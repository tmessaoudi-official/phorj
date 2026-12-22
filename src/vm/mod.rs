//! Stack VM for a `Chunk` — `docs/specs/2026-06-15-m2-bytecode-vm-design.md` §6 (deleted spec;
//! upstream git history). P1–P3: scalar arithmetic/negate/print/return (P1); `main`-only
//! expression and statement surface (P2); user calls, clox-style call frames, and recursion (P3).
//! Output is captured into a String (mirrors `interpreter::interpret`) so the VM can be
//! differential-tested against the tree-walker.
//!
//! `run` returns a unified runtime `Diagnostic` (M2 P3.5 Wave 2 Task 2.1): the per-op `exec_op`
//! yields a bare fault body, and `run` attaches the source line from `Chunk.lines[ip]` so the
//! fault renders `runtime error at <line>: <body>`. The canonical body (`"division by zero"`,
//! `"integer overflow"`, …) is preserved verbatim, keeping error parity with the interpreter
//! (the `agree_err` oracle classifies by body, tolerating the VM-only line prefix).

use crate::chunk::{BytecodeProgram, Op, SeqOrd};
use crate::diagnostic::{Diagnostic, Fault};
use crate::limits::MAX_CALL_DEPTH;
use crate::value::{EnumVal, Instance, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// Whether the dispatch loop should fetch the next instruction or stop (the `main` frame
/// returned). Lets the per-op `exec_op` signal completion without owning the run loop.
enum Flow {
    Next,
    Done,
}

/// The JIT hot-function cache (b3b — wire `phg run` to the JIT). Shared across every `Vm` built for
/// one program via `Rc<RefCell<_>>`, so a function's native code is compiled **once per program**,
/// not once per `Vm` — critical for `phg benchmark`, which spins a fresh `Vm` each iteration (a
/// per-`Vm` cache would time cold Cranelift compilation against php's warmed JIT and erase the win).
///
/// Sharing across `Vm`s is sound because a [`crate::jit::Compiled`] is stateless: all run state is
/// the per-call `JitCtx` inside `run_unboxed`, so no cross-`Vm` leakage. The cache is keyed by
/// function index and is only valid for the one program it was built against (each program run gets
/// a fresh cache).
///
/// Only the UNBOXED path is cached/routed — it is the proven perf win. The boxed codegen stays the
/// byte-identity oracle, never a runtime (kernel-call-per-op would add fault/depth risk for no gain).
#[cfg(feature = "jit")]
pub struct JitCache {
    /// `idx → Some(compiled)` if the function (+ its transitive call graph) is unboxed-eligible,
    /// `idx → None` if a compile attempt proved it ineligible. A missing key means "not yet tried".
    compiled: std::collections::HashMap<usize, Option<Rc<crate::jit::Compiled>>>,
    /// Per-callee call counter driving the **hotness threshold**. A LOOPLESS function is compiled only
    /// after it has been called [`JIT_HOTNESS_THRESHOLD`] times, so a cold one-shot leaf never pays the
    /// Cranelift compile cost — the "never worse than the VM on cold code" guard that makes jit-by-
    /// default safe. A loop-containing function is compiled EAGERLY on its first call (a hot loop can
    /// live in a function called once — `bench(iters)` — so a call-count gate alone would wrongly skip
    /// it and lose the win). Correctness is unaffected either way: the VM and JIT are byte-identical
    /// (Invariant 1 / ovf-spec), so *which* path serves a call never changes output.
    attempts: std::collections::HashMap<usize, u32>,
    /// Number of `Op::Call` sites served natively by the JIT this program run. A VM-integration test
    /// asserts this `> 0` on a known-eligible program — a silent 100%-fallback would otherwise pass
    /// the differential identically and prove the JIT path was never hit.
    pub hits: u64,
    /// Code-5 REDOS: a compiled function ran natively, faulted, and re-executed on the VM —
    /// each redo pays BOTH costs, so a hot function redoing every call is a net perf LOSS
    /// (the observability half of the JIT-coverage metric).
    pub redos: u64,
}

/// How many times a **loopless** function must be called before it is JIT-compiled (loop-containing
/// functions compile eagerly on the first call — see [`JitCache::attempts`]). Small: recursion
/// (thousands of calls) and hot loops are unaffected; the guard exists only to spare cold one-shot
/// leaves the compile cost. Tunable — raise it to spare lukewarm (called-a-handful-of-times) functions
/// too, at the cost of delaying a genuinely-hot loopless function's compilation by a few calls.
#[cfg(feature = "jit")]
pub const JIT_HOTNESS_THRESHOLD: u32 = 2;

/// Runtime opt-out for the native JIT (`phg run --no-jit`). Default ON — the shipped binary JITs hot
/// functions out of the box. Read by [`crate::cli`]'s `vm_for` only when the `jit` feature is compiled;
/// a no-op on a `--no-default-features` (jit-off) build. Lets a user fall back to the pure VM without a
/// rebuild — an escape hatch for a suspected JIT issue (the VM is the byte-identical oracle). Not
/// feature-gated so `main` can set it unconditionally regardless of the compiled feature set.
static JIT_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Disable/enable the native JIT for this process (see [`static@JIT_ENABLED`]).
pub fn set_jit_enabled(on: bool) {
    JIT_ENABLED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the native JIT is enabled for this process (default `true`; `phg run --no-jit` clears it).
pub fn jit_enabled() -> bool {
    JIT_ENABLED.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(feature = "jit")]
impl JitCache {
    pub fn new() -> Self {
        Self {
            compiled: std::collections::HashMap::new(),
            attempts: std::collections::HashMap::new(),
            hits: 0,
            redos: 0,
        }
    }
}

#[cfg(feature = "jit")]
impl Default for JitCache {
    fn default() -> Self {
        Self::new()
    }
}

// Call-frame depth is capped by the shared `limits::MAX_CALL_DEPTH` (same limit the interpreter
// enforces, keeping the backends parity-identical). Exceeding it is a clean `"stack overflow"`
// runtime error rather than an OOM/abort (decision P3-4).

/// A live call frame: which function, the instruction pointer into its chunk, and the index
/// in the value stack where this frame's locals window begins (decision P3-1).
struct Frame {
    func: usize,
    ip: usize,
    slot_base: usize,
}

/// A live exception handler (M-faults 2b): the catch landing pad to jump to, plus the frame depth
/// and stack height to unwind to when a `Throw` reaches it. Pushed by `Op::PushHandler`, removed by
/// `Op::PopHandler` or consumed by an unwind.
struct Handler {
    catch_ip: usize,
    frame_depth: usize,
    stack_height: usize,
}

/// The process exit code carried by `main`'s return value (Batch-1 B; mirrors the interpreter's
/// `exit_code_of`): the `int` it returned, or `0` for `Value::Unit` (a `void` `main`).
fn exit_code_of(v: &Value) -> i64 {
    match v {
        Value::Int(n) => *n,
        _ => 0,
    }
}

/// Display name of a thrown value for an uncaught-exception message — its class for an instance,
/// else its type name (M-faults 2b; mirrors the interpreter's `throw_what` for trace parity).
fn throw_display(v: &Value) -> String {
    match v {
        Value::Instance(inst) => inst.class.to_string(),
        other => other.type_name().to_string(),
    }
}

pub struct Vm<'a> {
    program: &'a BytecodeProgram,
    stack: Vec<Value>,
    frames: Vec<Frame>,
    /// Program-lifetime `static` field storage (M-mut.7), indexed by `Op::GetStatic`/`SetStatic`.
    /// Seeded once from `program.static_seeds()` (the literal values; `None` = a computed static not
    /// set yet, whose read faults). Shared so every green task of one run uses the same statics
    /// (PER-TASK-STATICS; `vm::coop` hands it on).
    statics: std::rc::Rc<std::cell::RefCell<Vec<Option<Value>>>>,
    out: String,
    /// Active exception handlers, innermost last (M-faults 2b). `Op::PushHandler`/`PopHandler`
    /// maintain it; a `Throw` unwinds to the topmost handler owned by the current run loop.
    handlers: Vec<Handler>,
    /// Carries a thrown value alongside the [`THROW_SENTINEL`] fault (the analogue of the
    /// interpreter's field): set by `Op::Throw`, taken by the unwind that lands it or by the
    /// uncaught-exception path (M-faults 2b).
    pending_throw: Option<Value>,
    /// `main`'s return value, captured by `Op::Return` when the entry frame is about to pop (Batch-1
    /// B). `do_return` discards a return value once the stack is empty, so it is stashed here first;
    /// [`run_main`](Vm::run_main) reads its `int` (or `0` for `Value::Unit`) as the process exit code.
    exit_value: Value,
    /// How many `s = s + x` appends ran IN PLACE (the DEC-431 B accumulator peephole in
    /// `Op::Concat`). A test asserts it is non-zero on the idiom — the memory rule is "prove
    /// `hits > 0`, not wall-clock", because a fast-path that silently never fires reads green.
    pub(crate) concat_in_place: u64,
    /// Open `Output.capture` calls: the live stdout drain (`crate::live_out`) waits while > 0.
    capturing: u32,
    /// Per-site monomorphic **inline caches** for `Op::GetField`/`SetField` (M-perf S2), indexed
    /// `[func][ip]`. A site that repeatedly reads one class hits `(layout_ptr, slot)` and skips the
    /// `name → slot` hash entirely (and the name clone); a class change at the site refills it. The
    /// key is the receiver's `ClassLayout` pointer — every instance of one class shares that `Rc`, so
    /// a raw-pointer compare is an exact, allocation-free monomorphism test. Classes are immutable, so
    /// a filled entry never goes stale. Built empty per run (a fresh `Vm`), so no cross-run leakage.
    field_caches: Vec<Vec<FieldCache>>,
    /// Per-site monomorphic **inline caches** for `Op::CallMethod` (perf: methodcall micro is
    /// dispatch-bound — measured 2 heap allocs/call go entirely to rebuilding the `(class, method)`
    /// lookup key, atop a hash+`HashMap` probe, per call). Indexed `[func][ip]` exactly like
    /// [`field_caches`]. A monomorphic site hits `(layout_ptr, func_idx)` and skips the two owned-String
    /// key allocations, the hash, AND the `methods` probe; a class change refills it. Keyed by the
    /// receiver's `ClassLayout` pointer (every instance of one class shares that `Rc` — a raw-pointer
    /// compare is an exact, allocation-free monomorphism test). **Only ever filled for NON-overloaded
    /// methods** — an overloaded method selects by argument *values* at runtime, so it must never be
    /// cached to a single target; overloaded sites keep the null sentinel and always take the full path.
    /// A hit therefore returns exactly the func the `methods` probe would (byte-identical by
    /// construction); the fault/miss path is the unchanged existing lookup. Built empty per run.
    method_caches: Vec<Vec<MethodCache>>,
    /// Green-thread coordination (M6 W4): the scheduler/id-allocator + finished-task results. Owned
    /// per-`Vm` in the synchronous-degenerate path (`spawn` runs eagerly, storing its result here;
    /// `join` reads it); the cooperative driver shares one `Coop` across every task-`Vm` instead.
    /// `Value::Channel`/`Task` carry the `ChanId`/`TaskId` allocated from this scheduler.
    coop: std::rc::Rc<std::cell::RefCell<crate::green::exec::Coop>>,
    /// Green-thread cooperative cutover (S4.3): the suspension handle of the coroutine *this* task-VM
    /// runs on. `Some` only inside the cooperative driver ([`coop::run_cooperative_vm`]); `None` on the
    /// ordinary synchronous run path, where `spawn` is eager and `recv`/`join` fault. The borrow is a
    /// closure-local of the driver's coroutine body (it shares the program-borrow lifetime `'a`).
    coop_suspend: Option<&'a dyn crate::green::exec::Suspend>,
    /// The owning bytecode program, held only by a **cooperative** task-VM so a `SpawnCall` can build a
    /// fresh child task-VM coroutine (which captures a `'static` `Rc`). `None` on the synchronous path.
    /// The `program` field above borrows from this same program; this `Rc` keeps it alive for the
    /// coroutine and clones cheaply into each spawned child.
    #[cfg_attr(
        not(all(feature = "green", not(target_arch = "wasm32"))),
        allow(dead_code)
    )]
    program_rc: Option<std::rc::Rc<BytecodeProgram>>,
    /// The JIT hot-function cache (b3b), shared across `Vm`s built for the same program. `None` on
    /// the default path (no JIT wired, or the `jit` feature is off) → the VM interprets every call.
    /// Set via [`with_jit`](Vm::with_jit) by `cmd_run`/`benchmark` when the feature is on.
    #[cfg(feature = "jit")]
    jit: Option<Rc<RefCell<JitCache>>>,
}

