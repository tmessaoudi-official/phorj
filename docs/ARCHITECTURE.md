# Phorj Architecture

A one-page map of the codebase. For the *rules* that keep it correct see `docs/INVARIANTS.md`; for
the load-bearing decisions see `docs/adr/`, and for the fuller design rationale see `docs/specs/`
(see "Decision records" below).

## Pipeline

```
source .phg
  │
  ▼  tokenizer/      (iterative; &str → Vec<Token>)
tokens
  │
  ▼  parser.rs       (recursive descent; Vec<Token> → ast::Program)   depth-guarded: MAX_NEST_DEPTH
AST (untyped)
  │
  ▼  checker.rs      (type-check gate; validates, does NOT annotate)  depth-guarded: MAX_EXPR_DEPTH
AST (validated)
  │
  ├─▶ interpreter.rs     tree-walker            → stdout   ┐ reference semantics (the oracle)
  │                                                        │
  ├─▶ compiler.rs ─▶ chunk.rs (Op/Chunk) ─▶ vm.rs          │ bytecode backend; byte-identical to ──┐
  │       AST → BytecodeProgram        stack VM → stdout    │ the interpreter (differential spine)  │
  │                                                         │                                       │
  └─▶ transpile.rs       AST → PHP source       → stdout   ┘ runs under real PHP, byte-identical ───┘
```

The whole pipeline runs on a 256 MB worker thread (`cli::on_deep_stack`) so the explicit depth
limits in `limits.rs`, not Rust's ambient stack, bound recursion (invariant #6).

## Modules (`src/`)

Each large module is a **directory** (`foo/mod.rs` + cohesion sub-files) since the M-Decomp
milestone; see "Module decomposition" below. The roles are unchanged.

| Module | Role |
|------|------|
| `tokenizer/` · `token.rs` | source → tokens; `Span` = source-position truth |
| `parser/` · `ast/` | tokens → untyped AST |
| `checker/` | type-check gate (no annotation) |
| `interpreter/` | tree-walking evaluator — the reference semantics |
| `compiler/` | AST → `BytecodeProgram` |
| `chunk/` | `Op`, `Chunk` (code + consts + line table), `BytecodeProgram` + `validate` |
| `vm/` | stack VM; `exec_op` dispatch; reified call `Frame { func, ip, slot_base }` |
| `transpile/` | AST → PHP source |
| `value/` | `Value` + single-sourced arith/compare kernels (both backends) |
| `ext/` | DEC-273 extension layer: `registry.rs` (one row per extension — drives the disabled-import gate, `phg extensions`, generated `docs/EXTENSIONS.md`) + one self-contained `ext/<name>/` folder per migrated extension (natives + tests colocated) |
| `native/` | namespaced stdlib registry keyed by `(module,name)` (`Core.Output`/`printLine`, …); single-sources each native's checker sig + shared `eval` + PHP emission; target of `import Core.*` + `Op::CallNative` |
| `loader/` | multi-file project loader + cross-package name resolution |
| `diagnostic.rs` | unified `Diagnostic { stage, message, line, col }` |
| `limits.rs` | recursion/nesting caps + numeric-width policy |
| `mem.rs` | std-only Linux `/proc` RSS sampler (`VmRSS`/`VmHWM` + `clear_refs` peak reset) for `benchmark` |
| `serve/` | M6 HTTP serve runtime — `Transport` seam + `TcpTransport`; the determinism quarantine (outside `tests/differential.rs`, covered by `tests/serve.rs`) |
| `cli/` · `main.rs` | command pipelines (`run`/`check`/`parse`/`tokenize`/`transpile`/`lift`/`disassemble`/`benchmark`/`build`/`serve`/`lsp`/`test`/`format`/`debug`/`explain`/`extensions` + PM verbs `add`/`install`/`update`/`remove`) + thin dispatcher |

### Module decomposition (M-Decomp)

Each whale module was split into cohesion sub-files **inside one `mod`**, so child files see the
parent struct's private fields/methods — moved inherent methods take `pub(super)`; nothing crate-public
widens. The three coupled exhaustive `Op` matches (`vm::exec_op` in `vm/exec.rs`, `chunk::validate`,
`compiler::stack_effect` in `compiler/emit.rs`) each stay **whole** in one method (verified by a dummy-variant
smoke check). Layout:

