# NEG-POW-PRECEDENCE

> (CLOSED 2026-12-19, built as DEC-647 RULED (a); `~` restricted out, PENDING DEC-771; `docs/plans/DEFECTS-CLOSED.md`)
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** `-x ** 2` parses as `(-x) ** 2` and prints `4` on every leg; the ruling says `-(x ** 2)` = `-4`.

**Repro.** `NEG-POW-PRECEDENCE.phg`
```
int x = 2;
int a = -x ** 2;          Output.printLine("neg-pow: {a}");
int b = -2 ** 2;          Output.printLine("neg-lit-pow: {b}");
int c = (-x) ** 2;        Output.printLine("paren: {c}");
int d = -x ** 2 + 1;      Output.printLine("operand: {d}");
float f = -2.0 ** 2.0;    Output.printLine("float: {f}");
```
check rc=0. VM (JIT), `--no-jit`, tree-walker, PHP 8.6: all print `neg-pow: 4`, `neg-lit-pow: 4`, `paren: 4`,
`operand: 5`, `float: 4`, rc=0.  [Verified: legs.sh, 2026-12-14]
PHP itself: `php -n -r 'echo -2 ** 2, " ", ~2 ** 2;'` prints `-4 -5`.  [Verified: run in the image, 2026-12-14]

**Expected.** `neg-pow: -4`, `neg-lit-pow: -4`, `paren: 4`, `operand: -3`, `float: -4` on every leg. Register row
DEC-647: "**RULED (a)** — developer, 2026-12-10. `**` binds tighter than unary minus: `-x ** 2` is `-(x ** 2)` = -4
on every leg, as in PHP and Python; `(-x) ** 2` keeps 4. Pre-1.0, no shim (DEC-416)."

**Root cause.** `src/parser/exprs/climb.rs`, `fn parse_unary`: "`self.parse_unary().map(|expr| Expr::Unary {`". The
operand of a prefix operator is another `parse_unary`, which ends in `parse_postfix`; the function returns before the
binary climb (`fn parse_binary_from`) ever sees `**`, so the unary node becomes the LEFT operand of the power.
[Verified: read the function; the transpiled PHP is `__phorj_checked_pow(__phorj_checked_neg($x), 2)`]

**Fix.**
1. `fn parse_unary`, the `if let Some(op) = op` branch: for `UnaryOp::Neg` and `UnaryOp::BitNot`, after
   `let operand = self.parse_unary()?`, fold a power tail onto the operand before wrapping it:
   `let operand = self.parse_binary_from(operand, POW_BP)?` where `POW_BP` is the binding power `fn infix_op` gives
   `T::StarStar` (14 today; make it one named constant used by both places). At that minimum power
   `parse_binary_from` can only consume `**` (its `instanceof` / `is` / `as` branches need `8 >= min_bp`, `>>` needs
   `11 >= min_bp`, every other operator is below 14), and its existing right-associative step gives
   `-x ** 2 ** 3` = `-(x ** (2 ** 3))` and `2 ** -x ** 2` = `2 ** (-(x ** 2))`, as PHP.
2. `UnaryOp::Not` stays as it is: `!a ** b` is a type error under either grouping (`!` needs `bool`, `**` needs a
   number), so no program changes. `~` moves with `-` (see the note under "Rejected alternative").
3. `src/format/printer/exprs.rs`, the `Expr::Binary` arm ("`let right_assoc = matches!(op, BinaryOp::Pow);`"): when
   `op` is `Pow` and the LEFT operand is `Expr::Unary` with `Neg` or `BitNot`, print it in parentheses. Today
   `prec_of(Unary)` is `PREC_UNARY` (80) > 14, so `Pow(Neg(x), 2)` prints `-x ** 2`, which after step 1 re-parses to a
   different tree: without this step `phg format` would change a program's result.  The unary arm already prints
   `Neg(Pow(x, 2))` as `-(x ** 2)` ("`prec_of(expr) < PREC_UNARY`"); leave that (it re-parses to the same tree).
4. The same rule in `src/lift/printer/exprs.rs` (it carries its own copy: "`let right_assoc = matches!(op, BinaryOp::Pow);`").
5. Correct the two comments in `climb.rs` that call the `**` handling "PHP-identical" only for associativity: they
   are true for precedence too after step 1.