/// One inline-cache slot (M-perf S2): the `ClassLayout` pointer last seen at a field site and the
/// field's resolved slot. The `(null, _)` value is the never-filled sentinel (no real `Rc` is null).
/// Only ever *compared* by pointer — never dereferenced — so it carries no aliasing/lifetime hazard.
type FieldCache = std::cell::Cell<(*const crate::value::ClassLayout, u32)>;

/// One method-dispatch inline-cache slot: the **class-name** `str` data pointer last seen at a
/// `CallMethod` site and the resolved (non-overloaded) function index. `(null, _)` is the never-filled
/// sentinel. Only ever *compared* by pointer, never dereferenced — no aliasing/lifetime hazard.
///
/// Keyed by the class-NAME pointer, NOT the `ClassLayout` pointer (unlike [`FieldCache`]): a class name
/// is unique per class by definition (no two classes share an FQN), and every instance shares one
/// `Rc<str>` name (cloned from `ClassDesc.class`), so the name pointer is an exact, unconditional
/// per-class identity. The layout pointer only *happens* to be per-class today (each class gets a fresh
/// `ClassLayout::new`) — but method dispatch depends on the class, not the field shape, so a future
/// empty-layout dedup (tempting for zero-field DI services) would make two distinct classes share a
/// layout and silently return the wrong method. The name pointer is immune to that.
type MethodCache = std::cell::Cell<(*const u8, u32)>;

