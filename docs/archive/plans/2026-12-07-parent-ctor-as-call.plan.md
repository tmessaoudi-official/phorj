> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# PARENT-CTOR-AS-CALL — `parent.constructor(…)` runs the parent constructor as a call, not a splice

Defects (all found 2026-12-07 probing CTOR-PLAN-SHARED-SCOPE; one root): the front-end pass `inline_parent_ctors`
(`src/checker/inline_parent_ctor/`) splices ONE owner's constructor body into the child's constructor body.

| id | symptom (probe) | legs |
|---|---|---|
| PARENT-CTOR-INTO-MULTI-PARENT | `parent.constructor(4, "s")` into `C extends A, B` runs only `A`'s body (e2) | all three agree, wrong |
| PARENT-CTOR-RETURN-ESCAPES | a `return` in the parent body ends the child's constructor (g1: no `d-after`) | all three agree, wrong |
| PARENT-CTOR-SCOPE-LEAK | PHP has no block scope: the parent's parameter and locals overwrite the child's (g3 `d5`, g4 `d20` for `d4`, `d3`) | PHP only |
| PARENT-CTOR-PARENT-CALL | `parent.m()` in the forwarded body resolves against the CHILD's parent (g5: `in-a:a`, `new A` gives `in-a:p`) | all three agree, wrong |

Found with them, separate root (the checker): PARENT-CTOR-DEFAULT-ARGS, `parent.constructor(1)` into
`constructor(int x, int y = 4)` is refused (`expects 2 argument(s), found 1`) where `new A(1)` runs.

<!-- progress-block v1 -->
| # | Step | State | Evidence | Files |
|---|------|-------|----------|-------|
| 1 | Probes on the release binary (e2, g1, g3, g4, g5) | done | probe_dpt (scratchpad), 2026-12-07 | — |
| 2 | Red differential test, every symptom, with expected output | done | red for the stated reason: `a5 d ok` for `a5 bs d ok` (pcc_into_multi_parent) | tests/differential.rs |
| 3 | Lowering: one synthesized protected method per owner body, called in plan order | done | 15 shapes green on PHP 8.6 and 8.5 | src/checker/inline_parent_ctor/mod.rs src/checker/inline_parent_ctor/snap.rs src/checker/inline_parent_ctor/synth.rs |
| 4 | Reflection and every name listing skip the synthesized method | done | pcc_reflection_hides_the_lowering; the LSP reads the checker, before the lowering | src/native/mod.rs src/checker/mod.rs |
| 5 | Floor, goldens, mutants, records, gate, commit, push | done | mutants M1, M2, M4, M5, M6 each reddened the test; M3 equivalent | KNOWN_ISSUES.md docs/plans/SLICE-STATE.md CHANGELOG.md examples/guide/parent-constructor.phg examples/README.md playground/web/examples.js |
<!-- /progress-block -->

## Design (certified at 3C, advisor 2026-12-07)

- The pass keeps its place in `check_and_expand` (after `rename_overload_defs`, before `materialize_inferred_types`),
  so every backend sees the same AST: byte-identity by construction. Arguments are filled by `apply_default_fills`
  before it runs.
- A forwarding statement becomes a block: each argument evaluated once, in order, into a fresh temp
  (`__pc<span>_<i>`, typed by the parameter it feeds); every promotion of the target's plan from those temps; the
  initializers (`chain_inits`, DEC-585, unchanged); then one call per owner body of the target's plan, in plan order.
- The owners are the target's constructor plan (`plan_owners`, the same walk as `ast::ctor_plan`: own constructor,
  else a composed trait's, else every parent in `extends` order), not the first-parent chain (`find_owner`), which is
  what dropped `B` (PARENT-CTOR-INTO-MULTI-PARENT).
- Each owner body that has a statement becomes ONE synthesized method on its owner class,
  `protected function __phorj_ctorbody_<Owner>(<its params, unpromoted>)`, built once whatever the number of call
  sites, whose own `parent.constructor(…)` is lowered against the owner. A method call gives each body its own
  parameters, locals and `return` (PARENT-CTOR-RETURN-ESCAPES, PARENT-CTOR-SCOPE-LEAK), and `parent` resolves against
  the method's class, the owner (PARENT-CTOR-PARENT-CALL).
