# DIAMOND-INIT-LOSES-WRITE

> (CLOSED 2026-12-19, built as DEC-674 RULED (a); `docs/plans/DEFECTS-CLOSED.md`. Two deviations: the guard field
> is `protected`, not `private`, and the PHP leg sets the guards in `__phorj_inits()`, not through `field_initializers`.)
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** A class reached through two arms of a diamond runs its field initializers once per arm. When both
arms forward to the shared base's constructor, the second arm's forward re-runs the initializers and resets what the
first arm wrote.

**Repro.** `DIAMOND-INIT-LOSES-WRITE.phg`
```
open class Base { mutable int count = 0; constructor() {} }
open class L extends Base { constructor() { parent.constructor(); this.count = this.count + 1; } }
open class R extends Base { constructor() { parent.constructor(); this.count = this.count + 10; } }
class D extends L, R { }
function main(): void { D d = new D(); Output.printLine("count={d.count}"); }
```
check rc=0; VM, `--no-jit`, tree-walker, PHP 8.6: `count=10`, rc=0.  [Verified: legs.sh, 2026-12-14]
The no-forward twin (no `parent.constructor()`, no `Base` constructor) prints `count=11` (deep-review `diamond.phg`)
[Unverified today: taken from shard G1-580-642, not re-run], and the pinned test case
`open class Base { int b = k("base", 1); } … class D extends L, R {}` prints `base` twice
(`tests/differential.rs`, `init_chain_keeps_the_forwarding_and_diamond_shapes`: expected "`base\nbase\n1\n`").
[Verified: read the test]

**Expected.** `count=11`; the pinned case prints `base` once. Register row DEC-674: "(a) every class's field
initializers run at most once per construction, on first reach" — "**RULED (a)** — developer, 2026-12-10
(`AskUserQuestion`): supersedes DEC-586's 'once per arm'; DEC-613 and DEC-614 follow the same rule." Constructor
BODIES are not part of the ruling: `Base`'s body still runs once per forward.
Register inconsistency to fix in the same change: the rows DEC-613 and DEC-614 still read "**PENDING (Invariant 15)**"
although DEC-674 says they follow its rule; see `RULINGS.md`, "Residue: DEC-613 / DEC-614 status".

**Root cause.** Two places, both deliberate under DEC-586.
(1) The static prelude: `src/ast/field_inits.rs`, `fn init_chain_classes`, inner `fn walk`:
"`walk(program, p, parents_run, &mut seen.clone(), out);`". `seen` is cloned per parent, so a base shared by two
arms is pushed once per arm (its doc: "a diamond-shared base once per arm").
(2) The forward: `src/checker/inline_parent_ctor/forward.rs`, `fn build_inline`, step "(3) initialize the forwarded
ancestors (DEC-585)": "`out.extend([cx.call(Kind::Init, k, Vec::new(), span)]);`" for every class of the target's
`init_chain`, unconditionally, at every `parent.constructor(…)`. In the repro `L`'s lowered body and `R`'s lowered
body each call `this.__phorj_ctorinit_Base()`, so `count = 0` runs after `L` added 1.  [Verified: read both; the
output above]