// cohesion split (M-Decomp W4): exec/closure clusters.
mod closure;
mod cmp_seq;
mod concat;
mod exec;
mod live;
mod runtime_class;

// Cooperative green-thread driver (M6 W4 / S4.3) — native + `green` only (stackful coroutines, which
// corosensei cannot provide on wasm32; the wasm VM keeps the eager model).
#[cfg(all(feature = "green", not(target_arch = "wasm32")))]
mod coop;
#[cfg(all(feature = "green", not(target_arch = "wasm32")))]
pub use coop::run_cooperative_vm;

impl<'a> Vm<'a> {
    pub fn new(program: &'a BytecodeProgram) -> Self {
        Self {
            program,
            stack: Vec::new(),
            frames: Vec::new(),
            statics: std::rc::Rc::new(std::cell::RefCell::new(program.static_seeds())),
            out: String::new(),
            handlers: Vec::new(),
            pending_throw: None,
            exit_value: Value::Unit,
            concat_in_place: 0,
            capturing: 0,
            // One cache cell per op in every function (sparse use — only field sites read it — but a
            // one-time, per-run allocation keyed directly by `ip`, so the hot path is a flat index).
            field_caches: program
                .functions
                .iter()
                .map(|f| {
                    f.chunk
                        .code
                        .iter()
                        .map(|_| std::cell::Cell::new((std::ptr::null(), 0u32)))
                        .collect()
                })
                .collect(),
            // Parallel per-site cache for `Op::CallMethod` (see field docs). Same `[func][ip]` shape.
            method_caches: program
                .functions
                .iter()
                .map(|f| {
                    f.chunk
                        .code
                        .iter()
                        .map(|_| std::cell::Cell::new((std::ptr::null(), 0u32)))
                        .collect()
                })
                .collect(),
            coop: std::rc::Rc::new(std::cell::RefCell::new(crate::green::exec::Coop::new())),
            coop_suspend: None,
            program_rc: None,
            #[cfg(feature = "jit")]
            jit: None,
        }
    }

