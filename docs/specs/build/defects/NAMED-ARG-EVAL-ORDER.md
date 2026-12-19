# NAMED-ARG-EVAL-ORDER

> (CLOSED 2026-12-19, built as DEC-643 RULED (a); `docs/plans/DEFECTS-CLOSED.md`)
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** Named arguments are evaluated in the callee's DECLARATION order, not in the order written, on every
leg.

**Repro.** `NAMED-ARG-EVAL-ORDER.phg`
```
function t(string s): int { Output.printLine(s); return 1; }
function f(int a, int b): int { return a + b; }
function main(): void { int r = f(b: t("b"), a: t("a")); Output.printLine("r={r}"); }
```
check rc=0; VM, `--no-jit`, tree-walker, PHP 8.6: `a`, `b`, `r=2`, rc=0. The PHP leg emits `$r = f(t("a"), t("b"));`.
[Verified: legs.sh and `phg transpile`, 2026-12-14]

**Expected.** `b`, `a`, `r=2` on every leg. Register row DEC-643: "every sub-expression of a place and every
argument is evaluated exactly once, left to right as written, on every leg".

**Root cause.** `src/checker/calls/args.rs`, `fn normalize_named_args`: "`slots[slot] = Some((**value).clone());`"
places each named value in its declared slot and the result is emitted in slot order ("`Some(e) => out.push(e),`");
`fn record_pending_fill` then stores a positional `Expr::Call` with those arguments in `default_fills`
("DEC-297: a named call was front-normalized to a full positional list — REPLACE the args with it"), so every backend
receives a call whose argument list is already in declaration order.  [Verified: read both functions]

**Fix.** Carry the written order to the backends as a checker fact on the argument node (the repo's "AST field
carries a checker fact" pattern), and let each leg evaluate in list order and pass in slot order.
1. `src/ast/exprs.rs`, `Expr::NamedArg`: add `slot: Option<usize>` (`None` from the parser, the lifter and
   `src/ast/entry.rs`; the four construction sites are `src/parser/exprs/postfix.rs`, `src/lift/lifter/exprs.rs`,
   `src/loader/resolve.rs`, `src/ast/entry.rs`).
2. `fn normalize_named_args`: keep computing the slot vector. Then choose the output shape:
   - ORDERED shape, used only when the written order differs from the slot order AND at least two of the written
     arguments are not FIXED (FIXED = a literal, an identifier, `this`, a lambda): return the arguments in WRITTEN
     order, each named one as `NamedArg { name, value, slot: Some(k), span }`, positional ones unchanged (their
     slot is their index), then one `NamedArg { slot: Some(k) }` per omitted default, appended.
   - otherwise: today's positional list, unchanged. (Named arguments written in declaration order, or reordered
     literals and variables, compile exactly as now.)
   The arity/type check that follows must read the list in slot order in both shapes: give it a slot-ordered view
   (a `Vec<&Expr>` built from the same data), not the written list.
3. Tree-walker, `src/interpreter/call.rs`, `fn eval_args` ("`out.push(self.eval(a)?);`"): evaluate in list order;
   when any argument is a `NamedArg` with a slot, evaluate its `value` and place the result at index `slot`. It has 9
   callers and all go through this one function.  [Verified: grep count]
4. VM compiler, `src/compiler/expr/calls.rs` and `core.rs`: the 17 loops "`for a in args {`" become one helper
   `compile_call_args(args)`. Plain list: as today. Ordered list of `n`: compile each `value` in list order (they
   occupy stack slots `h .. h+n-1`, `h = self.height` before the first), then push them again in slot order with
   `Op::GetLocal(h + written_position_of_slot_k)` for `k` in `0..n`; emit the call as today (it consumes the `n`
   copies); then collapse the originals under the result with `Op::SetLocal(h)` and `n - 1` `Op::Pop`, the idiom of
   `src/compiler/expr/clone_with.rs` ("collapse newInstance over the scratch") and `src/compiler/matches.rs`
   ("result overwrites scrutinee slot"). The helper therefore returns what the caller must emit after the call; a
   `void` call pops all `n`. Slots are addressed from `self.height` (Invariant 8). No new `Op`.
   [Inferred: the op sequence was designed from the `Op` list and the two idioms, not compiled. Confirm first by the
   differential test below on `--no-jit`, then with the JIT on (a function containing the sequence must either
   compile or decline cleanly: `PHORJ_JIT_EXPLAIN=1`).]
5. `src/compiler/cty.rs`: the arm that lists `Expr::NamedArg { .. }` among the untyped forms must type a slotted one
   as its `value` (Invariant 7; add the differential case `f(b: t("b"), a: t("a")) + 1`).
