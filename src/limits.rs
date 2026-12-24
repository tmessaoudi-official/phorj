//! Central, documented home for every resource limit the pipeline enforces — "symmetry as
//! policy" (M2 P3.5 Wave 2 Task 2.2). These previously lived as scattered bare consts in
//! `value.rs` (`MAX_CALL_DEPTH`), `parser.rs` (`MAX_NEST_DEPTH`), and `checker.rs`
//! (`MAX_EXPR_DEPTH`); collecting them here makes the Wave 0 crash-guards a single, legible
//! posture rather than three independent patches, and gives one place to tune them.
//!
//! All three depth limits exist to keep adversarial-but-bounded input faulting *cleanly* (exit 1
//! with a `Diagnostic`) rather than overflowing the native stack (SIGABRT). They are reachable
//! because `cli::on_deep_stack` runs the whole pipeline on a 256 MB worker thread (see
//! `recursion-guards-pipeline-thread`).

/// Maximum call-frame depth, enforced **identically by both backends** — the interpreter's
/// `run_call` depth counter and the VM's `frames` cap. Exceeding it is a clean `"stack overflow"`
/// runtime error (exit 1), never an abort. A *single shared* limit is what keeps interp ≡ VM
/// in the fault path: separate limits would let one backend succeed where the other errors.
///
/// The value is far below what the VM's heap-allocated frames could hold (it formerly capped at
/// `64*1024`) because the interpreter recurses on the *native* Rust stack (~14 KB/frame in debug,
/// so ~875 frames fit a default 12.2 MB stack). `cli::cmd_treewalk`/`cmd_run` run the whole pipeline
/// on a dedicated 256 MB-stack thread so this limit is reachable with >4× native margin.
pub const MAX_CALL_DEPTH: usize = 4096;

/// Cap on expression-nesting depth in the recursive-descent parser. Past it, the parser returns a
/// clean `Diagnostic` instead of overflowing the native stack (SIGABRT) — measured: nested parens
/// abort the parser around ~1750 levels on the default 12.2 MB stack. The parser runs on the
/// caller's thread (a 2 MB test thread, wasm), so this limit is its own, far below that ceiling; real
/// source never nests beyond a few dozen. Expressions, statements, types and patterns share the one
/// counter (`crate::nesting`), so mixing them cannot nest deeper than one of them alone.
pub const MAX_NEST_DEPTH: usize = 512;

/// Cap on expression-tree depth, enforced by the parser (`crate::nesting`, so that `phg format` and
/// `phg lift` are bounded too) and again by the checker's `check_expr`. [`MAX_NEST_DEPTH`] bounds
/// *nesting* (parens, unary chains), but a long left-associative chain like `1+1+…` is built
/// *iteratively* and so escapes that limit — yet still produces a deeply left-leaning AST that
/// every recursive walker (checker, interpreter, compiler, printer, `Drop`) descends. Bounding it
/// faults such input cleanly (identically on interp/VM) instead of letting a walker overflow its
/// stack. Measured: a chain overflows the
/// 256 MB pipeline thread around ~50–100k terms, so this sits well below with margin.
pub const MAX_EXPR_DEPTH: usize = 10_000;

/// Cap on the parts of one checked type. A type can double at each line of a program, so without a cap
/// a few dozen lines take all memory; written types have a few dozen parts.
pub const MAX_TYPE_PARTS: usize = 1_000;

/// Cap on the `else if` links above any one point of a program. A chain is written flat but stored
/// nested (each `else if` is the sole statement of the `else` before it), so every walker recurses once
/// per link. Measured 2026-12-22: a chain of 9,000 overflowed the parser on the main thread's 8 MB.
pub const MAX_ELSE_IF_CHAIN: usize = 2_000;

/// Cap on the tokens the parser may copy while it expands or-patterns (`1 | 2 => body` becomes one arm
/// per alternative, each with its own copy of the body). The copies of nested matches multiply, so
/// without a cap a short file grows a tree that exhausts memory. Real programs copy a few thousand.
pub const MAX_OR_PATTERN_COPIES: usize = 250_000;

/// Cap on the tokens the compiler may copy for the `finally` blocks of one file: each way out of a `try`
/// (its end, a `catch`, a `return`, a `break`) runs its own copy, and nested ones multiply. A file may copy 32 more for each token it holds.
pub const MAX_FINALLY_COPIES: usize = 1_000_000;

/// Cap on the members the types of a program take from their parents and traits, each counted once for
/// every type that takes it: a class of 4,000 methods with 4,000 heirs is a 250 KB file and 16 million
/// methods.
pub const MAX_INHERITED_MEMBERS: usize = 500_000;

/// Cap on what the calls of a program copy of the defaults they leave out: one for each, and one more
/// for every 16 bytes of its text.
pub const MAX_DEFAULT_COPIES: usize = 1_000_000;