    /// Attach a shared JIT hot-function cache (b3b). Eligible `Op::Call` targets are then compiled
    /// (once, on first call) to native code and run through the unboxed path, with a VM-fallback on
    /// any fault. Pass the SAME `Rc` to every `Vm` built for one program (e.g. across `benchmark`'s
    /// timed iterations) so compilation is amortized. Builder-style so non-JIT call sites are
    /// untouched.
    #[cfg(feature = "jit")]
    pub fn with_jit(mut self, cache: Rc<RefCell<JitCache>>) -> Self {
        self.jit = Some(cache);
        self
    }

    /// Build a VM for a cooperative green task (S4.3): same as [`new`](Vm::new) but with a suspension
    /// handle, sharing `coop` (the scheduler + task results + spawn queue) with every sibling task so
    /// the shared `green::sched` kernel drives identical interleaving on both backends. The caller sets
    /// [`program_rc`](Vm::program_rc) so this task can itself `spawn`. Native + `green` only.
    #[cfg(all(feature = "green", not(target_arch = "wasm32")))]
    pub(super) fn new_cooperative(
        program: &'a BytecodeProgram,
        coop: std::rc::Rc<std::cell::RefCell<crate::green::exec::Coop>>,
        suspend: &'a dyn crate::green::exec::Suspend,
    ) -> Self {
        let mut vm = Vm::new(program);
        vm.coop = coop;
        vm.coop_suspend = Some(suspend);
        vm
    }

