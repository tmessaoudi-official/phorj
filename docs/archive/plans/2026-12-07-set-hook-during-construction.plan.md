> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# SET-HOOK-DURING-CONSTRUCTION (audit plan row 4f, DEC-571 RULED (a))

Goal: a subclass's property set hook runs for the parent constructor's promoted assignment, for a field initializer
and for `with`, on the VM and the tree-walker, as PHP runs it (KNOWN_ISSUES SET-HOOK-DURING-CONSTRUCTION, P1).

<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|---|---|---|---|---|
| 1 | Red test: construction, grandchild, `with` order, supertype `with`, unhooked runtime class; the supertype pin flipped to PHP's output | S | done | the new cases failed on both native legs (no `set:` lines) | tests/differential.rs |
| 2 | Tree-walker: `run_hook_set` helper; `construct` runs it per promoted param, `run_field_inits` per initializer; `with` evaluates all overrides, then writes through it | S | done | regression green | src/interpreter/construct.rs src/interpreter/expr.rs |
| 3 | VM: constructor calls the exact class's setter (`method_rets`), so an unhooked class keeps its instructions; `compile_clone_with` split out of calls.rs with a hooked path through `SetFieldOrHook` | M | done | regression green; JIT tests updated (a void setter declines the unboxed JIT) | src/compiler/ctors.rs src/compiler/expr/clone_with.rs src/compiler/expr/calls.rs src/compiler/expr/mod.rs src/compiler/cty_members.rs src/jit/tests/runtime_class_ops.rs |
| 4 | More shapes: explicit `parent.constructor`, field initializer, trait hook, two `with` in one expression (Invariant 8), a faulting setter | S | done | green on three legs | tests/differential.rs |
| 5 | Example + README row, playground regenerated; records (KNOWN_ISSUES, SLICE-STATE, CHANGELOG, UNIFIED-SPEC, MASTER-PLAN, audit plan row 4f, DEC-608 PENDING for HOOK-SELF-ACCESS) | S | done | three legs identical on the example | examples/guide/runtime-class-dispatch.phg examples/README.md playground/web/examples.js KNOWN_ISSUES.md docs/plans/SLICE-STATE.md CHANGELOG.md docs/specs/UNIFIED-SPEC.md docs/plans/MASTER-PLAN.md docs/archive/plans/2026-10-08-audit-remediation.plan.md docs/research/full-audit/raw/C-decisions.md |
| 6 | Sabotage | S | done | I1 (tree-walker promotion), I2 (initializer), I3 (with), V1 (VM promotion), V2 (VM initializer), V3 (VM with) each red on the regression, restored byte-exact | - |
| 7 | 6C round 1 (advisor): `with` on an exact class decides from its own hooks (an unrelated hooked class made an exact unhooked class's `with` dynamic); cases for an exact unhooked `with`, setter-before-initializer order and a hook two levels below `parent.constructor`; hot loop of hooked `with`/`new` identical on `run`, `--no-jit`, `--tree-walker`, PHP; the "same instructions" claims corrected | S | done | `a_with_on_an_exact_unhooked_class_ignores_other_classes_hooks` (mutant V4 red); regression green | src/compiler/expr/clone_with.rs src/jit/tests/runtime_class_ops.rs tests/differential.rs CHANGELOG.md KNOWN_ISSUES.md docs/specs/UNIFIED-SPEC.md docs/research/full-audit/raw/C-decisions.md |
| 8 | 6C round 2 (advisor): the hooked `with` sequence under the unboxed JIT, on an extended class with no hook of its own while another class hooks the names: int overrides compile unboxed and agree with the VM; a string override declines (`Str(Borrowed) into Str(Owned)`, fails closed), pinned. Correction to step 7 and its commit message: the hot loop's JIT decline was `MakeInstance with non-ctor-initialized … fields` in `Dog::new`, not the setter's `Unit`. An exact class inheriting the hook through `with` added to the regression | S | done | `the_hooked_with_sequence_agrees_under_the_unboxed_jit` (mutant V5, the stash slots swapped, red); regression green | src/jit/tests/runtime_class_ops.rs tests/differential.rs |
| 9 | 6C round 3 (advisor): a promoted parameter's default omitted at `new` (`set:dflt`, three legs) added to the regression; the string-override decline measured against the same function without the hooking class (it compiles there), so recorded as KNOWN_ISSUES HOOKED-WITH-STR-JIT (table D, perf OWED) and the test comment says so; "before any constructor body" corrected to "before the body of the constructor that promotes it" | S | done | regression green | tests/differential.rs src/jit/tests/runtime_class_ops.rs KNOWN_ISSUES.md docs/plans/SLICE-STATE.md docs/specs/UNIFIED-SPEC.md CHANGELOG.md |
<!-- /progress-block -->

## Residuals (probed 2026-12-07, not part of this row)
- HOOK-SELF-ACCESS: `this.name` inside `name`'s own hook recurses natively (`stack overflow`), PHP uses the stored
  value; construction now reaches it. PENDING DEC-608, table A.
- HOOK-FIELD-SHADOW (PENDING DEC-582): a grandchild re-declaring the stored field, unchanged.
- A hook composed from two parents: PHP fatals at composition (HOOK-MI-COLLISION, PENDING DEC-584), unchanged.
- A setter reading a field promoted later: PHP fatals "must not be accessed before initialization", the native legs
  read a value; the INIT-READ-BEFORE-SET family (PENDING DEC-587).

## Decisions Log
- [2026-12-07 03:25] ASSUMED (review): DEC-571 covers field initializers too: an initializer is a construction-time write, and PHP runs the setter for it (probe init: set:init on every leg), so it goes through the hook. Alternative: promoted params only, leaving initializers a split.
- [2026-12-07 03:25] ASSUMED (review): The VM constructor decides the setter call statically from method_rets of the exact class (the instance is exactly that class there), so an unhooked class emits no extra op and the unboxed JIT eligibility is unchanged for it. Alternative: SetFieldOrHook gated on any class having the hook, which made unrelated constructors JIT-ineligible.
