# Phorj Invariants

> **Numbering: `T-n` (technical), prefixed 2026-09-09 by DEC-518 — and it is NOT the same scale as
> `CLAUDE.md`'s delivery invariants.** The two lists were both numbered 1..n and the numbers COLLIDED:
> `CLAUDE.md` 7 is the **CTy-operand trap**, this file's 7 is **one `Diagnostic`**; 13 collides too
> (file-size caps vs the JIT sticky-flag rule). Only 1, 2 and 11 ever aligned. Every citation in
> `SLICE-STATE.md`, the plans and the register uses **`CLAUDE.md`'s** scale — so "the Invariant-7 trap"
> means the CTy trap, never `T-7`. The prefix was chosen over a renumbering so that nothing already
> written is renamed and the JIT rule keeps its identity as `T-13`.


The load-bearing rules that keep Phorj correct. Each is non-obvious, easy to break with a
plausible-looking change, and enforced somewhere concrete. Read this before touching the backends,
the value kernels, or the `Op` set. (Companion to `docs/ARCHITECTURE.md` for the layout, and the
frozen design records in `docs/specs/`.)

## T-1. Backend parity is the spine — `run --tree-walker` ≡ `run` (the VM), byte-identical
The tree-walking interpreter (`phg run --tree-walker`) and the bytecode VM (`phg run`, the
default engine) must produce
**identical stdout *and* identical failure behaviour** for every program. This is the project's
central correctness contract.
- **Enforced by** `tests/differential.rs`: `agree(src)` compares the `Ok` output; `agree_err(src)`
  compares *failures* by semantic `FaultKind` (matched on the fault **body** substring —
  `"division by zero"`, `"integer overflow"`, … — not the raw rendered string, because the CLI
  adds per-stage prefixes and the VM adds a source-line prefix the interpreter lacks).
- **Why it bites:** the original `Op::Neg` P0 (negating `i64::MIN`) hid in the gap that existed
  before `agree_err` — the Ok-only oracle never saw divergent *crashes*.
- **Third surface (M2.5 `phg build`):** a standalone binary runs its **embedded source** through
  `cli::cmd_run_exit` at startup (the self-detect hook in `src/main.rs:32`), so its output MUST equal
  `phg run <file>`. **Enforced by** `tests/build.rs::built_binary_matches_vm`. The startup
  hook must keep dispatching through `cmd_run_exit` (the VM leg — never `cmd_treewalk_exit`) and must
  not transform the source before execution — otherwise the distribution layer silently drifts off the
  spine while the differential suite (which never builds a binary) stays green.
  - **Cross-targets (Phase 2):** the surface now spans cross-built binaries. The stub-cache key is the
    **FNV-1a-64 of the running phg binary's bytes**, so a rebuilt phorj ⇒ cache miss ⇒ fresh stub —
    a stale stub can never embed your source into an *old* VM. Cross-parity is gated by
    `cross_musl_binary_matches_vm` (native exec) and `cross_windows_section_round_trips` (PE section
    round-trip). The object-file section readers (ELF/PE/Mach-O/fat) honor **EV-7**: every offset uses
    checked arithmetic, and malformed/adversarial images return `None`, never a panic or OOB read.

### Where the legs may differ

The exceptions to byte identity, each ruled (DEC-842). `tests/byte_identity_exceptions.rs` checks that each row's ruling
and test exist, that the count is the one `README.md` and `CLAUDE.md` give, and that the limits are the ones in the code; it
cannot find a difference nobody wrote down. The test a row names shows its native half where PHP cannot run it.

- A feature with no PHP mapping is no difference: `phg transpile` refuses it by name (`E-TRANSPILE-…`,
  `E-FOREIGN-RUNTIME`), so there is no PHP to compare (Invariant 14). Concurrency has a row because Invariant 1 names it.
- Three trades leave a difference on a narrow shape, disclosed in `KNOWN_ISSUES.md`: a decimal compared inside an
  erased generic body (STRING-EQ-DECIMAL-ERASED, DEC-557), a link planted while a durable write runs
  (DURABLE-FS-PHP-LEG, DEC-719), and the null `systemMessage` of a file error where PHP does not say why an fsync failed
  (same entry, DEC-907).
