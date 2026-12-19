# TRAIT-CTOR-VISIBILITY-DROPPED

> (P1 proposed; no DEC: an existing rule not enforced) **CLOSED 2026-12-19** as specified.
>
> Build spec, written and re-run on 2026-12-14 (package `checker`). The defect and its cause are proven by the
> runs below; the fix is a design that has not been compiled. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.


**Claim today.** A trait's constructor becomes the using class's constructor but its visibility does not travel:
`new C(4)` on a class whose constructor is a trait's `private constructor` checks clean and runs on the VM and the
tree-walker, and is a PHP fatal. The reverse also fails: a public trait constructor on a class whose parent's
constructor is private is refused, although the trait's constructor is the one that runs.

**Repro.** A: `TRAIT-CTOR-VISIBILITY-DROPPED.phg`
```
trait T { private constructor(public int b) {} }
class C { use T; }
function main(): void { C c = new C(4); Output.printLine("{c.b}"); }
```
check rc=0; VM `4` rc=0; `--no-jit` `4` rc=0; tree-walker `4` rc=0; PHP 8.6: `Fatal error: Uncaught Error: Call to
private C::__construct() from global scope`, rc=255.  [Verified: legs.sh, 2026-12-14]
B: `…/repro/TRAIT-CTOR-VISIBILITY-DROPPED-B.phg`
```
open class Base { private constructor(public int a) {} }
trait T { constructor(public int b) {} }
class C extends Base { use T; }
function main(): void { C c = new C(4); Output.printLine("{c.b}"); }
```
check rc=1 on every leg: `the constructor of `C` is private [E-CTOR-VISIBILITY]`, hint "construct it only inside
`Base`".  [Verified: legs.sh, 2026-12-14]

**Expected.** A: refused at check on every leg with `E-CTOR-VISIBILITY` ("the constructor of `C` is private", owner
`C`), the same refusal a class's own `private constructor` gets (`src/checker/tests/ctor_visibility.rs`,
`external_new_on_private_ctor_is_error`). B: checks clean and prints `4` on every leg (PHP accepts B; the shard's
public-parent twin already prints `4` on three legs). The rule is the one the merge already states for the
signature: "a `use`d trait's constructor becomes the class's ctor signature, replacing any inherited parent ctor
(trait wins, PHP P2)" (`src/checker/collect/inherit.rs`).

**Root cause.** `src/checker/collect/inherit.rs`, `fn inherit_class_members`, the block
"`if !child.has_ctor && tinfo.has_ctor {`": it copies `ctor`, `ctor_defaults`, `ctor_param_names`, `ctor_throws` and
sets `has_ctor`, and never writes `ctor_vis` or `ctor_owner`. The first inheritance pass ran before it
(`merge_inherited_pass(.., false)`) and, for B, already copied the parent's visibility
("`child.ctor_vis = parent_info.ctor_vis;`" under "`if child.ctor_owner == name && parent_info.ctor_vis != MemberVis::Public`").
So A keeps the default `Public` and B keeps `Base`'s `Private`. A trait's own `ctor_vis` is correct: a trait is
collected through `collect_class` on a synthetic `ClassDecl` (`fn collect_trait`), which sets
"`ctor_vis = MemberVis::of(modifiers);`".  [Verified: read all four places]

**Fix.**
1. In that block add `child.ctor_vis = tinfo.ctor_vis;` and `child.ctor_owner = cls.clone();` (a trait member is
   re-owned to the using class, exactly as the loop above does for `method_vis`:
   "`.or_insert((v.0, cls.clone()));`").
2. Nothing else: the second pass (`merge_inherited_pass(.., true)`) skips the parent-visibility copy for this class
   because the block set `has_ctor = true` and the copy sits inside "`if !child.has_ctor {`"; a subclass of `C`
   inherits `C`'s now-correct visibility and owner through the same copy.
Invariants: 1 (A stops before any leg runs; B runs the same constructor on all legs); 17 (checker only, so the LSP
shows the same diagnostic).

**Rejected alternative.** Emitting the trait constructor as `public` in PHP: it makes the legs agree by discarding
the modifier the user wrote, and `E-CTOR-VISIBILITY` already exists to enforce it.

**Test first.** `src/checker/tests/ctor_visibility.rs`: `trait_private_ctor_blocks_external_new` (program A,
`assert!(has(src, "E-CTOR-VISIBILITY"))`; today `errors_of` is empty) and
`trait_public_ctor_replaces_a_private_parent_ctor` (program B, no error; today it carries `E-CTOR-VISIBILITY`). Add
`trait_private_ctor_allows_a_static_factory` (`new C(4)` inside a static method of `C` checks clean) so the owner is
pinned to `C`, not to the trait.

**Sabotage check.** Delete the `child.ctor_vis = tinfo.ctor_vis;` line: the first test goes red.

**Surfaces in the same change.** example: a fault cannot be an example; add the refusal to `examples/errors/README.md`
and one accepted line (B) to `examples/guide/traits.phg`; FEATURES.md: n/a; KNOWN_ISSUES.md: n/a (no entry);
transpile: n/a; lift: n/a; LSP: n/a (same diagnostics); editors: n/a; `phg explain E-CTOR-VISIBILITY`: add "also a
constructor taken from a trait"; queue row to `docs/plans/DEFECTS-CLOSED.md`; CHANGELOG.

**Risk and size.** 1 file, 2 lines, 3 tests. Could break: a corpus program that constructs a class through a
non-public trait constructor from outside (none expected; `all_examples_match_between_backends` would show it as a
check failure).