| Module | mod.rs keeps | cluster files |
|------|------|------|
| `checker/` | struct + diagnostic/scope prims + entry fns | `resolve` `collect` `throws` `program` `casing` `stmt` `expr` `calls` `assign` `matches` `common` + `rewrite_{alias,generics,html}` |
| `parser/` | `Parser` struct + token primitives | `exprs` `stmts` `items` `types` `patterns` |
| `ast/` | type definitions | `walk` (free-var analysis) · `classes` (class-graph queries) |
| `loader/` | API + orchestration + context structs | `resolve` (name-resolution walkers) · `fs` (filesystem/parse) · `vfs` (the one disk seam: disk, record for `phg build`, replay in a built binary) |
| `compiler/` | struct + emission/scope core + `stack_effect` | `program` `stmt` `expr` `matches` |
| `transpile/` | `Transpiler` + output/scope core + `emit` | `program` `types` `stmt` `expr` `call` `matches` |
| `interpreter/` | `Interp` + `CallScopes` + driver + `match_pattern` | `stmt` `expr` `call` `construct` |
| `vm/` | `Vm` + driver + stack primitives | `exec` (`exec_op`, kept whole) · `closure` |

**Tests mirror the split** as sealed child modules (`#[cfg(test)] #[path] mod`), one file per concept —
**by language feature** for the cross-cutting `checker/tests/` (integration tests through `check()`), and
**by construct** for `parser/tests/` (which mirror the source clusters). `tokenizer/` (one cohesive
scanner) is deliberately left compact; `chunk/` keeps the shared `Op`/`validate` contract split as
`chunk/mod.rs` + `chunk/op.rs` (the `Op` enum) + `chunk/validate.rs` (+ `chunk/tests.rs`).

## Two `Frame`s — not the same thing
`vm::Frame` is a reified call record (`{func, ip, slot_base}`) on an explicit frame stack — the
future green-thread substrate (M2.5/M6). `interpreter::CallScopes` is the *block-scope chain* of
the currently executing call; the tree-walker keeps its call records on the native Rust stack. They
are opposite concepts (the rename in P3.5 removed the old name collision).

## Backends today vs. planned
Three backends exist as **free functions** dispatched by a string `match` in `main.rs`
(`cmd_run`/`cmd_treewalk`/`cmd_transpile`, defined in `src/cli/pipeline.rs`; the Invariant-14 tier-2 transpile gate sits beside it in `src/cli/ladder.rs`, split out 2026-09-02 — it must run PRE-EXPANSION and its module doc says why). There is no `Backend` trait yet — `grep -rnE '^\s*(pub )?trait ' src/ | grep -v test`
finds 5 traits (`Transport`, `DebugFrontend`, `Suspend`, `Task`, `DbObject`), none a backend abstraction;
the backend seam is deferred to the 4th backend (`phg build`, M2.5) per the Rule of Three — see ecosystem
spec E-1.

## Decision records
Phorj keeps architecture decisions in three complementary places:
- **`docs/adr/`** — the canonical one-page **Architecture Decision Records** for the load-bearing
  decisions: the *verdict + consequences*, in Nygard format, **immutable once Accepted**. Start here.
- **`docs/specs/`** — frozen design docs with numbered decision logs (e.g. the M2 VM design's
  `## 11. Decisions Log`, the language and ecosystem specs). These hold the *fuller design
  exploration* each ADR links back to.
- **`docs/plans/*.md`** — per-milestone plans, each with a `## Decisions Log` capturing
  implementation-time choices.

**Authority split:** an ADR is canonical for the *decision*; the spec is canonical for the
*exploration* behind it. A new decision gets an ADR (and may also extend the relevant spec/plan log);
a reversal **supersedes** the ADR rather than editing it. See `docs/adr/README.md`.

> History: through M8 these decisions lived only in `docs/specs/` + `docs/plans/` (no `adr/` tree),
> on the reasoning that a standalone set would duplicate them. M9 split that: a 7–16 KB design spec
> is a design *document*, not a discoverable one-page *record* — so the ADRs now distill the verdict
> while the specs keep the exploration. See [ADR-0001](adr/0001-no-shared-run-vm-ir.md).

## Design notes carried from closed plans

Each note below is the design section of a plan that closed and was archived on 2026-12-14, copied here so the
design stays beside the module map. The archived plan (same file name under `docs/archive/plans/`) holds the
probes, the results and the decisions log.

### PHP type-declaration order (CLASS-DECL-ORDER, 2026-12-06)

Source: `docs/archive/plans/2026-12-06-class-decl-order.plan.md`.

PHP declares a type when execution reaches it and hoists only a type with no parent and no interface, so the PHP
leg cannot emit types in source order (`class C extends B` before `B` stops PHP with `Class "B" not found`).