- Any other difference is a defect, in the queue of `docs/plans/SLICE-STATE.md`.

<!-- byte-identity-exceptions -->
| Exception | What differs | Ruling | Test |
|---|---|---|---|
| Concurrency | `spawn`, `Channel` and `Task` have no PHP leg: `phg transpile` refuses them (`E-CONCURRENCY-NO-PHP`) | DEC-369 | `src/cli/tests/concurrency_no_php.rs::every_use_of_green_threads_is_refused` |
| A wait under a signal | A signal ends a `Time.sleep` early on the native legs; PHP sleeps on | DEC-487 | `tests/signal_cli.rs::a_signal_wakes_a_sleep_and_the_handlers_run` |
| A wait under a signal | A signal ends a waiting read of stdin on the native legs; PHP dies by the signal | DEC-798 | `tests/signal_read.rs::a_signal_ends_a_waiting_read_and_the_handlers_run` |
| A wait under a signal | The same for a wait for a child process or for another process's file lock | DEC-863 | `tests/signal_wait.rs::a_signal_ends_the_wait_for_a_child` |
| Resource limits | Calls nest 4096 deep, then `stack overflow`; PHP has no such count and goes on until its memory or stack limit | DEC-842 | `tests/byte_identity_exceptions.rs::a_call_deeper_than_the_limit_faults_natively_only` |
| Resource limits | The nesting inside every live call counts on the stack of the tree-walker, so it may stop with `stack overflow` before 4096 calls where the VM goes on | DEC-891 | `tests/deep_inputs.rs::a_deep_call_inside_deep_nesting_faults_in_the_tree_walker` |
| Resource limits | A program that compiles to more than 10,000,000 instructions is refused by `phg run`; the tree-walker and PHP compile none | DEC-892 | `tests/copy_limits.rs::the_instructions_of_a_program_are_bounded` |
| Resource limits | A value nested too deep for `Json.stringify` or `Debug.dump` to write faults natively with `stack overflow`; PHP goes on until its memory limit | DEC-842 | `tests/deep_inputs.rs::a_value_nested_too_deep_to_write_is_a_fault` |
| Resource limits | `==` on a chain of tens of thousands of instances takes more than PHP's default 128 MB there | DEC-842 | `tests/byte_identity_exceptions.rs::a_very_long_chain_is_compared_natively_only` |
| Resource limits | Memory: the native legs ask the machine, PHP stops at its `memory_limit` | DEC-842 | `tests/alloc_limit/main.rs::a_native_sized_by_a_number_past_the_limit_is_refused` |
| Resource limits | A regex too large for the native engines is refused there; PCRE takes it or has limits of its own | DEC-884 | `src/ext/regex/tests_memory.rs::a_pattern_too_large_to_compile_is_refused` |
<!-- /byte-identity-exceptions -->

## T-2. The interpreter is the reference oracle
The ruling or the spec decides who is right (DEC-848, 2026-12-21). Where neither says, the **interpreter breaks the
tie**: it is the older, simpler implementation, and new VM behaviour is validated *against* it, never the reverse. It
was the wrong leg three times, so an agreement with it is not proof on its own.

## T-2b. Mechanical exhaustiveness covers `Expr` / `Stmt` / `Pattern`, not just `Op` (DEC-356)
A new `Op` variant must extend three exhaustive, wildcard-free matches (Invariant 3 below / rule 3 in
`CLAUDE.md`). **The identical rule now applies to `Expr` (38 variants), `Stmt` (16) and `Pattern` (11) — and,
since CD-31 (2026-09-02), to `Item` (8): the item-level walks that dispatch on `Item` carry explicit arms,
`item_leaves!()` exists, and the loader's `resolve_item`/`resolve_expr` are under the same ratchet (K8).**
- **A named catch-all is WORSE than `_`**: `other => other` / `leaf => leaf` compiles cleanly, reads as
  deliberate, and greps as a *handled* case. Both forms are banned in a rewriter's total walk.