    /// Execute the program from `main`, returning captured output (`Ok`) or a runtime
    /// error (`Err`). Stdout-only wrapper over [`run_main`](Vm::run_main) — preserves every existing
    /// caller and the differential harness (which gates stdout identity).
    pub fn run(self) -> Result<String, Diagnostic> {
        self.run_main().map(|(out, _exit)| out)
    }

    /// Like [`run`](Vm::run), but also returns `main`'s exit code (Batch-1 B): the `int` it returned,
    /// or `0` for a `void` `main`. The CLI maps it to the process exit status.
    pub fn run_main(self) -> Result<(String, i64), Diagnostic> {
        self.run_main_counting().map(|(out, exit, _)| (out, exit))
    }

    /// Like [`run_main`](Vm::run_main), but a fault also hands back the stdout written before it
    /// (DEC-530): the CLI prints that first, then the error, as PHP does. Kept off [`Diagnostic`]
    /// because a `Diagnostic` rides the interpreter's hot `Signal` type and must stay small.
    pub fn run_main_keeping_output(self) -> Result<(String, i64), crate::diagnostic::Faulted> {
        self.run_main_inner().map(|(out, exit, _)| (out, exit))
    }

    /// [`run_main`](Vm::run_main) plus the count of in-place accumulator appends (DEC-431 B) —
    /// for the test that proves the fast path FIRES, not merely that the answer is right.
    pub(crate) fn run_main_counting(self) -> Result<(String, i64, u64), Diagnostic> {
        self.run_main_inner().map_err(|f| f.diag)
    }