- `src/transpile/decl_order.rs` holds the order. `type_decl_edges` gives the edges: a class comes after its parents,
  its interfaces and its traits; an interface after its parents. `stable_topo_order` sorts them (Kahn's algorithm,
  smallest key first, a cycle broken at the smallest remaining key).
- Every type is ordered after what it extends, implements or uses, whether or not PHP would hoist the parent. Source
  order is the tie-break, so a program that was already ordered transpiles to the same bytes. A rule that tracked
  PHP's hoisting would be a second model of PHP to keep right.
- The flat emit walks `flat_item_order`. The namespaced emit orders every bucketed item by (bucket, source) and emits
  runs of one namespace as blocks, so one namespace can appear as several `namespace X {}` blocks. Ordering whole
  package blocks fails when two packages depend on each other in both directions; item order never does.
- The overload dispatcher's order uses `instanceof_table`, the table the backends use, with `stable_topo_order` over
  `dominates`: one table for every leg cannot drift.
- An override reached through a `rename` is checked by PHP under both names, and one over two unrelated returns takes
  what they have in common (`variance.rs`, `variance_types.rs`).

### `Core.List` sorting: an own merge sort (SORTWITH-PANIC, 2026-12-06)

Source: `docs/archive/plans/2026-12-06-list-ordering.plan.md`.

The standard library's `sort_by` may panic on a comparator that is not a total order (since Rust 1.81), and a user
comparator over floats with a NaN is not one. A panic must never be the control path, and no wrapper can make a user
comparator total, so `Core.List` has its own sort.

- `stable_order` in `src/native/list_order.rs` is a stable natural merge sort by index: runs ascending or strictly
  descending, short runs extended to 16 by insertion, an ordered pair of runs not merged. `sort`, `sortDescending`
  and `sortWith` go through it. It is linear on sorted and reversed input.
- The comparator receives the earlier element first (`cmp(earlier, later) == Greater` swaps), which is `usort`'s
  argument order. The PHP leg runs the same merge sort for `sortWith`, so the calls come in the same order (DEC-603).
- Two comparators, on purpose. The sort comparator `natural_cmp` is a total order (`-0.0` equals `0.0`, a NaN of
  either sign comes last). The folds (`min`, `max`, `minBy`, `maxBy`) use `fold_cmp`, which is PHP's `<=>` (a NaN is
  Greater both ways), because their PHP loop is fixed and `<=>` there is exact on every input.
- The checker admits ordered types only (DEC-826, `checker::order_bound`), so no comparator meets another kind.

### What orders a decimal in PHP: `checker::order_witness` (DEC-826)

PHP carries a decimal as a string, so inside `function larger<T: Ordered>(T a, T b)` nothing tells `"10"` the string
from `10` the decimal.

- The checker records how the values compare at each ordering site and at each call of a declaration with an
  `Ordered` parameter (`Reified.order`). The transpiler alone runs a pass that writes the answer as an argument.
- A program that orders a decimal somewhere gets one more parameter for each `Ordered` one (`$__phorj_ord_T`), and a
  class keeps the answer in a private field its constructor sets, which `__phorj_own_fields` leaves out of `==` and
  `Debug.dump`. Any other program gets none of that.
- One site checked twice with two answers is a transpile error, never a guess. So is a class that inherits its
  constructor and would need to store the answer.

### Synthesized multi-parent constructors share one scope (CTOR-PLAN-SHARED-SCOPE, 2026-12-07)

Source: `docs/archive/plans/2026-12-07-ctor-plan-shared-scope.plan.md`.


- VM: before compiling entry k's body, every local except entry k's own parameter slots and `this` is renamed to a
  non-identifier (`name#`), so neither another entry's parameter nor an earlier body's local resolves. Slots are
  addressed by index everywhere else (prologue, promotion, hooks), so nothing else changes.
- PHP: when the plan has two or more entries, each entry with a body becomes `private function
  __phorj_ctor_<Class>_<k>(<its params>): void { body }`, called from `__construct` after promotion and the
  initializers, in plan order; a `return` ends that method only, and its locals stay in it. `__construct`'s repeated
  parameter names get `__phorj_ctor<k>_<name>`, promotion assigns from them. A one-entry plan emits what it did.
- Test: d1, d4, d5, e7, e8, e9, e10, e11, e12, e2's `E`, e3, on all three legs with expected output.

### `parent.constructor(…)` is lowered to a call (PARENT-CTOR-AS-CALL, 2026-12-07)

Source: `docs/archive/plans/2026-12-07-parent-ctor-as-call.plan.md`.