**Fix.** The prelude half is static; the forward half needs a per-instance record, as DEC-613's option (a) already
described ("tracked at run time on every leg … a per-instance record only on constructors that forward, which PHP
needs as a hidden property and reflection must skip").
1. `fn init_chain_classes`: share ONE `seen` across the whole walk (pass `seen` itself, not `seen.clone()`), keeping
   first-reach order. Cycle safety is unchanged. Update the module and function docs (they state DEC-586).
   `src/transpile/init_chain.rs` reads the same list (its header cites DEC-586): no code change expected, update the
   header.
2. A class NEEDS A GUARD when some class of the program can reach its initializers twice in one construction: it has
   field initializers and it is in the `init_chain` (or the skipped set) of a forward. Compute the set once in
   `fn inline_parent_ctors` (`src/checker/inline_parent_ctor/mod.rs`) from the snapshot (`snap[..].field_inits`,
   `init_chain`, `cx.skipped`). Classes outside the set are untouched: no field, no cost.
3. For each guarded class `G`, the lowering adds a hidden instance field to `G`'s declaration:
   `mutable bool __phorj_ctorinited_<G>` (the `CTOR_LOWERING_PREFIX` family, same `safe` name mangling as
   `fn ctor_method` in `synth.rs`), with NO initializer of its own.
4. Setting it: every construction's prelude must give every guarded class in the constructed class's lineage a
   value before any body runs. `src/ast/field_inits.rs`, `fn field_initializers`: prepend, for each guarded class
   `G` in the lineage of `class`, the pair `(__phorj_ctorinited_<G>, <bool literal>)`: `true` when `G` is in
   `init_chain_classes(program, class)` (the prelude itself initializes `G`), `false` otherwise (a forward will).
   The three backends and the PHP prelude already run this list, so no backend changes.
5. `Kind::Init` method body for a guarded class (`fn inline_parent_ctors`, "`Kind::Init => {`"): wrap the
   assignments: `if (!this.__phorj_ctorinited_<G>) { this.__phorj_ctorinited_<G> = true; <assignments> }`.
   Unguarded classes keep today's body.
6. Hide the field everywhere fields are enumerated, by the prefix: reflection (`src/native/mod.rs`,
   "`if f.name.starts_with(crate::checker::CTOR_LOWERING_PREFIX) => {}`" does it for the methods: add the field
   case), `Debug.dump`, JSON encoding of an instance, structural `==`, `with { }` copy, the PHP leg (declare it
   `private bool`, skip it in every `__phorj_` helper that walks object properties), and struct patterns (the
   checker never sees it: the lowering runs after the check). [Inferred: the list of enumeration sites was not
   traced. Confirm first by: `grep -rn "fields" src/native src/value src/transpile/runtime_php*.rs` for per-field
   loops, and a test that dumps, JSON-encodes, compares and copies a guarded instance on all legs.]
7. `tests/differential.rs`: `init_chain_keeps_the_forwarding_and_diamond_shapes` expects `base\n1\n` for the diamond
   case (was `base\nbase\n1\n`); the DEC-585 double-forward pin, if one exists there, becomes once (DEC-613 (a):
   "it also changes DEC-585's pinned double forward to once").
Invariants: 1 (steps 4 and 5 are AST-level and shared by all legs "by construction", the lowering's own argument);
3 (no new `Op`, `Value` or variant); 13 (`mod.rs` of the lowering is at 299 lines: put the guard-set computation in
a new file `guard.rs` in `src/checker/inline_parent_ctor/`); 14 (PHP gets the same guard, no downgrade).

**Rejected alternative.** A static-only fix (dedupe in each forward's emitted list): the second arm's forward is in
another class's constructor body, which also serves `new R()`, so what it must skip is only known at run time
(DEC-613 lists four shapes with forwards under `if`). A hidden interpreter/VM "initialized set": a new `Value` or
frame state on two legs and a third mechanism on PHP.

**Test first.** `tests/differential.rs`, new case list `init_chain_runs_each_class_once` run through
`run_init_chain_cases`: the repro (`count=11`); DEC-613's shapes (1) to (4) with their corrected outputs; DEC-614's
`new C()` printing `init z` once; then `a_guarded_instance_hides_its_record` (step 6). Today the repro prints
`count=10`.

**Sabotage check.** Emit the `Kind::Init` body without the `if`: the repro prints `count=10` again.

**Surfaces in the same change.** example: `examples/guide/` has no diamond-init example; add the repro as
`diamond-init.phg` + README row; FEATURES.md: the multiple-inheritance row ("each class's initializers run once per
construction"); KNOWN_ISSUES.md: n/a (no entry for this id; "DIAMOND-EXPONENTIAL" is a different row); transpile:
steps 4 to 6; lift: n/a; LSP, editors: n/a; `phg explain`: n/a; register: DEC-586 marked superseded (already said by
DEC-674), DEC-613/614 status; queue row to `docs/plans/DEFECTS-CLOSED.md`; CHANGELOG (behaviour change: `base` once).

**Risk and size.** 5 to 8 files, about 150 lines plus tests. The risk is step 6: one missed enumeration site shows
the hidden field to a user (dump, JSON, equality). Could break: `pcc_named_ancestor_in_a_diamond_initializes_each_class_once`,
`s6b_diamond_shared_base_is_byte_identical`, `s6c_diamond_shared_field_is_not_a_conflict`,
`src/checker/tests/init_read_order.rs` (`keep_diamond_initializers`), the `E-INIT-READ-BEFORE-SET` analysis (it reads
the same chains through `mark_ctor_forwards`; the deduped chain changes what it considers set).

**Done when.** legs.sh on the repro prints `count=11` on all legs; the new and the amended tests pass; a dump / JSON
/ `==` of a guarded instance shows no `__phorj_` name on any leg; the full gate is green.

## Programs (complete, as run)

`DIAMOND-INIT-LOSES-WRITE-noforward.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

open class Base { mutable int count = 0; }
open class L extends Base { constructor() { this.count = this.count + 1; } }
open class R extends Base { constructor() { this.count = this.count + 10; } }
class D extends L, R { }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    D d = new D();
    Output.printLine("count={d.count}");
}
````

`DIAMOND-INIT-LOSES-WRITE.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

open class Base { mutable int count = 0; constructor() {} }
open class L extends Base { constructor() { parent.constructor(); this.count = this.count + 1; } }
open class R extends Base { constructor() { parent.constructor(); this.count = this.count + 10; } }
class D extends L, R { }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    D d = new D();
    Output.printLine("count={d.count}");
}
````

## Output on 2026-12-14 (release binary, every leg)

`DIAMOND-INIT-LOSES-WRITE-noforward.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
count=11
rc=0
=== run --no-jit
count=11
rc=0
=== run --tree-walker
count=11
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
count=11
rc=0
````

`DIAMOND-INIT-LOSES-WRITE.php85.txt`

````text
binary: phg 1.0.0-nightly.0   php: 8.5.13
=== transpile
rc=0
=== php (transpiled)
count=10
rc=0
````

`DIAMOND-INIT-LOSES-WRITE.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
count=10
rc=0
=== run --no-jit
count=10
rc=0
=== run --tree-walker
count=10
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)
count=10
rc=0
````
