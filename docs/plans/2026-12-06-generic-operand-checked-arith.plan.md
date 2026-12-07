# GENERIC-OPERAND-CHECKED-ARITH: a read off a generic instance takes its type argument's operator on the PHP leg (2026-12-06) Plan

> Defect-queue entry GENERIC-OPERAND-CHECKED-ARITH (P1, proposed; SLICE-STATE § DEFECT QUEUE), taken next after
> UNTYPED-DECIMAL-OPERAND in the away window (autonomous; cloud branch `claude/exciting-keller-qz3uq7`). Reproduced on
> the release binary at `d20ceea8`: `Holder<int> h; h.v * 4` past `i64` faults natively and prints `1.844674407371E+19`
> on PHP 8.6 and 8.5; the same for `h.get()`, `Pair<string, int>.b`, a `List<T>` member and a generic enum payload
> binder (`Gx<int>`, `R<string, int>` with `T` second). A `decimal` payload beside a typed arm
> (`P(k) => k + 1, N() => 0d`) stopped PHP with `strpos(): Argument #1 ($haystack) must be of type string`. Root cause,
> read in the code: generic parameters are erased before the transpiler runs and the erasure kept no position, so
> `generic_member_kind` could only guess (it kept the arguments when one was a `decimal`).

## Status
| # | Step | Size | State | Evidence |
|---|---|---|---|---|
| 1 | Erasure keeps the declaring type's parameter position (`Type::Erased(Span, Option<usize>)`) | M | done | every `Erased` site updated; `cargo check --all-targets` clean |
| 2 | Transpiler substitutes the type argument (`kinds_generic.rs`): fields, methods, payloads, struct fields; one helper for the arm's emission and the join | M | done | probes g1-g5, r3, r6, p3 agree on vm, tw, php8.6, php8.5; PHP faults are `OverflowException: integer overflow` |
| 3 | Regression + sabotage, SSOT, gate | S | done | `generic_member_read_takes_its_type_arguments_operator`; mutants S1-S7 and S9 red (S9 after the method's-own-parameter case was added), S8 (head guard) defensive; 7 changed corpus transpiles agree on every leg |

## Decisions Log
- [2026-12-06 18:24] ASSUMED (review): a position is used only for a member the receiver's HEAD class declares itself, and a payload only when the scrutinee's head is the variant's own enum; an inherited member keeps the old path — because `extends Holder<B>` does not parse (probed), so a parent's positions mean nothing for a subclass, and a wrong kind is worse than none. Alternatives: walk parents with a position map (no syntax produces one today).
- [2026-12-06 18:24] ASSUMED (review): overloads of one method whose declared return types differ (spans included) give no substitution — because the same collapse rule governs `method_ret_kinds`; two overloads both returning `T` lose the improvement, never correctness. Alternatives: compare types ignoring spans.
- [2026-12-06 18:24] ASSUMED (review): the struct-pattern shape is left out of the regression and recorded as GENERIC-STRUCT-PATTERN-FIELD — because the checker rejects it (found T and int), so the transpiler's substitution there cannot run; whether it must type-check is a language question, not this row's.

## Residuals (queued, not this row)
- GENERIC-INFERRED-RECEIVER: `var h = new Holder(…)` reaches the transpiler with no type arguments.
- MATCH-ARM-FAULT-LINE, GENERIC-STRUCT-PATTERN-FIELD (P2, proposed).