- The pass keeps its place in `check_and_expand` (after `rename_overload_defs`, before `materialize_inferred_types`),
  so every backend sees the same AST: byte-identity by construction. Arguments are filled by `apply_default_fills`
  before it runs.
- A forwarding statement becomes a block: each argument evaluated once, in order, into a fresh temp
  (`__pc<span>_<i>`, typed by the parameter it feeds); every promotion of the target's plan from those temps; the
  initializers (`chain_inits`, DEC-585, unchanged); then one call per owner body of the target's plan, in plan order.
- The owners are the target's constructor plan (`plan_owners`, the same walk as `ast::ctor_plan`: own constructor,
  else a composed trait's, else every parent in `extends` order), not the first-parent chain (`find_owner`), which is
  what dropped `B` (PARENT-CTOR-INTO-MULTI-PARENT).
- Each owner body that has a statement becomes ONE synthesized method on its owner class,
  `protected function __phorj_ctorbody_<Owner>(<its params, unpromoted>)`, built once whatever the number of call
  sites, whose own `parent.constructor(…)` is lowered against the owner. A method call gives each body its own
  parameters, locals and `return` (PARENT-CTOR-RETURN-ESCAPES, PARENT-CTOR-SCOPE-LEAK), and `parent` resolves against
  the method's class, the owner (PARENT-CTOR-PARENT-CALL).
- `protected`, not `private`: PHP resolves a private method by the calling scope (`D`), which would fatal. In practice
  the transpiler emits every method without a visibility keyword (PHP's public; visibility is checker-enforced) and
  the native legs do not check it at run time, so no leg depends on the modifier today (mutant M3 is equivalent).
- Hidden from every name listing: `ClassTables` (reflection on all three legs) skips the `__phorj_ctorbody_` prefix;
  a decomposed class's interface `I<C>` declares public methods only (an interface method must be public).
- FORWARD-PRIVATE-INIT was NOT closed by the first commit: the initializers still ran in the child's scope. The 6C
  follow-up (step 6) moves the promotions and the initializers into owner methods too.
- The perf leg is OWED: no bench forwards a constructor; the call costs one method dispatch per owner body.

### `phg build` packs the project through one loader disk seam (DEC-746, 2026-12-13)

Source: `docs/archive/plans/2026-12-13-build-packs-project.plan.md`.

- Today: `cmd_build` embeds the entry file's bytes (`payload_kind` 0 = one UTF-8 source) and the binary runs it as
  a loose single file (`cmd_run_exit(source)`), so an `import` of a sibling package fails at build (`cmd_check(src)`
  is a loose check).
- **One seam.** Every disk question the unified loader asks (`read_file`, `is_dir`, `is_file`, a directory
  listing, `canonicalize`) goes through `src/loader/vfs.rs`. Three modes: disk (default, unchanged behaviour),
  record (the build: answer from disk and note each positive answer), replay (a built binary: answer only from
  the archive; anything not recorded is absent).
- **What is recorded** — every positive answer, so a replay gives the loader the same answers in the same order
  and the same unit results by construction: the bytes of each file read; each path that `is_dir`/`is_file`
  answered yes; each directory listing, filtered to the children the loader uses (directories and `.phg` files,
  so unrelated file names never enter the binary); each `canonicalize` result. A negative answer is not recorded:
  at replay anything absent is "no", as it was at build.
- **Paths.** The recorded paths are rewritten relative to the app root (the parent of a recorded `src/` or
  `vendor/`, else the entry's folder; a canonical answer leading outside it refuses the build), and the
  replay serves them under a fixed relative root `app/`, so the build machine's directories stay out of the
  binary and its traces. Lookups compare path components, so `/` and `\` agree (a Windows target).
- **Runtime.** `run_embedded` decodes kind 1, installs the replay, then runs what `phg run <entry>` /
  `phg serve <entry>` run: `loader::load("app/<entry>")`, then `run_program_exit(&unit)` or
  `serve_program(&unit.program, &unit.diag_src, …)`. Kind 0 stays readable: an artifact built before this still
  runs its source as before.
- **Build side.** `phg build` (host, `--target`, `--all`) records `loader::load(entry)`, checks the unit as
  `phg check` does (`check_program`), decides the role from the unit's program, and embeds the archive. Every
  new build is kind 1, a one-file program included, so a built binary always runs what `phg run <file>` runs
  (one semantics; a one-file program outside `package Main` now builds where `phg run` already ran it).
- `--target`/`--all` stubs come from this tree or this release's manifest (`build_stub`, `download_stub`), so a
  cross stub understands kind 1.
