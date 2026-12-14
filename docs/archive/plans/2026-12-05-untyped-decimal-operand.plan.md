> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# UNTYPED-DECIMAL-OPERAND: a `var` the transpiler cannot type takes the wrong PHP operator (2026-12-05) Plan

> Defect-queue entry UNTYPED-DECIMAL-OPERAND (P1 proposed 2026-12-03, SLICE-STATE § DEFECT QUEUE), first in the
> 2026-12-03 resume point's queue order. Cloud session, branch `ccr-1df32f32-pntke2`, autonomous (`away`, 7 days).
> Reproduced on the release binary at `419416c2`, PHP 8.6 and 8.5 (`php -n -d extension=bcmath`), both native legs
> printing `4.50`: a `var r = match (m) { A(k) => k + 1, B(k) => k + 2 }` with a `decimal` payload, then `r * 2`, prints
> `4.5` on PHP; `var x = f()?` with a `decimal` payload (the core `Result` and a program's own flipped
> `enum Result<E, T>`), then `(x + 1) * 2`, dies with `OverflowException` from `__phorj_checked_mul(2.25, 2)`.
> The `int` sibling is red too and worse: `var r = match (m) { A(k) => k + 1, B(k) => k + 2 }` with an `int` payload,
> then `r * 4` past `i64`, faults `integer overflow` on both native legs and prints `1.844674407371E+19`, exit 0, on PHP.
> Root cause [Verified: read the code]: the checker computes every `var`'s type in `check_var_decl`
> (`src/checker/stmt/var_decl.rs`) but records it for `materialize_inferred_types` only when it is a tuple (DEC-504);
> the transpiler then falls back to `expr_kind(init)`, which is `Other` for a match whose arms all bind
> (`branches_kind_of_arms`) and for `?` (duck-typed, DEC-329.3), and `Int` for `x + 1` with an untyped `x` (the
> arithmetic join trusts its one typed operand).

## Decisions Log
- [2026-12-05 23:11] ASSUMED (review): scope: record int, float and decimal var types (not decimal only), because the int sibling (an all-binding match value printed past i64) faults natively and prints a float on PHP through the same missing record; fixed by the same line. Alternatives: decimal only (leaves a P1-shaped int divergence), every var type (the large untested change materialize.rs warns about).
- [2026-12-05 23:11] ASSUMED (review): the row stays OPEN, narrowed: the direct match operand with every arm binding and a generic arm binder are not reached by a var-level record; typing them needs the checker's facts in the transpiler (a pipeline change), out of proportion for this row. Alternatives: an arm-binding overlay in expr_kind (needs interior mutability on local_kinds).
- [2026-12-05 23:13] ASSUMED (review): scope narrowed to int and decimal (float dropped): an all-binding float match value and a float ?-local under ** -1.0 print inf on every leg with notices on (3C round 2 probe), so no red test exists for float. Alternative: keep float (a test that was never red proves nothing).
- [2026-12-05 23:48] ASSUMED (review): Shipped scope is int and decimal only (float dropped at 23:13; the first entry's 'int, float and decimal' is superseded). Basis: a float var never routes to a checked helper, so it has no wrong-operator shape to fix.
- [2026-12-06 17:54] ASSUMED (review): remainder (a match used directly as an operand) closed in the transpiler, not by threading checker facts: each arm is judged with its binders typed exactly as classify_pattern types them for the arm's own emission, through an arm-local RefCell scope; an arm with an untyped or erased binder is left out (the wrong-kind trap). Basis: the same kinds the emitted arm already uses, no pipeline change, corpus transpile diff = one intended line (match-expr 1 + match now __phorj_checked_add). Supersedes the 23:11 entry's 'a pipeline change, out of proportion'. Alternatives: an Expr::Match type field filled by the checker (wide AST change).

## Formal Plan

1. **Failing test first** (`tests/differential.rs`, pinned output, three legs): the decimal match value, the decimal
   `?` with the core and a flipped `Result`, the int match value printing past `i64` (fault parity, the product
   printed, never stored), a float match value.
2. **Checker**: record the inferred type of a `var` whose type is `int`, `float` or `decimal` beside the tuple case,
   through a recorder with `record_propagate`'s rule (a zero-length span skipped, two different types on one span
   become unknown); `materialize_inferred_types` skips an unknown entry. Comments in `var_decl.rs` and
   `materialize.rs` updated ("tuples only" no longer holds).
3. **Sabotage, SSOT, gate**: one mutant per guard; queue row narrowed (not removed) to the shapes this does not reach;
   KNOWN_ISSUES, CHANGELOG; full all-features gate on the host runner (PHP 8.6 and 8.5); release binary re-probed.

Not reached by this fix, stays queued: a match value used DIRECTLY as an operand with every arm binding
(`(match (m) { A(k) => k + 1, B(k) => k + 2 }) * 2` prints `4.5` on PHP), and an arm binder of a generic payload
(`Bx<decimal>`: `Some(k) => (k + 1) * 2` throws `OverflowException`), which is GENERIC-OPERAND-CHECKED-ARITH's class.

## Status
<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|------|------|-------|----------|-------|
| 1 | Failing three-leg differential test | S | done | `inferred_scalar_var_keeps_its_operator` red before the fix (decimal `4.5`, int float exit 0), green after; int `?` and generic-field cases added after baseline transpiles showed bare `*` | tests/differential.rs |
| 2 | Checker records scalar `var` types | S | done | unit test `an_inferred_var_keeps_only_an_agreed_scalar_or_tuple`; corpus diff vs baseline: only intended transpile changes | src/checker/stmt/var_decl.rs src/checker/resolutions.rs src/checker/rewrite_pipe/materialize.rs |
| 3 | Sabotage, SSOT, gate | S | done | commit `fix: a var local keeps its int or decimal operator on the PHP leg`: 5 mutants + an int-arm sabotage reddened; full gate green on PHP 8.6 + 8.5, pre-push OK, pushed; VM bytecode unchanged on the repro shapes (disassemble diffs = DISASSEMBLE-OVERLOAD-ORDER noise); perf OWED (microbench on the PC) | docs/plans/SLICE-STATE.md CHANGELOG.md |
| 4 | Remainder red: a match used directly as an operand (2026-12-06) | S | done | `match_value_with_binding_arms_keeps_its_operator` red on `3190d5a2` (PHP `4.5` for `4.50`); the other five shapes red by direct probes on that binary | tests/differential.rs |
| 5 | Arm binders typed in the match-value join | S | done | `src/transpile/kinds_arms.rs` (arm-local scope); corpus transpile diff vs `3190d5a2`: one intended line; `differential` 320/320 | src/transpile/kinds_arms.rs src/transpile/kinds_calls.rs src/transpile/kinds.rs src/transpile/stmt.rs src/transpile/mod.rs src/transpile/state.rs |
| 6 | Sabotage, SSOT, gate for the remainder | S | done | 7 of 7 mutants reddened (arm scope, unknown binder, variant payload, struct field, catch-all, type-pattern class, throw arm); full gate on PHP 8.6 + 8.5 at the commit | docs/plans/SLICE-STATE.md CHANGELOG.md |
<!-- /progress-block -->
### Blocked
### Needs input
### Needs research
### Fragile
### Known issues