- `protected`, not `private`: PHP resolves a private method by the calling scope (`D`), which would fatal. In practice
  the transpiler emits every method without a visibility keyword (PHP's public; visibility is checker-enforced) and
  the native legs do not check it at run time, so no leg depends on the modifier today (mutant M3 is equivalent).
- Hidden from every name listing: `ClassTables` (reflection on all three legs) skips the `__phorj_ctorbody_` prefix;
  a decomposed class's interface `I<C>` declares public methods only (an interface method must be public).
- FORWARD-PRIVATE-INIT was NOT closed by the first commit: the initializers still ran in the child's scope. The 6C
  follow-up (step 6) moves the promotions and the initializers into owner methods too.
- The perf leg is OWED: no bench forwards a constructor; the call costs one method dispatch per owner body.

## Result

- `plan_owners` (`snap.rs`) replaces `find_owner`: the owners of the target's plan, the same walk as `ast::ctor_plan`.
- The forwarding block: temps `__phorj_pc<span start>_<i>` (unique within one constructor body, so two forwards in
  `if`/`else` never share one in PHP), promotions from the temps, initializers, one call per owner body with a
  statement. Owner methods are built after every constructor is rewritten, draining the owners their own bodies
  forward to; each lands once at the end of its owner's members.
- A decomposed owner (a parent of a multi-parent class) carries the method in `T<A>` and declares it in `I<A>` like
  every method; probes and the regression (`pcc_owner_is_a_decomposed_parent`) agree on the three legs.
- Mutants: M1 (owners from the first parent only), M2 (reflection lists the method), M4 (the method body not
  lowered), M5 (no promotion), M6 (one temp for every argument) each reddened the test; M3 (a private method) is
  equivalent for the reason above.
- The example `examples/guide/parent-constructor.phg` (and its playground copy) forwards into a two-parent parent.
- Step 6 (6C follow-up, the advisor's finding: PHP's `private` is per declaring class): the promotions and the
  forwarded initializers also run as calls, to `protected function __phorj_ctorpromote_<Owner>(<promoted params>)`
  and `__phorj_ctorinit_<Class>()`, built like the body methods (`Kind` Promote / Init / Body, one shared prefix
  `__phorj_ctor` that `ClassTables` skips; the checker's camelCase rule keeps any user method off it). A `private`
  promoted parameter, a `private` initializer (FORWARD-PRIVATE-INIT, CLOSED) and a private promoted parameter through a
  multi-parent parent agree on the three legs, PHP 8.6 and 8.5; a fault in a forwarded body fails alike on every leg.
  Mutants M1, M2, M4, M5, M6, M7 (no initializer calls) and M8 (promotions inline in the child's scope) each redden
  the tests; M8 reddens only the PHP leg (`php exited non-zero` for the private promoted case).
- Step 7 (NAMED-ANCESTOR-SKIPPED-INITS, P0, pre-existing since INIT-CHAIN, found reading `between` at the step-6
  6C): `between` walked the first-parent chain only, so a named-ancestor forward through a multi-parent class left
  the other branches' fields unset on every leg. It now returns every ancestor of the forwarding class that the
  target's own construction does not initialize (the target and all its ancestors), base-first in `extends` order,
  each once. Three shapes in the regression (`pcc_named_ancestor_through_a_second_parent_initializes_the_rest`,
  `pcc_named_first_parent_still_initializes_the_second_branch`,
  `pcc_named_ancestor_in_a_diamond_initializes_each_class_once`, the last with a printing initializer), red before
  the fix (`no field a on D`), green on PHP 8.6 and 8.5; mutants B1 (no subtraction of the target's set: the diamond
  base initialized twice) and B2 (first parent only) each redden it.
  Correction (step 8): step 7's set started from the forwarding class, so it took in that class's OTHER direct parents;
  `class C extends A, B` forwarding to `A` then to `B` re-ran `A`'s initializers after `A`'s body (`c.a` printed the
  initializer's `5` for the body's `1`, every leg). Its commit message's "a direct-parent forward still gives none" was
  false for a multi-parent class.
- Step 8 (6C of step 7): the set belongs to the constructor, not to one forward. `lower_ctor_body` scans the body once
  for every forward's target, then `skipped_inits(lexical, targets)` gives every ancestor that no target's
  construction initializes, base-first; each forward runs its target's chain, then that set. Exact for one forward, for
  each parent of a multi-parent class forwarded in turn, and for a parent no forward names (it is now initialized:
  `pcc_a_parent_no_forward_names_is_still_initialized`, which faulted before step 7). Two shapes stay wrong on every
  leg and are recorded, not decided: FORWARD-MULTI-TARGET (PENDING DEC-613).
  Correction (step 9): subtracting every forward's target assumed every forward runs. On exclusive branches it
  broke even a single chain (`if (f) { parent(A).constructor(); } else { parent(B).constructor(); }` in
  `D extends C extends B extends A`: `no field b on D`, every leg, where `34ea4558` printed `2`), and its record's
  "every version before step 8 faulted here too" was false (step 7 initialized `B` in the two-parent branch shape). `build_inline` and `Cx::call` moved to
  `forward.rs` (Invariant 13: `mod.rs` was past the soft cap). Mutants B1 (no subtraction), B2 (first parent only)
  and B3 (each forward subtracts only its own target) each redden the test; green on PHP 8.6 and 8.5.
- Step 9 (6C of step 8): a forward counts on another only when that one is a direct statement of the constructor
  body, so certain to run. `skipped_inits(lexical, forwards)` gives one set per forward, in source order: every
  ancestor of `lexical` minus what its own target initializes, minus what each OTHER direct forward's target
  initializes, minus what an earlier direct forward already ran. Exact for direct forwards whose targets share no
  class (two through one skipped class: once) and for one forward per branch (both parents' and both chain shapes). Left:
  forwards nested together (two in one branch: silent `5` for `1`), a conditional forward to a class an earlier one
  initialized (its initializer twice), loops, early `return`: FORWARD-MULTI-TARGET, narrowed, P1 proposed, PENDING
  DEC-613 (recommended: a check error when a constructor has several forwards and one is not direct). Three more
  shapes (`pcc_two_direct_forwards_initialize_a_skipped_class_once`,
  `pcc_forwards_on_exclusive_branches_each_initialize_the_other_parent`,
  `pcc_named_ancestors_on_exclusive_branches_of_one_chain`); mutants B2, B4 (every forward counted on), B5 (earlier
  runs not subtracted) and B6 (other direct forwards not subtracted) each redden the test; green on 8.6 and 8.5.
  A skipped class missing from the snapshot is now skipped by `snap.get`, not an index.
  Correction (6C review of step 9, backend-parity lens, FINDINGS 4): (1) each forward still runs its target's whole
  chain, so direct forwards whose targets overlap re-run an earlier target's initializers after its body
  (`parent(A).constructor(1); parent.constructor();` in `C extends B extends A`: `a=5`, every leg); "any number of
  direct forwards" was false. (2) A conditional forward BEFORE a direct one loses a write the same way (`a=5`); only
  the direct-then-conditional order is harmless. (3) The 08:02 entry's "base-first order holds" is false: the
  skipped set runs before the target's body, so before what the target's own forward initializes (`F extends D, X`,
  `parent(D).constructor()`: `X`'s initializer reads `A` too early, every leg faults), recorded under
  INIT-READ-BEFORE-SET. (4) `parent` inside a lambda checks clean and the legs disagree: PARENT-IN-LAMBDA, filed,
  predates the series. (1) and (2) widen FORWARD-MULTI-TARGET and DEC-613; a diamond base under a named forward is
  PENDING DEC-614. No lowering change (see the 2026-12-07 entry on not subtracting earlier runs from a target's chain).

## Decisions Log
- [2026-12-07 06:42] ASSUMED (review): Lowering shape: parent.constructor(…) becomes argument temps, promotions, initializers, then one call per owner body of the target's constructor plan to a synthesized protected __phorj_ctorbody_<Owner> method — because the objective test is that the forwarded body means what it means under new A(…): its own parameters, locals, return and parent, and the target's whole plan; a call is the only shape that gives all four on every leg (the splice fails three of them). Trade: the generated PHP carries one protected method per forwarded owner and one call per forward; reflection hides it. Alternatives: keep the splice and rename every local and parameter per owner (fixes the PHP scope leak only, not return or parent), an immediately-invoked closure per body in PHP only (fixes PHP, not the native legs' return and parent).
- [2026-12-07 07:45] ASSUMED (review): NAMED-ANCESTOR-SKIPPED-INITS: a named-ancestor forward initializes every ancestor of the forwarding class that the target's own construction does not (target and all its ancestors), base-first in extends order, each once — because DEC-575 rules that such a forward skips the passed classes' constructors, never their initializers, and INIT-CHAIN (DEC-585) that every class's initializers run; under multiple inheritance the only set that leaves no field unset and none initialized twice is this difference. Alternatives: the first-parent chain only (the defect), a checker rejection of named-ancestor forwards through a multi-parent class (removes a working shape).
- [2026-12-07 08:02] ASSUMED (review): Step 8 supersedes the 07:45 entry, whose basis (the only set leaving none initialized twice) was refuted by its 6C: the classes a forward initializes besides its target's chain are computed per CONSTRUCTOR — every ancestor of the forwarding class that no forward of that constructor names — and emitted after each forward's chain, so DEC-585's base-first order holds. Basis: the objective test (each field initialized, none re-initialized after its class's body) on every single-forward shape and on each parent forwarded in turn; the two shapes no static set gets right are recorded PENDING DEC-613, not decided. Alternatives: per-forward sets (re-run a parent's initializers after its body), initializing at the top of the constructor (breaks base-first order).
- [2026-12-07 08:22] ASSUMED (review): Step 9 supersedes the 08:02 entry, whose rule (subtract every forward's target) assumed every forward runs and broke forwards on exclusive branches (probe p7, every leg): a forward counts on another forward only when that one is a direct statement of the constructor body, and subtracts what an earlier direct forward already ran. Basis: the objective test (every field initialized, none after its class's body) on every probed shape with direct forwards or one forward per branch; forwards nested together stay wrong and are PENDING DEC-613, not decided. Alternatives: subtract every target (step 8), subtract none (step 7).
- [2026-12-07 08:37] ASSUMED (review): The 6C review of step 9 found direct forwards whose targets overlap re-run an earlier target's initializers after its body (a=5). Not fixed in the lowering: subtracting earlier runs from a later target's chain would make DEC-585's pinned double forward (initchain_keep_double_forward, twice) run once, reversing a ruling; recorded under DEC-613 (option (b) widened to overlapping targets) — because a ruled behaviour is the objective test and only the developer can change it. Alternatives: subtract earlier runs from every chain (reverses DEC-585), run-time once-tracking (DEC-613 option (a)).
- [2026-12-07 09:06] ASSUMED (review): PARENT-IN-LAMBDA fixed with no new language rule: parent.m() in a lambda runs on every leg against the lambda's own class (both native legs capture the receiver, the tree-walker also the lexical class), and parent.constructor(...) in a lambda is the existing E-PARENT-CTOR-OUTSIDE — because the checker already accepted the method shape and a lambda already captures this on every leg (the precedent), PHP runs it, and a lambda body is not the constructor body the statement-only forward rule names; advisor() agreed (6C of the FORWARDER-NEVER-RUNS commit). Alternatives: a new check error rejecting parent in any lambda (removes a shape the checker accepts and PHP runs).
- [2026-12-07 09:29] ASSUMED (review): MI-CROSS-PACKAGE-TRANSPILE fixed with no language change (the PHP leg now matches the native legs); its probes' two new defects graded as proposals only: XPKG-STATIC-NAME P1 (the PHP leg fails where the native legs run), XPKG-TYPE-PATTERN P2 (a refused valid program, by the PARENT-CTOR-DEFAULT-ARGS precedent). Session stopped at the developer's request before fixing them.