Invariants: 1 (the three legs read one AST; the PHP leg emits helper calls, `__phorj_checked_neg(__phorj_checked_pow($x, 2))`,
so no PHP precedence is involved [Inferred: from today's emitted shape]); 3 (no new node, no new arm); 7 (a
differential case shaped `expr + 1` is in the test below); 17 (`phg check` and the LSP share the parser).

**Rejected alternative.** Refusing the unparenthesised form (as JavaScript): it is option (b) of DEC-647 and was not
chosen. Note on `~`: DEC-647's text names unary minus only. `~x ** 2` is `9` today and `-5` in PHP. This spec moves
`~` with `-` because the ruling's stated basis is "as in PHP and Python" and the parser treats both in one branch; it
is listed for one-line ratification in `RULINGS.md` ("Residue: NEG-POW and `~`"). If it is not ratified, restrict
step 1 and step 3 to `Neg`.

**Test first.** (a) `src/parser/tests/exprs.rs`, new test `unary_minus_binds_looser_than_pow`: parse `-x ** 2` and
assert `Expr::Unary { op: Neg, expr: Binary { op: Pow, .. } }`; today it is `Binary { op: Pow, lhs: Unary { .. } }`.
(b) `tests/differential.rs`, new test `neg_pow_binds_like_php` beside `int_power_faults_like_the_kernel_on_every_leg`,
using `agree_out_php` on the repro; today the first line is `neg-pow: 4`. (c) `src/format/tests.rs`: formatting
`(-x) ** 2` keeps the parentheses and is idempotent; today it prints `-x ** 2`.  [Inferred: from the printer code,
not run]

**Sabotage check.** Pass `POW_BP + 1` to `parse_binary_from` in step 1: nothing folds, test (a) and (b) go red.

**Surfaces in the same change.** example: add the four lines to `examples/guide/operators.phg` + its
`examples/README.md` row; FEATURES.md: the operator table row for `**`; KNOWN_ISSUES.md: n/a (no entry); transpile:
n/a (follows the AST); lift: printer only (the lifter does not parse PHP `**` yet: `phg lift` of `-$x ** 2` fails
"expected an expression, found Star", deep-review shard S15; when it does, PHP's tree maps 1:1); LSP: n/a; editors:
n/a (no grammar change); `phg explain`: n/a; `docs/specs/UNIFIED-SPEC.md`: state the precedence of `**` against
unary `-`/`~`; queue row to `docs/plans/DEFECTS-CLOSED.md`; CHANGELOG (a behaviour change: say so).

**Risk and size.** 4 files, about 30 lines plus tests. What could break: any corpus program that relied on
`-x ** n` with an even `n` (grep `examples/`, `bench/`, `tests/` for `-[A-Za-z0-9_.()]+ \*\*` before the change and
list the hits in the commit); guarded by `all_examples_match_between_backends` and the format idempotency tests. Edge
to pin in a test: `-9223372036854775808 ** 1` (whether the minimum-int literal is only legal directly under a unary
minus was not checked [Unverified: not read]).

**Done when.** `scripts/dk cargo nextest run -E 'test(neg_pow) | test(unary_minus_binds)'` passes with N > 0;
`the five-leg run (README of this folder) of NEG-POW-PRECEDENCE.phg`
prints `neg-pow: -4` on all five runs; the full gate is green.

## Programs (complete, as run)

`NEG-POW-PRECEDENCE-edges.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int n = -9223372036854775807 ** 1;
    Output.printLine("near-min-pow1: {n}");
    int x = 2;
    int t = ~x ** 2;
    Output.printLine("bitnot-pow: {t}");
    int p = (-x) ** 2;
    Output.printLine("paren: {p}");
}
````

`NEG-POW-PRECEDENCE-minint.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int m = -9223372036854775808;
    Output.printLine("min: {m}");
    int n = -9223372036854775807 ** 1;
    Output.printLine("near-min-pow1: {n}");
    int x = 2;
    int t = ~x ** 2;
    Output.printLine("bitnot-pow: {t}");
    int p = (-x) ** 2;
    Output.printLine("paren: {p}");
}
````

`NEG-POW-PRECEDENCE.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int x = 2;
    int a = -x ** 2;
    int b = -2 ** 2;
    int c = (-x) ** 2;
    int d = -x ** 2 + 1;
    int e = 2 ** -x ** 2 * 0 + ~x ** 2;
    float f = -2.0 ** 2.0;
    Output.printLine("neg-pow: {a}");
    Output.printLine("neg-lit-pow: {b}");
    Output.printLine("paren: {c}");
    Output.printLine("operand: {d}");
    Output.printLine("float: {f}");
}
````

## Output on 2026-12-14 (release binary, every leg)

`NEG-POW-PRECEDENCE-edges.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
near-min-pow1: -9223372036854775807
bitnot-pow: 9
paren: 4
rc=0
=== run --no-jit
near-min-pow1: -9223372036854775807
bitnot-pow: 9
paren: 4
rc=0
=== run --tree-walker
near-min-pow1: -9223372036854775807
bitnot-pow: 9
paren: 4
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
near-min-pow1: -9223372036854775807
bitnot-pow: 9
paren: 4
rc=0
````

`NEG-POW-PRECEDENCE-minint.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
NEG-POW-PRECEDENCE-minint.phg: lex error at 9:14: integer literal out of range
    int m = -9223372036854775808;
             ^
rc=1
=== run (VM, JIT)
NEG-POW-PRECEDENCE-minint.phg: lex error at 9:14: integer literal out of range
    int m = -9223372036854775808;
             ^
rc=1
=== run --no-jit
NEG-POW-PRECEDENCE-minint.phg: lex error at 9:14: integer literal out of range
    int m = -9223372036854775808;
             ^
rc=1
=== run --tree-walker
NEG-POW-PRECEDENCE-minint.phg: lex error at 9:14: integer literal out of range
    int m = -9223372036854775808;
             ^
rc=1
=== transpile
NEG-POW-PRECEDENCE-minint.phg: lex error at 9:14: integer literal out of range
    int m = -9223372036854775808;
             ^
rc=1
=== php 8.6 (transpiled)
(not run: transpile refused the program)
rc=-
````

`NEG-POW-PRECEDENCE.php85.txt`

````text
binary: phg 1.0.0-nightly.0   php: 8.5.13
=== transpile
rc=0
=== php (transpiled)
neg-pow: 4
neg-lit-pow: 4
paren: 4
operand: 5
float: 4
rc=0
````

`NEG-POW-PRECEDENCE.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
neg-pow: 4
neg-lit-pow: 4
paren: 4
operand: 5
float: 4
rc=0
=== run --no-jit
neg-pow: 4
neg-lit-pow: 4
paren: 4
operand: 5
float: 4
rc=0
=== run --tree-walker
neg-pow: 4
neg-lit-pow: 4
paren: 4
operand: 5
float: 4
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
neg-pow: 4
neg-lit-pow: 4
paren: 4
operand: 5
float: 4
rc=0
````