    fn run_main_inner(mut self) -> Result<(String, i64, u64), crate::diagnostic::Faulted> {
        // Fail fast on malformed bytecode (a compiler bug) with a clean error instead of a panic
        // mid-execution — keeps the no-crash contract (EV-7). See `BytecodeProgram::validate`.
        // Bytecode-validation faults have no source line, so they surface position-less.
        if let Err(e) = self.program.validate() {
            return Err(Fault::boxed(Diagnostic::runtime(e), String::new()));
        }
        // Batch-1 B/D: lay out the entry frame's slots. A class-static entry's compiled `Function`
        // reserves slot 0 for `$this` (a dummy receiver — a static method never reads it), so push a
        // placeholder first. Then a one-parameter `main` receives the program argv as the next slot;
        // a zero-parameter `main` gets nothing. `E-MAIN-SIGNATURE` bounds the params to 0 or 1.
        if self.program.main_is_static {
            self.stack.push(Value::Unit);
        }
        if self.program.main_params == 1 {
            self.stack.push(crate::native::process_args_value());
        }
        self.frames.push(Frame {
            func: self.program.main,
            ip: 0,
            slot_base: 0,
        });
        match self.run_to_completion() {
            Ok(()) => {}
            // `Runtime.exit(code)` (DEC-238): the clean-exit sentinel is a NORMAL completion — and
            // it is a shutdown, so the handlers run before the output is handed back (DEC-204).
            Err(e) if crate::chunk::exit_sentinel_code(&e.message).is_some() => {
                let code = crate::chunk::exit_sentinel_code(&e.message).expect("guarded");
                let code = self.run_shutdown_handlers().unwrap_or(code);
                return Ok((self.out, code, self.concat_in_place));
            }
            Err(e) => {
                // A faulting `main` is still a termination, so cleanup still runs — the same reason a
                // `finally` block is not skipped by the exception that triggered it.
                let exit = self.run_shutdown_handlers();
                // DEC-530: the output written before the fault (and by the handlers) goes back too.
                return Err(Fault::new(e, self.out, exit));
            }
        }
        // `main`'s return value was stashed into `exit_value` by its `Op::Return` (or left `Unit` for a
        // `void` `main`); the CLI maps the code to the process exit status. Read BEFORE the handlers
        // run — each one completes as a root frame and therefore overwrites `exit_value` with its own
        // result, which would otherwise silently become the program's exit status.
        let exit = exit_code_of(&self.exit_value);
        // DEC-204 / DEC-497 — the shutdown handlers run HERE, the VM twin of the interpreter's drain
        // in `run_program_main`: after `main`, while this Vm still owns both the call machinery and
        // the output buffer, so a cleanup message lands on the same stdout `main` was writing.
        let exit = self.run_shutdown_handlers().unwrap_or(exit);
        Ok((self.out, exit, self.concat_in_place))
    }

    /// Invoke a single resolved top-level function `entry` with pre-built `args`, returning its return
    /// **value** plus captured stdout — the VM analog of [`crate::interpreter::call_named`], used by the
    /// serve runtime (`crate::serve`) to run `respond(bytes) -> bytes` once per request on the bytecode
    /// backend instead of the tree-walker (perf: the VM avoids the per-node tree-walk — measured
    /// ~2.3× lower end-to-end serve latency on a representative handler). `args` become slots
    /// `0..arity` at the frame base, exactly as `Op::Call` lays out a callee's window. **Non-cooperative
    /// by design** — it mirrors `call_named` (which enters `run_call` directly, not the green-thread
    /// driver), so `interp ≡ VM` holds on the serve path; a `respond` body never uses concurrency.
    /// A fresh [`Vm`] per call re-seeds `statics` from `static_seeds()` and runs the computed
    /// initializers again, so each request starts from freshly initialized statics — identical to
    /// `call_named` building a fresh interpreter each call.
    pub fn run_entry(
        mut self,
        entry: usize,
        args: Vec<Value>,
    ) -> Result<(Value, String), Diagnostic> {
        self.program.validate().map_err(Diagnostic::runtime)?;
        self.run_static_init()?;
        // The callee window: args occupy slots `0..arity` at `slot_base = 0` (the entry frame is the
        // bottom frame, so its base is the empty stack). The compiler laid out `entry`'s body to read
        // its parameters from exactly these slots.
        for a in args {
            self.stack.push(a);
        }
        self.frames.push(Frame {
            func: entry,
            ip: 0,
            slot_base: 0,
        });
        self.run_to_completion()?;
        // `entry`'s `Op::Return` fired with `frames.len() == 1` (it is the bottom frame), so its return
        // value is in `exit_value`. (An entry that fell off the end without a `Return` — a compiler bug,
        // never emitted — would leave `Unit`, which the serve bridge degrades to a 500. Fine.)
        Ok((self.exit_value, self.out))
    }