**Done when.** `scripts/dk cargo nextest run -E 'test(trait_private_ctor) | test(trait_public_ctor)'` passes, N = 3;
legs.sh on A shows rc=1 with `E-CTOR-VISIBILITY` on all legs; legs.sh on B prints `4` on all legs.

## Programs (complete, as run)

`TRAIT-CTOR-VISIBILITY-DROPPED-B.phg`

````phorj
package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Output;

open class Base {
    private constructor(public int a) {}
}
trait T {
    constructor(public int b) {}
}
class C extends Base {
    use T;
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    C c = new C(4);
    Output.printLine("{c.b}");
}
````

`TRAIT-CTOR-VISIBILITY-DROPPED-publicparent.phg`

````phorj
package Main;

import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

open class Base {
    constructor(public int a) {}
}
trait T {
    constructor(public int b) {}
}
class C extends Base {
    use T;
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    C c = new C(4);
    Output.printLine("{c.b}");
}
````

`TRAIT-CTOR-VISIBILITY-DROPPED.phg`

````phorj
package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Output;

trait T {
    private constructor(public int b) {}
}
class C {
    use T;
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    C c = new C(4);
    Output.printLine("{c.b}");
}
````

## Output on 2026-12-14 (release binary, every leg)

`TRAIT-CTOR-VISIBILITY-DROPPED-B.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
type error at 18:11: the constructor of `C` is private
    C c = new C(4);
          ^
  [E-CTOR-VISIBILITY]
  hint: construct it only inside `Base` — e.g. a static factory method or a static field initializer
rc=1
=== run (VM, JIT)
type error at 18:11: the constructor of `C` is private
    C c = new C(4);
          ^
  [E-CTOR-VISIBILITY]
  hint: construct it only inside `Base` — e.g. a static factory method or a static field initializer
rc=1
=== run --no-jit
type error at 18:11: the constructor of `C` is private
    C c = new C(4);
          ^
  [E-CTOR-VISIBILITY]
  hint: construct it only inside `Base` — e.g. a static factory method or a static field initializer
rc=1
=== run --tree-walker
type error at 18:11: the constructor of `C` is private
    C c = new C(4);
          ^
  [E-CTOR-VISIBILITY]
  hint: construct it only inside `Base` — e.g. a static factory method or a static field initializer
rc=1
=== transpile
type error at 18:11: the constructor of `C` is private
    C c = new C(4);
          ^
  [E-CTOR-VISIBILITY]
  hint: construct it only inside `Base` — e.g. a static factory method or a static field initializer
rc=1
=== php 8.6 (transpiled)
(not run: transpile refused the program)
rc=-
````

`TRAIT-CTOR-VISIBILITY-DROPPED-publicparent.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
type warning at 13:1: class `C` runs trait `T`'s constructor; the parent constructor is not run
class C extends Base {
^
  [W-TRAIT-CTOR-PARENT-SKIPPED]
  hint: call the parent's initializer explicitly if it must run, or give the class its own ctor
OK (type-checks clean)
rc=0
=== run (VM, JIT)
type warning at 13:1: class `C` runs trait `T`'s constructor; the parent constructor is not run
class C extends Base {
^
  [W-TRAIT-CTOR-PARENT-SKIPPED]
  hint: call the parent's initializer explicitly if it must run, or give the class its own ctor
4
rc=0
=== run --no-jit
type warning at 13:1: class `C` runs trait `T`'s constructor; the parent constructor is not run
class C extends Base {
^
  [W-TRAIT-CTOR-PARENT-SKIPPED]
  hint: call the parent's initializer explicitly if it must run, or give the class its own ctor
4
rc=0
=== run --tree-walker
type warning at 13:1: class `C` runs trait `T`'s constructor; the parent constructor is not run
class C extends Base {
^
  [W-TRAIT-CTOR-PARENT-SKIPPED]
  hint: call the parent's initializer explicitly if it must run, or give the class its own ctor
4
rc=0
=== transpile
type warning at 13:1: class `C` runs trait `T`'s constructor; the parent constructor is not run
class C extends Base {
^
  [W-TRAIT-CTOR-PARENT-SKIPPED]
  hint: call the parent's initializer explicitly if it must run, or give the class its own ctor
rc=0
=== php 8.6 (transpiled)
4
rc=0
````

`TRAIT-CTOR-VISIBILITY-DROPPED.php85.txt`

````text
binary: phg 1.0.0-nightly.0   php: 8.5.13
=== transpile
rc=0
=== php (transpiled)

Fatal error: Uncaught Error: Call to private C::__construct() from global scope in /tmp/p85/o.php:10
Stack trace:
#0 /tmp/p85/o.php(13): main()
#1 {main}
  thrown in /tmp/p85/o.php on line 10
rc=255
````

`TRAIT-CTOR-VISIBILITY-DROPPED.txt`

````text
binary: phg 1.0.0-nightly.0 built 2026-12-13 13:46:01   php: 8.6.0
=== check
OK (type-checks clean)
rc=0
=== run (VM, JIT)
4
rc=0
=== run --no-jit
4
rc=0
=== run --tree-walker
4
rc=0
=== transpile
rc=0
=== php 8.6 (transpiled)

Fatal error: Uncaught Error: Call to private C::__construct() from global scope in /tmp/tmp.M4ZFJRgwoa/out.php:10
Stack trace:
#0 /tmp/tmp.M4ZFJRgwoa/out.php(13): main()
#1 {main}
  thrown in /tmp/tmp.M4ZFJRgwoa/out.php on line 10
rc=255
````