- The leaf sets are single-sourced as macros in `src/ast/leaves.rs` (`expr_leaves!`, `stmt_leaves!`,
  `pattern_leaves!`) — an or-pattern, so `rustc` keeps checking exhaustiveness. Adding a variant breaks
  the build at every site until someone rules whether it is a leaf. A `fn is_leaf(&Expr) -> bool` would
  reintroduce the catch-all by the back door, which is why these are macros.
- `ast::leaves::tests::no_fixed_rewriter_regrows_a_catch_all` asserts no fixed rewriter regrows one.
- **What this class costs when it slips:** `rewrite_html`'s catch-all swallowed `Expr::Tuple`, so
  `var (a, b) = (html"<p>{n}</p>", 1);` left the literal unresolved and the compiler PANICKED on valid
  user code — `unreachable!("html literal not resolved before compilation")` [Verified by before/after].
- **Exemptions are recorded, never silent.** `rewrite_ufcs`'s `apply_repl` kept a catch-all (CD-27, its
  domain being checker-CONSTRUCTED replacement shapes) until 2026-12-09, when its fallback became a re-walk
  and the exemption ended. A classifier whose fallback is the safe answer (CD-32:
  `expr_is_never`, where only a provable `never` is `true`) keeps its `_ => false` under a
  `// catch-all exempt (CD-<n>): <reason>` comment, which is the only form the ratchet accepts. CD-32
  (2026-10-08, audit A2) also brought the last six walking files under it, after `new` inside a tuple
  panicked all three backends. Full rule:
  `docs/specs/UNIFIED-SPEC.md#mechanical-exhaustiveness-for-exprstmtpattern`.

## T-3. Arithmetic & comparison are single-sourced in `src/value/`
The checked integer kernels (`int_add/sub/mul/div/rem/neg → Result<i64, String>`), the float
kernels (`float_*`), and `compare_ord` live **once**, in `src/value/` (the checked kernels + canonical fault consts in
`src/value/arith.rs`). Both backends call them.
- **Never** re-inline `checked_*` / `partial_cmp` / a fault string in `src/interpreter/` or `src/vm/` —
  that re-opens the dual-implementation drift that caused the `Op::Neg` P0.
- `value::three_way` sits **alongside** `compare_ord` and is single-sourced for the same reason. It is
  the `<=>` projection — `Less/Equal/Greater → -1/0/1`, and NaN's `Ok(None) → 1` to match PHP, whose
  `(a==b) ? 0 : (a<b ? -1 : 1)` shape makes every NaN comparison false. Writing that `None → 1` arm
  per-backend would have been three chances to drift on a case no ordinary program exercises; there
  is one copy, and the three legs call it (DEC-512).
- The three canonical fault bodies (`FAULT_DIV_ZERO`, `FAULT_MOD_ZERO`, `FAULT_INT_OVERFLOW`) are
  `pub const` in `src/value/arith.rs`; the `agree_err` oracle classifies on these exact bodies, so changing a
  body string is a parity-affecting change.