    /// Drive the frame stack to completion: fetch/execute ops until the bottom frame returns (or an
    /// `Op` signals [`Flow::Done`]), leaving captured stdout in `self.out` and the entry frame's return
    /// value in `self.exit_value`. Shared by [`run_main`](Vm::run_main) and [`run_entry`](Vm::run_entry)
    /// — the caller sets up the entry frame + args, then reads the results it wants. Returns a
    /// positioned runtime `Diagnostic` on an uncaught fault.
    fn run_to_completion(&mut self) -> Result<(), Diagnostic> {
        // Copy the program reference out of `self` (it is `&'a`, so this is a pointer copy, not a
        // borrow of `self`): `code`/`op` below then borrow `program` (lifetime `'a`), leaving `self`
        // free for the `&mut` `exec_op` call — so the op need not be cloned each fetch (M-perf).
        let program = self.program;
        // DISPATCH CACHE (DEC-448). `func → code` is IMMUTABLE for the program's lifetime, so caching
        // the last one is sound whatever the frame stack does — including recursion, where a new frame
        // with the same `func` wants the very same slice. Without it every single op re-walked
        // `program.functions[func].chunk.code`: a bounds-checked index plus a two-hop deref, per
        // instruction.
        let mut cached: Option<(usize, &'a [Op])> = None;
        loop {
            // ONE `last_mut` instead of three bounds-checked `self.frames[fr]` indexes: read `func`
            // and `ip`, and do the pre-increment, inside a single borrow. The borrow ends here so
            // `self` is free for the `&mut exec_op` call below.
            let fr = self.frames.len() - 1;
            let (func, ip) = {
                let f = self
                    .frames
                    .last_mut()
                    .expect("vm frame stack empty (compiler bug)");
                let ip = f.ip;
                f.ip = ip + 1;
                (f.func, ip)
            };
            let code = match cached {
                Some((cf, c)) if cf == func => c,
                _ => {
                    let c = program.functions[func].chunk.code.as_slice();
                    cached = Some((func, c));
                    c
                }
            };
            if ip >= code.len() {
                // The compiler emits a trailing `Return` for every function (P3-7); reaching
                // the end without one is a compiler bug — treat as an implicit `Unit` return.
                // `ip` was pre-incremented above; nothing reads it again on this path.
                self.do_return(Value::Unit);
                if self.frames.is_empty() {
                    return Ok(());
                }
                continue;
            }
            // Borrow the op from `program` (no clone — see the note on `exec_op`).
            let op = &code[ip];
            // `ip` is the *pre-increment* index — the op that actually executes. On a fault,
            // locate it via this function's `Chunk.lines[ip]` and surface a positioned runtime
            // `Diagnostic`. (The tree-walker can't supply a line — a deliberate backend
            // asymmetry the `agree_err` oracle tolerates: it classifies by fault body, not text.)
            match self.exec_op(op, code.get(ip + 1), fr, func) {
                Ok(Flow::Next) => {}
                Ok(Flow::Done) => return Ok(()),
                Err(msg) => {
                    // A thrown exception: unwind to the nearest handler (any handler, floor 0) and
                    // resume at its catch landing pad. If none exists, it escapes `main` uncaught —
                    // fall through to the diagnostic path below with an uncaught-exception body
                    // (the checker's `E-UNCAUGHT-THROW` makes this unreachable for a checked program).
                    if msg == crate::chunk::THROW_SENTINEL && self.unwind_throw(0) {
                        continue;
                    }
                    // Walk the live call stack innermost → outermost. Each frame's line is the source
                    // line of the op it is paused on: the faulting op for the top frame, the pending
                    // `Call` for the rest. `Frame.ip` was pre-incremented before `exec_op`, so `ip - 1`
                    // is that op. `file` is filled later by the loader source map (Task 4).
                    let frames: Vec<crate::diagnostic::Frame> = self
                        .frames
                        .iter()
                        .rev()
                        .map(|fr| {
                            let fline = self.program.functions[fr.func]
                                .chunk
                                .lines
                                .get(fr.ip.saturating_sub(1))
                                .copied()
                                .unwrap_or(0);
                            crate::diagnostic::Frame {
                                function: self.program.functions[fr.func].name.clone(),
                                file: None,
                                line: fline,
                                col: 0,
                            }
                        })
                        .collect();
                    let line = frames.first().map_or(0, |f| f.line);
                    // An uncaught throw (no handler matched above) surfaces as an uncaught-exception
                    // fault naming the thrown type; any other `msg` is a plain runtime fault.
                    let body = if msg == crate::chunk::THROW_SENTINEL {
                        let what = self
                            .pending_throw
                            .take()
                            .map_or_else(|| "?".to_string(), |v| throw_display(&v));
                        format!("uncaught exception `{what}`")
                    } else {
                        msg
                    };
                    return Err(Diagnostic::runtime_at_line(body, line).with_frames(frames));
                }
            }
        }
    }

    /// Try to unwind a pending `Throw` to the topmost handler owned by the current run loop (one
    /// whose `frame_depth` is above `floor`: `0` for the main loop, `target_depth` for a re-entrant
    /// `run_until`). On success, truncate frames + stack to the handler's marks, push the thrown
    /// value, jump the landed frame to the catch landing pad, and return `true` (ready to resume).
    /// On no handler, leave all state — including `pending_throw` — untouched and return `false`
    /// (the caller propagates the sentinel / reports an uncaught exception). M-faults 2b.
    fn unwind_throw(&mut self, floor: usize) -> bool {
        match self.handlers.last() {
            Some(h) if h.frame_depth > floor => {
                let h = self.handlers.pop().expect("checked by the guard");
                let v = self
                    .pending_throw
                    .take()
                    .expect("the throw sentinel implies a pending value");
                self.frames.truncate(h.frame_depth);
                self.stack.truncate(h.stack_height);
                self.stack.push(v);
                let top = self.frames.len() - 1;
                self.frames[top].ip = h.catch_ip;
                true
            }
            _ => false,
        }
    }

    /// Unwind the current frame: truncate its locals window and pop it; if a caller remains,
    /// push the return value onto the caller's stack (decision P3-2).
    fn do_return(&mut self, rv: Value) {
        let base = self.frames[self.frames.len() - 1].slot_base;
        debug_assert!(
            base <= self.stack.len(),
            "vm return base {base} > stack len {} (func {})",
            self.stack.len(),
            self.frames.last().map_or(usize::MAX, |f| f.func)
        );
        self.stack.truncate(base);
        self.frames.pop();
        // Drop any handler that belonged to the frame just popped (defensive: the compiler emits a
        // `PopHandler` on every normal/transfer exit from a try body, so a live handler should not
        // outlive its frame — but a future codegen path must never leave a dangling handler that a
        // later `Throw` could wrongly catch). M-faults 2b.
        let depth = self.frames.len();
        self.handlers.retain(|h| h.frame_depth <= depth);
        if !self.frames.is_empty() {
            self.stack.push(rv);
        }
    }
}

/// Ordering comparison for `Lt`/`Gt`/`Le`/`Ge` on int or float operands. The ordering and the
/// comparability fault are single-sourced in `value::compare_ord` (the interpreter calls the same
/// fn); only the `Op`→bool projection below is VM-local. NaN compares `false`.
fn compare(op: &Op, a: &Value, b: &Value) -> Result<bool, String> {
    let kind = match op {
        Op::Lt => SeqOrd::Lt,
        Op::Gt => SeqOrd::Gt,
        Op::Le => SeqOrd::Le,
        Op::Ge => SeqOrd::Ge,
        _ => unreachable!("compare only called with Lt/Gt/Le/Ge"),
    };
    Ok(cmp_seq::project_bool(
        crate::value::compare_ord(a, b)?,
        kind,
    ))
}

mod shutdown;
mod stack;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_concat;