/// Cap on the instructions of one compiled program. The compiler writes a `finally` once per way out of
/// its `try`, a pop per local at each `break`, and an inherited constructor once per class.
pub const MAX_PROGRAM_OPS: usize = 10_000_000;

/// How deep `phg lift` writes one string inside a hole of another: the escapes double per level.
pub const MAX_NESTED_STRINGS: usize = 8;

/// Nesting limit of `Json.parse`, matching PHP's `json_decode` default `$depth = 512`. PHP counts the
/// innermost value's level too, so at most `MAX_JSON_DEPTH - 1` = 511 nested arrays/objects decode and
/// 512 return `null` (measured on php-8.5.11, audit 2026-10-07 A3). Equal limits keep the native legs
/// and the transpiled `json_decode` agreeing on untrusted input, and bound the parser's recursion.
pub const MAX_JSON_DEPTH: usize = 512;

/// Native stack of every thread that runs user code or walks a user's AST: the pipeline thread
/// (`cli::on_deep_stack`) and each `phg serve` pool worker. The depth limits above only fault cleanly
/// when they are reached before this stack ends, so a thread with the platform's default (2 MB) would
/// abort the whole process instead. Only the pages a thread touches take memory.
pub const DEEP_STACK_BYTES: usize = 256 * 1024 * 1024;

/// What the tree-walker leaves free below its last step: one step's own frames, and a native's.
const STACK_RESERVE: usize = 16 * 1024 * 1024;

/// Where the stack stands: the address of a local of this call.
#[inline(always)]
pub fn stack_address() -> usize {
    let here = 0u8;
    std::ptr::from_ref(std::hint::black_box(&here)).addr()
}

/// The stack one native may use to walk a nested value; the tree-walker's reserve holds it.
const NATIVE_STACK: usize = 8 * 1024 * 1024;

/// How deep a native that starts here may recurse: a value nests as deep as the program built it.
#[derive(Clone, Copy)]
pub struct NativeStack(usize);

impl NativeStack {
    pub fn here() -> NativeStack {
        let room = if cfg!(target_family = "wasm") {
            0
        } else {
            NATIVE_STACK
        };
        NativeStack(stack_address().saturating_sub(room))
    }

    /// The fault of a value nested too deep. On wasm, whose stack is small, nothing is checked.
    #[inline]
    pub fn check(self) -> Result<(), String> {
        if cfg!(not(target_family = "wasm")) && stack_address() < self.0 {
            return Err(crate::value::faults::FAULT_STACK_OVERFLOW.to_string());
        }
        Ok(())
    }
}

/// The lowest address the tree-walker may reach on a [`DEEP_STACK_BYTES`] stack that has just been
/// entered. [`MAX_CALL_DEPTH`] and [`MAX_NEST_DEPTH`] each hold alone, but a deep call inside deep nesting
/// needs their product, which no stack holds. 0 (no check) on wasm, which has one small stack.
pub fn stack_floor() -> usize {
    if cfg!(target_family = "wasm") {
        return 0;
    }
    stack_address().saturating_sub(DEEP_STACK_BYTES - STACK_RESERVE)
}

/// Bit width of the language's integer scalar (`int` → Rust `i64`, two's-complement). Documented
/// here as policy; the overflow bound itself is enforced by the checked kernels in `value.rs`
/// (`int_add`/`int_mul`/… → `FAULT_INT_OVERFLOW`). A future sized-int / bignum surface (M3) is the
/// expected consumer.
pub const INT_BITS: u32 = i64::BITS;

/// Bit width of the language's floating scalar (`float` → Rust `f64`, IEEE-754 binary64). Float
/// arithmetic does not fault on overflow (it yields `inf`/`NaN`, matching the interpreter); this
/// constant documents the width as policy alongside [`INT_BITS`].
pub const FLOAT_BITS: u32 = 64;

#[cfg(test)]
mod tests {
    use super::*;

    /// Lock the limit values: a change here is a deliberate policy decision, not an accident.
    #[test]
    fn limit_values_are_stable() {
        assert_eq!(MAX_CALL_DEPTH, 4096);
        assert_eq!(MAX_NEST_DEPTH, 512);
        assert_eq!(MAX_EXPR_DEPTH, 10_000);
        assert_eq!(MAX_ELSE_IF_CHAIN, 2_000);
        assert_eq!(MAX_OR_PATTERN_COPIES, 250_000);
        assert_eq!(MAX_FINALLY_COPIES, 1_000_000);
        assert_eq!(MAX_INHERITED_MEMBERS, 500_000);
        assert_eq!(MAX_DEFAULT_COPIES, 1_000_000);
        assert_eq!(MAX_PROGRAM_OPS, 10_000_000);
        assert_eq!(MAX_NESTED_STRINGS, 8);
        assert_eq!(MAX_JSON_DEPTH, 512);
        assert_eq!(MAX_TYPE_PARTS, 1_000);
        assert_eq!(INT_BITS, 64);
        assert_eq!(FLOAT_BITS, 64);
    }
}
