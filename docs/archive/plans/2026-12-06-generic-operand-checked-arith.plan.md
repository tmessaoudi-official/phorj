> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# GENERIC-OPERAND-CHECKED-ARITH: a read off a generic instance takes its type argument's operator on the PHP leg (2026-12-06) Plan

> Defect-queue entry GENERIC-OPERAND-CHECKED-ARITH (P1, proposed; SLICE-STATE § DEFECT QUEUE), taken next after
> UNTYPED-DECIMAL-OPERAND in the away window (autonomous; cloud branch `claude/exciting-keller-qz3uq7`). Reproduced on
> the release binary at `a5c8257b`: `Holder<int> h; h.v * 4` past `i64` faults natively and prints `1.844674407371E+19`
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
- [2026-12-06 22:55] ASSUMED (review): GENERIC-INFERRED-RECEIVER writes a var's inferred type when it is an instance of a class, enum or interface the program declares (non-generic included), its type arguments built of scalars, collections, optionals, tuples and named types, with a type parameter or an unbound argument written as an erased hole; null, function, union, intersection and fixed-list arguments are never written — because the written type is the one the program could annotate itself (holes type nothing, so no kind can be wrong), and the advisor's probes showed the generic enum, interface and generic-function shapes red under the narrower first rule. Alternatives: generic classes and enums with fully concrete arguments only (left three red shapes, recorded as a residual).
- [2026-12-06 23:12] ASSUMED (review): ARM-JOIN-NARROW is fixed as a soundness defect, not raised as an Invariant-15 question: a match, list literal or map literal now takes the wider of its arms' or elements' types (the rule DEC-535 states for an if expression), so a program that stored a Par in a Kid-typed variable is rejected — because a static type that does not hold its value broke the VM (with rebuilt the wrong class) and the checker's core promise, and the if-expression rule already decides which type wins. Alternatives: record it PENDING and keep the narrowing (leaves a VM-vs-oracle split live); type the join as a union (no rule for it).

## Residuals (queued, not this row)
- GENERIC-INFERRED-RECEIVER: `var h = new Holder(…)` reaches the transpiler with no type arguments. CLOSED 2026-12-06: the checker writes the inferred `Holder<decimal>` onto the `var` (`record_inferred_var`), for any declared class, enum or interface instance.
- MATCH-ARM-FAULT-LINE, GENERIC-STRUCT-PATTERN-FIELD (P2, proposed).
