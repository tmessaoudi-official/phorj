> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# BARE-NAME-SUBCLASS (audit plan row 4g, DEC-573 RULED (a))

Goal: a bare name never reads a field, so a name matching a field only a SUBCLASS stores is the top-level function on
every leg (KNOWN_ISSUES BARE-NAME-SUBCLASS, P1).

<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|---|---|---|---|---|
| 1 | Probe the shapes on the release binary: subclass method and trait (tree-walker faults, VM and PHP print `5`); an inherited parent constructor body (VM `cannot call int as a function`, tree-walker faults, PHP `5`); an explicit `parent.constructor` forward; a lambda; a parent-promoted name (`shadows the top-level function`, a checker error, unchanged) | S | done | probe table in the session; the parent-field shape is `E-BARE-FIELD` on every leg | - |
| 2 | Red test: subclass method, trait, inherited constructor body, explicit forward, grandchild field | S | done | the tree-walker failed with `f` is not a function | tests/differential.rs |
| 3 | Remove the bare-field path from all three legs: the tree-walker's `eval_ident`, the VM's `Ident` lowering and its operand typer (`field_tags` deleted), the transpiler's `resolve_ident` (`cur_class_fields`, the field sets and `is_instance_field` deleted); three unit tests that bypassed the checker moved to `this.x` | M | done | regression green; full suite 3869 passed, 1 transpile unit test updated to `{$this->name}` (a typed field interpolates natively) | src/interpreter/expr_leaves.rs src/compiler/expr/core.rs src/compiler/cty.rs src/compiler/mod.rs src/compiler/emit.rs src/compiler/ctors.rs src/compiler/program.rs src/compiler/expr/lambda.rs src/transpile/expr.rs src/transpile/mod.rs src/transpile/state.rs src/transpile/functions.rs src/transpile/classes.rs src/transpile/classes_synth.rs src/interpreter/tests.rs src/compiler/tests.rs src/transpile/tests_enums.rs tests/run_integration.rs |
| 4 | Sabotage: each leg's old fallback restored in turn (B1 tree-walker, B2 VM, B3 transpiler) | S | done | all three red on the regression, restored byte-exact | - |
| 5 | Records: KNOWN_ISSUES (entry FIXED; the "no bare field access" backend note corrected), SLICE-STATE (table A 47, cursor), CHANGELOG, UNIFIED-SPEC, MASTER-PLAN, register DEC-573 BUILT, audit plan row 4g | S | done | doc-guards green | KNOWN_ISSUES.md docs/plans/SLICE-STATE.md CHANGELOG.md docs/specs/UNIFIED-SPEC.md docs/plans/MASTER-PLAN.md docs/research/full-audit/raw/C-decisions.md docs/archive/plans/2026-10-08-audit-remediation.plan.md |
| 6 | 6C round 1 (advisor): every other bare-name site checked (bare callee, assignment target, member reads: none reads a field); a callable subclass field case added; mutants rerun naming the failing case; the trait-user `E-BARE-FIELD` recorded PENDING DEC-609 instead of ASSUMED; HOOK-SELF-ACCESS and TRACE-FRAME-NAMES item (2) cross-referenced | S | done | `bare_name_callable_field` green on three legs; B1/B2/B3 red on their own leg's case; doc-guards green | tests/differential.rs KNOWN_ISSUES.md CHANGELOG.md docs/specs/UNIFIED-SPEC.md docs/plans/SLICE-STATE.md docs/research/full-audit/raw/C-decisions.md docs/archive/plans/2026-12-07-bare-name-subclass.plan.md |
| 7 | 6C round 2 (advisor, clean): five compiler comments that still described the removed bare-field path reworded; the conformance note added; INIT-READ-BEFORE-SET's E-code name, noted pending since 2026-11-20 with no register row, recorded PENDING as DEC-610 and the cursor corrected (it does not block) | S | done | build clean, doc-guards green | src/compiler/mod.rs src/compiler/cty.rs src/compiler/ctors.rs src/compiler/program.rs src/compiler/expr/lambda.rs docs/plans/SLICE-STATE.md docs/research/full-audit/raw/C-decisions.md docs/archive/plans/2026-12-07-bare-name-subclass.plan.md |
<!-- /progress-block -->

## Notes
- No example: the fix makes no new construct run, it removes a path valid code could reach only by accident (Invariant
  9 covers shipped features).
- No perf measurement: no valid program's bytecode changes except the ones that reached the removed path, which now
  call the function [Inferred: the checker rejected every bare own-field read before this change, so the VM path fired
  only for a name a subclass stores].
- LSP: its diagnostics are the checker's, which did not change. Hover and go-to on the bare `k` were not probed; the
  LSP's name-based member lookup is table A's QA-N1 LSP-MEMBER-BY-BARE-NAME (P2), unchanged by this row.
- Sabotage B2 and B3 are reconstructions of the deleted paths (the VM's from `class_field_ctys` of the current class,
  the transpiler's from `class_field_types`), not the old code restored; each went red on its own leg's case (B1 on
  `bare_name_subclass_method`, B2 on `bare_name_inherited_ctor_body`, B3 on `bare_name_explicit_parent_ctor_body`).
- No conformance fixture: the change removes no diagnostic and adds none (`E-BARE-FIELD` keeps its golden,
  `conformance/diagnostics/trait-bare-name.phg`), and the run behaviour is pinned on three legs by the regression.
- The trait-user `E-BARE-FIELD` is PENDING DEC-609, not decided here (the first Decisions Log entry below is superseded).

## Decisions Log
- [2026-12-07 04:48] SUPERSEDED by PENDING DEC-609 (Invariant 15: the ruling left this case open, so it is the developer's) — was ASSUMED (review): Step 3's E-BARE-FIELD for the current class's and a trait user's fields stays as a diagnostic: DEC-573 option (a)'s own text says it stays a lint for the class's own fields (phorj has no bare field access), and removing it would let a typo'd this-less field read silently call a same-named function. Alternative: drop the lint now that no leg reads a bare field.
- [2026-12-07 04:48] ASSUMED (review): The VM operand typer's bare-field branch (cty.rs) and the compiler's field_tags, the transpiler's cur_class_fields and is_instance_field are deleted, not kept as dead state: each existed only for the bare-field path DEC-573 removes. Alternative: keep the state and remove only the reads.