6. PHP leg, `src/transpile/call.rs`, `fn emit_args` ("`args.iter().map(|a| self.emit_expr(a)).collect()`"): for an
   ordered list emit the bindings `native_order.rs` already uses for natives, inside one array literal, which PHP
   evaluates left to right: `[$__phorj_n1 = t("b"), $__phorj_n2 = t("a"), f($__phorj_n2, $__phorj_n1)][2]`. Because
   the binding wraps the whole call, `emit_args` has to return the prefix as well: change the 8 callers to receive
   `(prefix_bindings, argv)` and wrap their finished call text. For a method call whose receiver is not FIXED, bind
   the receiver first (`$__phorj_n0 = recv()`), so the receiver is still evaluated before the arguments.
   `src/interpreter/expr.rs`, `src/compiler/expr/core.rs` and `src/transpile/expr.rs` keep their `Expr::NamedArg`
   arm for a slot-less node (still unreachable: the checker erases those), reworded as an internal error.
7. `src/transpile/parent_calls.rs` ("`Expr::NamedArg { value, .. } => pc_expr(value, out),`") and the walks in
   `src/ast/walk.rs`, `src/ast/subexprs.rs`, `src/cli/rewrite_new.rs` already descend into `value`: no change beyond
   the new field in patterns that do not use `..`.
Invariants: 1 (three legs, one rule; the test states the expected output, it does not derive it from a leg);
2 (tree-walker first); 3 (no new variant); 5 (the `name` is still erased in meaning: only `slot` is read by a
backend); 7 and 8 (steps 4, 5); 14 (PHP gets real single evaluation, no downgrade).

**Rejected alternative.** (a) Wrapping the call in an immediately-invoked lambda whose parameters are the written
arguments: needs a spelled type for each parameter (generic callees have none), moves `this`/`parent` calls into a
closure body, and costs a closure per call. (b) Emitting PHP named arguments (`f(b: …, a: …)`): overload dispatchers
and mangled parameter names do not have a 1:1 PHP signature, and it does nothing for the two native legs.

**Test first.** `tests/differential.rs`, new test `named_args_evaluate_in_written_order` beside
`named_args_free_fn_reorder_and_defaults`, `agree_out_php` with expected output stated: the repro (`b`, `a`,
`r=2`); a constructor `new P(y: t("y"), x: t("x"))`; a method on a non-fixed receiver `mk().m(b: t("b"), a: t("a"))`
(expects `mk`, `b`, `a`); a default in the middle; and the operand case of step 5. Today the first program prints
`a` before `b`. The three existing `named_args_*` tests must stay green unchanged (they use literals: positional
shape).

**Sabotage check.** In step 2 force the positional shape always: the new test prints `a`, `b`.

**Surfaces in the same change.** example: `examples/guide/named-args.phg` gains the side-effect case + README row;
FEATURES.md: the named-arguments row states written-order evaluation; KNOWN_ISSUES.md: n/a (no entry); transpile:
step 6; lift: n/a for the lifter (it already emits `f(b: t("b"), a: t("a"))` verbatim, which is now correct: shard
S02 measured the PHP original printing `b`, `a`); add that pair to `tests/lift_roundtrip.rs`; LSP: n/a; editors:
n/a; `phg explain`: n/a; the register's DEC-297 row says "transpiles 1:1 to PHP 8.0 named args": it never did
(positional), note the correction; queue row to `docs/plans/DEFECTS-CLOSED.md`; CHANGELOG.

**Risk and size.** About 12 files, about 200 lines; the compiler helper is the delicate part (stack heights). Could
break: `src/compiler/expr/calls.rs` call paths that compute `argc` from `args.len()` after a receiver push (the
helper must be given `h` after the receiver); the span-keyed `default_fills` map (unchanged key). Guarded by the
three `named_args_*` tests, `qualified_class_construction_fills_defaults_and_named_args`, the user-attribute tests
(`src/checker/tests/user_attributes.rs`: attributes reuse `normalize_named_args` and must keep the positional shape:
attribute arguments are compile-time values, so pass a flag or keep them FIXED-only).

**Done when.** legs.sh on the repro prints `b`, `a`, `r=2` on all five runs; the new test passes with the JIT on and
off; `phg benchmark` on a named-argument microbench shows no change for in-order calls (Invariant 11); the full gate
is green.

## Programs (complete, as run)

`NAMED-ARG-EVAL-ORDER.phg`

````phorj
package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

function t(string s): int {
    Output.printLine(s);
    return 1;
}

function f(int a, int b): int {
    return a + b;
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int r = f(b: t("b"), a: t("a"));
    Output.printLine("r={r}");
}
````

## Output on 2026-12-14 (release binary, every leg)

`NAMED-ARG-EVAL-ORDER.php85.txt`

````text
binary: phg 1.0.0-nightly.0   php: 8.5.13
=== transpile
rc=0
=== php (transpiled)
a
b
r=2
rc=0
````

`NAMED-ARG-EVAL-ORDER.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
a
b
r=2
rc=0
=== run --no-jit
a
b
r=2
rc=0
=== run --tree-walker
a
b
r=2
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
a
b
r=2
rc=0
````
