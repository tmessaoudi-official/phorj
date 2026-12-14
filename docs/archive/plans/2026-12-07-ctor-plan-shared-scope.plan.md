> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# CTOR-PLAN-SHARED-SCOPE — every body of a synthesized multi-parent constructor shares one scope

Defect (found 2026-12-07 working MI-TRANSPILE-COMPOSITION's first row, `Redefinition of parameter $raw`; P0: the
default engine prints wrong output). A class with no own constructor and two or more parents runs a constructor
PLAN: each parent's constructor, in `extends` order (`ast::ctor_plan`). The tree-walker (the oracle) runs each entry
as its own call. The VM and PHP compile all entries into one function with one scope:

- **VM** (`compile_constructor`, `src/compiler/ctors.rs`): every entry's parameters are named locals in one frame and
  `resolve_local` searches from the end, so a body reads a LATER entry's same-named parameter, or an earlier body's
  local named like its own parameter.
- **PHP** (`emit_synth_construct`, `src/transpile/classes_synth.rs`): the parameter list repeats a name (compile
  fatal), an earlier body's local overwrites a later entry's parameter, and a `return` in an earlier body skips every
  later body.

<!-- progress-block v1 -->
| # | Step | State | Evidence | Files |
|---|------|-------|----------|-------|
| 1 | Probes on the release binary | done | probe_dpt d1-d5, e1-e12 (scratchpad), 2026-12-07 | — |
| 2 | Red differential test | done | red on PHP: `Redefinition of parameter $raw` (cps_diamond_promoted_param) | tests/differential.rs |
| 3 | VM: each entry's body sees only its own parameters and locals (and `this`) | done | the release binary's VM = tree-walker on every probe that runs (d1-d5, e2, e3, e7-e12, f3, f4, f6, f7) | src/compiler/ctors.rs |
| 4 | PHP: one private method per entry, called in plan order | done | 11 cases green on PHP 8.6 and 8.5 | src/transpile/synth_ctor.rs src/transpile/classes_synth.rs src/transpile/mod.rs |
| 5 | Floor, mutants, records, gate, commit, push | done | "fix: each parent constructor of a multi-parent class runs in its own scope (CTOR-PLAN-SHARED-SCOPE)"; mutants V1-V3, P1-P2 each reddened the test | KNOWN_ISSUES.md docs/plans/SLICE-STATE.md CHANGELOG.md src/transpile/tests_static_composition.rs |
<!-- /progress-block -->

## Probes (release binary with the DECOMPOSED-PARENT-TRAITS fix, PHP 8.6)

| case | shape | tree-walker (oracle) | VM | PHP |
|---|---|---|---|---|
| d1 | diamond, `R(public mutable int raw)`, `new C(4, 5)` | `5` | `5` | `Redefinition of parameter $raw` |
| d4 | `A(int x)` prints `a{x + 1}`, `B(string x)` prints `b{x}`, `new C(4, "s")` | `a5 bs` | `as1 bs` | same fatal |
| d5 | diamond, `R(int raw)` prints `r{raw}`, `new C(4, 5)` | `r4 r5` | `r5 r5` | same fatal |
| e7 | `A(decimal x)` prints `x + 1.5d`, `B(int x)` | `a3.75 b8` | `a8.5 b8` | same fatal |
| e8 | `A(string x)`, `B(int x)` prints `x + 1` | `as b5` | `a4 b5` | same fatal |
| e9 | `A()` declares a local `y`, `B(int y)` prints `y` | `a3 b8` | `a3 b3` | `a3 b3` |
| e10 | `A(int x)` stores a closure over `x`, `B(int x)` | `b9 8` | `b9 18` | same fatal |
| e11 | three parents, `x` in all three | `a1 b32 d4` | `a4 b42 …` | same fatal |
| e12 | `A`'s body returns early | `a-early b2` | `a-early b2` | `a-early` (B's body skipped) |
| e2 | `E extends C` inheriting C's plan | `a8 bt` | `at1 bt` | same fatal |
| e3 | d1 then `c.raw = 9`, a method on `R`, `with` | `9 9 11` | `9 9 11` | same fatal |

