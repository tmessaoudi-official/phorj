# COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE

> (CLOSED 2026-12-19, built as DEC-643 RULED (a); `docs/plans/DEFECTS-CLOSED.md`. Built with a recorded
> written form on `Stmt::Assign` and a post-check lowering instead of a new `Stmt` variant.)
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** `place op= value`, `place++` and `place--` evaluate every sub-expression of the place twice on
every leg (once for the read, once for the write).

**Repro.** `COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE.phg`
```
class Counter { mutable int n = 0; constructor() {} }
function k(Counter c): int { c.n = c.n + 1; return 0; }
function main(): void {
    Counter c = new Counter();
    mutable List<int> a = [10, 20];
    a[k(c)] += 5;
    Output.printLine("calls={c.n} a0={a[0]}");
}
```
check rc=0; VM, `--no-jit`, tree-walker, PHP 8.6: `calls=2 a0=15`, rc=0.  [Verified: legs.sh, 2026-12-14]
The PHP leg emits `$a[k($c)] = __phorj_checked_add(__phorj_index($a, k($c)), 5);`.  [Verified: `phg transpile`]
Second program, `…/repro/probe-compound.phg`: `a[k(c)]++;` then `h(c, x).count += 5;` (a call as the place's root)
gives `calls=4`: two calls per statement, both shapes.  [Verified: VM and tree-walker, 2026-12-14]
`phg format` prints the first statement back as `a[k(c)] = a[k(c)] + 5;`.  [Verified: `phg format` on a copy]

**Expected.** `calls=1 a0=15` (first program) and `calls=2 a0=11 count=5` (second) on every leg. Register row
DEC-643: "**RULED (a)** — developer, 2026-12-09: every sub-expression of a place and every argument is evaluated
exactly once, left to right as written, on every leg; the transpiler and the lifter bind sub-expressions to temps so
PHP agrees".

**Root cause.** `src/parser/stmts.rs`, `fn finish_assign_or_expr`: the compound branch builds
"`lhs: Box::new(expr.clone()),`" inside the value and returns `Stmt::Assign { target: expr, value, .. }`; the
`++`/`--` branch does the same. The place is duplicated in the AST at parse time, so no later stage can tell it was
written once: the checker, the three backends and the formatter all see `a[k(c)] = a[k(c)] + 5`.
[Verified: read the function; the formatter output above]

**Fix.** Keep the statement as written until one lowering, placed with the other pre-checker lowerings.
1. New `Stmt` variant `CompoundAssign { target: Expr, op: CompoundOp, value: Expr, span: Span }` in
   `src/ast/stmts.rs`, where `CompoundOp` is a small enum: `Binary(BinaryOp)` for `+= -= *= /= %= ??=` (the
   operator `fn compound_op` in `src/parser/mod.rs` returns), `Inc`, `Dec`. For `Inc`/`Dec` the `value` is
   `Expr::Int(1, span)`. `fn finish_assign_or_expr` returns this node instead of the desugared `Stmt::Assign`.
2. New lowering `lower_compound_assign(program) -> Program` (new file `lower_compound.rs` in `src/ast/`, beside
   `lower_using.rs`), called in `src/cli/pipeline.rs` at the two places that call `lower_pipes`
   ("`let prog = &crate::checker::lower_pipes(prog.clone());`" in `fn check_and_expand_reified_mode` and in
   `fn front_end_diagnostics_result`), directly after it. It rewrites every `Stmt::CompoundAssign`:
   a. Split the place into its root and its steps (`.field` / `[index]`), outermost last.
   b. A sub-expression is FIXED when it is a literal, an identifier, `this`, or a `.field` chain over those; fixed
      parts are left in place. Every other index expression, and a root that is not an identifier or `this` (a
      call, an index into a call…), is bound once, in written order, to an immutable local:
      `Stmt::VarDecl { ty: Type::Infer(span), name: "__phorj_ca<span.start>_<i>", init: <the expression>, mutable: false, span }`
      (the naming and the `VarDecl` shape of `src/checker/inline_parent_ctor/forward.rs`,
      "`let temp = |i: usize| format!("__phorj_pc{}_{i}", span.start);`").
   c. With `P'` the place over the temps: emit `Stmt::Assign { target: P', value: Binary { op, lhs: P', rhs: value } }`
      (for `??=`: `op` is `Coalesce`, as today).
   d. No temp needed: the result is exactly today's `Stmt::Assign` (so every existing program lowers to the tree it
      has now). Otherwise the result is `Stmt::Block(vec![decls…, assign], span)`.
   The right-hand `value` is not hoisted: it is evaluated once already, after the place's parts, which is the
   written order.
3. Every total walk over `Stmt` gains the arm (Invariant 3, no catch-all). The sites are the ones that name
   `Stmt::Using` today: run `grep -rn "Stmt::Using" src --include=*.rs` (58 hits in 40 non-test files on 2026-12-14). A
   walk that runs before the lowering (the loader's `src/loader/resolve_stmts.rs`, `src/checker/rewrite_pipe/walk.rs`,
   `src/cli/rewrite_new.rs` if it runs first, `src/ast/walk.rs`, the formatter, the LSP, the lift printer) walks
   `target` and `value`; a stage that runs after it (`src/checker/stmt/core.rs`, `src/compiler/stmt/core.rs`,
   `src/interpreter/stmt.rs`, `src/transpile/stmt.rs`) gets an arm that returns an internal error naming the
   lowering, not `unreachable!` (EV-7: no panic on a missed path).