- **Every OTHER fault body is single-sourced the same way, in `src/value/faults.rs`** (DEC-361 —
  Wave 1.5). That module is the one import surface: it re-exports the arithmetic consts above and defines
  the rest (`FAULT_STACK_OVERFLOW`, `FAULT_INDEX_OOB`, `FAULT_NON_EXHAUSTIVE_MATCH`, …), with the
  payload-carrying bodies as FUNCTIONS (`panic_with`, `assert_with`, `no_field`, `no_enum_case`) so the
  message *shape* cannot be re-typed either. Two ratchets enforce it, and both must stay:
  - `value::faults::tests::no_backend_re_inlines_a_canonical_fault_body` — a body may appear as a
    string LITERAL only where it is defined. It caught 38 sites when it was written.
  - `differential.rs::no_canonical_fault_body_escapes_the_classification_table` — `classify` DERIVES its
    needles from these consts. Before DEC-361 it kept its own independent copies of all twelve bodies, so
    the test whose whole job is catching fault-body drift was the thing HIDING it: adding a body without
    classifying it now fails here.
  - The drift this found had already happened: the PHP leg's non-exhaustive-`match` fault carried PHP's
    own message (an empty `\UnhandledMatchError`, or the native `match`'s "Unhandled match case …") where
    both Rust legs said `"non-exhaustive match at runtime"`. The emitter now passes the canonical body.

**`int` is a fixed 64-bit signed integer (`i64`), pinned by design.** Unlike PHP's `int`, whose width
is platform-dependent (32-bit on a 32-bit build, 64-bit elsewhere), Phorj's `int` is **always** `i64`
on every target — the backends all carry `Value::Int(i64)` and the transpile floor (PHP 8.5) is 64-bit
in practice, so the width never varies. `int` arithmetic that would leave the `i64` range is a **checked
fault** (`FAULT_INT_OVERFLOW`, EV-7 — never a silent wrap, unlike PHP which auto-promotes an overflowing
`int` to `float`). `float` is IEEE-754 double (`f64`). `decimal` is an exact i128-carried fixed-point
value (M-NUM S1). Conversions between these are **explicit** natives (`Core.Conversion`) — there is no
implicit coercion.

## T-4. Float display parity — `12.0` renders as `"12"`
`printLine`/interpolation render via `Value::as_display`, which formats floats with Rust `{}`
(`12.0 → "12"`, design rule EV-6). Both backends use the same method, so the transpiled PHP and
both runtimes agree. Don't introduce a second formatting path.

## T-5. Adding an `Op` variant requires its match arm in the same commit
A new `Op` touches **three** match surfaces, and as of M9 **all three are exhaustive (no `_`
wildcard)** — so a missing arm is a *compile error*, never a silent hole:
- `vm::Vm::exec_op` (`src/vm/exec.rs:12`) — the per-op execution semantics (irreducibly per-`Op`).
- `compiler::Compiler::stack_effect` (`src/compiler/emit.rs:77`) — the net stack delta.
- `BytecodeProgram::validate` (`src/chunk/validate.rs:21`) — the operand-index bounds check (EV-7). Until M9
  this carried a `_ => None` wildcard, so a new index-carrying `Op` could silently skip its bounds
  check; it now enumerates every variant (index-checked arms via `.then(|| …)` + one explicit
  no-index `=> None` arm), matching the other two. **Do not reintroduce a `_` wildcard here** — it
  is the forcing function that makes the bounds check un-skippable.

A new `Op` that carries a *pool* index (`Const`, `Call`, jumps, `MakeInstance`/`GetField`/`MatchTag`,
`MakeClosure`, …) must add its bounds arm to `validate`; one that carries only a count or local slot
goes in the no-index arm. Either way the compiler now refuses to build until you choose.

## T-6. No crash on input (EV-7)
Malformed or adversarial `.phg` must exit 1 with a clean `Diagnostic`, **never** SIGABRT/panic.
- The whole pipeline runs on a 256 MB worker thread (`cli::on_deep_stack`) so the *explicit* depth
  limits — not Rust's ambient stack — bound recursion. The tree-walker is the one that also looks at the stack it
  has left (`stack_floor`): the nesting inside every live call counts there (DEC-891).
- Limits are centralised in `src/limits.rs`: `MAX_CALL_DEPTH`, `MAX_NEST_DEPTH` (parser recursion),
  `MAX_EXPR_DEPTH` (expression chains such as `a.b.c`, refused by the parser and again by the checker),
  `MAX_TYPE_PARTS` (checker), `MAX_ELSE_IF_CHAIN`, `MAX_NESTED_STRINGS` (a lifted draft). Both backends share
  `MAX_CALL_DEPTH`.
- What the compiler writes more than once is bounded too, because two such copies multiply: `MAX_OR_PATTERN_COPIES`,
  `MAX_FINALLY_COPIES`, `MAX_INHERITED_MEMBERS`, `MAX_DEFAULT_COPIES`, and `MAX_PROGRAM_OPS` for what they make
  together. A new pass that copies a part of the program per use counts what it copies, and before it copies.
- A new construct that recurses in the parser goes through `Parser::nested`, and one that wraps what is
  already read through `Parser::link` (`src/parser/depth.rs`; the PHP parser of the lifter has the same two,
  `src/lift/parser/depth.rs`). A tree without a bound overflows the stack in a later walker, `Drop` included.
- A length another program sends (`Content-Length` of `phg lsp` and `phg debug --dap`) is never an allocation
  size: `src/framing.rs`.
- `BytecodeProgram::validate` turns would-be out-of-range panics into clean errors before the VM
  runs a single op.

## T-7. Errors are one `Diagnostic`; backend position-asymmetry is deliberate
All stages produce `diagnostic::Diagnostic { stage, message, line, col }`. `Display` has three
forms (`line==0` → no position; `col==0` → `at <line>` (VM runtime); else `at <line>:<col>`
(front-end)). Both backends now attach a source line to runtime faults (the VM via
`Chunk.lines[ip]`, the interpreter via its stack-trace frames) and they agree for ordinary faults.
**Former limitation (fault-line skew — W0-5 / H §5), FIXED 2026-09-02:** a fault raised *inside* a
`"{…}"` string interpolation used to report **line 1** on the VM while `run` reported the true line,
because the interpolation sub-tokenizer restarts at 1:1 and the parser re-based only the token
`start`. The parser now re-bases `line`/`col` as well, so both backends agree on the line;
`interpolation_fault_line_matches_between_backends` in `tests/differential.rs` is un-ignored and
green. (The earlier diagnosis — "needs VM debug symbols, W5-13" — was wrong; W5-13 stays queued for
named locals / DAP, not for this.)

## T-8. Determinism — sort `HashMap`-derived lists before rendering
Any user-facing list built from `HashMap`/`HashSet` iteration must be sorted before `join`, or the
output varies with the hash seed. Live example: the non-exhaustive-`match` error in `src/checker/`
sorts the missing-variant list. New diagnostics that enumerate map keys must do the same.

## T-9. The AST is untyped; backends re-derive types
The checker validates **without annotating** the AST. Backends that need a type re-derive it
structurally from the declared `Type` annotations — the compiler via `compiler::CTy` + `ctype`/
`num_ty` (M2 Wave 4 made this class-aware: `CTy::Class(name)` carries an instance's class so
`obj.field`/`obj.m()`/class-typed payloads resolve). Don't assume a node carries a resolved type.

## T-10. The quality gate is a compile-time + pre-commit invariant
`#![deny(unsafe_code)]` on both crate roots (relaxed from `forbid` for the JIT: its
finalize→transmute→fn-ptr `unsafe` is the sole first-party island, confined to `src/jit/` behind the
CI `unsafe-island` gate); `[lints] warnings = "deny"` + `clippy.all = "deny"` in `Cargo.toml` (so a
warning *fails the build*); the toolchain is pinned (`rust-toolchain.toml`) to keep that gate
reproducible. The tracked git hooks are tiered (2026-07-08): `pre-commit` runs `fmt --check` +
`phg format --check` + the fast nextest tier; `pre-push` runs the FULL suite + `clippy -Dwarnings`
(both feature configs) + size-gate + validate-infra + the PHP-oracle spine check + the speed ratchet.
Green means: `cargo test` + `cargo clippy --all-targets` + `cargo fmt --check` + `cargo build
--release`, all clean. As of 2026-07-09 `jit` is a **default feature**, so those bare commands include
native codegen; additionally verify the jit-off path with `cargo check --no-default-features` (with
`jit` off the only way to build, that path can otherwise bit-rot).

## T-11. No perf change without a measured before/after
`phg benchmark <file>` (median-of-N, output-identity gated) is the baseline tool. Any
perf-motivated change (Copy-on-`Op`, deep-copy elimination, dispatch tweaks) must ship with a
before/after number from it — perf claims are **Verified**, not asserted.

## T-12. Keyword-vs-import 3-way rule — "nothing in the wind" is about *symbols*, not *grammar*
Phorj's namespace decision ("everything namespaced, nothing in the wind") governs **symbols**
(functions and user/library types), never the **type grammar**. There are exactly three tiers, and
the boundary is not negotiable per-file:

1. **Built-in types — never imported (keyword-class).** They are part of the type grammar, like
   `if`/`for`. The named set is single-sourced in `is_builtin_type_name` (`src/checker/common.rs`):
   `int float bool string bytes decimal double i8..i64 u8..u64 void never empty`, the containers
   `List Map Set`, the markers/handles `Error Channel Task`, and `Html Attr`. The **structural**
   type forms are equally import-free: optional `T?`, function types `(A, B) => R`, unions `A | B`,
   intersections `A & B`, ranges `a..b`. You never write `import Core.Types.int` — importing a
   primitive would break familiarity-first (no mainstream language does it) and buy nothing.
2. **User / library types — `import Pkg.Path.Name [as Alias];`.** A `class`/`enum`/`interface`/`trait`
   defined in another package is reached through a single `import` whose path resolves to a type —
   the resolver then binds the **bare type name** (`import Acme.Geometry.Rect;` → `Rect`). The former
   `import type` keyword was **removed** in the 2026-07-03 unified-import model and no longer parses
   (see `docs/specs/UNIFIED-SPEC.md` §"Unified import and injected-type discipline"). No wildcard
   (PHP has no `use A\*`).
3. **Stdlib *functions* — `import Core.X;` then leaf-qualified calls (`X.fn(...)`).** e.g.
   `import Core.Output;` → `Output.printLine(...)`. A function imported by name (`import
   Core.Output.printLine;`, DEC-197) is called bare; there is no bare global.

An import counts in the file that writes it. The checker is the only stage that reads imports
(`src/checker/file_imports.rs`): it writes the module's full path (`Core.List`) into each call it resolves,
and code the compiler writes names its module the same way, so no back end looks a name up again.

Corollary (rejected designs, M-DOGFOOD): **no forced import of primitives** and **no `Integer`/
`Float`/`Decimal` object wrappers** — method-on-primitive is UFCS (`n.abs()`), nullability is `T?`,
primitives-in-generics already work (`List<int>`), and `decimal` is already a primitive. A wrapper
tier would be Java autoboxing: redundant capability plus surprise.

## T-13. JIT unboxed speculation — every faulting op sets sticky OR branches to code 5 (MUST-CHECK)
The unboxed JIT codegen (`build_body_unboxed`, `--features jit`) is **speculative**: int arithmetic
uses WRAPPING ops and records overflow in a sticky-flag Cranelift `Variable` instead of branching
per-op (the "ovf-spec" slice). Correctness rests on a coupling invariant, the same class as the
`Op`-variant and CTy-operand MUST-CHECKs:

- **Every faulting op in the unboxed subset must either OR its fault condition into `sticky` (for
  non-trapping ops — arith overflow, `ineg` of `MIN`) or branch to the shared fault-exit with code 5
  (for hardware-trapping ops — `sdiv`/`srem` zero and `MIN/-1`, and the `Op::Call` depth cap).** At
  every loop **back-edge**, every `Return` AND **before every user-function call** (`emit_call_to`:
  `Call`, `CallValue`, `CallMethod`, the HOF per-element calls), `sticky != 0` ⇒ exit code 5. The call
  check was added 2026-12-09 (JIT-CALL-BEFORE-STICKY-CHECK): a wrapped argument reached a callee that
  starts with its own clear sticky and looped ~4.6e18 times where the VM faults.
- Code 5 = "redo on VM": `run_unboxed` maps it to `JitRun::Fault(REDO_ON_VM)`; the b3b `Op::Call` hook
  (`src/vm/exec.rs`) re-runs the callee on the VM, whose per-op CHECKED arithmetic is the single
  source of fault truth (renders the exact, correctly-ordered fault + line). The unboxed path never
  emits a user-facing fault string itself.
- A loop compiled on its own (`src/jit/loops.rs`, entered by `src/vm/hot_loop.rs`) follows the same rule from the
  other side: the subset has no side effect, so on any code other than 0 the VM runs the loop from the head it was
  entered at. What native code writes is handed back only with code 0, never through the frame.
- **Widening the subset to a new faulting op (shift, checked `as`, `pow`, float faults, …) that
  forgets this = a SILENT byte-identity P0**: a speculatively-wrapped success would mask a VM fault
  (return a wrong value where the VM faults). Add the sticky/branch AND a differential/end-to-end case
  in the SAME commit.
- **The back-edge guard is mandatory, not optional hardening.** Without it, speculation can extend a
  loop past the VM's fault point and even non-terminate where the VM faults (`while (i != 0) { i = i *
  3; }`: `3^k mod 2^64` is never 0 → infinite native loop vs a ~40-iter VM overflow fault). The guard
  bounds native to ≤1 partial iteration past the first overflow. Guard tests:
  `ovf_spec_*` in `src/jit/tests/` (end-to-end `cmd_run` vs `cmd_treewalk`).

**Float ops (slice v1).** Floats live in the unboxed `vars` as their f64 BITS (an i64); code `bitcast`s
I64↔F64 only at the float op. `AddF/SubF/MulF` are TOTAL (overflow → inf, never a fault) → NO sticky,
NO branch. `DivF` faults ONLY on a zero divisor (`value::float_div`: `b == 0.0`, incl. `-0.0`) →
`fcmp Equal b, 0.0` → the same code-5 redo (NaN/inf divisors do NOT fault: `fcmp Equal` is false for
NaN, matching `Ok(a/b)`). `RemF` is EXCLUDED (no native Cranelift `frem`; `fmod` libcall deferred).
Params are typed by their declaration (`Function::param_scalars`: exactly `int`, `float` or `bool`, 2026-12-28), so a
float param is known as one without arithmetic; floats cross calls as their bits, but a function with both a float
op and a call stays on the VM (`collect_functions_unboxed`). What stays `Unknown` (an optional, a type parameter) is
one word like any other: **a comparison needs two operands of the SAME KNOWN kind**, else it is rejected (one word
for `null`, `0`, `false` and `0.0`: a silent byte-identity bug), and a parameter such a value reaches is `Unknown` too, whatever other calls pass
there; a string or a list never gets there (`analyze/call_args.rs`, JIT-UNKNOWN-ARGUMENT-TYPED). Two floats compare with `fcmp`. `Return` accepts
`Float` and records `Compiled.ret_kind` (asserted consistent across all reachable entry Returns) — the
sole signal telling `run_unboxed` to decode the i64 return as `Value::Float(from_bits)` vs `Value::Int`.

## T-14. Standing rules from the 2026-07-16 full-reopen audit (delivery invariants 13/16/17/18 in CLAUDE.md)

Recorded here so this file stays the one-stop invariant read; the normative text lives in
`CLAUDE.md` (invariants 13, 16–18) and the rulings in `C-decisions.md` §2026-07-16.

- **File-size cap: soft 300 / hard 500 lines** per source file (DEC-262 — amends the old 800/1000).
  Split-as-you-go is the default; split by cohesion (M-Decomp), never by line count alone.
- **META-7 — cross-language scan + byte-identity-is-a-tool.** Before designing anything meant to
  beat PHP, survey how other languages solved it. Emitting a `__phorj_*` helper to keep the PHP leg
  identical is always an acceptable tool — but the trade is ALWAYS surfaced to the developer, never
  self-decided.
- **`phg check` ≡ LSP diagnostics** (DEC-252): same pipeline, never diverge. The LSP must see the
  same injected-prelude world `check` sees.
- **Transpile AND lift updated in the same change** as every language/stdlib feature — a feature
  that runs but doesn't transpile/lift (or vice versa) is not done. Editors both-same-change
  (DEC-181) unchanged.
- **Perf-bench doctrine** (DEC-259/267): everything with a PHP equivalent is benched against it
  (I/O via fixtures); real-application MACRO benches join the suite; WIN-OR-FLAG applies to all
  of it; NO-HIDDEN-LOSS (DEC-365) — unmeasurable = verdict OWED, never "passed"; losses are
  fixed, never suppressed.