Rejected by the checker (not reachable): a parameter shadowing a top-level function (e1), two parents promoting the
same field name (e5).

Found and recorded separately: **PARENT-CTOR-INTO-MULTI-PARENT** (e2's `class D extends C { constructor() {
parent.constructor(4, "s"); } }`): both native legs run only `A`'s body (`a5`, no `bs`).

## Design

- VM: before compiling entry k's body, every local except entry k's own parameter slots and `this` is renamed to a
  non-identifier (`name#`), so neither another entry's parameter nor an earlier body's local resolves. Slots are
  addressed by index everywhere else (prologue, promotion, hooks), so nothing else changes.
- PHP: when the plan has two or more entries, each entry with a body becomes `private function
  __phorj_ctor_<Class>_<k>(<its params>): void { body }`, called from `__construct` after promotion and the
  initializers, in plan order; a `return` ends that method only, and its locals stay in it. `__construct`'s repeated
  parameter names get `__phorj_ctor<k>_<name>`, promotion assigns from them. A one-entry plan emits what it did.
- Test: d1, d4, d5, e7, e8, e9, e10, e11, e12, e2's `E`, e3, on all three legs with expected output.

## Result

- VM: a local of the shared frame other than entry k's parameters and `this` is renamed `name#` while entry k's body
  compiles (an earlier pass's rename of entry k's own parameters is undone first); every name is restored after the
  last body. The prologue, promotion and hooks address slots by index, so they are unchanged.
- PHP: `emit_synth_construct` moved to its own file, `src/transpile/synth_ctor.rs` (`classes_synth.rs` was 315 lines,
  over the soft cap; it is 262 now). A plan of two or more entries gives each entry with a body a `private function
  __phorj_ctor_<Class>_<k>`; a one-entry plan emits the inline body it did.
- Probes with the fix, the release binary, PHP 8.6 and 8.5, that RUN and agree on the three legs: d1-d5, e2, e3,
  e7-e12, f3 (named arguments: the call site passes them positionally), f4 (a nested multi-parent class
  `E extends C, D` with `C extends A, B`), f6 (initializers between promotion and bodies), f7 (default parameters),
  h3 (a fault in the second body: pinned with `agree_err_php`). Rejected before any leg runs, so they prove nothing
  about the fix: e1, e4, e5, e6, f2 (checker), f5 (parser). f1 (`parent.m()` in an inherited constructor body under
  MI) is refused at transpile as before, loud: R9-BC-6.
- MI-TRANSPILE-COMPOSITION's first row as written there (the diamond WITH a hook on `R`, h5) gets past the
  constructor now and stops at PHP's hooked-property composition fatal, the third row's cause (`TA and TB define the
  same hooked property ($view)`); the unhooked diamond (d1) is fixed. h1/h2 (a hook on the promoted name itself) hit
  the same composition fatal.
- Found probing: PARENT-CTOR-INTO-MULTI-PARENT (e2's `D`), PARENT-CTOR-RETURN-ESCAPES (g1: a `return` in a forwarded
  parent body ends the child's constructor, all three legs), MI-CROSS-PACKAGE-TRANSPILE (a multi-package program emits
  every class through `emit_class`, so PHP drops every parent after the first, silently); each recorded.
- Mutants: V1 (the VM hides nothing), V2 (the VM hides only parameters), V3 (the VM never unhides an entry's own
  parameters), P1 (PHP bodies inline), P2 (PHP without the rename): each reddened the new test.

## Decisions Log
- [2026-12-07 06:03] ASSUMED (review): PHP shape: one private __phorj_ctor_<Class>_<k> method per plan entry with a body, only when the plan has two or more entries — because it gives each body its own parameters, locals and return as the oracle's separate calls do; a __phorj_* helper is an accepted tool (Invariant 16), as the __phorj_init_<C> methods of DEC-575 already are. Alternatives: an immediately-invoked closure per entry (same scoping, no new method name, but $this binding and by-reference captures to manage); renaming every local per entry (keeps one method, does not fix the early return).
