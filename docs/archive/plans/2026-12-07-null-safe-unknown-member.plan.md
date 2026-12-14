> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# NULL-SAFE-UNKNOWN-MEMBER: `x?.name` on a receiver typed `null` compiles on the VM (2026-12-07) Plan

> Table A, P1; taken in the away window (autonomous; cloud branch `claude/exciting-keller-qz3uq7`).
> The checker types `x?.name` as `null` when it typed `x` as `null`, and accepts any `name` there, so the access is
> dead code. The VM compiler still looked the name up: an undeclared name stopped `phg run` with ``compile error:
> unknown field `foo` `` (`null?.foo`, `null?.foo()`), and `(null?.a ?? 7) + 1` stopped it with ``cannot infer type
> of field `a` `` even for a declared `a`, where the tree-walker and PHP print the coalesced value. The KNOWN_ISSUES
> entry said only a literal `null` receiver reaches it [Inferred]; the probe refuted that: `(null)`, `null?.foo?.bar`
> and an `if` whose arms are both `null` reach it too.

## Decisions Log
- [2026-12-07 02:41] ASSUMED (review): an undeclared name after ?. compiles to the unreachable fault inside the safe access, not to the receiver - because the checker proves the receiver null so the branch never runs, and a fault names the broken invariant should it ever run (advisor agreed). Alternatives: emit the receiver (yields null), intern the name.

## Status
<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|------|------|-------|----------|-------|
| 1 | Test `a_null_safe_access_to_an_undeclared_member_is_null_on_every_leg` (literal, paren, chain, call with a side-effecting argument, `if` of two nulls, declared field, each form inside `(… ?? 7) + 1`, three `??` in one arithmetic expression with the call first (Invariant 8), `null?.value`) red first for the stated reason | S | done | red: `compile error: unknown field foo` | tests/differential.rs |
| 2 | Compiler: an undeclared name after `?.` compiles to the `unreachable` fault inside the safe access (`member.rs`, `calls.rs`); the `CTy` of a safe field read or method call on an untyped receiver is untyped (`cty.rs`), so `??` takes the right-hand side's type (Invariant 7); an undeclared method's args are not compiled (6C) | S | done | mutants M1 (cty field arm), M2 (member fault), M3/M3b (call fault), M4 (cty call arm) all red, restored; non-null receivers (generic field, generic result, lambda param, nullable local, interface) agree old and new on all four legs | src/compiler/expr/member.rs src/compiler/expr/calls.rs src/compiler/cty.rs src/compiler/cty_call.rs src/compiler/mod.rs |
| 3 | Records: KNOWN_ISSUES FIXED (the literal-only inference corrected), SLICE-STATE row removed, CHANGELOG | S | done | the commit "fix(vm): x?.name on a receiver typed null compiles (NULL-SAFE-UNKNOWN-MEMBER)" | KNOWN_ISSUES.md docs/plans/SLICE-STATE.md CHANGELOG.md |
<!-- /progress-block -->
### Known issues
- `cty.rs` passed the 500-line hard cap with the new arms; its call arm moved unchanged into `cty_call.rs` (379 + 149 lines, Invariant 13).
- Perf: compile-time only; no instruction changes for a declared member, the dead branch adds one `Fault` op.
