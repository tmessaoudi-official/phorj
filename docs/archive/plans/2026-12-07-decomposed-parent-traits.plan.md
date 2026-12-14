> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# DECOMPOSED-PARENT-TRAITS — a multi-parent class and its parents keep their `use`d traits in PHP

Defect: KNOWN_ISSUES DECOMPOSED-PARENT-TRAITS (P1, table A), row 4c's close round 3; also the trait rows of
MI-TRANSPILE-COMPOSITION (row 2 closed; row 3, a hooked trait through two parents, is now a PHP composition error). Defects first (DEC-578).

<!-- progress-block v1 -->
| # | Step | State | Evidence | Files |
|---|------|-------|----------|-------|
| 1 | Probes on the release binary: both native legs agree, PHP fails | done | probe_dpt p1-p14 (scratchpad), 2026-12-07 | — |
| 2 | Red differential test, every shape | done | red on PHP: `Call to undefined method M::hi()` (dpt_parent_uses_trait) | tests/differential.rs |
| 3 | Fix: the decomposed `trait T<C>` and the multi-parent class `use` the class's own traits, with their clauses | done | 19 cases green on PHP 8.6 and 8.5; mutants M1-M5 each reddened | src/transpile/classes_synth.rs src/transpile/trait_clauses.rs src/transpile/program_emit.rs |
| 4 | The protected trait static (second half): fix or PENDING ladder question | blocked | PENDING DEC-611 | docs/research/full-audit/raw/C-decisions.md |
| 5 | PHP 8.5 floor, mutants, records, gate, commit, push | done | "fix: a multi-parent class and its parents keep their traits in PHP (DECOMPOSED-PARENT-TRAITS)" | KNOWN_ISSUES.md docs/plans/SLICE-STATE.md CHANGELOG.md |
<!-- /progress-block -->

## Cause

`emit_class` (`src/transpile/classes.rs`) emits `use <traits> [{ clauses }]` for a plain class.
`emit_decomposed_class` and `emit_multi_class` (`src/transpile/classes_synth.rs`) never read `c.uses`: the
decomposed parent's `trait T<A>` and the multi-parent class itself lose every trait they compose, so its
methods, fields, hooks and statics are missing from PHP.

## Probes (release binary built before the fix, at "docs: DEC-573 6C round 2"; VM = tree-walker on every row)

| case | shape | native | PHP 8.6 |
|---|---|---|---|
| p1 | parent A uses T (method + static) | `hi 3` | undefined `M::hi()` |
| p2 | the multi-parent class's own `use T` | `hi` | undefined `M::hi()` |
| p3 | decomposed A called directly | `hi` | undefined `A::hi()` |
| p4 | the second parent uses T | `hi` | undefined method |
| p5 | trait field through A | `4 4` | dynamic property `M::$n` |
| p6 | protected trait static | `3` | undeclared static `A::$s` |
| p7 | two parents use the same trait (field) | `3` | dynamic property `C::$store` |
| p8 | the same with a hook | `7 7` | undefined property `C::$label` |
| p11 | trait static mutated through A and M | `5 5` / `9 9` | undeclared static `A::$s` |
| p12 | decomposed A resolves two traits (`use U.hi`) | `u u` | undefined `M::hi()` |
| p13 | diamond base R uses T | `hi` | undefined `M::hi()` |
| p14 | the multi-parent class's own trait field | `4` | dynamic property `M::$n` |

p9 (a trait method vs the other parent's method, `use B.hi`) passes today only because `TA` is empty; it must
still pass after the fix (the `insteadof` clause from `build_trait_clauses` covers it).

## Plan

- First draft: a second `use <C's traits>` statement with `build_use_trait_clauses`. The 3C advisor round showed that
  neither builder covers a collision between a parent's member and an own trait's (p17-p20), so the built design is
  one statement and one builder over both (below).
- Probe every shape on PHP 8.6 and 8.5; p6 (protected trait static named `A::$s` from `M`) decides step 4.

## Result

- One clause builder (`build_trait_clauses`) over parents and own traits, used by both emitters; one `use` statement
  (`emit_composed_use`), so a clause may name a parent's trait and an own trait together. A multi-parent class with
  no own trait emits what it did before (the builder adds nothing when `c.uses` is empty); a decomposed `T<C>` now
  also carries its parents' collision clauses, which it lacked (only a decomposed multi-parent class has any, p21).
- The dispatch now decomposes a multi-parent class that is itself a parent (p21: `Trait "TA" not found`).
- Mutants: M1 (no trait sources in the clauses), M2 (no own traits in the `use` list), M3 (every source named
  `T<x>`), M4 (the old dispatch order), M5 (the decomposed trait without collision clauses): each reddened the new test.
- 6C round 1 probes, the release binary with the fix, PHP 8.6 and 8.5: a decomposed multi-parent parent with a promoted
  parent constructor, a field initializer, a static, its own constructor and a `parent(P).m()` call (q1, q2); a trait
  constructor through a decomposed parent (q3); a trait static reached through two parents (q4); a trait's computed
  static (q5): all agree on the three legs. The whole p-set on 8.5 fails only on the recorded open shapes (p6, p8,
  p16, p25, p26).
- Recorded, not fixed: p6 (DEC-611), p8 (MI-TRANSPILE-COMPOSITION, now a composition fatal), p16/p25/p26
  (TRAIT-STATIC-BY-TRAIT-NAME, DEC-612).

## Decisions Log
- [2026-12-07 05:51] ASSUMED (review): Compose a decomposed class's own traits inside its T<name> (nested), not in the concrete class and the multi-parent class (flattened) — because PHP gives a trait's own members precedence over the traits it uses, so a class overriding its trait's method needs no clause; probed on 8.6 and 8.5. Cost: a hooked trait reached through two parents is a PHP composition error (MI-TRANSPILE-COMPOSITION row 3, open). Alternatives: flatten every trait (needs an insteadof clause for every own override); flatten only hooked traits.
- [2026-12-07 05:51] ASSUMED (review): Fix in the same change the dispatch of a multi-parent class that is itself a parent (decompose it first) — because the probe p21 showed it had no I<A>/T<A> (every such program failed with Trait TA not found, so no working PHP output can regress), and the shared clause builder is what it needed. Alternative: record it as its own defect and leave it.