4. `phg format` (`src/format/printer/stmts.rs` and `stmts_inline.rs`, next to the `Stmt::Assign` arms): print the
   node as written, `target op= value;` / `target++;` / `target--;`. This also ends today's rewrite of every
   compound assignment into its desugar, which after this fix would otherwise CHANGE a program's behaviour
   (`a[k(c)] = a[k(c)] + 5` calls `k` twice by definition).
5. The C-style `for` clause parser also calls `finish_assign_or_expr`; its step clause then holds the node and the
   lowering turns it into a `Stmt::Block` there. [Inferred: `Stmt::CFor` holds statements for its clauses; confirm
   first by a `for (…; …; a[k(c)]++)` case in the test below.]
Invariants: 1 (one lowered tree for all legs, as `lower_using` argues in its header); 3 (step 3); 5 (the node never
reaches a backend); 8 (no mid-expression scratch slot: the temps are ordinary block locals); 13 (new file; check
`src/parser/stmts.rs` and the printers against the size gate); 17 (the LSP's document walk gets the arm in the same
change).

**Rejected alternative.** Hoisting inside the parser (returning the `Stmt::Block` directly): the formatter prints
from the parser's tree, so `phg format` would write `__phorj_ca…` temps into the user's file. Teaching each backend
a single-evaluation compound store: three implementations of one rule, and the PHP leg would still need temps.

**Test first.** `tests/differential.rs`, new test `a_compound_assignment_evaluates_its_place_once` beside
`mutation_compound_assign_agrees`, `agree_out_php` on the two repro programs plus `m[key()] ??= 1`, a
`for (…; …; a[k(c)]++)` step and `this.items[next()] -= 1`; expected `calls=1 a0=15` etc. Today the first line is
`calls=2 a0=15`. `src/format/tests.rs`: `a[k(c)] += 5;` and `i++;` format to themselves (today they print the
desugar). `src/parser/tests/stmts.rs`: the parser returns `Stmt::CompoundAssign`.

**Sabotage check.** In step 2b treat a call as FIXED: the differential test prints `calls=2` again.

**Surfaces in the same change.** example: `examples/guide/compound-assign.phg` gains the `a[k(c)] += 5` case and its
`examples/README.md` row drops "all pure desugar … (`x op= e` ⟶ `x = x op e`)" for "the place is evaluated once";
`examples/guide/element-set.phg` row likewise; FEATURES.md: the compound-assignment row; KNOWN_ISSUES.md: n/a (no
entry); transpile: n/a (reads the lowered tree); lift: see LIFT-COMPOUND-TARGET-TWICE; LSP: the walk arm; editors:
n/a; `phg explain`: n/a; `docs/specs/UNIFIED-SPEC.md`: evaluation order of a compound place; queue row to
`docs/plans/DEFECTS-CLOSED.md`; CHANGELOG. Corpus: the formatter change means the examples may now KEEP `+=` where
a past `phg format` had expanded it; no example needs editing, but if a "corpus is format-canonical" test exists it
will not re-sugar old files (nothing to do).

**Risk and size.** About 35 files touched by the new arm (mechanical, compiler-guided), 1 new file of about 120
lines, about 300 lines in all. Could break: any pass that pattern-matches the desugared shape `x = x op e` to
recognise a compound assignment (grep `SetIndexLocal`, `SetPathLocal` in `src/compiler/stmt/core.rs`: the in-place
fast paths key on a `Stmt::Assign` whose value reads its own target; they still see that shape because step 2d keeps
it for fixed places, and step 2c produces it over temps). Guarded by `mutation_compound_assign_agrees`, the element-set
and tuple-field-assign examples, and the microbench gate (in-place append).

**Done when.** legs.sh on the repro prints `calls=1 a0=15` on all legs and on `probe-compound.phg`
`calls=2 a0=11 count=5`; `phg format` leaves both files byte-identical; the new tests pass; the full gate is green.

## Programs (complete, as run)

`COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

class Counter { mutable int n = 0; constructor() {} }

function k(Counter c): int {
    c.n = c.n + 1;
    return 0;
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Counter c = new Counter();
    mutable List<int> a = [10, 20];
    a[k(c)] += 5;
    Output.printLine("calls={c.n} a0={a[0]}");
}
````

## Output on 2026-12-14 (release binary, every leg)

`COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE.php85.txt`

````text
binary: phg 1.0.0-nightly.0   php: 8.5.13
=== transpile
rc=0
=== php (transpiled)
calls=2 a0=15
rc=0
````

`COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
calls=2 a0=15
rc=0
=== run --no-jit
calls=2 a0=15
rc=0
=== run --tree-walker
calls=2 a0=15
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
calls=2 a0=15
rc=0
````
