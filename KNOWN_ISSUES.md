# Known Issues & Limitations

> Commit hashes cited below from the 2026-10-25..29 cloud branch (`216af26c` = `909a5045`, `3b61324c` = `098d72d9` on `master`, and any other) resolve through `docs/research/2026-10-29-ccr-resign-map.md`.

## NONUTF8-PROCESS-INPUT — the native and PHP legs disagree on a non-UTF-8 argument or environment variable (found 2026-11-20)

The native legs (`run`, `--no-jit`, `--tree-walker`, a built binary) refuse a non-UTF-8 command-line argument before the
program starts (R9-G-1: one stderr line, exit 1) and leave a non-UTF-8 environment variable out of `Environment.all()`,
where `Environment.get` answers `null` (R9-G-2). The transpiled PHP passes such input through as raw bytes: `$argv`
carries the argument and `getenv()` keeps the variable (measured with `scripts/dk php -n`, 2026-11-20). `Process` and
`Environment` programs are quarantined from the differential (impure), so no gate sees the split. Which behaviour every
leg should have (keep it out, read it lossily, or a bytes API) is DEC-590, PENDING (Invariant 15).

## DEV-PRERELEASE-FROM-BRANCH — a pushed branch can move the `dev` tag and its prerelease (found 2026-11-07)

Found by the DEC-577 6C panel (security lens). `release.yml` publish-dev and `stub-registry.yml` primary-and-publish
run in the GitHub environment `release` (deployments from branch `master` and tags `v*` only), which refuses those
jobs when the workflow file runs UNMODIFIED from another ref. It does not stop a branch that edits its own copy: a
pushed branch runs the workflow file as that branch has it, so it can drop `environment:` and the `if:`. Nothing else
then gates the job: the environment holds no secret (`gh api …/environments/release/secrets` → 0, repository secrets → 0),
the only credential is the `GITHUB_TOKEN`, and a same-repo branch workflow may request `contents: write` even though the
repository default is read (the `dev` prerelease itself is written that way). With it, a branch can force-move
`refs/tags/dev` (outside the `v*` tag ruleset on purpose: publish-dev moves it) and recreate the `dev` prerelease with
other binaries. The `v*` tags are protected by their ruleset (only a repository admin can create, move or delete them).
`master`: the `master-signed` ruleset first required only signatures, no deletion and no force-push, which a commit the
API creates for the Actions token would likely satisfy (GitHub signs those, [Inferred: not tested, it would write
master]); since 2026-11-07 (6C round 2, the developer's ruling) it also restricts updates, with a Repository-admin bypass
only [Verified: `gh api …/rulesets/26086018` → rules required_signatures, deletion, non_fast_forward, update; bypass
RepositoryRole 5]. Release ASSETS are not covered by either ruleset (immutable releases are off): the same token could
replace the files of a future `v*` release. Out of the cloud-ready scope (ruled 2026-11-07); recorded so it is not lost.

Pre-existing: any branch anyone with push access pushed could do this before DEC-577; the cloud branch patterns only add
a session that pushes branches. Who can push a workflow change is the real boundary (GitHub refuses a push touching
`.github/workflows/**` from a credential without the `workflows` permission) — whether the claude.ai cloud credential
has it is [Unverified]. **ACCEPTED as documented by the developer, 2026-11-07** (`AskUserQuestion`, 6C round 1): `dev` is a
throwaway channel; the `v*` tags and (since round 2) `master` updates are ruleset-restricted to a repository admin.

## FIXED — SET-HOOK-DURING-CONSTRUCTION — PHP runs a subclass's set hook during construction and `with`; the native legs did not (found 2026-10-26, fixed 2026-12-07)

Found by row 4b's CI run (the PHP leg of `tests/differential.rs`). This predates the row: the transpiler output is
unchanged by it, and the interpreter and the VM agree. Two shapes split the interpreter from PHP:

| program | interpreter = VM | PHP 8.5 / 8.6-dev |
|---|---|---|
| `open class Animal { constructor(public mutable string name) {} }` with `class Dog extends Animal { string name { get => "hooked"; set(string v) { Output.printLine("set:{v}"); } } }`, then `new Dog("d")` | prints nothing at construction | `set:d`: the parent constructor's promoted assignment goes through the child's set hook |
| the same `Dog`, then `d with { name = "Fido" }` | writes the slot; the setter does not run | `clone($d, ['name' => 'Fido'])` runs the set hook |

A get-only hook is not affected (no setter to run). Which behaviour phorj wants is a language question, recorded
PENDING as DEC-571 (Invariant 15); **RULED (a) by the developer, 2026-10-26: the setter runs, as in PHP** — queued as plan
row 4f. `vm_hook_write_through_a_supertype_runs_the_setter` pins today's PHP output so
that either side changing reopens it.

**Fixed 2026-12-07** (plan `docs/plans/2026-12-07-set-hook-during-construction.plan.md`, regression
`a_subclass_set_hook_runs_at_construction_and_with_on_every_leg`; the pin above now expects `set:d` / `set:w` on every
leg): construction writes each promoted parameter through the runtime class's set hook after every promotion and before
the body of the constructor that promotes it (at the call, through an explicit `parent.constructor(…)`), and each field
initializer likewise; `with` evaluates every override first, then writes each in
source order through the set hook (the tree-walker's `construct`/`run_field_inits`/`with`, the VM's constructor and
`compile_clone_with`). The VM decides the constructor's calls, and a `with` on a class nothing extends, from that
class's own hooks, so such a class with no hook compiles to the same instructions as before; a `with` on a class that is
extended writes a field through `SetFieldOrHook` when any class in the program hooks its name. A hook body that reads its own property, which construction now reaches, is the
separate defect HOOK-SELF-ACCESS below.

## HOOKED-WITH-STR-JIT — a string `with` override leaves the unboxed JIT when any class hooks the name (perf, found 2026-12-07)

A cost of the DEC-571 fix, no output difference. A `with` on a class that is extended writes its overrides through
`SetFieldOrHook` when ANY class in the program set-hooks one of the overridden names (the receiver's runtime class may
be one). That sequence reads each override back from a stash slot as a borrowed word, and the unboxed tier declines a
borrowed string stored into an owned string field (`unboxed: SetField value kind Str(Borrowed) into Str(Owned) field`),
so such a function falls back to the VM. [Verified 2026-12-07: `cloneHookedStr` in
`src/jit/tests/runtime_class_ops.rs` declines with that reason; the same function with the hooking class removed
compiles unboxed.] Int overrides still compile unboxed and agree with the VM; an exact receiver class (nothing extends
it) decides from its own hooks and keeps the static build. Fix (not done): the unboxed tier clones a borrowed string
word on that store, or the compiler keeps the static build when no class that the receiver's static class covers
hooks the name. Not measured with `phg benchmark` (Invariant 11): OWED.

## HOOK-SELF-ACCESS — a hook that reads or writes its own property recurses on the native legs; PHP uses the stored value (found 2026-12-07)

Found building SET-HOOK-DURING-CONSTRUCTION; it predates that fix. Inside a property's own hook, PHP's `$this->name`
is the property's stored value; on both native legs it calls the hook again, until the depth limit:

| program | tree-walker = VM | PHP 8.6 |
|---|---|---|
| `class Dog { string name { get => "<" + this.name + ">"; set(string v) { this.name = v + "!"; } } }`, then `d.name = "x"` and print `d.name` | exit 1, `runtime error: stack overflow` | `<x!>` |
| `open class Animal { constructor(public mutable string name) {} }` and `class Dog extends Animal` with that hook, then `new Dog("rex")` | exit 1, `stack overflow` (reached at construction since the fix above; before it, only by a later write) | constructs |

[Verified: `target/release/phg` run / `--tree-walker` / transpiled under `php8.6 -n`, 2026-12-07.] The checker accepts
both programs. Whether a hook reads its own backing store, as in PHP, or the self-access is rejected at check time is a
language question, PENDING as DEC-608 (Invariant 15). Grade P1 (proposed): the legs disagree on a checked program; the
native legs fail cleanly, with no crash. The same overflow's differing frame names between the two native legs are
TRACE-FRAME-NAMES item (2); under DEC-608 (a) that item disappears with it.

## FIXED — HOOK-INHERITANCE — a subclass does not inherit its parent's property hook on the native legs; PHP does (found 2026-10-26, fixed 2026-11-17)

Found by row 4b's close panel (correctness and safety lenses). It predates the row. The oracle looks a hook up on the
runtime class's own members and its `use`d traits only (`Interpreter::hook_get` / `hook_set`), never on a parent, and
the VM's `methods` table aliases inherited methods but not the synthetic `<name>$get` / `<name>$set`:

| program | interpreter = VM | PHP |
|---|---|---|
| `open class Animal { constructor(public mutable string name) {} }`, `open class Dog extends Animal { string name { get => "hooked"; } }`, `class Puppy extends Dog {}`; `Puppy p = new Puppy("p"); p.name` | `p` (the stored field) | inherits the hook, presumably `hooked` [Unverified: no PHP 8.5 in the cloud box] |
| `open class Dog { string label { get => "L"; } }`, `class Puppy extends Dog {}`; `Dog d = new Puppy(); d.label` | ``runtime error: no field `label` on `Puppy` `` | inherits the hook |
| `open class Dog { constructor(public mutable int raw) {} int label { get => this.raw; set(int v) { this.raw = v * 10; } } }`, `class Puppy extends Dog {}`; `Dog d = new Puppy(1); d.label = 5;` | the write is **silently dropped** (`raw` stays `1`): no slot, no setter | inherits the setter, presumably `raw = 50` |

Until row 4b's close the VM also disagreed with the oracle on both (``no method `name$get` on `Puppy` ``); it now
agreed (the test that pinned it, `vm_hook_on_an_extended_class_is_decided_by_the_runtime_class`, became
`hooks_are_inherited_like_methods` with the fix; the write row was found by round 2 of the close panel). The silent write drop on a program that checks
clean is the strongest case for DEC-572's recommended option. Whether hooks are inherited is a language question,
recorded PENDING as DEC-572 (Invariant 15). **RULED (a) by the developer, 2026-10-26: hooks are inherited, as in PHP**
— queued as plan row 4e.

**Fixed 2026-11-17** (plan `docs/plans/2026-11-17-hook-inheritance.plan.md`). A hook is inherited like a method, per
accessor: `ast::class_hook_origins` (`src/ast/member_origins.rs`) resolves each `(class, <name>$get|$set)` with the
method resolver's own machinery (override, multi-parent, diamond), the oracle's `hook_get` / `hook_set` fall back to it,
and the compiler aliases the accessor to the declaring class's compiled hook exactly as it aliases an inherited method.
All three rows above now match PHP (`hooked`, `L`, `50`), and so do a child that redeclares only `get` (it keeps the
parent's `set`: the native legs used to drop that write too), a three-level chain, a hook from a trait the parent uses,
an unrelated second parent, compound assignment and a hot loop (`tests/differential.rs::hooks_are_inherited_like_methods`). Not
covered, and unchanged: a subclass that STORES a field named like its parent's hook keeps reading its field natively
while PHP runs the inherited hook; whether the field or the hook wins is PENDING as DEC-582 (Invariant 15), pinned on
the native legs in the same test. The checker still types a child that redeclares ONE accessor as replacing the whole
property (`p.label = 3` on such a child is rejected as read-only; PHP accepts it): PENDING as DEC-583. A hooked property
inherited from two parents (hook + hook, or hook + stored field) type-checks, and until it is ruled the hook is NOT
inherited, so both native legs keep their pre-fix behaviour: hook + hook faults ``no field `label` on `C` ``, hook + field
reads the field (`4 4 4`, whichever parent comes first; verified on both orders), while PHP fatals ("Conflict resolution
between hooked properties is currently not supported"). One declaration reached twice (a diamond, or a trait both parents
`use`) is not a clash and is inherited. Whether to reject the shape is PENDING as DEC-584,
pinned natively in `hook_from_two_parents_is_pending_dec_584`. Construction-time and `with` setter runs are SET-HOOK-DURING-CONSTRUCTION (row 4f, FIXED 2026-12-07).

## BARE-NAME-SUBCLASS — FIXED 2026-12-07: a bare name that matches a field only a SUBCLASS stores splits the legs (found 2026-10-26)

**FIXED 2026-12-07 (DEC-573 (a), audit plan row 4g; regression
`a_bare_name_matching_only_a_subclass_field_is_the_function_on_every_leg`).** No leg resolves a bare name to a field any
more: the tree-walker, the VM compiler (its operand typer included) and the transpiler each lost their bare-field path,
so `k` is the function on every leg. The fix also covers a shape none of the three agreed on: a parent constructor body
that a subclass inherits or forwards to (`open class C { constructor(public int n) { … apply(k) … } }` under `class D
extends C { int k = 9; }`) printed `5` on PHP only when the subclass forwarded explicitly; the VM stopped with `cannot
call int as a function` and the tree-walker faulted. `E-BARE-FIELD` stays for the current class's own fields (DEC-573
(a): a lint, since phorj has no bare field access); for a trait's users' fields it is unchanged and PENDING DEC-609. The text below is the record as found.

Found by row 4b's close panel (all three lenses). It predates the row and is the sibling TRAIT-BARE-NAME leaves out:

```
function k(): int { return 5; }
function apply(() => int f): int { return f(); }
open class C { function m(): int { return apply(k); } }
class D extends C { int k = 9; }   // main: C c = new D(); c.m()
```

`phg check` is clean; the VM and PHP print `5` (the function); the tree-walker reads `D`'s field and faults with
`` `f` is not a function, variant, or class ``. The same holds when `m` sits in a trait that `open class C` uses. The
checker's `is_cur_field` looks at the current class and the trait's direct users, never at their subclasses. Which side
is right is a language question, recorded PENDING as DEC-573 (Invariant 15); **RULED (a) by the developer, 2026-10-26: a bare name
is never a field, so `k` is the function on every leg** — queued as plan row 4g. Workaround until then: rename the
function or the field.

## FIXED — PARENT-IN-LAMBDA — `parent` inside a lambda checks clean and the legs disagree (found 2026-12-07, fixed 2026-12-07)

Found by the 6C review of NAMED-ANCESTOR-SKIPPED-INITS step 9; it predates that series (the first inliner had no
lambda handling either). The checker never resets `in_constructor` (or the method context) for a lambda body, so
`parent` there passes `phg check`, and the backends disagree [Verified: release `phg` with step 9, PHP 8.6]:
- in a constructor, `open class A { int a = mark("a"); constructor(int x) { … } }` and `class B extends A {
  int b = mark("b"); constructor() { var f = function(): void { parent.constructor(1); }; f(); … } }`: the VM
  stops at compile time (`` `parent` used outside a method ``, no output); the tree-walker prints `init a`, `init b`,
  then faults `` `parent` has no receiver ``; PHP prints the same two lines, then `Call to undefined method
  A::constructor()`. The forward lowering (`src/checker/inline_parent_ctor/`) does not descend into expressions, so
  this `parent.constructor(…)` reaches the backends;
- in a method, `class B extends A { public function run(): int { var f = function(): int { return parent.m(); };
  return f(); } }` with `A.m()` returning `7`: the VM stops at compile time, the tree-walker faults `` `parent` has
  no receiver ``, PHP prints `7` (a PHP closure binds `$this` and `parent::`).
Fixed with no new rule. The method case is a program the checker already accepted, and a lambda already captures
`this` on every leg, so it now runs on every leg: a `parent` call counts as using `this` (`ast::lambda_uses_this`),
so both native legs capture the receiver, and a tree-walker closure also captures its lexical class and restores it
while it runs, as the VM's sub-compiler bakes it in, so `parent` resolves against the lambda's own class wherever
the lambda is called (before, the tree-walker used whichever class was running at the call). The constructor case
is the existing rule: a lambda body is not the constructor's body, so the checker now resets `in_constructor`
there and the forward is `E-PARENT-CTOR-OUTSIDE`. Test `parent_inside_a_lambda_runs_the_lexical_classs_parent_on_every_leg`
(called in its method, from `main`, from another class's method, nested) and the checker test
`parent_constructor_inside_a_lambda_in_a_constructor_errors`.

## FORWARD-MULTI-TARGET — several forwards in one constructor: overlapping targets, or not all of them certain to run (found 2026-12-07)

Found at the 6C gates of NAMED-ANCESTOR-SKIPPED-INITS (plan `docs/plans/2026-12-07-parent-ctor-as-call.plan.md`, steps
8 and 9). A forward runs its target's chain, then the ancestors it skips: every ancestor of the forwarding class except
what its target initializes, what any OTHER forward that is a direct statement of the constructor body (so certain to
run) initializes, and what an earlier direct forward already ran. The lowering is static, so a forward nested in `if`,
a loop or `try` is never counted on. That is exact for direct forwards whose targets share no class and for one
forward per branch. Each forward still runs its target's whole chain, as DEC-585 pins for a second forward to the same
target (`initchain_keep_double_forward`), so a later forward re-runs whatever an earlier one already initialized.
Left, on every leg alike [Verified: release `phg` with step 9, PHP 8.6, probes r1 and r3, and p4, p5, p8, p10 of the
step-9 review]:
- two direct forwards whose targets overlap: `open class B extends A { int b = mark("b"); constructor() { … } }` and `class C extends B { constructor() { parent(A).constructor(1); parent.constructor(); } }` with `A { mutable int a = 5; constructor(int x) { this.a = x; } }`, then `new C()`: `a=5` where `A`'s body wrote `1` (`B`'s
  chain is `A, B`, so the second forward re-runs `A`'s initializer after `A`'s body; silent wrong output). The same
  through a skipped class (`D extends C extends B extends A`, `parent(A)…; parent(B)…;`), and in a diamond
  (`E extends D, X`, both arms reaching `A`, `parent(B)…; parent(X)…;`): `A`'s constructor runs once and its
  initializer twice, the second time after `A`'s body;
- two forwards inside one branch: `class C extends A, B { constructor(bool f) { if (f) { parent(A).constructor(1); parent(B).constructor(2); } else { … } } }` with `A { mutable int a = 5; constructor(int x) { this.a = x; } }`, then `new C(true)` and `c.a`: `5` where the body wrote `1`. Neither
  forward is direct, so each counts the other's target as skipped and re-runs `A`'s initializer after `A`'s body
  (silent wrong output);
- a conditional forward to a class an earlier forward already initialized: `class C extends A, B { constructor(bool f) { parent(A).constructor(1); if (f) { parent(B).constructor(2); } } }` with `B { int b = mark("b"); … }`, then `new C(true)`: `init b`
  twice, before `B`'s body, so no write is lost in that order; in the reverse order, `class C extends A, B { constructor(bool f) { if (f) { parent(A).constructor(1); } parent(B).constructor(2); } }`, `new C(true)` prints
  `a=5`: the direct forward re-runs `A`'s initializer after `A`'s body (silent wrong output);
- a forward in a loop, or an early `return` between forwards (not probed).
Steps 7 and 8 got other shapes wrong on the way, all fixed in step 9: two direct forwards through one skipped class
initialized it twice (step 8), and forwards to different parents, or to two named ancestors of one chain, on exclusive
branches left the other's fields unset (step 8; `34ea4558` got the single-chain shape right).

What a constructor with several forwards means is a language question: PENDING DEC-613.

A related question, no defect: a diamond base reached only through a named forward is initialized once, where normal
construction initializes it once per arm (DEC-586). With `open class Z { int z = mark("z"); }`, `A extends Z`,
`B extends Z`, `C extends A, B { constructor() { … } }` and `class D extends C { constructor() {
parent(B).constructor(5); } }`, `new C()` prints `init z` twice and `new D()` once, on every leg [Verified: release
`phg` with step 9, PHP 8.6, 2026-12-07]. `pcc_named_ancestor_in_a_diamond_initializes_each_class_once` pins once:
PENDING DEC-614.

## TRACE-FRAME-NAMES — three stack-trace frame-name forms differ between the native legs (found 2026-10-26)

Found by row 4b's close panel (rounds 2 and 3, correctness lens); all three predate the row and change no output, fault kind,
message or exit code — only the frame names in the trace. (1) A fault inside a trait method names the frame `C::f`
(the using class) on the tree-walker and `T::f` (the trait) on the VM. (2) A get hook that reads itself
(`get => this.name`) overflows the stack on both legs, with different frame names in the trace; PHP reads the stored
value there instead, which is HOOK-SELF-ACCESS (PENDING DEC-608). (3) A fault inside a get
hook reports the hook's line and a `Sub::name$get` frame on the VM, the caller's line and no hook frame on the
tree-walker (round 3, correctness lens; the exact-class path too). (4) Since PARENT-CTOR-AS-CALL (2026-12-07), a fault
inside a forwarded parent constructor shows the lowering's synthesized method as a frame, named `A::__phorj_ctorbody_A`
on the VM and `D::__phorj_ctorbody_A` on the tree-walker, above `D::new` (before, only `D::new`); PHP's trace shows
`A->__phorj_ctorbody_A(0)` [Verified: probe p5, 2026-12-07]. Owner: plan row 9 (the craftsmanship batch), with
DISASSEMBLE-OVERLOAD-ORDER.

## WHILE-LET-FORMAT-EXPANDS — `phg format` rewrites a while-let into its desugar (found 2026-12-09)

`phg format` turns `while (var x = next() when x > 0) { … }` into
`while (true) { if (var x = next() when x > 0) { … } else { break; } }`. The program behaves the same, but the user's
source changes shape and the sugar is gone: the parser desugars a while-let into that loop and `Stmt::While` keeps no
binding, so the printer cannot tell the two apart. The corpus-wide format of 2026-07-03 ("purge -> from the .phg
corpus") already rewrote the while-let examples in `examples/guide/loops.phg` this way. Its if-let twin had the same
cause and is fixed (IFLET-GUARD-EXPONENTIAL, 2026-12-09: the guard became a field of the if node). Fix: keep the
binding on the loop node the same way, then restore the examples. Queue row WHILE-LET-FORMAT-EXPANDS (P2, proposed).

## FIXED — IFLET-GUARD-EXPONENTIAL — a guarded `else if` chain grew exponentially at compile time (found 2026-12-09, fixed 2026-12-09)

Security (compile-time memory exhaustion from an ordinary program). The parser rewrote `if (var x = e when g) A else B`
into `if (var x = e) { if (g) A else B } else B`, copying `B`. In an `else if` chain each link's `B` is the rest of the
chain, so the tree doubled at every link: 16 links (a 52-line file) took 1.6 s and 800 MB to check on the pre-fix
release binary, and each further link doubles it. `phg format` printed that expansion back, deleting the `when` and
writing the else body twice. The guard is now the if-let node's own `guard` field, evaluated once after the bind with
`x` in scope, and lowered once per leg; 200 links check in 0.03 s and 26 MB.

## FIXED — DISASSEMBLE-OVERLOAD-ORDER — `phg disassemble` numbers overload sets nondeterministically (found 2026-10-26, fixed 2026-12-09)

Running `phg disassemble examples/guide/overloading.phg` six times on one binary gave four different listings: the
overload-set indices in `CallOverload(set, argc)` are permuted from run to run. The program's output is stable, and
every leg runs it the same way. But the listing is user-facing, and Invariant 10 requires any list derived from
`HashMap` iteration to be sorted before it is rendered. This predates the 2026-10-26 work. Likely cause [Inferred]:
overload sets are numbered by iterating a `HashMap` in the compiler. Confirmed and fixed 2026-12-09: the compiler
numbered both the free-function sets and the method sets in `HashMap` order; it now numbers them in the order their
first declaration appears; two tests pin it (the listing of `examples/guide/overloading.phg` over 17 compiles in one
process, and the method-set ids, which no listing shows).

## FIXED — NULL-SAFE-UNKNOWN-MEMBER — `null?.foo` on a receiver typed `null` fails to compile on the VM (found 2026-10-26, fixed 2026-12-07)

Found by row 4b's close panel (round 4, correctness lens); it predates the row. The checker types any `null?.x` as
`null`, so it accepts a member name that nothing declares: `int? a = null?.foo; int t = a ?? 3;` then printing `t`
gives `3` on the tree-walker, while `phg run` (and `--no-jit`) stop with exit 1, `compile error: unknown field
\`foo\``, because the name was never interned; `null?.foo()` fails the same way [Verified: `target/release/phg`, all
three legs, 2026-10-26]. The entry said only a literal `null` receiver reaches it; the 2026-12-07 probe refuted that:
any receiver the checker types `null` does (`(null)?.foo`, `null?.foo?.bar`, `(if (t) { null } else { null })?.foo`),
and `(null?.a ?? 7) + 1` failed even for a declared `a` (``cannot infer type of field `a` ``).

**Fixed 2026-12-07** (plan `docs/plans/2026-12-07-null-safe-unknown-member.plan.md`, regression
`a_null_safe_access_to_an_undeclared_member_is_null_on_every_leg`): the access is dead, so the VM compiler emits the
`unreachable` fault for a name the program never declares (the receiver's null check skips it), and types a safe
field read or method call on an untyped receiver as untyped, so a `??` around it takes its right-hand side's type.

## TEST-STDIN-INHERIT — the format-safety sweep blocks when the test process's stdin is open (found 2026-10-27)

`tests/format.rs` `every_repo_phg_formats_idempotently_and_safely` runs every repo `.phg` in-process
(`cmd_treewalk`), and `examples/cli/stdin-filter.phg` and `examples/cli/demo.phg` read standard input, so the test
finishes only when its stdin is at EOF. CI and the git hooks give it a closed stdin; a shell whose stdin stays open
(a background job in a cloud session, 2026-10-27) hangs it indefinitely [Verified: `sleep 200 | cargo test --test
format every_repo_…` blocks with a thread in `unix_stream_data_wait` on fd 0; `</dev/null` passes in 19 s]. It is
a test-isolation defect, not a language one. Workaround: run the suite with `</dev/null`. Fix: give the sweep's
in-process runs an empty stdin. Owner: plan row 9 (the craftsmanship batch).

## FIXED — INIT-CHAIN — a subclass with its own initializers or constructor does not run its ancestors' field initializers (found 2026-10-27, fixed 2026-11-18)

Found by row 4c's close panel (correctness F2/F4/F5, safety F3); it predates the row. Only the class whose constructor
plan runs contributes its initializer set (`ast::field_initializers`), so `open class A { int x = 1; } class B extends A
{ int y = 2; }` then `new B().x` checks clean and faults `no field x on B` on every leg; the same when `B` declares a
constructor without `parent.constructor(…)`, for a trait's initializers on a subclass of its user, and for a diamond
whose arms have initializers of their own (the shared base's never run). Two related PHP-leg shapes: a class with its
own initializers and an inherited constructor synthesizes a zero-arg `__construct` that overrides the inherited one
(`transpile/classes.rs`), and `parent.constructor(…)` into a parent whose constructor comes from a trait inlines an
empty block (on every leg, not only PHP: re-probed 2026-11-18) (`checker/inline_parent_ctor.rs` `find_owner` looks only for an own constructor). **DEC-575 RULED (a) by
the developer, 2026-10-27: every class's initializers run, base-first down the chain**, each class's traits then its
own; PHP via a `protected function __phorj_init_<Class>()` per class. Queued as plan row 4h.

**Fixed 2026-11-18** (plan `docs/plans/2026-11-18-init-chain.plan.md`; DEC-575 refined by DEC-585 and DEC-586, both
ruled that day). `ast::field_initializers` now walks the whole chain base-first, each class's traits then its own,
stopping at a class whose own constructor forwards (`ClassDecl::ctor_forwards`, set by the inliner before it splices
the call away); a `parent.constructor(…)` call runs the target's chain at the call, as before, plus any class between
a named ancestor and the caller; a diamond's shared base runs once per arm. The inliner counts a composed trait
constructor as its class's. The PHP leg emits `protected __phorj_init_<Class>()` per class and a virtual
`__phorj_inits()` per class of an initializing hierarchy, called from every constructor prelude, so an inherited
constructor runs the subclass's chain in the native order and a `private` field is set in its own class's scope; the
zero-arg `__construct` that overrode an inherited constructor is gone. Regressions:
`init_chain_runs_every_class_initializers`, `init_chain_keeps_the_forwarding_and_diamond_shapes` (the kept shapes
pinned), example `examples/guide/init-chain.phg`. INIT-READ-BEFORE-SET below FIXED 2026-12-08 (FORWARD-PRIVATE-INIT, also below, FIXED 2026-12-07).
"Base-first down the chain" does not mean every ancestor is initialized before every initializer: under a constructor
that forwards, the classes from it down run their sets in the prelude and the forwarded ancestors only at the call
(DEC-585), so an initializer below that point cannot read an ancestor's field (INIT-READ-BEFORE-SET, DEC-587).

## FIXED — INIT-READ-BEFORE-SET — an initializer reads a field not yet set, checks clean, and faults on every leg (found 2026-11-18)

**FIXED 2026-12-08** (DEC-587 built; the code's name, DEC-610): `phg check` and the editors reject such a read as
`E-INIT-READ-BEFORE-SET`, naming the class whose construction fails (at the initializer when it is that class's own,
at the class otherwise). The check replays each concrete class's construction on the lowering's own facts (the
initializer chains, the forwards and the ancestors a named forward initializes), so it covers an inherited forwarding
constructor, a class's own forward, a replaced promoting constructor (inherited or not) and a named-ancestor forward.
Regressions: `checker::tests::init_read_order` (nine tests rejecting, eleven keeping fourteen shapes, among them the inherited-plan shape,
the diamond and a forward nested in a branch) and `tests/init_read_order_project.rs` (a parent in another package).
Not covered: a read through a method (DEC-587's scope); a class with two constructors (CTOR-OVERLOAD-ACCEPTED below,
PENDING DEC-634); and, after `this` escapes (a method call on it, `this` passed on, or a property hook running), a
`mutable` field the code reached never sets: the check counts every mutable field as set from there (an immutable one is still judged, DEC-524), so `open class A { mutable int m = 1; constructor(int z) {} }`, `open class B extends A { int b = 2; constructor() { parent.constructor(5); } }`, `class C extends B { int c0 = this.helper(); int c = this.m + 10; function helper(): int { return 0; } }` checks clean and
faults on every leg (INIT-READ-AFTER-ESCAPE, PENDING DEC-633).

`open class A { int a = 1; constructor(int z) {} } open class B extends A { int b = 2; constructor() {
parent.constructor(5); } } class C extends B { int c = this.a + 10; }`, then `new C()`: both native legs fault ``no
field `a` on `C` ``, PHP fatals (`Typed property A::$a must not be accessed before initialization`) [Verified: release
binary at `87a63ed6`, PHP 8.5 oracle, 2026-11-19]. `C` inherits `B`'s forwarding constructor, so `C`'s set runs in the
prelude and `A`'s only at `B`'s forward (with printing initializers: `B.init C.init B.pre A.init A.body B.body`). The
same with `C`'s own forwarding constructor, and with `class B extends A { constructor() {} }` over `open class A { int d
= this.x * 2; constructor(public int x) {} }` (``no field `x` on `B` ``: `B` never forwards, so the promotion never
runs). Not all pre-existing: c1 and c1d faulted on a missing field before `87a63ed6` too, but the last shape with no
read of `d` or `x` (a bare `new B()`) ran before it, because `B`'s own constructor skipped `A`'s set, and faults since
(DEC-585's prelude now runs `A`'s initializer) [Verified: faults on all three legs at `87a63ed6`, 2026-11-19;
Inferred for the pre-fix run: `git show 10a8480e:src/ast/field_inits.rs`, a class with its own constructor returned
only its own set; the pre-fix binary is gone]. A read through a method (`int c = this.getA() + 10;` under the first
hierarchy) faults the same way and stays a runtime fault: DEC-587 covers `this.f` reads only (scope ruled by the
developer, 2026-11-19). **DEC-587 RULED by the developer, 2026-11-19: reject
at check time** with a new E-code; the inherited-plan shape (`class B extends A { int e = 1; }`, `new B(3)` prints
`3 6 1`) and DEC-585 (c) keep running. Built 2026-12-08 (above).


A named-ancestor forward adds a placement DEC-587's check must model (found 2026-12-07, 6C of
NAMED-ANCESTOR-SKIPPED-INITS step 9): the classes the forward skips are initialized right after its target's chain,
before the target's body, so before any class the target's own forward initializes. `open class A { int a = 5; }`,
`open class D extends A { constructor() { parent.constructor(); } }`, `open class X extends A { int x = this.a + 100; }`
and `class F extends D, X { constructor() { parent(D).constructor(); } }`: `new F()` faults `no field a` on both
native legs (PHP: typed property `F::$a` accessed before initialization), because `X`'s initializer runs before
`D`'s body initializes `A` [Verified: release `phg` with step 9, PHP 8.6]. The legs agree on the fault; the VM's
trace names line 7 and `X::__phorj_ctorinit_X`, the tree-walker's line 8 and `F::__phorj_ctorinit_X`
(TRACE-FRAME-NAMES).
## FORWARD-PRIVATE-INIT — a `private` ancestor field initialized through `parent.constructor(…)` fails in PHP (found 2026-11-18; FIXED 2026-12-07)

**FIXED 2026-12-07** by PARENT-CTOR-AS-CALL (plan `docs/plans/2026-12-07-parent-ctor-as-call.plan.md`): a forward now runs the
promotions and the forwarded initializers as calls to synthesized methods on their own class
(`__phorj_ctorpromote_<A>`, `__phorj_ctorinit_<A>`), so PHP runs `$this->x = 4` in `A`'s scope. The same fix covers a
`private` promoted parameter of the forwarded constructor. All three legs print `4 2`, PHP 8.6 and the 8.5 floor
(`init_chain_private_field_through_forwarding`, `pcc_private_initializer_in_the_owners_scope`,
`pcc_private_promoted_param_in_the_owners_scope`, `pcc_private_promoted_param_through_a_multi_parent_parent`).

The original report:

`open class A { private int x = 4; public function getX(): int { return this.x; } constructor(int z) {} } class B
extends A { int y = 2; constructor() { parent.constructor(1); } }`, then `new B()`: both native legs print `4 2`; PHP
warns "Creation of dynamic property B::$x is deprecated" and fatals (`Typed property A::$x must not be accessed
before initialization`) [Verified: row 4h debug build, PHP 8.5 oracle, 2026-11-18]. Pre-existing: the inliner splices the
forwarded initializers into `B`'s constructor as `this.x = 4`, which PHP runs in `B`'s scope. The fix would route
that spliced run to `__phorj_init_A()` (row 4h), but the splice carries no marker the transpiler can read without a
new `Stmt` variant. Native legs were pinned by `init_chain_private_field_through_forwarding_native_legs` (now `…_forwarding`, on all three legs).


## DECOMPOSED-PARENT-TRAITS — a multi-parent parent's own `use T` is dropped in PHP (found 2026-10-27; first half FIXED 2026-12-07, second half PENDING DEC-611)

**First half FIXED 2026-12-07** (plan `docs/plans/2026-12-07-decomposed-parent-traits.plan.md`). A decomposed class's
`trait T<A>` and a multi-parent class now compose the class's own traits in their one `use` statement, after the parents'
`T<P>`, and one clause builder (`build_trait_clauses`, `src/transpile/trait_clauses.rs`) writes the `insteadof`/`as`
lines over parents and traits together, as `class_method_origins` composes them (a trait method winning over a
parent's, `use A.hi` against an own trait, a `rename` of a trait method). Found probing the fix and fixed with it: a
multi-parent class that is itself a parent of one (`open class A extends P, Q`, `class M extends A, B`) was emitted as
a plain multi-parent class, with no `I<A>`/`T<A>` (`Trait "TA" not found`); it is now decomposed. Nineteen shapes agree
on all three legs and on the PHP 8.5 floor (`a_decomposed_or_multi_parent_class_keeps_its_traits_on_every_leg`).
**Still open (second half, PENDING DEC-611):** the protected trait static below.

The original report:

Found by row 4c's close panel round 2 on frozen `216af26c`; pre-existing in the transpiler (neither row-4c diff touches it),
made reachable by item 5's checker fix [Inferred]. `trait T { function hi(): string { return "hi"; } static int s = 3; }
open class A { use T; } open class B {} class M extends A, B {}`, then `new M().hi()` and `M.s`: VM and tree-walker
`hi 3`; PHP `Call to undefined method M::hi()` [Verified: release `phg` at `216af26c`, PHP 8.3 — the transpiled `trait TA`
is empty]. `emit_decomposed_class` and `emit_multi_class` (`src/transpile/classes_synth.rs`) never read `c.uses`, so the
decomposed parent's trait never reaches its `TA`; `class M extends A, B { use T; }` likely drops it too [Inferred].
Second half (item 6 of STATIC-COMPOSITION-PARITY): DEC-574's forced `public` covers only a decomposed class's OWN
statics, so a `protected` trait static it owns, named `A::$s` from `M`, fails in PHP (`Cannot access protected
property A::$s`) once the first half is fixed; PHP cannot widen a trait property's visibility at `use`, so this may need
a ladder decision (Invariant 14/15). No example or differential case exercises a trait-using decomposed parent, which is
why CI stayed green. Owner: plan row 4c (close round 3). Probes: the round-2 report's p1/p1b/p3.

## TRAIT-STATIC-BY-TRAIT-NAME — `T.s`, a static named through its trait, splits all three legs (found 2026-12-07)

Found probing DECOMPOSED-PARENT-TRAITS. `trait T { static mutable int s = 0; function bump(): int { T.s = T.s + 1;
return T.s; } } class U { use T; }`, then `u.bump()` twice and `U.s`: VM `1 2 0` (a slot on the trait, apart from
`U`'s copy), tree-walker `no static field s on T`, PHP `Undefined variable $T` and a blank line; `T.s` read from `main`
gives VM `1`, the same tree-walker fault and PHP warning [Verified: release `phg` at 51860809 plus this plan's change,
PHP 8.6, probes p16/p25/p26]. `phg check` accepts both. PHP deprecates a static accessed on a trait directly (8.6: `Accessing static trait property T::$s is deprecated, it should only be accessed on a class using the trait`), and inside a trait `self::$s` names the using class's copy. Which meaning `T.s` takes (the using class's copy,
a check error, or one trait-wide slot) is a language decision: PENDING DEC-612. A trait's static methods named the same
way are not probed [Unverified].

## STATIC-REDECL-TYPE — a static or member redeclared with another type through a trait or an arm splits the legs (found 2026-10-27)

Found by row 4c's close panel; all predate the row and pass `phg check`. (1) A class that redeclares its trait's static
with another type (`trait T { static int s = 1; } class U { use T; static string s = "abc"; }`): the checker types `U.s`
as `string`, the VM's trait-copy loop overwrites the class's own slot (`1!`), the tree-walker faults, and PHP should
reject the composition [Inferred]. (2) Two traits declaring a same-named static of different types: VM `r1`, tree-walker
a type fault. (3) `use P.m` is not applied when the checker types a call, so `string x = v.f()` holding an `int` runs on
every leg. (4) A static redeclared in one arm of a diamond transpiles to two traits declaring `$s` with different
defaults, which PHP rejects as incompatible [Verified: CI run #681 on PHP 8.5, `TR and TBase define the same property ($s) … incompatible`; the diamond case of `static_owner_order_trait_first_inits_and_a_protected_multi_parent_static` is pinned on the native legs only until row 4i rules]. The likely fix is a checker rejection of a type-changing
redeclaration across a composition (a language decision, Invariant 15). Owner: plan row 4i.

## DIAMOND-EXPONENTIAL — stacked diamonds take exponential time to run and transpile (found 2026-10-27)

Found by row 4c's close panel (safety lens); mostly pre-existing. Eighteen stacked diamonds run in ~11.8 s and transpile
in ~10.1 s (`phg check` 0.03 s), ~10 s even with no initializers; `ast::field_initializers` walks parents the same 2^n
way. Never a crash. Owner: plan row 9.

## FIXED — VM-WITH-STATIC-CLASS — on the VM, `with` and property-hook reads are decided at COMPILE time from the receiver's compiler type (found 2026-10-08, fixed 2026-10-26)

Found by the P0 slice's close panel (rounds 2 and 3, correctness lens). It predates the 2026-10-07 audit batch: the
2026-10-06 release binary behaves the same. Three VM paths pick a class at compile time from the receiver's `CTy`:
- `compile_clone_with` (`src/compiler/expr/calls.rs`);
- `hook_get_method` and `hook_set_method` (`src/compiler/cty_members.rs`).

The tree-walker and PHP use the runtime class. When the compiler cannot type the receiver at all (`CTy::Other`: an erased
generic value such as a `Result` binder, or `null ?? …`), the hook is skipped, or `with` is refused. When it types the
receiver as a supertype, the supertype's behaviour wins. The five observed shapes:

| program | VM | tree-walker = PHP |
|---|---|---|
| `Animal a = new Dog("q"); (a with { name = "z" }).kind()` | `animal z` | `dog z` |
| `Dog` hooks `name`; `Animal a = d;` then `{d.name} {a.name}` | `hooked d` | `hooked hooked` |
| `Dog` hooks `name`; `c.name` with `c` a `Result<Dog, string>` binder, or `(null ?? new Dog("e")).name` | `d` / `e` (stored field) | `hooked` |
| a hooked-only property (`string name { get => … }`, no stored field) read the same two ways | `compile error: unknown field name` | `cat:x` / `cat:z` |
| `(null ?? new Dog("q")) with { name = "z" }`, or `with` on a `Result<Dog?, string>` binder | ``compile error: `with` requires a class instance`` | `dog z` |

The first three are silent byte-identity breaks (Invariant 1); the last two are refusals of valid programs.
`tests/differential.rs::null_coalesce_class_rhs_keeps_the_runtime_class` covers only the non-null path, and no example
covers any of these shapes. Fix queued as plan row 4b (`docs/plans/2026-10-08-audit-remediation.plan.md`): resolve the
hook and the `with` target at run time when the compiler's type is not exact. Its failing-first tests are the five rows
above, plus the null path of that differential test.

**Fixed 2026-10-26 (row 4b, step 2; corrected by its close panel, round 1).** The compile-time path stays only where
it is exact: a CLASS (not a trait, whose `this` is any using class) that no class extends (`Compiler::is_exact_class`),
and for `with`, overrides already in declaration order. Everywhere else the VM decides at run time with three new ops
(`src/vm/runtime_class.rs`): `CloneInstance` copies the runtime instance, and the overrides are then written in SOURCE
order; `GetFieldOrHook` / `SetFieldOrHook` call the runtime class's `<name>$get` / `<name>$set`, or else use the stored
field. The run-time ops are emitted only when the receiver's class or a class extending it has the hook
(`hooked_at_or_below`), any class for an untyped receiver or a trait's `this`; a hook in an unrelated hierarchy leaves
`GetField`. A hook-only property takes the same ops, so a class without the hook faults `no field`, as the oracle does.
The first cut of the fix (frozen at `3b61324c`) got two of these wrong, both caught by the panel before any merge: it
called `<name>$get` at compile time on an EXTENDED class that has the hook, which a subclass does not inherit
(HOOK-INHERITANCE below), and on ANY receiver when no class stores the name, which made a backed enum's `.value` fault
whenever a class had a hook-only `value` property. The fix also covers three shapes found while building it, each split
on the pre-fix binary:
- a hooked WRITE through a supertype (the VM wrote the stored field; the oracle runs the setter);
- `this.name` read inside a base-class method that a subclass hooks;
- a `with` whose overrides have side effects, written out of declaration order (the VM evaluated them in
  declaration order; the oracle uses source order).

Tests: the `vm_with_*`, `vm_hook_*`, `vm_trait_body_this_read_runs_a_subclass_hook`,
`backed_enum_value_ignores_an_unrelated_hook_only_value_property`,
the three `backed_enum_value_through_an_untyped_receiver_*` cases and
`backed_enum_safe_value_through_an_untyped_receiver_on_every_lowering` (close panel rounds 2–5),
`vm_runtime_class_ops_compose_in_one_expression` and `null_coalesce_class_rhs_null_path_runs_the_hook` cases in
`tests/differential.rs`, and `src/compiler/tests_hook_gate.rs` (which receivers pay for run-time dispatch).

**Cost on the default engine (panel round 2, safety lens; step 5).** The first cut made the unboxed JIT decline every
function containing a runtime-class op, so a hot loop fell to the VM: a supertype read whose subclass hooks the name
took 3522 ms against 62 ms hook-free (~57×), a supertype write 3865 vs 50 ms (~80×) [Verified: `target/release/phg`,
one core, 2×10⁷ iterations]. **Step 5 closed both**: the unboxed tier knows each receiver's exact class
(`Kind::Inst`), so `src/jit/analyze/runtime_class.rs` resolves each site to the class's own hook (`CallMethod`) or the
field (`GetField`, or `SetField` consuming the `Pop` after it); the same probes now run in 47–55 ms, equal to the
hook-free controls. Three shapes still decline: (1) a write whose runtime class HAS the setter runs a void method, which
the unboxed subset declines, exactly as the exact-class static path declines the same call; (2) a class with a map
field, which has no clone repr, declines `with` on a non-exact receiver; (3) `with` on an instance that arrives as a
parameter (or `this` reached through a method call) declines on its Unknown receiver kind, as `CallMethod` does there. **Step 5b closed the third cliff**: `with` on a
non-exact class (`CloneInstance`) took 1330 vs 35 ms (~38×) in a hot loop; the unboxed tier now copies the exact class's
slot word by word and clones each string/list handle (`emit_unboxed/clone.rs`), 46–53 ms against 50–56 ms hook-free.
What remains is the run-time check itself, paid
wherever a read is NOT JIT-compiled: on the VM (`--no-jit`), and on the default engine in any function the unboxed tier
declines (an instance arriving as a parameter, for one). Measured: debug `--no-jit` `phg benchmark` median of 101,
1560.2 vs 1462.8 ms (~7%); release `--no-jit`, K=11 twice, 1286 vs 1148 and 1224 vs 1169 ms (+5 to +12%); release default
engine on a declined parameter receiver, K=21 and K=11, 557 vs 507 and 519 vs 507 ms (+2 to +10%) — a few percent, at
the edge of run-to-run noise.
`bench/micro` has no entry for these shapes, so `microbench-gate` cannot see them; the micro (with and without a
subclass hook) and its baseline need the PC (docker + PHP) and are OWED. Tests: `src/jit/tests/runtime_class_ops.rs`.
Example:
`examples/guide/runtime-class-dispatch.phg`. Bytecode, measured with `phg disassemble` on the pre-row-4b and the final
binary over every example that loads as a single file (277; the 74 project and library files do not): 274 listings are
identical; `property-hooks.phg` and `traits.phg` differ only in name-pool indices (a hook's bare name is now interned
for the stored-field fallback), and the third is the new example. `overloading.phg` can also differ between any two
runs (DISASSEMBLE-OVERLOAD-ORDER), which is not this change.

## DEEP-INPUT-CRASHES — some inputs still abort a `phg` process instead of failing cleanly (found 2026-10-08)

Found by the P0 slice's close panel (rounds 3 and 4, safety lens). All predate the 2026-10-07 batch, and the 2026-10-06
release binary behaves the same. The common cause is a command that runs the pipeline on the main thread's stack instead
of the 256 MB thread (`on_deep_stack`) that `phg check`/`run`/`transpile`/`disassemble` and plain `phg debug` use. All
are queued with plan row 5 (A5, the editor-tooling no-crash work):
- **`phg debug --dap` aborts on an ordinary recursion.** `src/limits.rs` promises that exceeding `MAX_CALL_DEPTH` (4096)
  is a clean `stack overflow` runtime error. But `run_dap` (`src/main.rs`) runs the interpreter inline on the main
  thread, so a plain `down(3000)` recursion, which `phg run --tree-walker` finishes, aborts under DAP (`down(500)` is
  fine).
- **`phg format` and `phg format --check` abort on deep source.** A 9,999-term `1+1+…+1` chain checks, runs and
  transpiles clean, but both formatter commands overflow the stack (exit 134). `phg debug --dap` does the same.
- **`phg lsp` checks on the main thread's stack.** `MAX_EXPR_DEPTH` (10,000) is sized for the 256 MB pipeline thread
  that `phg check` uses. `int x = 1+1+…+1;` with 9,999 terms checks clean under `phg check`, but `phg lsp` on `didOpen`
  aborts with a stack overflow (exit 134). That breaks `phg check` ≡ LSP (DEC-252) and `src/limits.rs`'s "faults
  cleanly".
- **Dropping a very deep syntax tree overflows the stack.** `phg check` on a 200,000-term chain aborts while FREEING the
  AST, in `drop_glue<Expr>`, on the main thread. The depth cap protects the walkers, not `Drop`.
- **`Content-Length` is trusted.** `phg lsp` (`src/lsp/mod.rs`) and `phg debug --dap` (`src/dap.rs`) allocate
  `vec![0u8; len]` from the header. `Content-Length: 18446744073709551615` panics with "capacity overflow", and
  `9223372036854775807` aborts on a failed allocation. This is row 5's planned `Content-Length` cap.

## FIXED — TRANSPILE-WITH-CALL — a method call directly on a `with` result transpiles to invalid PHP (found 2026-10-08, fixed 2026-10-26)

`int a = p with { x = 5 }.d();` prints `10` on the VM and the tree-walker. The transpiler emits
`$a = clone($p, ['x' => 5])->d();`, which php-8.5.11 rejects with `Parse error: syntax error, unexpected token "->"`.
This predates the 2026-10-07 batch. Workaround: bind the copy first (`P q = p with { x = 5 }; q.d()`). The fix
(parenthesize the `clone(…)` when it is a receiver) is queued with plan row 4b.
**Fixed 2026-10-26 (row 4b, step 1):** `Transpiler::emit_receiver` (`src/transpile/expr.rs`) wraps a `with` result
as `(clone(…))` wherever it is the receiver of `->`/`?->`, for both calls and field reads. Tests:
`src/transpile/tests_receivers.rs` and `tests/differential.rs::clone_with_as_a_receiver_agrees_on_every_leg`. Example:
`examples/guide/clone-with.phg`.

## FIXED — TRAIT-BARE-NAME — in a trait method, a bare name shared by a top-level function and the USING class's field splits the legs (found 2026-10-08, fixed 2026-10-26)

```
function k(): int { return 5; }
function apply(() => int f): int { return f(); }
trait T { function m(): int { return apply(k); } }
class C { use T; int k = 9; }   // main prints new C().m()
```

`phg check` is clean, and the VM and PHP print `5` (the function). The tree-walker, the oracle, reads `C`'s field `k` and
faults with `` `f` is not a function, variant, or class ``. The checker types the trait body against the trait, which has
no field `k`, so it cannot see the collision. A field declared in the trait itself is `E-BARE-FIELD` (fixed in the
2026-10-08 round-5 work). This predates that work. Workaround: rename the function or the field (`this.k` does not
check inside the trait, which declares no `k`). Queued with plan row 4b.

**Fixed 2026-10-26 (row 4b, step 3):** the checker records which classes use each trait (`trait_users`), and
`is_cur_field` answers for all of them inside a trait body, so the program above is `E-BARE-FIELD`, whose hint
names the using class and advises renaming the function `k` or the field (or, with no such function, passing the value
in or requiring it with an abstract method — not declaring `k` in the trait, which faults today: STATIC-COMPOSITION-PARITY
item 4). A trait whose
users store no `k` keeps the function. Tests: `src/checker/tests/trait_bare_name.rs`,
`tests/differential.rs::trait_bare_name_without_a_using_field_is_the_function_on_every_leg`; golden:
`conformance/diagnostics/trait-bare-name.phg`.

## STATIC-COMPOSITION-PARITY — static/trait/multi-parent shapes that pass `phg check` and split the legs (found 2026-10-08; all five items FIXED 2026-10-26/27, row 4c)

The correctness pass on the round-5 re-check fix found the first four while probing static contexts; row 4c found
the fifth. All predated that work, and each passed `phg check`. All five are fixed in plan row 4c; the close panel's
round 1 (2026-10-27) tightened items 1 and 2 (below), and the shapes it found outside them are recorded in
INIT-CHAIN and STATIC-REDECL-TYPE.

1. **FIXED 2026-10-26 (row 4c) — a trait's non-literal static initializer never ran.** `trait T { static int s = k() + 1;
   } class U { use T; }`, then `U.s + 1`: VM `expected int, found unit`, tree-walker `cannot apply Add to unit and int`,
   PHP `Typed static property U::$s must not be accessed before initialization`. The checker and the interpreter walked
   only classes' static initializers, and the VM evaluated the trait's once into an inert trait slot (a side effect
   there printed on the VM only). `ast::static_runtime_inits` is now the one ordered list all three run — each class's
   own non-literal statics, then each class's copy of its traits' — and the checker type-checks a trait's initializer
   (`a_trait_non_literal_static_initializer_runs_once_per_user`, `a_trait_static_initializer_is_type_checked`; example
   `guide/static-init.phg`). Close panel round 1: each class runs its traits' statics, then its own — the first cut ran
   every class's own first, so `class U { use T; static int own = U.s + 1; }` read the trait copy before it ran.
2. **FIXED 2026-10-26 (row 4c) — an inherited static field read through the subclass.** `open class A { static int sa
   = 2; } class M extends A {}`, then `M.sa`: VM `undefined variable M` (compile error), tree-walker `no static field
   sa on M`, PHP `2`; a write through `M` forked a second copy on the tree-walker. `ast::static_field_owners` now maps
   `(class, field)` to its owning class (own and trait statics are owned; the rest resolve up the MRO, most-derived
   first — spec Area A's rule for static methods), and all three backends use it: the VM aliases the owner's slot, the
   interpreter keys reads and writes on the owner, the transpiler emits `Owner::$f` (for a multi-parent child,
   `M::$f` would be M's own trait copy). Tests: `an_inherited_static_field_is_the_declaring_classs_one_slot`,
   `transpile::tests_static_composition`; example `guide/static-inheritance.phg`). Close panel round 1: the owner is
   found in the CHECKER's order (`ast::class_lookup_order`, depth-first in `extends` order) — the first cut used the
   breadth-first MRO, so a diamond whose right arm redeclared the static with another type split the native legs
   (VM `r1`, tree-walker a type fault); the LSP's hover and definition use the same order (they answered with the
   farthest redeclaration); and per DEC-574 (RULED, one shared slot) a decomposed parent's static is emitted `public`
   in PHP, so a `protected` one it declares itself, named through a multi-parent child, is valid there — NOT one a trait supplies (item 6).
3. **FIXED 2026-10-26 (row 4c) — a multi-parent class whose parent has a static method.** `open class A { static
   function fa(): int { return 1; } } open class B { int j = 2; } class M extends A, B {}`: VM and tree-walker `1`; PHP
   `Cannot make non static method IA::fa() static in class A`. The synthesized parent interface declared the method
   non-static; it now says `public static function` (`static_method_on_a_decomposed_parent_agrees`).
4. **FIXED 2026-10-27 (row 4c) — instance-field initializers in a trait or a multi-parent parent.** `trait T { int k = 9; …
   } class U { use T; }` reading `this.k`: VM and tree-walker `no field k on U`, PHP `18`; `trait Tagged { mutable string
   name = "stored"; }` read as `new Base().name` the same; `open class A { int x = 1; } open class B { int y = 2; } class M
   extends A, B`: native `no field y on M`, PHP `M::$x must not be accessed before initialization`. The slot existed
   (`class_field_layout` gathers trait fields); the INITIALIZER did not run, because `ast::field_initializers` returned
   only the invoked class's own declared initializers. It now mirrors `ast::ctor_plan` (`ast/field_inits.rs`): a class's
   set is its traits' then its own, owned by the class whose constructor plan runs, and a multi-parent class with
   nothing of its own runs every parent's set in `extends` order. The PHP leg follows: a trait no longer synthesizes an
   init-only `__construct` (a user's own constructor overrode it; two traits collided), the user's constructor carries
   the set, a class composing a trait constructor plus other initializers emits its constructor from the plan, and a
   decomposed parent runs its own initializers (`new A().x` was itself broken in PHP). The synthesized constructor now
   promotes, initializes, then runs bodies — the native order (`trait_and_multi_parent_field_initializers_run_on_every_leg`,
   `transpile::tests_static_composition`; example `guide/traits.phg`).
5. **FIXED 2026-10-26 (row 4c) — a subclass of a trait-using class did not see the trait's members** (found 2026-10-26 by
   row 4c; pre-existing). With
   `trait T { function f(): int { return 1; } } open class U { use T; } class V extends U {}`, `new V().f()` is a type
   error (`type V has no method f`); so are `V.sf()` for a trait static method, `v.k = 4` for a trait field and `V.s`
   for a trait static. It is a false rejection on every leg, not a split: PHP accepts all four. The checker flattens
   class inheritance before it merges traits into their using classes, so nothing a trait supplies reached a subclass. A
   trait constructor did not either (`new V(3)`: `V expects 0 argument(s)`). The checker now inherits a second time
   after the trait merge; every member copy keeps the first pass's precedence, and a class with no own constructor
   rebuilds its signature from its parents' final ones. The trait merge now also carries the constructor's parameter names,
   so `new U(k: 3)` (DEC-297) resolves on the user and the subclass alike (it was `E-NAMED-ARG-UNKNOWN` on `U` too), and the
   LSP lists a trait's statics after `U.` and `V.` (`checker::tests::trait_subclass`,
   `a_subclass_of_a_trait_user_inherits_the_trait_members`; example `guide/traits.phg`).

## STRING-EQ-DECIMAL-ERASED — a decimal compared inside an erased generic BODY is scale-sensitive on the PHP leg (DEC-557, 2026-10-02)

`==`/`!=` on `string` transpiles to `===`/`!==`, and any operand whose type the transpiler cannot pin goes through the
structural `__phorj_eq` helper. A `decimal` is a PHP *string* carrier, so where the operand's type is the bare, erased type
parameter the helper cannot tell `"1.50"` the decimal from `"1.50"` the string and compares exactly. The ONE remaining
shape, `true` natively and `false` in the transpiled PHP: `function same<T>(T a, T b): bool { return a == b; }` with
`same(1.50d, 1.5d)` (also `same(o1, o2)` for two `Option<decimal>` — the body sees only `T`). Developer ruling (DEC-557):
strings win there, because the string case (`same("10", "10.0")`) is the common one and was silently WRONG.

Everything the transpiler can type keeps numeric decimal equality and agrees on all three legs, pinned by
`examples/guide/string-equality.phg` (35 lines) and, arm by arm, by `tests/transpile_eq.rs`: `decimal`, `decimal?` (params,
returns, fields), `List<decimal>`, `Map<string, decimal>`, plain classes and enums with decimal fields or payloads (alone,
or nested in a class or list), an interface- or base-typed operand holding a decimal implementer, a directly constructed
variant, a generic instantiated at decimal at a typed site (`Box<decimal>`, `Option<decimal>`, `Result<decimal, string>`),
call results (a generic function echoes its argument's kind; a native such as `Map.get`/`List.first` binds its type
parameters from the arguments), field reads (also off a generic instantiation, through its type arguments), `xs[0]`,
`(o ?? a)`. The typing is SYNTACTIC (declared annotations, signatures, literals), not the checker's, so an expression whose
type only the checker knows still reaches the string-exact helper. Residuals, both silent and `Invariant 14` tier 3: (1) a
class or container that mixes a `decimal` with other fields compares the OTHER fields with PHP's loose `==` on the PHP leg
— strings numerically AND `null == 0` / `0 == false` (`new M(1.50d, null) == new M(1.5d, 0)` is `false` natively, `true` in
PHP; found by the round-5 safety lens); (2) a generic instantiation holding a decimal gives its erased-`T` reads the type
arguments, so `Pair<string, decimal>` reads are loose too; (3) a decimal behind a generic call whose return is NOT the bare parameter — `wrap<T>(T x): List<T>`, `wrapO<T>(T): T?`, `mkBox<T>(T): Box<T>`, and `new Box(1.50d)` with inferred arguments — is invisible to the syntactic typing (the type parameters are erased before the transpiler runs), so `wrap(1.50d)[0] == wrap(1.5d)[0]` is `true` natively and `false` in PHP (found by the round-6 correctness lens).

## STRING-EQ-INT-STRING-UNION — an `int | string` holding `10` and `"10"` compares equal on the PHP leg (found by the round-6 safety lens; DEC-557 trade-off)

`__phorj_eq` compares an int and a string as `(string)$a === (string)$b`, because PHP turns an integer-like string map KEY into an int (`STRING-EQ-MAP-KEY`) and a key read back through an unresolved operand must still equal its string. The same branch also equates a genuine `int` with a genuine `string` reached through `int | string`: `same(int | string a, int | string b)` with `10` and `"10"` is `false` natively and `true` in the transpiled PHP. It is a trade between two rare cases, not a bug in either; PENDING a developer ruling (narrowing the branch re-opens the map-key case). Before DEC-557 the loose `==` gave the same wrong answer. The structural fix is a distinguishable decimal carrier in PHP (a separate
large slice). The LIFTER half is open: PHP loose `==` still lifts to strict `==` (scout row 4l-b9). RULED 2026-12-10 (DEC-672): not
an exception: the transpiler will mark map-key values and cast only those, and the helper's int-vs-string branch goes
strict (queue entry STRING-EQ-INT-STRING-UNION).

## STRING-EQ-MAP-KEY — `==` on a string now survives PHP's integer-key coercion (DEC-557, 2026-10-02)

PHP turns an integer-like string KEY into an int, so a key read back from `Map.keys` or `for (string k in m)` is `int(10)`
while its static kind is `string` (the older "Map key coercion" caveat, still true for DISPLAY). The loose `10 == "10"` the
transpiler used to emit hid that for comparisons; the strict `===` DEC-557 emits would have exposed it (the panel measured
`k == "10"` going `true` → `false` on the PHP leg). A non-literal string operand is therefore cast, `(string)$k === "10"`,
and the helper compares a string against an int as strings, so key reads compare as they do natively
(`Map.keys(m) == ["7"]` too, pinned in the example). Display of such a key under PHP is unchanged.

## PLAYGROUND-EQ-UNGUARDED — no CI check runs `__phorj_eq` through php-wasm (found 2026-10-02 by the DEC-557 panel)

`playground/tests/php-run.test.mjs` runs 8 hand-written emit-shape checks plus one real-transpiler check that needs a `phg`
binary, which the playground CI job does not build. One reviewer ran `examples/guide/string-equality.phg`'s emitted PHP
through php-wasm 0.1.0 (PHP 8.4.1) by hand: 23 lines identical to the VM and PHP 8.5.11 `-n` at that time (SPL,
`spl_object_id`, `static`, `try/finally` and `\Closure` all work there). Nothing keeps that true.

## DEEP-EQ-PHP-LIMIT — comparing a very deep instance chain with `==` exhausts PHP's memory where native succeeds (found 2026-10-02 by the DEC-557 panel)

`__phorj_eq` recurses through `(array)$obj` (one array copy and one `try/finally` frame per level). A singly linked chain
of equal instances compared through it (`same(chain(n), chain(n))`) prints `true` natively but dies in the transpiled PHP
under the default 128M `memory_limit`: 20000 levels pass, 30000–50000 fail with `Allowed memory size … exhausted`
(measured twice by independent reviewers, `php -n`, php-8.5.11). Not a regression — the loose `==` it replaced segfaulted
at 50000 — and cycles are unaffected (the pair guard is keyed on `spl_object_id`, linear). A shared-instance DAG
(`new N(c, c)` nested 22 deep) used to be exponential on the PHP leg (>100 s); visited pairs now live until the outermost
call returns, so it is walked once (0.4 s, pinned by the example and `tests/transpile_eq.rs`). Also not new: the NATIVE
`Value::eq_val` visited-pair scan is quadratic, so the same chain takes ~40 s natively. Fix shape: an iterative worklist
in the helper. Not built.

## SET-EQ-ORDER — `Set == Set` is order-sensitive on the PHP leg (found 2026-10-02 by the DEC-557 panel; PRE-EXISTING)

`Value::eq_val` compares two `Set`s by membership (`Set.of([1,2,3]) == Set.of([3,2,1])` is `true` natively). A Phorj
`Set` erases to a PHP list, and the transpiler has no `Set` operand kind, so `__phorj_eq` cannot tell it from a `List`
and compares positionally: `false` in the transpiled PHP. The bare loose `==` emitted before DEC-557 had the same defect,
so this is not a regression, but the helper must not be described as mirroring `eq_val` for Sets. Fix needs a `Set`
kind in `OpKind` (or a runtime tag on the carrier) — a design question about the PHP carrier, not ruled.

## DECIMAL-EQ-PRECISION — `==` on two decimals that differ past ~15 significant digits is `true` on the PHP leg (found 2026-12-07 by the 3C of LIST-CONTAINS-INSTANCES; PRE-EXISTING)

```phorj
decimal a = 1.0000000000000000001d;
decimal b = 1.0000000000000000002d;
Output.printLine("{a == b}");   // false on the VM and the tree-walker, true on PHP 8.6
```

[Verified 2026-12-07 on the release binary and `/usr/bin/php8.6 -n`.] A kind that holds a `decimal` takes PHP's loose
`==` (DEC-557: it makes `1.50d == 1.5d` true), and PHP compares two numeric strings as FLOATS, so digits past a double's
precision are lost; the integer part above 2^53 likewise. The same loose comparison now serves the list searches
(LIST-CONTAINS-INSTANCES), so `List.contains([a], b)` is `true` on PHP as well. That case is NEW in the searches: their
old strict search compared the two strings byte for byte, right for two decimals of the same scale and wrong for
`1.50d` against `1.5d`; the change traded the narrow case for the common one, so the Q-0908-3 ruling covers the list
searches as well as `==`. The twin of DECIMAL-ORDER, whose entry
had said equality was not affected. The fix is the same: compare decimals with `bccomp` in a helper, which is the
Invariant 16 trade banked as Q-0908-3, so this waits on that ruling.

## SERVE-IDLE-KEEPALIVE-STARVATION — FIXED 2026-12-09 (DEC-641): an idle keep-alive connection held its worker while others waited

Found by the HTTP throughput bench: a `serve` worker owns a whole connection and waited between two requests for the
whole `--timeout`, so as many idle kept-alive clients as there are workers stalled every other client that long
(7.93 s measured at `--timeout 8` with 2 workers). Fixed by DEC-641 (a): the idle wait runs in slices and the
connection yields its worker when another one waits (`src/serve/idle.rs`; CHANGELOG). The stalled-request half is the
next entry.

## SERVE-SLOW-REQUEST-HOLDS-WORKER — a request that has started but stalls holds its worker without a bound (found 2026-12-09 fixing SERVE-IDLE-KEEPALIVE-STARVATION)

```bash
phg serve app.phg --workers 1 --timeout 2
# a client sends "GET /plaintext HTTP/1.1..." one byte every 1.5 s: each read succeeds within the timeout
# a second client is still unanswered after 9 s (measured); the only bound is the request cap (maxBodySize, 8 MiB unset)
```

[Verified 2026-12-09 on the release binary, a socket probe against `bench/http/phorj/serve.phg`.]
`read_http_request` (`src/serve/framing.rs`) reads the head and body under the socket's per-read timeout only, with
no deadline for the whole request, so a client that keeps sending a byte inside each timeout holds its worker as
long as it likes (slowloris). A whole-request deadline or a minimum data rate would bound one connection's hold, but
N clients reconnecting would still occupy N workers: only a serving model where a stalled connection costs a buffer,
not a worker (DEC-638, DEC-639 `mio`), removes the exposure. The interim bound is PENDING DEC-642 (Invariant 15).
Until then, run `phg serve` behind a reverse proxy that buffers requests (nginx, Caddy) on an untrusted network.

## SERVE-ACCEPT-POLL-LATENCY — FIXED 2026-12-09: every new `phg serve` connection waited up to 100 ms to be accepted (found 2026-12-09 certifying SERVE-IDLE-KEEPALIVE-STARVATION)

```bash
phg serve app.phg --workers 2
# 20 sequential requests, each on a new connection with `Connection: close`:
# min 57.0 ms, median 100.3 ms, max 100.8 ms per request (measured; 100.6 ms median with --workers 1)
```

[Verified 2026-12-09 on the release binary, a socket probe against `bench/http/phorj/serve.phg`.]
The CLI always installs the graceful-shutdown flag (S4.2), and std's `TcpListener` has no accept timeout, so the
accept loops (`serve_pool_with` in `src/serve/transport.rs`, `TcpTransport` in `src/serve/single.rs`) run the
listener non-blocking and sleep `ACCEPT_POLL_INTERVAL` (100 ms, `src/serve/mod.rs`) after every empty poll: a
connection that arrives during the sleep waits for its end. The output is unchanged, so the grade by rule 1's letter
is P2 (proposed); the cost lands on axis 14 (a client that opens a connection per request pays up to 100 ms each, and
the 100-request keep-alive cap rotates every connection under load) and on the idle-yield of DEC-641 (on the pool
path a newcomer is counted only once accepted, so its wait is the accept poll plus one 10 ms slice). A std-only fix
keeps a blocking accept and wakes it on shutdown with a connection to the listener's own address. Whether
latency-only behaviour is a rule-1 defect is the north star's open item on perf rows.

**Fixed the same day, inside the bench slice** (ASSUMED (review) in the bench plan's Decisions Log): with as many
connections as workers the poll alone broke axis 14's bar (c=4, 4 workers, 1000 req/s open loop: p99 37.6-66.1 ms
with the 100 ms poll, 1.2-1.6 ms with a 1 ms poll, two runs each). The accept blocks again and `src/serve/wake.rs`
wakes it once the shutdown flag flips (CHANGELOG).

## SERVE-BUSY-CONNECTION-HOLDS-WORKER — a busy kept-alive connection holds its worker until the 100-request cap while others wait (found 2026-12-09 certifying SERVE-IDLE-KEEPALIVE-STARVATION)

```bash
phg serve bench/http/phorj/serve.phg --workers 4 --timeout 30
oha -z 8s -c 32 -q 1000 --latency-correction http://127.0.0.1:18080/plaintext
# p50 0.3 ms, p99 810 ms, max 2.81 s (measured); the slow requests finish in steps of ~0.4 s
```

[Verified 2026-12-09 on the release binary.] The yield of DEC-641 fires only when a kept-alive connection is idle
for a 10 ms slice. Under load the connections a worker holds are never idle that long: they answer in 0.3 ms, so the
load generator's next requests go to them (about 250 requests a second each here), and a worker gives its connection
up only at `MAX_REQUESTS_PER_CONN` (100, `src/serve/framing.rs`), every ~0.4 s. A connection queued behind them waits
one rotation per place in the queue. Two probe binaries settled the cause: with the cap at 25 the steps fall to
~0.1 s (0.12, 0.21, 0.31, 0.41 s) and the maximum to 0.71 s; with the accept poll at 1 ms instead of 100 ms the tail
is unchanged (p99 758 ms, p99.9 2.80 s), so with more connections than workers SERVE-ACCEPT-POLL-LATENCY is not the
first limiter (with as many connections as workers it was, and it is fixed). The output
is unchanged, so the grade by rule 1's letter is P2 (proposed); it is the first measured fact for DEC-638 (the serving
model): a thread that owns a connection cannot be fair across more connections than threads, and a smaller cap only
trades the wait for reconnections. Go's `net/http` also runs one goroutine per connection, but a goroutine waiting on
a socket holds no OS thread, and FrankenPHP's worker mode hands each request, not each connection, to a PHP worker
[Unverified: from recall, no source read in this session].

## SERVE-STATUS-RANGE — a `Response` status outside 100..599 goes on the wire as written (found 2026-12-07 by the 3C of SERVE-REASON-PHRASE)

```phorj
bytes wire = Response.text(1000, "x").serialize();   // "HTTP/1.1 1000 \r\nContent-Length: 1\r\n…"
```

[Verified 2026-12-07 on the release binary: `1000` and `-5` both serialize, every leg alike.] RFC 9110 section 15
makes a status code three digits, 100 to 599, so a client rejects that status line (a malformed response, where the
handler meant something else). Nothing checks the range: not `Response`'s constructor, `text`, `status()`, nor
`serialize()`. Whether an out-of-range code is a programming error (fault, like DEC-363's header guard: `serve`
turns it into a 500) or is clamped or left alone is an API decision: PENDING DEC-607 (Invariant 15). Graded with the
membership-unconfirmed entries until then.

## SET-ELEMENT-KIND — `Set<decimal>` and `Set<C>` check clean, then fault on the native legs while PHP runs (found 2026-12-07 by the 3C of LIST-CONTAINS-INSTANCES)

```phorj
Set<decimal> d = Set.of([1.5d, 1.50d]);
Output.printLine("{Set.size(d)}");   // VM and tree-walker: runtime error "invalid set element: decimal"; PHP: 2
```

[Verified 2026-12-07.] The native set holds only the hashable subset (`HKey`: int, bool, string), and `build_set`'s doc
says the checker constrains a `Set<T>` element to it, but no check does: `Set.of` over a `List<decimal>` or a list of
instances checks clean. For instances both legs fault (PHP cannot stringify the object in `array_unique`), with
different messages. Whether the checker rejects such a `Set<T>` (as `E-MAP-KEY` does for a map key) or the runtime
accepts more element kinds is a language decision: PENDING DEC-606.

## LIST-CONTAINS-INSTANCES — FIXED 2026-12-07: `List.contains` / `unique` / `difference` / `intersection` / `indexOf` used PHP identity on instances (found 2026-10-02 by the DEC-557 panel; PRE-EXISTING)

**FIXED 2026-12-07** (regressions `list_searches_use_value_equality_on_every_leg`,
`list_searches_use_value_equality_across_packages`, `list_search_comparison_follows_the_element_kind`). The defect
was wider than instances: the strict search was also scale-sensitive on two decimals (`List.indexOf([1.50d], 1.5d)`),
order-sensitive on two maps, found a closure `eq_val` says equals nothing, and covered `List.lastIndexOf` and
`Map.containsValue` too. The transpiler now picks the comparison from the element kind, by the rule `==` uses
(`src/transpile/runtime_php_search.rs`): a string or scalars on both sides keep PHP's strict `in_array`/`array_search`
byte for byte; a kind holding a `decimal` compares with `==`; anything else with `__phorj_eq`. The residuals are
`==`'s own: a value mixing `string` and `decimal` compares loosely, a `decimal` inside an erased generic body compares
by scale (STRING-EQ-DECIMAL-ERASED, DEC-557: `has(ds, 2.00d)` in `function has<T>(List<T> xs, T v)` is `false` on
PHP, `true` natively), and two decimals that differ past ~15 significant digits compare equal (DECIMAL-EQ-PRECISION).
The original entry follows.

These helpers lower to `in_array($v, $xs, true)` / `array_search(…, true)` (`src/transpile/runtime_php.rs` ~1082-1219), and
`===` on two PHP objects is IDENTITY, while native equality is field-wise: `List.contains([new Pt(1)], new Pt(1))` is `true`
natively and `false` in the transpiled PHP. Strings are exact there (the strict flag), so DEC-557's string class is not
affected. Fix shape: route the object case through `__phorj_eq`. Not built.

## LIFT-FOREACH-DESTRUCTURE — positional patterns lift (row 5v, 2026-09-26); these are refused by name

```php
foreach ($xs as [$a, $b]) {}          // lifts: for ((a, b) in xs)
foreach ($xs as [, $b]) {}            // refused: a skipped slot — phorj has no wildcard binder (`_` is not a legal name)
foreach ($xs as ['k' => $v]) {}       // refused: a KEYED destructure reads a map by key (DEC-510)
foreach ($xs as [[$a, $b], $c]) {}    // refused: nested
foreach ($m as $k => [$a, $b]) {}     // refused: a key AND a destructured value
```

Three consequences worth knowing. A binder that reuses a name the function already declared BEFORE the loop
fails `phg check` with `E-SHADOW-LOCAL` (PHP overwrites the outer variable; phorj forbids the shadow) —
loud, never silent [Verified 2026-09-26 on the release binary: outer `$w = "before"`, then
`foreach ($ps as [$w, $n])` → "`w` is already declared in this function"]. A positional pattern over a
variable the lifter KNOWS holds named tuples (`@param list<array{id: int, name: string}> $rows`, then
`foreach ($rows as [$id, $name])`) is refused by name: PHP reads keys 0 and 1, which a keyed element does
not have, while phorj's erasure would read the fields. The same pattern over a CALL whose elements are
named tuples is not seen by the lifter and lifts — phorj accepts a positional destructure of a named
tuple — so it diverges only on PHP that is already reading undefined keys (null plus a warning). And a positional LITERAL list (`[['a', 1], ['b', 2]]`, or `$out[] = [$a, $p]`) is not seeded into
tuples the way a keyed one is under DEC-515, so iterating one fails check on the element type; elements
built by a function whose `@return` is `array{…}` do become tuples.

## LIFT-SPREAD — spread lifts over LISTS only (DEC-538, row 5u, 2026-09-26); the rest is refused by name

```php
$all = [...$a, $x, ...$b];                    // lifts: List.flatten([a, [x], b])
$flat = array_merge(...array_values($m));     // lifts: List.flatten(Map.values(m))
array_unshift($reasons, ...$more);            // lifts (as a statement): reasons = List.concat(more, reasons)
$n = max(...$xs);                             // refused: call-site unpacking (DEC-299, ruled, not built)
$m2 = [...$map];                              // refused when $map is provably a map (keyed literal, map const, Map-declared)
$names = array_map(strlen(...), $xs);         // refused: first-class callable (Tier-2)
function f(int ...$xs) {}                     // refused: variadic parameter
```

The checker, not the lifter, judges that a spread operand is a list: an operand the lifter cannot prove is
a map lifts, and a non-list fails `phg check` on `List.concat`/`List.flatten`/`Map.values` — loud, never a
silent renumbering difference, because a phorj List is sequential. Two consequences worth knowing: a lone
`[...$a]` lifts to `List.flatten([a])` (a bare `a` would let a map through unchecked), and a keyed literal
INSIDE a spread segment of a `@var list<array{…}>` local stays a `Map` rather than becoming a tuple, so
the draft fails `phg check` on it. A parameter as `array_unshift`'s target fails check the way `usort` on
one does (§ "A PARAMETER target" below).

Two neighbouring gaps, both pre-existing and both loud: the long form `array(…)` is not lifted at all
(`array(1, 2)` passes through as an unknown call), so `array(...$a)` gets the call-site-unpacking refusal
rather than the list-literal lift; and a plain `array_values($list)` lifts through its `lift_from` row to
`List.enumerate`, which returns `Map<int, T>` and fails `phg check` against a `list<T>` return. That is why
`lifter/spread.rs` maps an `array_values($m)` SPREAD operand to `Map.values(m)` itself instead of inheriting
the registry row.

## TUPLE-FIELD-WRITE — FIXED 2026-09-25 (DEC-536, row 5s) for local places; a class-field or call base is still refused

```phorj
kept[0].tags = List.append(kept[0].tags, "b");   // OK since row 5s — a mutable local place
this.row.id = 9;                                  // still E-ASSIGN-TARGET — a class-field base
```

A named tuple's field is assignable through a `mutable` place: a local, then `[i]` and named-tuple `.f`
steps. A place that STARTS at a class field or a call result is still refused — the same boundary as
`this.xs[0] = …`, which predates DEC-536. The compiler's index-chain flatten walks only a local root, so the
checker refuses such a place first rather than letting it reach an `unreachable!`. Workaround: copy the field
into a `mutable` local, assign, store it back. Scout `Dedup.php` writes through a LOCAL (`$kept`) and is
covered; its file-level check verdict is not measured (the scout project stops at unlifted imports).

## NARROWED-REASSIGN — a NESTED assignment inside a narrowed block keeps the narrowed type (direct case FIXED 2026-09-25, row 5t)

```phorj
mutable (id: int, name: string)? seen = null;
if (seen instanceof null) {
    seen = r;              // OK since DEC-537 (row 5t): checked against the declared `(…)?`
}
if (seen instanceof null) {
    if (ok) { seen = r; }  // still E-ASSIGN-TYPE — nested; the hint names DEC-537
}
```

[Verified 2026-09-25, `checker::tests::narrow_reassign`.] DEC-537's scope (ruled 2026-09-25 20:01) is a
DIRECT statement of the block that narrowed the variable. A nested assignment, or one made while a second
narrowing of the same variable is live, is still checked against the narrowed type: letting it change the
type needs flow merging — the narrowing must widen back after the inner block, an outer narrowing of the
same variable would go stale, and inside a loop the body's earlier reads were already typed against the
old narrowing. Rewrite with one condition (`if (seen instanceof null && ok) { seen = r; }`) or assign
outside the narrowed block. Full flow merging is the rejected-for-now option of that ruling.

## PERF-COLLECTION-CONST-JIT — a function that reads a List/Map constant stays off the JIT (found 2026-09-24 by scout row 5m)

A collection constant compiles to `Op::Const` holding a `Value::Map`/`Value::List`, which the unboxed
JIT has no form for, so the whole function declines and runs on the VM:

```
phg: jit declined `total` — Unsupported("unboxed Const Some(Map([(Str("a"), Int(1)), (Str("b"), Int(2))]))")
```

[Verified 2026-09-24 with `PHORJ_JIT_EXPLAIN=1`; the VM, `--no-jit` and `--tree-walker` all print the
same result.] Correct, not fast: the scout shape (`self::FOLD[$c]` per character) is exactly a hot loop
over a map constant. `bench/micro/constmap.{phg,php}` measures it; its verdict is OWED (DEC-365) — the
box sat at load 17–22 when it landed. Same class as §PERF-COALESCE-OPTIONAL-JIT (a non-scalar
`Op::Const`); a fix would teach the JIT to keep a constant collection as an opaque boxed operand.

## FIXED — LSP-CLASS-QUALIFIED-MEMBERS — hover, go-to-definition and completion on `Class.member` answer nothing (found 2026-09-24 by scout row 5m)

For EVERY member kind — a scalar `const`, a collection constant, a static method — the LSP answers
`null` for hover and go-to-definition on `K.MAX` / `K.twice(1)`, and an empty list for completion
after `K.` [Verified 2026-09-24 with probe tests against `Server::handle`; `definition_of` resolves only
top-level items and locals, and member completion resolves an instance receiver's type, not a class
name]. Pre-existing — not introduced by DEC-533 — and it is an Invariant-17 gap, so the fix is the
developer's call to schedule. What does work: diagnostics, and the outline lists every member.

**Fixed (row 5o, 2026-09-25).** `src/lsp/class_member.rs` keys the lookup on the RECEIVER: when the
identifier before `.` (or `::`) names a user class — and no local of that name is in scope — the
member is searched among the class's constants, `static` fields and `static` methods, then up its
supertype chain (`class_supertypes`, the backends' hierarchy). Hover shows the member's declaration and
doc; definition jumps to its name; completion after `K.` lists those members. An instance member is
not class-qualified and still answers nothing. Keying on the receiver also removes a decoy: `K.twice`
now reaches `K`'s static method, not a top-level `function twice` that hover would have matched by
name. Completion joins the class's statics with a Core module of the same name, because the checker
accepts both on one qualifier [Verified: a user `class Output { static function hello() }` beside
`import Core.Output;` runs `Output.hello()` and `Output.printLine` in one file]. Not covered:
completion after `K::` (the server's trigger characters are `.` and `[`, and `.` is phorj's spelling),
a class declared in ANOTHER file (the lookup reads the current document's program), and user enum
variants, which are written bare (`Defend()`) and so have no `Enum.Variant` form to resolve.
`src/lsp/tests_class_members.rs` pins it — six tests, six sabotages.

## FIXED — LIFT-UNICODE-ESCAPE — a PHP `"\u{…}"` escape lifts as literal text, changing the string (found 2026-09-24 by scout row 5m; fixed 2026-09-25, scout row 5n)

In a DOUBLE-quoted PHP string, `\u{2019}` is one character (`’`). The lifter copies it as the eight
characters `\u{2019}`, escaped so phorj keeps them literal:

```
PHP   : function q(): string { return "a\u{2019}b"; }   →  a’b
lifted: return "a\\u\{2019\}b";                          →  a\u{2019}b
```

[Verified 2026-09-24: `phg lift` on that file, then `phg run` vs `php`, compared with `od -c`.] A
SILENT meaning change — the draft checks and runs, and prints something else. Pre-existing (string
literals are not touched by DEC-533); found because scout's `Core/Text.php` `APOSTROPHES` constant is
four such escapes, so its lifted apostrophe folding would never match a real `’`. Other double-quoted
escapes (`\x`, octal, `\$`) are unaudited on the same path.

**Fixed (row 5n).** The audit found the class was wider than `\u{…}`, and every member was silent
[Verified 2026-09-25 against the PHP 8.5 oracle with `bin2hex`]: a SINGLE-quoted `'a\nb'` decoded to a
newline (PHP keeps `\n`; single quotes decode only `\\` and `\'`); a double-quoted `"\'"` lost its
backslash; `\x`, octal, `\v`, `\e`, `\f` and `\$` stayed literal on the plain path; and the
INTERPOLATION path had its own table that turned `\{` into `{` (PHP has no escaped hole —
`"a\{$x}b"` is `a\{X}b`). Two tables, disjoint bugs, so a string's meaning depended on whether it held
a `$`. Now one decoder (`src/lift/escapes.rs`) serves both paths, decoding to bytes so
`"\xE2\x80\x99"` is one character, then checking UTF-8. Refused by name, never guessed: bytes that
are not UTF-8 (`"\x80"`, a surrogate `\u{D800}`), an octal escape past `\377` (PHP warns and wraps
it), and the `\u{…}` forms PHP itself rejects at parse time. The printer now writes any other control
character as `\u{HEX}` rather than a raw byte. Pinned by `src/lift/lifter_tests_escapes.rs` and the
`string_escapes` case of `tests/lift_roundtrip.rs` (original PHP ≡ interpreter ≡ VM ≡ transpiled-back
PHP). Not covered: heredoc/nowdoc, which the lifter does not lex at all.

Scout after the fix [Verified 2026-09-25, `phg lift /stack/projects/scout/src/php`]: 82 of 155 lift.
`Core/Whitespace.php` is now refused by name, and that is the fix working: its
`trim($value, " \t\n\r\0\x0B\x85\xA0\xAD")` names three single Windows-1252 BYTES, which the old
lexer copied as the literal text `\x85\xA0\xAD` — so the draft would have trimmed the characters `\`,
`x`, `8`, `5`, … instead, a wrong answer on exactly the scraped input that line exists for [Inferred
from the old lexer's keep-the-backslash arm; the old draft was not run]. A byte-mask `trim`
has no phorj string form; porting it means a `bytes` value or a code-point mask, which is L7's call.

## LIFT-TERNARY-IN-CONCAT — a PHP ternary inside a `.` concatenation lifts to a draft that does not lex (found 2026-09-24 by scout row 5k)

```php
function f(bool $b): string { return "a:" . ($b ? "yes" : "no"); }
```

lifts to `return "a:{if (b) { "yes" } else { "no" }}";` — the `if` expression lands inside a string
interpolation, whose `}` then closes the hole early: `lex error … unexpected '}' in string`. Three scout
drafts hit it (`Car/VehicleFormatter`, `Core/Notify/NtfyChannel`, `Adapters/Http/RobotsResolver`). It predates
DEC-531 (same result with no reserved word involved). Workaround: assign the ternary to a local first. Not yet
ruled or queued.

## PERF-COALESCE-OPTIONAL-JIT — any `??` on an optional keeps its function off the JIT (found 2026-09-24 by scout row 5l)

The unboxed JIT declines a function that applies `??` to an optional, because `??` compiles to a
comparison against a `null` constant it has no unboxed form for:

```
phg: jit declined `orZero` — Unsupported("unboxed Const Some(Null)")
```

[Verified 2026-09-24 with `PHORJ_JIT_EXPLAIN=1` on `function orZero(int? n): int { return n ?? 0; }`
and its `?? throw` twin — both decline with the same message.] The whole function then runs on the VM.
Measured through `scripts/microbench.sh` at K=7, pinned and interleaved against docker `php:8.5-cli`,
under load (core 7 ~38% idle, spreads 233–358%): `throwexpr` **0.02× LOSS** (VM 1027 ms vs php 24 ms)
and its control `coalesceor` **0.03× LOSS** (VM 781 ms vs php 20 ms). The two phorj legs sit in the
same ratio to each other as the two PHP legs, so the throw-expression adds nothing of its own; the loss
is `??` on an optional. An `if`-expression that throws JITs normally (`PHORJ_JIT_DISASM` shows it
compiled; 0.2 s against 12–24 s under `--no-jit`). Per DEC-365 both benches ship UNPROTECTED (not in
`bench/micro-baseline.json`), `--emit` was not run, and closing the loss — an unboxed form for a
nullable scalar — is the developer's call (DEC-507).

## RESERVED-WORD NAMES — what DEC-531 (scout row 5k) does NOT cover

A reserved word is a member name only in member position. Still reserved, by design or not yet reached:
top-level function/type names; locals and plain parameters in HAND-WRITTEN phorj (the lifter renames them to
`<word>Value`); struct-pattern field names (`Rule { type }` — a shorthand would bind a reserved local); the
method in a trait resolution clause (`use P.match`); named-tuple labels; enum variant names; and
`constructor` as a member name. The lifter refuses (by name) a promoted reserved-word parameter READ inside
its own constructor body, and a local whose `<word>Value` spelling is already taken. The LSP answers hover /
go-to-definition on `.match` exactly as on any other member (members are not resolved in v1); signature help
on the `::` form (`Rule::match(`) is absent — as it is for `Rule::score(`, because `signature::callee_before`
does not walk `::` (pre-existing).

The editor grammar is certified by `tests/editor_grammar.rs`, a small TextMate emulator over `fancy-regex` —
NOT by an Oniguruma engine or a rendered editor capture. One known heuristic hole: the declaration-slot rule
reads the raw character before a reserved word, so `do {` or `try {` colours as a property when the previous
TEXT on the line ends in a letter or digit (e.g. after a trailing comment word). Cosmetic only.

## FIXED — FAULT-DROPS-STDOUT — a program that faults loses everything it printed first (2026-09-24, DEC-530, scout row 5f0)

```phorj
function main(): void {
    Output.printLine("before");
    var z = 0;
    Output.printLine("{10 / z}");
}
```

`phg run`, `phg run --tree-walker` and `--no-jit` print **nothing** on stdout, then the runtime error on
stderr, exit 1. The transpiled PHP prints `before`, then its fatal error, exit 255 [Verified 2026-09-24].
That breaks Invariant 1's "identical stdout AND identical failure behaviour", and it is not one of the two
disclosed exceptions.

**Cause.** stdout is buffered for the whole run and handed back only on success: `Vm::run(self) ->
Result<String, Diagnostic>` (`src/vm/mod.rs:319`) and the tree-walker's equivalents carry the buffer inside
`Ok`, so the `Err` arm has no output to give, and `src/main.rs` prints only the error. The backends do keep
the partial output internally (see the `Output.capture` entry below); the loss is at the return type.

**Why no gate caught it.** `tests/differential.rs` `agree_err` compares only the fault KIND, and
`agree_err_php` only requires the PHP leg to exit non-zero. Neither compares stdout written before a fault.

**Ruled (DEC-530):** on a fault, write the buffered stdout, then the error on stderr, on every leg and entry
path; the fault-parity gate starts comparing pre-fault stdout. The exit code stays 1 (PHP's is 255 — both
non-zero, which is what the gate asserts). Build: scout plan row 5f0.

**Fixed 2026-09-24 (row 5f0).** The backends' `*_keeping_output` entry points and the concurrency `run_loop`
hand the partial output back with the error; `cli::RunFailure` carries it to `main.rs`, which prints it
before the error on `run`, `-e`/stdin and a built binary. `agree_err` / `agree_err_php` now compare pre-fault stdout (PHP run with
`display_errors=stderr`); all 19 PHP-leg fault cases agreed. **Found while building it, and fixed with it:**
the VM ran `Runtime.onShutdown` handlers on top of the ENDED program's frames, so after a fault — or a
`Runtime.exit` inside a nested call, which was live on the shipped binary (`body cleanup 1 after`, exit 3,
where the interpreter printed `body cleanup`) — the handler's return resumed `main` past the fault or exit
point. `run_shutdown_handlers` now unwinds frames, stack and `try` handlers first.

**CI never certified the `tests/build.rs` gate until 2026-09-28.** CI's `gate` job did not install
llvm-objcopy, so the DEC-530 test failed there on every push from 64570d14 (2026-09-24, the first push
carrying f7517841) to 67887630: 52 red runs. Because `cargo test` stops at the first failing test binary,
the 43 binaries after `build` (the `differential.rs` gate above among them) did not run on CI either.
Fixed by installing llvm-tools in `gate` and running `cargo test --no-fail-fast`.

**Not covered:** `phg debug` still drops pre-fault stdout (`interpret_debug` keeps only the diagnostic; its UI
is stderr-first). The `phg serve` → `run` role-mismatch switch prints the partial output too, but only behind an
interactive-terminal prompt, so no test reaches it. A fault inside `spawn` goes through `run_loop`'s error arm,
which carries the output, but no test prints and then faults in a task.

## LIBRARY-REACHES-MAIN — a library's bare call or template tag falls back to `Main`'s same-named function with no import (ruled DEC-671: to be refused) {#library-reaches-main}

Found at scout row 5h1's 6C (2026-09-14); it predates that row. Inside a library package, a bare
call `mark(…)` or a tag `mark"…"` that names no function of the library's own package and no import
resolves to `package Main`'s `mark` when one exists — the name is left as written by the loader, and
`Main`'s functions are keyed bare. All three legs agree (the transpiled PHP falls back to `\Main\mark`
through its `use`), so it is not a byte-identity break; it is a symbol used with no import, which the
"nothing in the wind" rule forbids.

```
// examples/project/tag-package/ with src/Acme/Text/mark.phg deleted
package Acme.Text;
function badge(string name): string { return mark"badge {name}!"; }   // no import of anything
```

`phg run` prints `badge (phorj)!` — `Main`'s tag — instead of failing [Verified 2026-09-14 on the
release binary]. With `mark` removed from `Main` as well, the same file is `E-UNKNOWN-TAG`.
`a_library_tag_declared_only_in_main_agrees_on_every_leg` (`tests/differential.rs`) pins leg agreement
only, not that this is intended. DEC-671 (2026-12-10) rules that a library may not reach `Main`: the bare form becomes `E-UNKNOWN-TAG` /
`E-UNKNOWN-IDENT` at check; the fix is queued as LIBRARY-REACHES-MAIN (`docs/plans/SLICE-STATE.md`).

## UFCS-CROSS-PACKAGE — a method-style call reaches only the CURRENT package's free functions (deferred by DEC-527 to scout L7) {#ufcs-cross-package}

Since scout row 5h (2026-09-14), `s.shout()` inside `package Acme.Text` resolves `Acme.Text`'s own
`shout` from any file of that package, and a `private` function is file-scoped for method-style
calls too. A free function of ANOTHER package is not reachable method-style, imported or not:

```
package Main;                         // Acme.Util declares `public function shout(string s): string`
import Acme.Util.shout;               // binds the bare call form `shout(s)` only
…
Output.printLine(s.shout());          // type error at 9:29: type `string` has no method `shout`
```

The message is the same with and without the import; no `E-UNUSED-IMPORT` fires for it [Verified
2026-09-14: `phg check` on both shapes]. Call it module-qualified (`Util.shout(s)`) or bare after the
import (`shout(s)`). Pinned by `ufcs_on_a_function_of_another_package_stays_loud`. Deferred by DEC-527:
whether an imported function should become UFCS-eligible is decided with scout's `Rent.Cli` /
`Rent.Store` / `Rent.Config` callers in L7.

**Surface difference, disclosed.** A `private`-function violation reaches the developer by two routes
carrying the same code:

| Call form | Reported by | Shape |
|---|---|---|
| `wrap(s)` from another file | the loader, before checking | ``<file path>: function `wrap` is not visible here — it is `private` in package `Acme.Text`; widen its visibility to call it [E-VIS-PRIVATE]`` |
| `s.wrap()` from another file | the checker | ``type error at 3:18: function `wrap` is not visible here — …`` + `[E-VIS-PRIVATE]` + a hint |

The two message bodies are a deliberate duplicate: they are written separately in
`src/loader/resolve.rs` and `Checker::ufcs_private_violation` (`src/checker/calls/visibility.rs`), so
changing one without the other makes the two routes drift. The checker path only is visible in the LSP's diagnostics as a positioned error. Go-to-definition and
hover on a method-style call to a package function are UNCERTIFIED: the LSP has no UFCS-specific code
and they were not probed on a running server.

## LIFT-ENUM-CROSS-PACKAGE — a lowered enum method called from ANOTHER package does not check (scout row 5i, 2026-09-23; waits on L7) {#lift-enum-cross-package}

Since row 5i (DEC-526), a directory lift writes a namespaced enum's lowered methods to a sibling
`<Enum>Functions.phg`, and every caller in the enum's own package checks and runs
(`examples/project/lift-enum-functions/`). A caller in another package still fails, loudly:

```
// Rent\Cli\Show.php:  return $t->isExcluded();   return Tenure::fallback();
// lifted:              return t.isExcluded();     return fallback();
type error at 8:28: type `Rent\Core\Tenure` has no method `isExcluded`
type error at 11:24: unknown function `fallback`
```

[Verified 2026-09-23 on the release binary, with the entry importing `Show` so the file is loaded at
all — without that, `phg check` never reaches it (row 5e, DEC-525) and reports clean.] The instance
form needs UFCS through a function import (§ UFCS-CROSS-PACKAGE, deferred to L7 by DEC-527). The static
form needs the lifter to emit a member import `import Rent.Core.fallback;` for a lowered method it
calls from outside the package, which it does not yet do. scout's `Rent.Cli`, `Rent.Store` and
`Rent.Config` are exactly these callers, so both halves land with L7.

Two more notes on the same row:
- **Single-file lift keeps one file.** `phg lift Tenure.php` prints one draft, with the functions
  beside the enum. Outside `Main` that draft is `E-FILE-MIXED-PUBLIC`: stdout has nowhere to put a
  second file. The directory lift is the surface that writes the split.
- **Fixed with the row.** Two whole-file scans never saw enum methods: the exception-site scan (a
  `catch (\RuntimeException $e)` in an enum method lifted to a bare `RuntimeError` with no import,
  `E-INJECTED-TYPE-BARE`) and the DEC-397 hoist notes (a refused hoist got no `// CANNOT LIFT:`
  line). Both date from DEC-509 and are pinned by `whole_file_scans_see_lowered_enum_methods`.
- **Method-name collisions are refused per PHP FILE, not per package.** Two enums in one file that
  declare the same method name are refused by the lifter. Two enums in DIFFERENT files of one
  namespace now emit two same-named free functions into one package; `phg check` reports them, the
  lifter does not [Inferred: not probed].
- **A hoist note lands on the enum's file.** A `// CANNOT LIFT:` note for a hoist refused inside a
  lowered method is written at the top of `Tenure.phg`, while the function it names lives in
  `TenureFunctions.phg`. The note names the function, so it can be found.

## DEP-ADVISORIES — three RustSec advisories remain after the 2026-11-19 dependency refresh, none with a reachable fix

`cargo audit` (cargo-audit 0.23.0, advisory DB fetched 2026-11-19, run on `Cargo.lock` after the 2026-11-19 refresh,
312 crates) reports one vulnerability and two warnings [Verified: `RUSTSEC-2023-0071`, `RUSTSEC-2025-0052`,
`RUSTSEC-2026-0441`; an OSV batch query over the 310 registry crates returns the same three].

**Cleared 2026-11-19** (`docs/plans/2026-11-19-dependency-refresh.plan.md`): an OSV query over the pre-refresh lock
listed 11 crates; the refresh cleared eight, none of which had been recorded here. `rustls` 0.23.45 (RUSTSEC-2026-0346
to -0349, floor now 0.23.46), `rustls-webpki` (RUSTSEC-2026-0382), `webpki-roots` (RUSTSEC-2026-0381, floor 1.0.10),
`lettre` 0.11.23 (RUSTSEC-2026-0560 to -0565, floor 0.11.24), `tokio` (RUSTSEC-2026-0386), `ctutils`
(RUSTSEC-2026-0385, in the default build), `rustix` (RUSTSEC-2026-0486) by the compatible lock refresh; the bundled
SQLite of `libsqlite3-sys` 0.38.2 (RUSTSEC-2026-0459, default `database` feature) by rusqlite 0.40 → 0.43.
The 2026-09-13 upgrade cleared two yanked-crate warnings (`chacha20` 0.10.1 → 0.10.2 under `postgres`; `mysql`
28.0.0 → 28.0.2), and the 2026-09-29 refresh cleared the `lru` and `rustls` advisories (below). What is left, each
gated behind a NON-default feature:

- **RUSTSEC-2023-0071 — `rsa` 0.9.10, Marvin Attack (timing side channel on the private key).** Pulled
  in only by `lettre`'s `dkim` feature (`mail`), which `Core.Mail` uses for DKIM signing
  (`src/ext/mail/natives.rs`, `MailSys.dkim`). There is no patched release: `rsa` 0.10 is still a
  release candidate, and dropping `dkim` would remove a shipped feature. The exposure is to an attacker
  who can time many signatures made with the same key [Inferred from the advisory; not measured here].
  Revisit when `rsa` 0.10 ships and `lettre` adopts it.
- **RESOLVED 2026-09-29 — RUSTSEC-2026-0253, `lru` unsound (`LruCache::pop` not panic-safe).** `mysql` 28.0.3
  moved to `lru` 0.18.x, and the lock now holds `lru` 0.18.5, above the fixed 0.18.2
  [Verified: `Cargo.lock` `lru` 0.18.5; `cargo tree -i lru` → `mysql` v28.0.3; `cargo audit` no longer lists it].
  Kept here as a record of why the `mysql` floor is 28.0.3.
- **RESOLVED 2026-09-29 — RUSTSEC-2026-0285, `rustls` TLS 1.3 handshake messages accepted across encryption-level
  boundaries** (advisory dated 2026-09-14; affected 0.23.13 to 0.23.44, patched 0.23.45). The refresh moved the lock
  from `rustls` 0.23.44 to 0.23.45, and the `Cargo.toml` floor is now `0.23.45` so a fresh resolve cannot go back
  [Verified by the panel's safety lens: `cargo audit --no-fetch` on the pre-refresh lock lists it, on the refreshed
  lock does not]. Reached through the non-default `http-client`, `http-server-tls` and `mail` features.
- **RUSTSEC-2025-0052 — `async-std` 1.13.2, unmaintained.** Listed in `Cargo.lock` as an optional
  `lettre` dependency that phorj does not enable; it is never compiled
  (`cargo tree --workspace --all-features --target all -i async-std` finds no path). Nothing to do
  unless a `lettre` feature that needs it is switched on.
- **RUSTSEC-2026-0441 — `pin-utils` 0.1.1, unmaintained** (new in the advisory DB since 2026-09-29). Listed in
  `Cargo.lock` only as a dependency of that same uncompiled `async-std` (`cargo tree --workspace --all-features
  --target all -i pin-utils` prints nothing). Same disposition as `async-std`.

Re-run `cargo audit` after any `cargo update`; it is not in CI (developer ruling 2026-09-13).

## DECIMAL-ORDER — `<` on two large `decimal`s disagrees with the PHP leg (pre-existing; NOT an Invariant-1 exception)

**This is a BUG with a known fix, not a disclosed byte-identity exception.** Invariant 1 still has
exactly TWO disclosed exceptions — concurrency, and `Time.sleep` under a signal — and this must not
be counted as a third: those two have no PHP analog at all (Invariant 14 case 2), whereas this one
has a straightforward fix that has simply not been ruled yet.

Found by measurement while building `<=>` (scout-forcing-function L2, 2026-09-08), not by review:

```
phorj:  9007199254740992.00 < 9007199254740993.00   →  true
PHP:    same program, transpiled                    →  false
```

**Root cause** [Verified on `php-8.5.9`, the gate oracle]. `decimal` is an i128 fixed-point value
natively, and `compare_ord` compares it exactly. Its PHP carrier is a numeric **string**, and PHP
compares numeric strings **as floats** — so above 2⁵³ the comparison loses the low bits:
`9007199254740993.00 <=> 9007199254740992.00` is `0` in PHP and `1` natively. Only `< > <= >=` on
`decimal` are affected; `Decimal.*` arithmetic, equality and rounding are not. **Refuted for equality on 2026-12-07:**
`==` on two decimals takes PHP's loose `==`, which reads them as floats too — see DECIMAL-EQ-PRECISION.

**Scope.** Bare `d1 < d2` carries it. The surfaces added by DEC-512 do NOT: `<=>` and tuple ordering
refuse `decimal` by name (`E-ORDER-DECIMAL`) rather than widening the hole — deliberately narrow, so
the divergence does not spread to two more operators while it is open.

**The fix, and why it is not applied yet.** A `__phorj_dec_cmp` helper on the PHP leg (`bccomp` over
the string carriers, which `bcmath` is already a gate requirement for) closes it for `<` and would
let `decimal` join the new surfaces. Emitting a helper to preserve byte-identity is **Invariant 16's
trade**, which is explicitly the developer's to rule and never self-decided — so it is banked as
question **Q-0908-3** in `docs/plans/2026-09-07-scout-forcing-function.plan.md` § *Needs input*.
scout does not order decimals, so nothing is blocked on it.


## SERVE-TLS — inbound TLS v1 is TERMINATING ONLY; four features are ruled-and-deferred (S3.5, 2026-08-29, DEC-331 D7)

`phg serve` terminates TLS (`--features http-server-tls`): both `cert` and `key` set on the
`ServeConfig` bind HTTPS, `tlsMinVersion` is the floor. That is the whole of v1, **by ruling, not by
oversight** — the spec deferred these four in the same breath as it ruled the feature:

| Deferred | What it would take | Why it is not a silent gap |
|---|---|---|
| HTTP→HTTPS redirect | a second listener on the plaintext port | today you bind one scheme; there is no port that answers and redirects |
| HSTS | a response header, and a policy about `max-age`/`preload` | a header with a long `max-age` is hard to un-send, so it wants its own ruling |
| certificate hot-reload | re-reading cert/key without dropping connections | a renewed cert currently needs a restart |
| mTLS (client certificates) | `with_client_cert_verifier` + a trust anchor surface | there is no way to require a client certificate |

Two more limits worth knowing, both stated in `src/serve/tls.rs` rather than discovered later:

* **`cert`/`key` paths resolve against the process working directory**, not the application root in
  site mode (`phg serve <dir>`). A relative `certs/site.pem` follows your shell, not your project.
* **Encrypted (passphrase-protected) private keys are not supported** — PKCS#8, PKCS#1 and SEC1 are
  read, and a still-encrypted key fails with `E-SERVE-TLS-CERT`. Decrypt it first.

Not deferred and not owed: the refusals. A half-configured, unruled-floor, unbuildable or unreadable
TLS setup is a startup error (`E-SERVE-TLS-{INCOMPLETE,MIN-VERSION,DISABLED,CERT}`), never a server
that quietly answers in the clear.

## TEST-RAW-CHECKER — FIXED 2026-09-02 (DEC-486): `phg check` ≡ LSP ≡ `phg test` now holds

**FIXED — third and final step, same day (DEC-486).** A document that declares a `test` item is checked
in TEST MODE by `phg check`, `phg check --json` and the LSP (`cli::check_and_expand_for_check`,
`cli::front_end_diagnostics_result`, both deriving the flag from `ast::has_test_items`), so every
`selftest/*.phg` passes `phg check` and diagnoses clean in both editors; the outline lists each test.
`run`/`transpile`/`build` and the bundle gate keep rejecting the item. Two sibling defects fell with
it: `phg check --json` called the RAW checker (no prelude injection — an injected-prelude program came
back as `unknown function \`Secret\``), and the loader's `resolve_item` ended in a named catch-all so a
`test` body in a library file was never mangled (DEC-356 class). Pinned by `pipeline_tests.rs`,
`lsp/tests_test_mode.rs` and `tests/mtest.rs`; six sabotage mutations verified red. The history below
is kept because "FIXED" was claimed twice before it was true.


**Not caused by S3.4** — recorded because it was found there. `phg test <file>` runs a `<check>`
pseudo-test that calls `crate::checker::check_tests(&unit.program)` directly
(`src/cli/test_runner.rs:90`). That is the RAW checker: no prelude injection, no intrinsic/variant
import resolution, no DI/Db desugar. Every symbol that exists only in an injected prelude is therefore
unknown to it.

```console
$ phg test web_only.phg          # a file that `phg run` and `phg check` both accept
web_only.phg :: <check> ... FAILED
    type error at 12:3: unknown identifier `Http`                     [E-UNKNOWN-IDENT]
    type error at 12:14: unknown function `ServeConfig`
    type error at 12:14: `new` is only for constructing a class or enum variant
    type error at 12:30: a named argument (`name: value`) is only allowed in a call's argument list
```

[Verified 2026-08-28: identical output from `target/release/phg` built at `6145a64d`, i.e. before the
S3.4 change — this predates it.]

**This is exactly the hole DEC-252 closed for the LSP and left open here.** That row's own words:
the old direct `checker::check` call "produced a wall of spurious `E-UNKNOWN-IDENT`s on injected-type
programs". `src/lsp/mod.rs:534` was routed through `cli::front_end_diagnostics`; `phg test` was not,
so `phg check` ≡ LSP holds while `phg check` ≢ `phg test`.

**Blast radius is wider than `Core.Http`**: any program importing an injected module — `Core.Http`,
`Core.Database`, `Core.Secret`, `Core.DI`'s `inject<T>()`, `Core.Runtime.EntryKind` — cannot be
`phg test`ed at all, and the failure is reported as the user's type error rather than as a tooling
gap. Note the cascade in the sample above: three of the four messages are consequences of the first,
so the output badly misdirects.

**PARTIALLY FIXED 2026-09-02 — and the first write-up of this said "FIXED", which a milestone panel
disproved the same day. Of the two gaps it found, ONE remains (the LSP); the item-desugar gap was
closed later the same day by CD-31. Both are listed, the closed one struck through, because the
sequence is the point: "FIXED" was claimed twice before it was true.**

1. ~~**The LSP still calls the non-test path**~~ **CLOSED (DEC-486, above).** A file containing `test` items —
   including every `selftest/*.phg` this repo ships — reports `E-TEST-OUTSIDE-TESTS` in VS Code and
   JetBrains on lines `phg test` accepts. Invariant 17's 100% rule and DEC-252's "same pipeline, never
   diverge" are violated in the direction OPPOSITE the one just fixed, and the parameter that would
   close it now exists and is simply not threaded there.
2. ~~**The item-level desugars skip `Item::Test`.**~~ **CLOSED 2026-09-02 (CD-31).** It was proven
   with byte-identical bodies — clean in `function main()`, `E-INJECTED-VARIANT-BARE` in
   `test "…" { }` — and it was indeed a DEC-356 exposure. Widening that ruling to `Item` turned up
   five further LIVE defects, four of them crashes and one an Invariant-1 spine break; nine item
   walks now carry explicit arms, `item_leaves!()` exists, and the DEC-356 ratchet covers the parent
   files. `selftest/injected_preludes.phg` exercises the `resolve_variant_imports` arm through
   `phg test` and goes red if the arm is stubbed back out. See CD-31 + its addendum.

**What IS fixed:** prelude injection, so injected-prelude TYPES resolve under `phg test`.

The sizing note below was right that it is not a call swap — the fix threads a
test-mode flag through the SHARED pipeline rather than giving test mode a pipeline of its own, since a
second pipeline would recreate the very divergence being closed. `checker::check_resolutions_mode` and
`cli::check_and_expand_tests` are the two new entries; the runner calls the latter. `phg check` ≡ LSP ≡
`phg test` now holds by construction.

Guarded by `a_test_file_using_an_injected_prelude_type_is_checked_through_the_front_end`
(`tests/mtest.rs`) and by `selftest/injected_preludes.phg`, which is a real Invariant-9 surface: every
import in it reaches a type that exists only because a prelude was injected. Sabotage-verified —
pointing the runner back at the raw checker turns exactly that test red and leaves the other eight
green.

One thing the fix did NOT change, checked rather than assumed: `EntryKind` is injected only as the
attribute-argument surface for `#[Entry(kind:)]`, so `EntryKind k = EntryKind.Web;` is `E-UNKNOWN-TYPE`
under `phg test` — and identically under `phg check`. The agreement is the property; it is simply
visible on a rejection instead of an acceptance.

*(Original sizing note, kept because it was accurate:)* `check_tests` allows `test` items, which
`check_and_expand`'s path does not, so routing through the front end needs the test-mode flag threaded
rather than the call simply swapped.

## LOADER-ALIAS-EXPORT — a `public type` alias in a library package cannot be imported (P2, 2026-09-02)

Found while probing DEC-486's loader arm, NOT caused by it. The loader's Pass-1 index
(`src/loader/assemble.rs`, the `match item { … _ => continue }` that fills the function/type tables)
registers functions, classes, enums, interfaces and traits — never `Item::TypeAlias` — so a library
package that declares `public type Boxes = List<Box>;` exports nothing under that name:

```console
$ phg run main.phg          # main.phg: `import Lib.Boxes;`  Lib/Boxes.phg: `public type Boxes = List<Box>;`
main.phg: package `Lib` exports no member `Boxes` — no such function, type, or sub-module [E-IMPORT-UNKNOWN]
```

[Reproduced 2026-09-02 on the debug binary.] Consequently `resolve_item`'s `TypeAlias` arm (the
alias TARGET is not mangled either) has never been reachable across packages; both halves are one
fix — index the alias in Pass 1 and resolve its target like a field type — and belong to the same
slice. Aliases inside `package Main` are unaffected (expanded by `check_and_expand`, Invariant 5).

## DOCS-STALE-SPEC-PATHS — 35 references still point at spec files archived in July (found 2026-09-02, PRE-EXISTING)

Found by the post-Slice-3 consolidation's own zero-stale sweep, and **not caused by it** — verified
stale at `cf6875db`, i.e. before that work started.

Fourteen specs were folded into UNIFIED-SPEC on 2026-07-03 and 2026-07-16 and their originals moved to
what is now `docs/archive/specs/`. **35 references across the repo still spell them as
`docs/specs/<name>.md`**, a path that has not existed for weeks. The heaviest are
`2026-06-27-dependency-policy.md` (8 files) and `2026-06-21-php-parity-and-beyond.md` (6).

**Why it was not fixed in the same pass.** The consolidation's Part 7 check covers the files THAT
consolidation moved. ⚠ Correction 2026-09-02: that check said "all 18 resolve cleanly" and a milestone
panel falsified it — four BACKTICK citations of the old relative `archive/` directory survived inside
`UNIFIED-SPEC.md` (lines 9, 1735, 1797, 2540), covering `2026-07-14-core-db.md` and
`2026-07-15-core-mail.md`, which ARE in the moved set. They resolved before the move and did not after,
so that was a regression the sweep caused, not July debt. Now repointed. The sweep missed them because
it looked for markdown links and path-prefixed strings, not bare backtick directory citations. These 35 are older debt, and most sit inside
historical CHANGELOG entries and frozen research reports where a mechanical repoint edits the record
rather than a pointer. That is the same reason a 2026-07-25 review finding was left naming the broken
anchor it had found: a finding that is silently corrected inside itself stops making sense.

**The fix, when someone takes it:** the target files all exist at `docs/archive/specs/<name>.md`, so
it is a mechanical `docs/specs/` → `docs/archive/specs/` rewrite for these fourteen names. Decide per
file whether a historical document should be repointed at all, or left as a record of what the path
was at the time — that judgment is the actual work, not the substitution.

## PRELUDE-ALIAS-COLLISION — FIXED 2026-09-02 (DEC-459 built): prelude-internal bindings are isolated from user imports

**FIXED.** Every `import Core.Native.X as A;` a Core prelude declares is rebound at injection under
`A#prelude` — `#` is not an identifier character, so no user token can spell it — and the set is computed
over every fragment (the serve fragment calls `NativeHttp.registerServe` through the request fragment's
import). The injection's already-present check compares path AND alias, so a user `import Core.Native.Http
as Raw;` no longer drops the prelude's import; a user alias spelled `NativeHttp` binds the user's module
only; and `NativeHttp` / `NativeInput` / `NativeUri` / `NativeDebug` are unknown identifiers in user code
(panel F6, nothing in the wind). The by-name containment arm in `ladder.rs` was removed with its test
flipped. Pinned by `tests/prelude_isolation.rs` (repro runs on both backends) and `tests/serve.rs`; three
sabotages red, the corpus gates byte-identical through the change. The prelude-line diagnostic rendering
this entry also described (carets drawn against the USER's file for an injected line) is a separate P3,
recorded in the readiness plan §5e. History below.


**Reproduced, not inferred.** A `Web` program that imports the raw HTTP natives under any alias other
than `NativeHttp` — and actually uses it — fails to type-check, with every diagnostic pointing into
the INJECTED PRELUDE:

```phg
import Core.Native.Http as NH;      // any alias but `NativeHttp`
import Core.Http;
// … a Web entry whose handler calls NH.parseQuery("a=1") …
```
```
type error at 50:5:   unknown identifier `NativeHttp`   [E-UNKNOWN-IDENT]
type error at 84:41:  unknown identifier `NativeHttp`   [E-UNKNOWN-IDENT]
type error at 89:25:  unknown identifier `NativeHttp`   [E-UNKNOWN-IDENT]
type error at 122:12: unknown identifier `NativeHttp`   [E-UNKNOWN-IDENT]
```

Lines 50/84/89/122 are **prelude** lines. The user's file is a fraction of that length, so the spans
name code they cannot open, and nothing in the output says the cause is their own alias. Spelling the
alias `NativeHttp` type-checks clean [both verified 2026-09-02 against `target/release/phg`].

**Mechanism.** `src/cli/http_serve_prelude.rs` deliberately does not re-import `Core.Native.Http` — it
relies on the sibling `http_request_prelude` fragment's `import Core.Native.Http as NativeHttp;`,
because prelude imports are program-wide once injected and repeating it would be a second, drifting
declaration of the same alias. A user import of the same module replaces that binding with THEIR name,
and the prelude's own references to `NativeHttp` then resolve to nothing.

**Pre-existing, and the trigger surface is now wider.** The mechanism predates DEC-331 Slice 3, but the
serve prelude added more `NativeHttp` reference sites, so more of them fire. Note also that
`E-IMPORT-NATIVE-MEMBER` actively RECOMMENDS the whole-module import spelling that reaches this.

**Masked in the common case:** if the user's aliased import is never used, `E-UNUSED-IMPORT` fires
first and the collision never surfaces — which is why this looks rarer than it is.

**NOT fixed here, and deliberately so.** The real fix is to make prelude-internal bindings immune to
user import aliasing, and that is a change to the import model, not a patch: it decides whether
injected preludes get an isolated binding namespace, and it sits in the same territory as
§span-collision (prelude/user span keys). Self-ruling it would be exactly the kind of user-visible
design decision Invariant 15 reserves for the developer, so it is **queued as an adjudication**
alongside the post-Slice-3 batch rather than guessed at.

**Interim guidance:** import the raw module as `NativeHttp`, or reach the natives through the friendly
`Core.Http` surface. (Since 2026-09-02 a `Core.Native.Http` import also refuses to transpile — see the
ladder gate in `src/cli/ladder.rs` — so the friendly surface is the supported path in both senses.)

## FIXED — BENCHMARK-SKIPS-LADDER-GATE: `phg benchmark --vs-php` and the playground reached the PHP emitter without the native-only refusal (PRE-EXISTING, surfaced 2026-09-02 → fixed 2026-09-02)

**FIXED 2026-09-02 (harness-trust step 1, panel round-3 C7/C8/F1).** Both ungated paths now refuse
with the ladder's own code, pre-expansion like every other caller: `cli::transpile_source` is the
single-source chokepoint (`cmd_transpile` and the playground's `transpile_json` both call it — the
playground can no longer emit-then-execute a native-only program behind its parity badge), and
`benchmark --vs-php` gates the raw program before `parse_checked_reified`, so a `Core.Database` program
is `E-TRANSPILE-DB` instead of "transpile divergence, exit 0". The plain `phg benchmark` (no PHP leg) is
deliberately NOT gated. Pinned by `playground::tests::transpile_json_refuses_a_native_only_module_like_the_cli_does`
and `cli::benchmark::tests::vs_php_refuses_a_native_only_module_before_emitting_anything`; the ladder
header now counts FOUR callers. The record below is kept as the history of the defect.


**Not caused by the `Core.Native.Http` row** — found while sweeping every emit path for it, and it
applies to all five native-only modules equally, so it long predates that change.

Three callers refuse before emitting: `cmd_transpile`, `transpile_program` and `build_php` all run
`ladder::reject_native_only_transpile` first. **TWO do not** — `src/cli/benchmark.rs` and, found by the
2026-09-02 milestone panel, **`playground/src/lib.rs`'s `transpile_json`**, which is worse than the
benchmark leg: the playground EXECUTES the emitted PHP under php-wasm and renders a Phorj-vs-PHP
*agreement badge*, so Invariant 14's hard error degrades into an "outputs differ" warning on a shipped
user-facing surface rather than a refusal. `src/cli/benchmark.rs` does not — it calls
`crate::transpile::emit(prog)` directly to build the PHP leg it times against. So benchmarking a
program that imports a native-only module produces PHP carrying placeholder helpers rather than the
`E-TRANSPILE-<FEATURE>` refusal the other three give.

**Severity P3, and the reason is reachability, not correctness.** The output is never shipped or
compared for byte-identity — it is fed to `php` for a timing sample — and a benchmark of a
`Core.Database`/`Core.Mail`/`Core.Native.Http` program would fail loudly on the undefined helper
rather than diverge silently. No such benchmark exists in the repo. It is recorded because "every
emit path is gated" is the kind of claim that should be true or written down as not-yet-true, and
because a future reader adding a sixth ladder row would reasonably assume the sweep was complete.

**Fix when touched:** call the gate at the head of `benchmark.rs`'s PHP-leg construction, same as
its three siblings. One line; deliberately not bundled into the A0 fix, whose scope was the spine
break.

## CONFORMANCE-FIXTURES-FOR-SLICE3-CODES — the eight new diagnostic codes have zero conformance fixtures (tracked ratchet debt, recorded 2026-09-02)

`codes_in_conformance` read 25 before the DEC-331 Slice 3 arc and 25 after, while the arc added eight
new codes (`E-NO-ENTRY-FOR-ROLE`, the four `E-SERVE-TLS-*`, and siblings). All eight ARE asserted by
tests and ARE covered by `phg explain` — the surface-ratchet's `codes_asserted` floor rose with them.
What they lack is a conformance FIXTURE.

This is inside the ratchet's tracked-debt design, not a hole in it: the floor holds at 25 and cannot
regress, and the 2026-08-31 milestone panel recorded the gap as a fact rather than a defect. It is
written here so the next conformance batch adds them deliberately instead of the debt being silently
absorbed. Queue with that batch; do not backfill in isolation.

## TRANSPILE-NS-REFLECT-TABLES — the two `get_class()`-keyed helper tables are UNGATED on the namespaced path (found 2026-08-23, DEC-455.11)

**Severity: unknown, and that is the issue.** `__phorj_reflect_of` (`Core.Reflect`) and
`__phorj_debug_enums` (`Debug.dump` of an enum) look their static tables up by the **string**
`get_class($v)` returns. Under namespaced (project) emission `get_class` returns `Main\Color_Green`,
while the table key is built from the bare Phorj name — so the lookup reads like it must miss, which
would render an enum as a plain object instead of `Color.Green`.

**What is actually established, and what is not.** The mismatch is [Inferred] from reading
`runtime_tables.rs` and `runtime_php.rs`, **not measured** — do not repeat it as fact. What IS
verified: **no example project exercises either table.** `phg transpile examples/project/shapes/src/main.phg`
emits neither helper, because both are gated on use, and no project example uses `Core.Reflect` or
dumps an enum [Verified 2026-08-23: grepped the emit, zero hits for both names].

So the coverage hole is the certain part and the divergence is the suspected part. The next slice
here writes the probe first (a project that dumps a cross-package enum), reads the result, and only
then decides whether there is a bug to fix.

**Measured 2026-09-05 (`examples/project/reflectdump/`):** `__phorj_reflect_of` was already
namespace-safe — its table is keyed by the mangled class name and `get_class` matches it directly;
`methods`/`interfaces`/`parents` are byte-identical on all three legs. `__phorj_debug_enums` was NOT:
the PHP leg printed `Acme\Color_Green {}` where both native legs print `Acme\Color.Green`. Fixed by
keying the row by the FQN the emitter declares (no strip at lookup — `Acme\Color_Green` and
`Other\Color_Green` would strip to the same leaf and one would take the other's enum name).
**Latent, recorded not fixed:** `__phorj_class_name` DOES strip at lookup and carries exactly that
two-package leaf collision; no example reaches it today.

**Why `use \Main\…` aliasing does not cover it:** the DEC-455.11 fix binds *names*; these two sites
compare *strings*. Sites that strip the namespace prefix explicitly — `__phorj_round_mode`,
`__phorj_class_name`, and the `Secret` redaction in `__phorj_debug_render` — are already
namespace-safe [Verified: read in the emitted PHP].

## PERF-closures-never-jit — a closure is NEVER JIT-compiled, however hot (found 2026-08-01, DEC-434)

The JIT hot hook lives at exactly ONE call site: `src/vm/exec.rs:504`, inside the `Op::Call` arm. It is
absent from `Op::CallValue` (`:972`, calling a first-class function value) and from
`Vm::call_closure_value` (`src/vm/closure.rs`, the path every higher-order NATIVE uses). So the body of a
`List.map` / `filter` / `reduce`, of `FileSystem.forEachLine`, and of any `f()` on a function value runs on
the interpreter forever. `PHORJ_JIT_EXPLAIN=1` prints nothing for such a program — not a decline, but no
attempt.

Measured on `forEachLine` over 40,000 lines (fixture excluded, so this is the read alone): **2,806 Ir per
line, of which 48.68% (1,366 Ir) is VM closure machinery** — `exec_op` 19.1%, `run_until` 10.6%,
`call_closure_value` 5.4%, `Value` stack traffic 10.7%, `do_return` 2.9%. The actual line scan
(`memchr`) is **4.9%**. Half the cost of reading a line is calling the one-expression closure.

This is why HOFs split so sharply on the scoreboard: `listfilter` 8.0x, `listmap` 7.2x and `mapfilter` 5.2x
have bespoke JIT **verticals** that bypass the closure entirely, while `fsforeachline` (no vertical) loses
3.4x. The verticals treat the symptom one native at a time.

**MEASURED FOLLOW-UP (DEC-434.2): hooking the closure path would achieve NOTHING today.** Compiled as JIT
entries, a capturing lambda declines with `"capturing entry (deferred)"` and a non-capturing one with
`"entry return kind Unknown"` — a closure only has known operand kinds in the context of its CALL SITE, and
the entry boundary throws them away. That makes the per-native vertical strategy design-forced rather than
a stopgap, and makes kind-specialized closure entries (monomorphization keyed on
`(closure_fn_idx, arg_kinds)`) the principled fix.

**NOT RULED** — options and their trade-offs are in DEC-434 and DEC-434.2. Byte-identity is unaffected; this is a speed
cliff, like PERF-throws-kills-jit below, and the two compound in any fallible higher-order code.

## PERF-throws-kills-jit — a FALLIBLE CALL anywhere in a function takes the WHOLE function off the JIT (found 2026-08-01, DEC-431)

**Measured, three ways, same program.** A hot integer loop — `acc = acc + (i * 3 - 1)`, 5,000,000
iterations, the exact `intadd` bench body:

| shape | time |
|---|---|
| loop alone (the `intadd` bench) | **3.43 ms** |
| loop + a call to an INFALLIBLE prelude method (`String.length`) | **1.90 ms** |
| loop + a call to a FALLIBLE one (`FileSystem.writeText(…)?`) | **773.83 ms** |
| the same, with that one call HOISTED into a separate function | **2.42 ms** |

So a single fallible call in the same function as a hot loop costs **~320x**, and moving that one line
into another function recovers all of it. Nothing about the loop changed.

**Root cause.** JIT eligibility is transitive over the `Op::Call` graph: `Compiled::compile_unboxed`
compiles the callee set reachable from the entry, and if any member is not compilable the whole graph is
declined. The fallible prelude method is not compilable, so the CALLER — including a hot loop that has
nothing to do with it — is interpreted. Verified from the disassembly: `work`'s loop is plain int ops and
the only other instruction is `Call(16) -> FileSystem::writeText/3`.

**Why it matters more than the number suggests.** `throws` is not exotic — the checker REQUIRES it for
any fallible call, so every function that touches the filesystem, a database, the network or a lock
declares it. Any hot loop in such a function is interpreted. This is invisible: the code type-checks,
the output is byte-identical (Invariant 1 holds — this is purely a speed cliff), and nothing warns.

**Workaround, until it is ruled:** keep hot loops in their own function and hoist fallible calls out of
it. Verified above (773.83 ms -> 2.42 ms).

**DIAGNOSE IT: `PHORJ_JIT_EXPLAIN=1 phg run <file>`** (added 2026-08-01, DEC-431.2) prints every hot
function the JIT declined and why. On this shape it prints `work — Unsupported("unboxed Const Some(Unit)")`
plus the two prelude declines; on the hoisted version it prints nothing.

**MECHANISM CORRECTED (DEC-431.2) — read that entry, not just this one.** The first blocker is the caller's
OWN `Const(Unit)` (the dummy receiver for a prelude-class static), not transitivity; supporting that alone
buys nothing, because every prelude-class static also declines on its own un-whitelisted `CallNative`; and
the fix DEC-431 recommended (bail to the VM at the call site) is REFUTED — code 5 re-executes from `ip: 0`,
so the hot loop would be paid twice.

**How it was found, because the path matters.** Profiling the `fsforeachline` loss (0.30x): 97% of the
callgrind profile was `memcpy`, and 14.0 of the 14.18 BILLION instructions turned out to be the bench's
own `fixture()`, not the read under test. `fixture()` builds a string in a loop and then writes it, so it
declares `throws` — which put it on the interpreter, where string append is quadratic (see
PERF-vm-concat-quadratic below). The bench had been paying that since it was written.

**NOT RULED — the fix is a design decision** (register: DEC-431). The obvious candidates, none chosen: make
the fallible prelude methods compilable; stop letting an un-compilable callee disqualify a compilable
caller (compile the caller and bail to the VM at that call site only); or warn at compile time when a hot
loop sits in a declined function. A `fallibleloop` bench is deliberately NOT added yet: its ratio would be
~0.005 and would measure a compiler limitation rather than a feature, distorting the geomean. Recorded
here instead of hidden — and stated so rather than silently omitted.

## PERF-vm-concat-quadratic — `s = s + x` in a loop is O(n^2) off the JIT (found 2026-08-01, DEC-431) — **VM FIXED 2026-09-05 (DEC-431 B, an implementation choice per DEC-463)**

**Fixed on the VM, by a lookahead rather than a new `Op`.** At `Op::Concat(2)`, when the NEXT op is
`SetLocal(k)` and the left operand is the very `Rc` that slot `k` holds, the slot's reference is about
to be overwritten anyway — so the VM takes it (leaving `Unit`), which makes the stack copy unique, and
appends in place (`PhStr::append_in_place`, the JIT's own path). Nothing executes between the two ops
and a two-`Str` concat cannot fault, so the placeholder is never observable; a self-append (`s = s + s`)
holds a third reference and simply declines to the copying path. Invariant 3's three exhaustive
matches are untouched because there is no new variant. Measured on `bench/micro/strappend` at 20 000
lines, `--no-jit`, core-pinned, on a loaded box (same box, same binary lineage, before/after):
**425 ms → 18 ms**; the JIT path is unchanged (~1.5 ms) and the tree-walker, deliberately not
touched (Invariant 2 — the oracle stays simple), still measures **464 ms**. Proven to FIRE, not merely
to be fast: `vm::tests::accumulator_append_runs_in_place_and_counts` asserts ≥250 in-place appends on a
300-line loop, and `examples/guide/string-accumulate.phg` pins the aliasing cases on all three legs.
**Still open:** the tree-walker's quadratic append (by design, the oracle), and DEC-431 A (the JIT cliff).

`PhStr::concat(a, b)` always allocates a fresh buffer and copies BOTH sides. It cannot do better as
called: the bytecode for `body = body + x` is `GetLocal(1); Const; Concat(2); SetLocal(1)`, so at the
`Concat` op the accumulator's `Rc` is ALIASED — the local slot holds one reference and the stack copy
another — and `Rc::get_mut` can never succeed. Every iteration therefore re-copies the whole accumulator.

Measured, same program, 5k / 10k / 20k lines:

| backend | 5 000 | 10 000 | 20 000 |
|---|---|---|---|
| JIT | 0.66 ms | 1.18 ms | **2.33 ms** (linear) |
| VM (`--no-jit`) | 18.1 ms | 72.2 ms | **492.1 ms** (quadratic) |
| tree-walker | 18.2 ms | 69.1 ms | **494.8 ms** (quadratic) |

211x apart at 20k. The JIT is amortized because its inline concat ladder appends into a uniquely-owned
arena slot; the VM and the tree-walker have no equivalent. `--no-jit` is documented as a byte-identical
escape hatch — it still is, but it is unusable on this idiom.

**Now benched:** `bench/micro/strappend` (added with this entry) measures the DEFAULT (JIT) path at
**0.48x** — phorj ~2.1x behind PHP's `.=`, an honest bounded loss with a solid 7%/5% spread. The existing
`strbuild` bench does NOT cover this: it resets the accumulator at 512 bytes, so it never grows and
reports a 2.06x WIN. That blind spot is why this went unmeasured.

**NOT RULED.** A fix needs the accumulator to be unaliased at append time — e.g. a `TakeLocal`-style op
emitted for the recognized `x = x + e` shape, which is a new `Op` variant and therefore Invariant 3's
three exhaustive matches plus tree-walker parity work. Ladder and alternatives: DEC-431.

## LIFT-USING — a lifted `try`/`finally` is not raised to `using` (2026-07-31; was LIFT-TRY)

**LIFT-TRY is BUILT.** `try`/`catch`/`finally` is now in the lift subset: the lift AST has
`PhpStmt::Try` + `PhpCatch`, the parser reads all four real shapes (root-qualified `\RuntimeException`,
a UNION `catch (A | B $e)`, PHP 8's variable-less `catch (T)`, and `try`/`finally` with no catch), and the
printer emits the phorj equivalent. A lifted draft re-parses — asserted, not eyeballed.

**What remains, deliberately.** A PHP `try { … } finally { $h->close(); }` lifts as the `try`/`finally`
the source actually wrote; it is NOT raised to `using`. That is a SHAPE-RECOGNITION decision rather than
a printing one — the lifter would have to conclude that a particular try/finally *is* a scope guard, and
guessing wrong would rewrite the meaning of code it does not understand. A test pins the current
behaviour so it cannot drift silently
(`lifter_tests::a_try_finally_lifts_as_itself_and_is_not_raised_to_using`).

If it is built, the rule must be exact: only a `finally` whose SOLE statement is a `close()` on the
variable the `try` guards, and a plain try/finally must keep lifting as itself.

**`throw` is now BUILT too** (2026-07-31), including the qualified `new \RuntimeException(…)` that real
PHP writes — that spelling had been a LEX error, so it could not even be read. PHP 8's throw-as-an-
EXPRESSION (`$x = $y ?? throw new E()`) stays refused: lifting it wrongly would move where the throw
happens.

**The exception TYPES are now mapped — DEC-421 is BUILT** (2026-08-01, superseding what this paragraph
used to say). Phorj ships a standard error taxonomy (`Core.ErrorModule`: `RuntimeError`, `LogicError`,
`MathError`, `TypeMismatchError`, `InvalidValueError`, `IoError`) and the lifter maps PHP's builtin
exception classes onto it in both `catch` and `throw new` position, emitting the member imports the
draft needs. A lifted `catch (\RuntimeException $e)` now type-checks with NO hand edits — asserted, not
eyeballed (`lift::lifter::exceptions::tests::a_lifted_catch_of_a_php_builtin_type_checks_with_no_hand_edits`).
An exception class with no honest counterpart keeps its own name and gets a `// CANNOT LIFT:` note.

## LIFT-THROWS — a lifted `throw` needs its `throws` clause added by hand (2026-08-01)

Phorj has **checked exceptions** and PHP does not. So a lifted function whose body throws has nothing a
`throws` clause could be derived FROM, and the draft stops at `E-THROW-UNDECLARED`:

```
type error at 22:9: `InvalidValueError` is thrown here but neither caught nor declared
  [E-THROW-UNDECLARED]
  hint: add `throws InvalidValueError` to the enclosing function, or wrap this in `try`/`catch`
```

[Verified: `phg lift examples/lift/errors.php > /tmp/e.phg && phg check /tmp/e.phg` reports exactly
three of these, one per `throw`, plus one unrelated `Output.print(int)` type error — see LIFT-ECHO-INT
below.] This is a diagnostic pointing at the exact
statement with the exact fix, not a silent wrong answer — the draft names real types and the human adds
one clause per throwing function. `examples/lift/errors.phg` is that draft, hand-finished.

**Why it is not simply inferred.** The analysis itself is mechanical (which literal `throw`s escape the
enclosing `try`), but making a draft that *checks* needs three more things, and each is a
draft-visible design choice rather than a derivation:
  1. **Transitive propagation.** Declaring `throws E` on `f` makes every call to `f` an
     `E-CALL-UNHANDLED` — so the lifter must also thread `?` through the intra-file call graph.
  2. **`?` is all-or-nothing.** `?` propagates EVERY error the callee declares, ignoring any enclosing
     `try`; a bare call inside `try` must have all of them caught right there. "Handle one, propagate
     the rest" has no one-step spelling, so the lifter must choose which shape to emit (see the second
     `catch` in `examples/lift/errors.phg`, which exists for exactly this reason).
  3. **`main`.** It can declare `throws`, or the lifter can synthesize a wrapping `try`/`catch`. Two
     visibly different drafts.

Recorded as a PENDING question in the register rather than self-ruled (Invariant 15). Out of scope for
DEC-421, which was ruled as the type MAPPING.

## LIFT-CAST-FIDELITY — a lifted `(int) $s` / `(float) $s` on a STRING is strict where PHP is lenient (noted 2026-09-05)

`(T) e` lifts to `e as T` (Lane R-3). For the numeric-source pairs (`int` → `float`, `int`/`float` →
`string`, …) the as-matrix conversion is total and transpiles back to the same PHP, so the round
trip is exact. For a STRING source the matrix types the result as fallible — `s as int` is `int?`
and parses the whole string — while PHP's `(int) "12abc"` yields `12` and `(int) "abc"` yields `0`.
The draft therefore carries an `int?` where the PHP had an `int`, and `phg check` reports the
mismatch at the first arithmetic use rather than the lifter guessing a lenient parse. The
`// lifted (verify)` header covers the review; this entry names the specific divergence so it is
not mistaken for a lifter bug. `(bool)` on a string follows PHP's truthiness through
`Conversion.asBool` and is exact.

## LIFT-ECHO-TERNARY — a ternary in an `echo` argument lifts to an `if` inside a string interpolation, which does not lex (P1, found 2026-09-07)

```php
echo $l->isBlocked() ? "blocked\n" : "allowed\n";
```
lifts to
```phorj
Output.print("{if (l.isBlocked()) { "blocked\n" } else { "allowed\n" }}");
```
which fails at the LEXER: `unexpected '}' in string (no matching '{')`. The draft does not merely
mis-say something — it does not tokenise.

**Cause**: Lane L's echo rule wraps a non-string, non-bare-variable argument in ONE interpolation so
it stringifies. A PHP ternary lifts to a phorj `if`-expression, and an `if`-expression is not a valid
interpolation body — the inner `"` and `}` close the string early. The rule is right for the
arguments it was written for (`echo $n;`, `echo $o->count();`) and wrong for any argument whose
lifted form contains a brace or a quote.

**Found by RUNNING an example, not by reading one** — `examples/lift/enums.php` used the ternary and
its lifted pair was accepted by the lift, by `phg check`'s file read and by the formatter's pair
test, because none of those three runs the program. `tests/differential.rs` is what caught it, and
only because the example carries an `#[Entry]`. That is the general lesson and it is the second time
this week: a lift example without an entry is a lift example that is never executed.

**Scope**: any `echo <expr>` whose lifted form is not a plain value. A ternary is the common case;
a `match` expression would be the same shape.

**The fix worth building** (Lane L, not taken here to keep the enum change reviewable): decide the
wrapping on the lifted expression's SHAPE, not on the PHP argument's — an expression that already
yields a string, or one containing a brace, is emitted as a bare argument rather than interpolated.
Until then a ternary inside `echo` needs a hand edit in the draft.

## LIFT-ARRAY-CALLBACKS — two loud edges of the `usort` / `array_map` lift (noted 2026-09-13, scout row 5f)

`usort($xs, $cmp);` lifts to `xs = xs.sortWith(cmp);` and `array_map($f, $xs)` to `xs.map(f)`
(`src/lift/lifter/array_fns.rs`). Both edges below fail `phg check` loudly. Neither is a silent
divergence.

- **A PARAMETER target.** `usort($words, …)` on a parameter lifts to a reassignment, and a phorj
  parameter is immutable, so the draft reports `E-ASSIGN-IMMUTABLE`. A lifted `$param = …` gets the
  same result. Fix the draft by copying the parameter into a local first.
- **An associative array.** The lifter records `import Core.List` without knowing the receiver's
  type. An `array_map` over a declared `array<string, int>` lifts to `m.map(f)` on a `Map`, and
  `phg check` reports `type Map<string, int> has no method map`. Swapping the draft's import to
  `import Core.Map` makes it check and run, and `Map.map` keeps the keys, as PHP does
  [Verified 2026-09-13 on the release binary].

## LIFT-DISCARD — a call written for its side effect lifts fine, then fails `phg check` (noted 2026-09-05)

PHP discards a statement's value silently, so `$logger->info('x');` and `$t->add(3);` are ordinary
statements. phorj requires the result of a non-`void` call to be used: the lifted `t.add(3);` is
`E-UNUSED-VALUE`, with the hint to bind it or prefix `discard`. The draft therefore lifts, and the
refusal arrives at check time rather than at lift time — which is the right place for it, but it
means a fluent API called for effect needs a hand edit.

Why the obvious fix was not taken: `discard` IS accepted on a `void` call (measured — a `discard
noise();` where `noise(): void` runs clean), so emitting `discard` for every statement-position call
would always be CORRECT. It would also put `discard` in front of every lifted `echo`, which is
noise in every draft to remove one refusal in a few. The rule worth building is the typed one — emit
it only where the callee's declared return is not `void`, which the lifter knows for a class in the
file it is lifting.

## LIFT-ECHO-INT — `echo <non-string>` lifts to a `Output.print(int)` type error (noted 2026-08-01) — **FIXED 2026-09-05**

**Fixed:** in echo position a non-string expression lifts to an interpolation (a `.`-chain flattened into one,
a call wrapped, int/bool literals as the text PHP prints; a string literal and a bare variable stay as written); `tests/lift_roundtrip.rs` now carries an
`int_echo` sample instead of avoiding the case. Outside `echo`, `.` still lifts to `+` — an int operand
there remains a type error in the draft; stated, not hidden. Original entry follows.

PHP's `echo` coerces; phorj's `Output.print` takes a `string`. So `echo halfOrZero($n);` lifts to
`Output.print(halfOrZero(n));` and `phg check` reports *"`Output.print` argument 1 expects `string`,
found `int`"*. [Verified: the fourth diagnostic from the LIFT-THROWS command above.]

Long-standing, and already worked around rather than fixed: `tests/lift_roundtrip.rs` says its samples
"echo a STRING … raw int echo is avoided on purpose". Naming it here so the workaround stops reading as
coverage. The fix is a lift-side conversion (`Output.print("{e}")`, or `Conversion.toString(e)`) chosen
by the lifted expression's type — which the lifter does not currently track, hence a slice rather than a
one-liner.

## No CONSTANT FOLDER — an attribute with a computed argument cannot be re-emitted into PHP (found 2026-08-05, DEC-437)

phorj has no constant folder at all. That is normally invisible, but DEC-437 gave it a user-visible edge:
PHP parses attribute arguments as CONSTANT expressions, so `#[Tag(1 + 2)]` cannot be re-emitted — `1 + 2`
lowers to `__phorj_checked_add(1, 2)`, and a function call there is
*"Fatal error: Constant expression contains invalid operations"*, which kills the whole FILE before any
output. [Both verified under php-8.5.8; `#[Tag(1 + 2)]` also type-checks clean, so the shape is reachable.]

The attribute is therefore not emitted, and the PHP output says so
(`// phorj: \`#[Tag(…)]\` not re-emitted — an argument has no PHP constant form`). Disclosed, never silent.

**The fix is a constant folder**: fold an attribute's arguments at compile time and emit the literal
(`#[Tag(3)]`), which is exactly faithful — an attribute argument is compile-time metadata, so folding it
changes nothing. It also removes a second piece of conservatism: a CONCATENATION argument (`"a" + "b"`) is
refused today even though PHP's `'a' . 'b'` IS a valid constant expression, because the gate admits no
operator at all rather than trying to tell the safe ones from the helper-lowering ones.

**Not a regression** — before DEC-437 no attribute reached PHP at all.

## ❌ RETRACTED (2026-08-05) — "`phg check` rejects an enum member as an attribute argument" was MY BUG, not the checker's

**The claim was false and is withdrawn.** I reported that `#[Painted(Colour.Red)]` fails with
*"unknown identifier `Colour`"* and filed it as a checker gap. It does fail — but so does
`Colour c = Colour.Red;` in an ordinary function body [Verified], because `Colour.Red` is not valid phorj
in ANY position: construction is `new`-mandatory (Invariant 12 / `E-NEW-REQUIRED`). The correct spelling
is `new Colour.Red()`, and it type-checks clean in attribute position [Verified].

I wrote invalid phorj in my own test, did not check whether the same expression failed elsewhere, and
attributed my error to the checker. The lesson worth keeping: *before filing a gap in component X, run the
same input through a path that does not involve X.* One extra command would have caught it.

**What the mistake was hiding — a REAL bug, in code I had just shipped.** Because the test used a shape
that cannot exist, it passed against an emitter arm that could never fire: `php_const_arg` matched
`Expr::Member` (bare `Colour.Red`), so EVERY enum-valued attribute fell silently through to
"no PHP constant form" and was not re-emitted. Fixed by matching the real shapes — a construction `Call`,
and `Expr::New`, which still wraps it here (see the next entry). Now verified end to end: reflection on the
transpiled output constructs the attribute and its enum field (`Painted c=Colour_Red` under php-8.5.8).

## `Expr::New` REACHES the transpiler inside an attribute argument — Invariant 5's claim is not true there (found 2026-08-05, DEC-437)

Invariant 5 says compile-time-only sugar is expanded OUT of the AST before any backend, and
[`Expr::New`]'s own doc comment states "the interpreter/compiler/transpiler never see it". Both are FALSE
for attribute arguments: neither `unwrap_new` (`src/checker/rewrite_new.rs:50`) nor `qualify_variants`
(`src/checker/qualify_variants.rs:46`) walks `attrs` — each visits function bodies and class members only
[Verified by reading both item walks].

**The latent hazard.** `transpile/expr.rs` carries
`unreachable!("Expr::New is unwrapped before transpilation")`. Nothing routes an attribute argument through
the ordinary expression emitter today (DEC-437's gate is the only reader, and it unwraps `New` itself), so
there is no live panic — but one careless `emit_expr(attr_arg)` would panic the compiler on valid user
code. That is the same class as the `html"…"`-in-a-tuple panic Invariant 3 was widened for.

**NOW GUARDED (2026-08-05, DEC-449).** The hazard was recorded but untested. `tests/attribute_transpile.rs`
::`attribute_arguments_are_expanded_and_never_panic_a_backend` pins the three shapes that could reach a
backend — a nested `new`, an alias-typed foldable argument, and an `html"…"` argument (declined with the
disclosure, which is what keeps the `unreachable!` unreached). A future `emit_expr(attr_arg)` now fails a
test instead of shipping.

**The root fix** is to make the desugars walk attribute arguments so the invariant is actually true. It is
not a one-liner: every attribute-consuming desugar (`desugar_di`, `desugar_config`, `desugar_router`, the
`#[Entry]` reads) inspects attributes STRUCTURALLY, so each would have to be re-verified against the
rewritten shapes, and desugar ORDER starts to matter. Recorded rather than attempted inside an unrelated
slice.

## ✅ FIXED (2026-08-05, LIFT-ATTR) — the PHP lifter was blind to EVERY PHP 8 attribute (found 2026-07-29, DEC-417)

**Was:** `src/lift/lexer.rs` treated `#` as a PHP line comment and skipped to end of line. PHP 8
attributes are spelled `#[...]`, so **every** attribute in a lifted file was silently swallowed as a
comment — `#[\Deprecated]`, `#[\Override]`, and any framework attribute (routes, DI, ORM mappings,
validation). [Verified before the fix: `phg lift` on a PHP file whose function carried
`#[\Deprecated(message: "use shout")]` emitted the function with no attribute and no warning.] A lifted
draft lost annotation-carried semantics with no diagnostic — and for frameworks that put routing or
mapping in attributes, that is the most meaningful part of the file.

**Fixed by:** a `PTok::AttrOpen` token (`#[`, distinct from a bare `#`, which is still a comment),
attribute groups on top-level declarations in the parser, name RESOLUTION in the lifter, and printing on
classes as well as functions (the printer emitted function attributes only, which is how class
attributes stayed invisible). `examples/lift/attributes.{php,phg}` + `examples/lift/README.md` carry the
worked example; `src/lift/lifter_tests_attrs.rs` pins the resolution rules.

The name is resolved the way PHP resolves a class name — `use` map, then the current namespace, `\` for
the root — and only then spelled for phorj: root `Attribute`/`Deprecated` → the canonical `Core.Runtime.*`;
a class in the file's own package → the BARE leaf (a single-file compile keys classes bare, so
`#[App.Meta.Tag]` matches nothing and is `E-ATTR-TARGET`); anything else → the FULL path, because phorj
matches a built-in attribute as a segment-boundary SUFFIX and a Symfony `#[Route("/home")]` lifted bare
would bind to `Core.Http.Route` — checking clean and meaning something else.

This also satisfies Invariant 17's "lift updated in the same change" for DEC-417's `#[Deprecated]`: PHP's
own `#[\Deprecated(message:)]` now maps onto phorj's `#[Deprecated(message:)]`.

> **Ordering correction (2026-08-04, LIFT-NS), kept for the record.** This was NOT the first blocker for
> framework code. `namespace` and `use` were in the lifter's `UNSUPPORTED_KW` and were hard parse errors,
> so a Symfony / Laravel / Doctrine file failed at the PARSER before attributes were ever reached.
> LIFT-NS fixed that first; this entry was the *next* blocker.

**What remains (deliberate, refused loudly — not silently dropped):**

- an attribute on a **method, property, class constant, parameter, enum or enum case** is a lift REFUSAL
  with the position named. phorj allows `#[…]` on a top-level `function` or `class` only
  (`E-ATTR-TARGET`), and `#[ORM\Column]` on a property *is* the meaning of that line — so a Doctrine
  entity still does not lift, but it now says why instead of quietly losing its mapping. Widening
  phorj's own attribute targets is the follow-on that unblocks it;
- an **unqualified** name equal to one of phorj's eleven built-in attribute names (`#[Route]`,
  `#[Config]`, … in a file with no namespace and no `use` for it) is refused: phorj resolves the
  unqualified name to the built-in, so emitting it would mean something different;
- **arguments are never rewritten**, so `#[Attribute(Attribute::TARGET_CLASS)]` lifts to a marker the
  CHECKER rejects (`E-ATTRIBUTE-ARGS` — phorj's target restriction is not implemented yet) rather than
  the lifter quietly dropping the restriction. Implementing `#[Attribute(targets:, repeatable)]` in
  phorj is what makes a framework's own attribute *declarations* lift clean;
- an attribute naming a class not present in the lifted file (every framework attribute) emits the
  qualified path and the draft reports `E-UNKNOWN-ATTRIBUTE` — the same open dependency as LIFT-NS's
  imports: **project-aware lifting**.

## ✅ FIXED (2026-07-19, `a355c342`) — 🔴 was P0: the example byte-identity GLOB was a NO-OP: `all_examples_match_between_backends` skipped ALL 201 examples

⊳ **Follow-up closed 2026-09-02 (panel K4):** all three corpus gates now tally RUN/SKIP by reason,
floor the RUN count (195 / 190 / 18) and require the skipped set to equal an explicit expected list in
both directions, so this class of silent skip fails with the file named.

**Severity: P0 — the primary enforcement of Invariant #1 (byte-identity spine) over the example
corpus has been DEAD since the DEC-191 `#[Entry]` migration.** Measured: `all_examples_match_between_backends`
skips **201/201** examples, **runs 0** (`differential: SKIP (impure/quarantined)` for every file). The
companion `all_examples_transpile_and_match_php` shares the root cause (both use `uses_impure_native` +
`collect_phg`; it completes in ~0.05s).

**Root cause [Verified: 0 RUN measured]:** `uses_impure_native(src)` (tests/differential.rs) tests
`src.contains(&format!("import {m}"))` for each impure module `m`. Since DEC-191, EVERY example imports
`Core.Runtime.Entry` (the `#[Entry]` attribute). `Core.Runtime` is an impure module (exit/monotonicNanos/
memoryBytes). The substring `"import Core.Runtime"` is contained in `"import Core.Runtime.Entry"` → every
`#[Entry]` example is misclassified impure → quarantined → never byte-identity-tested. It is a SUBSTRING
bug (the same class as the memory-noted "sweep-batch-1 substring hole"), now catching the whole corpus.

**Blast radius of the BUG (not the fix):** examples added/changed since DEC-191 were never glob-gated.
Confirmed one already-broken example: `examples/guide/strings-ext.phg` (missing `import Core.String`,
introduced 90015c91 this session) — it fails `phg run` yet the suite stayed green because the glob skipped
it. Named `agree_out_php` tests (e.g. `deque_double_ended`) still gate their features; only the auto-glob
over the corpus is dead.

**Correct fix (per-MEMBER granularity, NOT a Core.Runtime special-case):** quarantine on a WHOLE-module
impure import (`import Core.Runtime;`) or a member-import of an IMPURE member — but NOT a member-import of a
PURE member. `import Core.Runtime.Entry` (pure marker) must NOT flag; `import Core.Time.Duration` (pure
ctor) must NOT flag while `import Core.Time.Instant` (reads clock → impure) MUST. Under-flagging is a NEW
failure mode: whole-module `Core.Time`/`Core.Random`/`Core.Process`/`Core.File`/… examples must STILL skip
(non-deterministic), or the glob goes flaky.

**Status: ✅ FIXED (2026-07-19, `a355c342`).** `uses_impure_native` now parses each import line and
classifies per-MEMBER: a whole-module impure import (`import Core.Time;`) or an impure-member import
flags; a pure-member import (`Core.Runtime.Entry`, `Core.Time.Duration`) does not. Impure native members
come from the registry; impure PRELUDE classes are an explicit small set (`Core.Time.{Instant,Date}`).
Measured: 201 SKIP → **8 SKIP, 0 RUN → 139 RUN**; the 8 remaining skips are correctly non-deterministic
(Time/File/Random/stdin/fs). Reviving surfaced exactly ONE hidden-broken example — `strings-ext.phg`
missing `import Core.String` (fixed `bb39af6f`) — and one TIER1 gap, `ucwords()` (added to TIER1_PHP;
core/always-available). Full gate green (2250 tests, clippy both legs, release built). See memory
`example-glob-noop-since-dec191`. Note: `uses_impure_native` has THREE callers (the fault-parity leg
+ the interp ≡ VM glob + the transpile glob — differential.rs:198/1595/2751), all revived by the shared-fn
fix. ✅ FOLLOW-UP DONE (2026-07-19): the SIBLING `uses_unavailable_gated_module` shared the same
`src.contains("import {m}")` substring pattern for feature-gated modules — converted to the per-line
whole-token parse (for a GATED module the WHOLE module is absent, so any import under it — whole or
member — flags; a name-prefix-sharing module like `Core.MailFoo` does not). 2252 green, no regression.
No other callers of the substring pattern remain (grep-confirmed).

> **⚠ 2026-07-16 FULL REOPEN AUDIT — this file was fully re-verdicted.** Every row was reopened;
> 17 rows are STALE (superseded by later shipped work) and 8 new flags were raised and ruled.
> The authoritative current-state record + all rulings (DEC-239…267) live in
> `docs/research/2026-07-16-full-reopen-audit.md` §D2 and `docs/research/full-audit/raw/C-decisions.md`.
> The AUDIT BUILD QUEUE (ordered) is in `docs/plans/MASTER-PLAN.md` §0.2. Individual stale rows
> below are corrected as their build slices land; until then, cross-check against the audit report.


> **⚠ 2026-07-18 — recent-DEC doc-drift + a run≠tree-walker divergence (DEV SWEEP OWED).** Autonomous
> session findings; safe living-showcase/example/comment instances were FIXED (2026-07-18: `src/main.rs`
> comments, example READMEs, `FEATURES.md` rows 70/94). The remaining items touch governing/policy docs
> or need a design call, so they are flagged for a coordinated dev pass (Invariant 15), not autonomously
> rewritten. One consolidated punch-list — grep the retired names on a healthy box:
>
> 1. **CLI command renames left stale refs (DEC-113).** `fmt→format`, `bench→benchmark`, `lex→tokenize`,
>    `disasm→disassemble` — the old names are dead verbs (`phg -h` confirms; they print usage). Fixed in
>    the example docs; sweep the rest.
> 2. **interp/VM labels stale/inverted.** The CLI merged the backends: **`phg run` = the bytecode VM**,
>    **`phg run --tree-walker` = the interpreter (oracle)**; there is **no `phg runvm` subcommand**. Docs
>    still name a literal `phg run` and/or label `phg run` as "the interpreter". The shorthand
>    "`interp ≡ VM ≡ PHP`" (the spine's *name*, ~800 refs) is benign — NOT the target. Misleading literal /
>    inverted instances: `docs/INVARIANTS.md` (intro + built-binary row), `CONTRIBUTING.md`, `CLAUDE.md`
>    (Invariant 1), `.github/ISSUE_TEMPLATE/bug_report.md` (`phg run -e`), `KNOWN_ISSUES.md`
>    (`phg run --dump-on-fault`). Fixed the internal `src/main.rs` comments already.
> 3. **DEC-282 manifest retirement left stale refs.** Retired: `phorj.toml`, `[require]`, `phorj.lock`,
>    `phg vendor` (compiler never touches the network now). Fixed `FEATURES.md` (was self-contradictory,
>    rows 70 vs 94). Remaining: `SECURITY.md` (calls `phg vendor` "the only command that touches the
>    network" — since DEC-316 the network commands are `phg add`/`install`/`update`/`remove`), `CLAUDE.md` Invariant 10 (same), the "Transitive deps /
>    `phg vendor` fetches" row below (moot), `conformance/README.md` ("a `phorj.toml` is a project" — now
>    src/-root walk-up), `docs/adr/0005-offline-only-vendor.md` (mark superseded by DEC-282).
> 4. **`run ≠ run --tree-walker` divergence — "no entry point".** Running a no-`#[Entry]` file (e.g. a
>    project library leaf) renders `compile error: …` on the VM vs `runtime error: …` on the interpreter —
>    identical message, different STAGE prefix (Invariant 1 "identical failure behaviour"). The differential
>    misses it (runs project ENTRIES, not leaf sub-files). Two defects: (a) the message is DUPLICATED in
>    `src/compiler/program.rs:117`, `src/interpreter/mod.rs:347`, `src/interpreter/coop.rs:158` (the coop
>    copy is SHORTER — Invariant 4 single-source violation); (b) the stage differs. Recommended (dev call —
>    classification is a judgment): single-source the string; classify "no entry point" consistently — it
>    is a pre-execution LOAD condition (the program compiles + type-checks; nothing runs), so a distinct
>    load-error stage or "compile error" on BOTH is more accurate than the interpreter's "runtime error"
>    (an Invariant-2 tension: the oracle's prefix is the less-correct one here). Not autonomously changed.

Phorj is pre-1.0. This page lists current limitations and known rough edges. Most "limitations" are
**deliberate scope boundaries** — features that are *planned* (see [ROADMAP.md](ROADMAP.md)) rather
than broken. The key property is that out-of-scope constructs are **rejected cleanly** (a type or
parse error, non-zero exit) — never a crash.

## CRAFT-2026-07-20 — alignment-pass craftsmanship flags (developer to triage; from the lift/transpile/LSP audit)

Batched per the developer's "flawless" directive; each has a location + recommendation. These are the
best-practice/craftsmanship findings the alignment audit surfaced (coverage gaps are in M-gap-matrix §4.13).

- **CRAFT-1 — file-size (Invariant 13) burn-down** (figures at 2026-07-19 audit time: 90 files over the
  500 HARD cap, 174 over the 300 soft cap, of 386 src files; **as of 2026-07-28: 66 src files over the
  hard cap, size-gate fails=0, 72 grandfathered baseline rows**). RATCHET-frozen by `scripts/size-gate.sh`
  (pre-push) with the breaches grandfathered in `scripts/size-baseline.txt` (may only shrink; new files capped at 500). This is the
  burn-down backlog. Worst offenders (sizes at audit time; `src/jit/analyze.rs`,
  `src/ext/database/natives.rs`, `src/jit/handles.rs`, and `src/cli/explain.rs` have since been
  M-Decomp-split into directories): `src/jit/analyze.rs` 3196 (39 fns + 3 impls — NOT a single-dispatcher
  exemption, a genuine split candidate), `src/checker/desugar_db.rs` 3144, `src/jit/tests/verticals.rs` 2423,
  `src/ext/database/natives.rs` 2360, `src/jit/handles.rs` 2280, `src/cli/explain.rs` 1998, `src/jit/emit_unboxed/mod.rs`
  1987. M-Decomp burns these down as it reaches them.
- **CRAFT-2 — ✅ RESOLVED: transpile gated-helper registration consolidated** — the `HelperGates`
  sub-struct landed (`src/transpile/gates.rs`, 86 `uses_*` fields — all of them; 0 remain on
  `Transpiler`), closing the scattered 3-touch DRY smell this entry recorded (83 bool flags + 78
  set-sites at audit time).
- **CRAFT-3 — one AT-RISK dead-gate (the DEC-191 bug class): `interop_projects_refuse_to_run_and_match_php_golden`
  (`tests/interop.rs:144`)** early-returns on empty collection instead of asserting a seed count, so it silently
  passes green if the interop project(s) ever lose their `phorj.toml` marker. All OTHER corpus-iterating gates
  were audited and have seed guards. Recommend replacing the `if projects.is_empty() { return; }` with a hard
  `assert!(!projects.is_empty(), …)` like its sibling at line 103.
- **CRAFT-4 — LSP advertises a capability it doesn't fulfill + completion dies mid-edit.** The server advertises
  `completionProvider` with a `.` trigger (`src/lsp/mod.rs:436`) but has NO member completion, and `completion()`
  (`:261`) is parse-dependent: it returns `[]` on incomplete input (e.g. `Output.` mid-type) — useless exactly
  when completing. Fix is scheduled in the LSP build slice (parse-tolerant completion + member/import/project).
- **CRAFT-5 — stale "286 natives" figure** repeated across this file (PERF-native-call-in-loop) and M-gap-matrix.
  Real count is **492 all-features / 465 default** (see C-decisions §2026-07-20 AUDIT CORRECTION). Bench coverage
  is therefore 40/465 (~8.6%), not 40/286. Correct at each touch.

## RICHREQ-2026-07-24 — rich Request v1 build limitations (DEC-331 slice 2; all recorded, reopenable)

0. **6C-hardened (2026-07-24, all fixed in the same slice):** the multipart PHP twin now mirrors
   the Rust oracle exactly — a UTF-8 gate on the part head (F1), RFC-7230 OWS trim (space+htab
   only, not PHP `trim()` nor Rust `str::trim()`) (F2b), and a `[; \t]` boundary char class (not
   PCRE `\s`) (F2a); `Request.fake`/`rebuild` now CR/LF-guard the method AND target, not just
   header name/value (F3 — the rebuild path is no longer an injection primitive via `fake`'s
   target). Locked by `rich_request_multipart_agrees_on_all_legs` — 3-leg parity over the
   well-formed multipart path, the non-UTF-8 reject, AND a > 256 KiB SPILL round-trip (the first
   PHP-leg exercise of the tempnam/file_put_contents/file_get_contents twin — deterministic because
   the temp PATH never surfaces to phorj, only the read-back length does) — plus the extended CRLF
   `agree_err_php`. No differential-coverage gap remains on the slice.
1. **Spill temp files outlive the process** (each up to `maxBodySize`, 8 MiB unless raised) — on the native legs, spilled bodies (> 256 KiB) are
   written to one owner-only `phorj-spill-*` directory per process under the OS temp dir (since 2026-10-08; they
   were `<pid>`-named files in the shared temp dir before), addressed by deterministic in-process handles
   (never by path, Inv 10). Nothing deletes them, mid-run or at exit (corrected 2026-10-08: this
   entry used to say process exit cleans up, which it never did); the OS tmp reaper is the only
   cleanup today, so request bodies stay on disk until it runs. Slice 3's serve loop should clean per-response. The transpiled PHP leg uses
   `tempnam(sys_get_temp_dir(), 'phorj-spill-')`, which creates each file atomically with mode 0600.
   **Handles outlive the request on the native legs** (found 2026-10-08, close panel round 5). The spill list is
   thread-local, and a `phg serve` worker thread serves many requests without clearing it. So the integer handles
   keep counting across requests, and an earlier request's body stays readable from a later one through a forged
   `new RequestBody(b"", n)` (the constructor is public). With several workers the same handle names different bodies
   depending on the worker, while the PHP twin starts at 0 per request. It is not reachable without the app's own
   code forging a handle. The fix (clear the list per request, or make the handle unforgeable) is queued with plan
   row 5.
2. ~~**`ServeConfig.maxBodySize` is INERT under serve**~~ — **FIXED 2026-12-10**: the configured cap
   reaches the framing (413 above it) and the body stash, both ways (lowered and raised). A raised
   cap costs what it allows: the framing holds a body up to the cap in memory per worker, and a
   spilled body up to the cap stays on disk (item 1). The entry as it stood (SERVE-MAX-BODY-SIZE-INERT,
   queue § C, P1 proposed; re-read 2026-12-09): the setting is range-checked (`src/serve/settings.rs`
   `validate`) and then never passed on: the framing (`src/serve/framing.rs`) caps a request at its
   own hard-coded `MAX_REQUEST` (8 MiB, head+body) and answers **413** above it (the truncation
   described here before was fixed: a declared body over the cap is no longer served). So a program
   that LOWERS the cap, e.g. to 64 KiB, still accepts bodies up to 8 MiB. The eager
   oversize→null→400 branch of `Request.parse` is still reachable only via `Request.fake`/direct
   `Request.parse`. The fix passes the configured cap to the framing, so the 413 fires at it.
3. **Superglobal lift mappings deferred** — the lifter recognizes no `$_GET`/`$_POST`/`$_FILES`/
   `getallheaders()` today (verified), so spec §4's "where already recognized" is vacuously
   satisfied. A faithful mapping needs an ambient→parameter transform (the enclosing function must
   gain a `Request` param) — a design slice of its own.
4. ~~**`Response`-side CRLF is unguarded**~~ — **FIXED 2026-07-29 (DEC-363).** The slice had hardened
   only the REQUEST rebuild path (fake/withers fault on CR/LF) while `Response.withHeader` and
   `Cookie.render` still interpolated unchecked — the actual outbound injection sink, and a
   request-smuggling shape rather than mere response splitting. The guard now lives in the phorj
   prelude (`HeaderSafety` in `src/cli/http_header_prelude.rs`), so all three legs reject CR/LF/NUL — and `:`
   in a name — identically by construction; `HeaderSafety.isValidName`/`isValidValue` ship (the
   ruling's `Http.isValidHeaderName` spelling was never built, CD-12) so a
   handler can return a clean 400 for user-derived input. Rule:
   `docs/specs/UNIFIED-SPEC.md#response-side-header-injection-guard`. (This entry said "build queued"
   until 2026-09-02 — stale for over a month.) **Correction 2026-10-08 (audit A1):** the 2026-07-29 fix
   guarded the builders and `Cookie` only; the public constructor `new Response(status, body, lines)`
   (and `status()`, which re-constructs from the stored lines) still put raw lines on the wire, and
   an empty `lines` list emitted a second blank line, ending the head before the body. `serialize()`
   now checks every line (`HeaderSafety.requireLine`) and ends the head with exactly one blank line;
   tests `dec363_the_public_constructor_cannot_bypass_the_guard`,
   `an_empty_header_list_serializes_one_head_terminator`. Still accepted, none of them needing CR/LF
   and all outside DEC-363's ruled set (panel 2026-10-08; whether to widen it is PENDING as DEC-568):
   a raw line with no `:` at all; a raw line starting with a space or tab, which an obsolete
   line-folding parser joins to the previous header; and a handler-supplied `Content-Length` or
   `Transfer-Encoding` line, which `serialize()` emits after its own `Content-Length`, so a proxy
   may frame the body differently from the client. The per-line scan on the serve path is
   unmeasured — **perf OWED** (DEC-365). ~~Separately, `Response.reason()` names only 200/400/404, so
   any other status serializes as `Internal Server Error` (e.g. `HTTP/1.1 302 Internal Server
   Error`).~~ **FIXED 2026-12-07 (SERVE-REASON-PHRASE):** `Response.reason` names every code of the
   IANA registry by its RFC 9110 name (`HTTP/1.1 302 Found`), and an unregistered code has an empty
   phrase (`HTTP/1.1 299 `); test `response_reason_names_every_registered_status`. A status outside
   100..599 is still written as given (SERVE-STATUS-RANGE, PENDING DEC-607).
4b. ~~**P2 SECURITY-HARDENING — the DEC-316 PM git path carries none of the retired vendor path's
   argument hardening**~~ — **FIXED 2026-07-29 (Q28 / DEC-414).** `src/pm/fetch.rs` now rejects the
   injection shapes before spawning git (`ext::`/`file::` remote helpers case-insensitively, a leading
   `-` on the url or ref, empty values), passes `--` on `clone`, sets `-c protocol.ext.allow=never` on
   every invocation, and scrubs the inherited `GIT_*` environment. 6 tests, each verified to FAIL with
   the guard neutered. Residual (not a regression, recorded for a future hardening pass): the helper
   check is a DENYLIST — an allowlist of `https`/`ssh`/`git`/`file` transports plus bare paths would be
   stronger still.

## STACKDEPTH-deep-member-chain — pathological deep left-associative expressions SIGABRT the checker (PRE-EXISTING, surfaced 2026-07-25 DEC-337 review)

**Severity: P2 — pathological adversarial input only; no real program hits it.** A deeply nested
left-associative expression — a member chain `a.a.a.…` (~50–100k+ segments), and the same shape in
any position — overflows the native stack and aborts (`SIGABRT`, `thread 'main' has overflowed its
stack`) during `phg check`/`run`. Reproduced: `discard a.a.…(200k).a;` in an ordinary function body
aborts, exactly like `#[Entry(kind: a.a.…)]` does — it is NOT entry-specific.

**Root cause [Verified: reproduced + traced].** Member access is parsed ITERATIVELY (a postfix loop
in `src/parser/exprs/climb.rs`), so a long chain is built without tripping the parser's
`MAX_NEST_DEPTH`. Several checker passes then walk expressions with per-segment native recursion and
NO depth guard — notably `src/checker/enforce_injected.rs` `walk_expr` (the `Expr::Member { object,
.. } => self.walk_expr(object)` arm, run first via `src/cli/pipeline.rs` `enforce_injected_discipline`).
The main checker's `check_expr` DOES guard at `MAX_EXPR_DEPTH` (`src/limits.rs`), but attribute args
are never `check_expr`'d and `enforce_injected` runs before it, so the guard is bypassed. `limits.rs`
already documents this left-associative-chain class as a known limitation.

**DEC-337 relationship (NOT a regression).** DEC-337 made the entry `kind:` an injected member
expression, so `#[Entry(kind: EntryKind.Cli)]` now flows through these walkers like any member
expression — at the SAME depth threshold as ordinary code, no entry-specific lower bound. The DEC-337
commit additionally made `flatten_dotted_path` (`src/ast/entry.rs`, the `kind:` reader) iterative,
removing one such recursion on that path; the general `enforce_injected`/expr-walker recursion is
pre-existing and unchanged.

**Fix (deferred — general robustness slice, not DEC-337).** Add a shared depth guard to (or make
iterative) the checker's expression walkers (`enforce_injected::walk_expr` first; audit
`qualify_variants`, `rewrite_html`, `collect`, and the recursive `Drop` of the deep AST), bailing
with a clean diagnostic at a bound consistent with `MAX_EXPR_DEPTH` instead of overflowing. Tracked;
awaiting prioritisation.

## F-032 — overloaded interface-method visibility not checked at declaration — **FIXED 2026-07-30 (DEC-379)**

> **CLOSED.** `E-IFACE-VIS` now keys on the overload that CONFORMS, via a per-overload visibility
> vector index-aligned with the signature set (`ClassInfo::method_overload_vis`), so the
> `overloads == 1` guard is gone. The text below is the AS-FOUND analysis, kept as the record —
> **two of its claims did not survive reproduction:**
> - It called this *"NOT a soundness/security hole"*. It was one: `phg check` accepted a `private`
>   conforming overload and all three legs called it through a plain interface-typed receiver.
>   DEC-379 re-rated it a soundness bypass and ordered it done early.
> - It said the PHP leg *"fatals at the class declaration"*, making this an interp≡VM-vs-PHP break.
>   It does not. Overloads are emitted as `greet__ovl_N` **with no visibility modifier** (⇒ public
>   in PHP) plus a dispatcher, so the PHP leg accepted it too and printed the same output — all
>   three legs agreed. That means it was purely a soundness hole with NO parity component, and it
>   also means the transpiler still drops per-overload visibility (recorded as CD-28).

`E-IFACE-VIS` (DEC-251(c) — a class implementing a public interface method as private/protected is
rejected) fires only when the class provides a **single overload** of the method. `method_vis` records
only the first-declared overload's modifiers, so on an overload SET the checker cannot identify *which*
overload satisfies the interface; checking the first would false-reject valid code (a `private m()`
beside a conforming `public m(int)`). The overloaded case is therefore deferred at DECLARATION time.
**Residual divergence (rare):** a class implementing a public interface method via a private-conforming
overload, accessed through a plain `I`-typed receiver (`I x = new C(); x.m(...)`), is accepted and
dispatches to the private method on interp/VM, whereas transpiled PHP fatals at the class declaration —
a interp ≡ VM-vs-PHP break in this narrow shape. NOT a soundness/security hole (the single-overload common
case — the actual intersection-bypass enabler — is fully closed; intersection access-site enforcement
covers the `I & C` path). Full fix = track per-overload visibility so the conforming overload's
visibility is the one enforced. Low priority (overloaded + interface + reduced-visibility is rare).

## PERF-jsonround — structural perf loss vs C `json_decode`/`json_encode` (FLAGGED 2026-07-18, DEC-294)

The `jsonround` macro-bench is a **documented, arithmetic-backed structural loss** (~0.3–0.4× vs
PHP), and it is the ONLY micro/macro-bench that is a genuine loss (every other is WIN or parity as
of 2026-07-18). Cause: Phorj's `Json` is a **typed ADT** — `Json.parse` allocates one `Rc<EnumVal>`
per JSON node — whereas PHP's `json_decode($doc, true)` yields a **bare nested array** with zero
per-node objects. Measured: parse ALONE = ~205ms (allocation-bound — proven proportional to node
count: a 1-node doc = 74ms, the 9-node doc = 205ms), which already exceeds PHP's ENTIRE round-trip
(~153ms). So no amount of match/build/stringify optimization can flip it — the floor is the parse
allocation. Within-representation wins already taken (DEC-293: scalar-node interning + alloc-free
encode) moved it 0.28×→0.32× but cannot cross the floor. **The flip requires a lazy/compact Json
value** (materialize ADT nodes only on `match`); that is GREENLIT (DEC-294) as a fresh-context,
spine-sensitive slice (~15 runtime deconstruction touch-points + a new `Value` variant — byte-identity
is invariant #1, so it is not rushed). Not a correctness issue; interp ≡ VM≡PHP output is byte-identical.

## PERF-native-call-in-loop — non-JIT'd native calls lose 3–50× to php builtins in hot loops (FLAGGED 2026-07-19; PERVASIVE)

Surfaced by the 2026-07-19 micro-suite expansion (List higher-order + linear search), then CONFIRMED
PERVASIVE by the Map/Set/Math/String expansion (28→40 of 286 natives benched). Pinned vs `php:8.5-cli`+JIT
(the big losses are far enough from 1.0 to be real despite box noise):

| bench | phg vs php | | bench | phg vs php |
|---|---|---|---|---|
| `listmap` | **7.9× WIN** (JIT vertical) | | `setcontains` | **0.02×** (~50× slower) |
| `setintersection` | **1.58× WIN** | | `maphas` | **0.03×** |
| `mapget` | **1.08× WIN** | | `mathmax` | **0.03×** |
| `listreduce` | 0.27× | | `mapkeys` | **0.07×** |
| `listfilter` | 0.22× | | `mapvalues` | 0.08× |
| `listcontains` | **0.02×** (~44×) | | `mapmerge` | 0.10× · `stringcontains` 0.11× · `mapmap` 0.30× · `setdifference` 0.40× |

Only `List.map` (JIT vertical), `Set.intersection` and `Map.get` (enough work/call to amortize dispatch)
win; the rest lose 3–50×.

**Root cause [Verified].** The JIT special-cases ONLY `Core.List.map`; every other stdlib native called
in a hot loop runs the general VM→native dispatch (~188 ns/call measured for `listcontains`: 564 ms /
3 M calls) vs php's ~4 ns/call C builtins (`in_array` 12.8 ms / 3 M). Higher-order ones (`filter`/
`reduce`) add a per-element re-entrant VM closure invocation on top. The pattern is GENERAL + PERVASIVE:
**phg wins where the JIT applies (map, index, arithmetic, dispatch, match, alloc, strings) and loses
3–50× on arbitrary stdlib native calls in tight loops.** Honest answer to "are we faster than php across
the stdlib": NO in hot loops over non-JIT'd natives. (Real programs rarely loop-call a native millions of
times, but WIN-OR-FLAG / Invariant 18 flag it regardless.)

**✅ FIX LEVER #1 — SLICE FAST-PATH MEASURED + COMMITTED (2026-07-19).** The `NativeEval::Pure` slice
fast-path in `vm/exec.rs` (read args as an in-place stack SLICE via `pop_n_start` + `truncate` instead of
`split_off`, which heap-allocs an argc-Vec every call — truncate BEFORE the `?` so a fault leaves the exact
stack the old path did; the re-entrant arms HigherOrder/Capturing/Reflective keep `split_off` since they
borrow `&mut self`) is now **measured and committed**. The prior "unmeasured at load 6–9" caveat is closed:
measured **core-pinned + interleaved** (`taskset -c 7`, before/after adjacent in time, core7 ~99% idle
despite aggregate load ~3 — per-core idle, not load-average, is the real gate) across TWO independent runs.
Result = a **stable 2.5–12% VM improvement on every measured Pure native** (6 sampled: mapkeys −9…−12%,
maphas/mapmerge/mapvalues/listcontains/setcontains −2.5…−5%; generalizes to all Pure natives by the shared
`CallNative` dispatch mechanism — [Inferred]), with the JIT winners (listmap, mapget) flat (±3%, within
noise — they don't ride the Pure dispatch path so their flatness confirms the signal) — no regression. Lifts ALL pure natives at once for zero per-native work. It does NOT flip the php
losses (listcontains still ~560ms vs php's ~13ms C `in_array`) — those need the deeper lever below — but it
is a genuine, byte-identical (full `--all-features` gate + PHP oracle green) same-binary win. The deeper
lever (per-op JIT verticals like map's) is the audited `unsafe` island — dev-driven, not delegated.

**Root cause [Verified].** The JIT special-cases ONLY `Core.List.map`; every other stdlib native called
in a hot loop runs the general VM→native dispatch (~188 ns/call measured for `listcontains`: 564 ms /
3 M calls) vs php's ~4 ns/call C builtins (`in_array` 12.8 ms / 3 M). Higher-order ones (`filter`/
`reduce`) add a per-element re-entrant VM closure invocation on top. So the pattern is general: **phg
wins where the JIT applies (map, index, arithmetic, dispatch, match, alloc, strings) and loses 3–44×
where it does not (arbitrary stdlib native calls in tight loops).** This is the honest answer to "are we
faster than php across the whole stdlib" — NO, not in hot loops over non-JIT'd natives. (Real programs
rarely call `contains` 3 M times in a loop, but WIN-OR-FLAG / Invariant 18 flag it regardless.)

Recorded honestly in `bench/micro-baseline.json` (map WIN-armed; filter/reduce/contains LOSS-armed for a
future win). **Two fix levers (GREENLIT, fresh-context, JIT/VM-spine — not rushed at depth):** (a) per-op
JIT verticals mirroring the map vertical (`src/jit/analyze/` + `src/jit/`, the audited `unsafe` island)
— targeted, lifts one native at a time; (b) the higher-leverage architectural fix — reduce the general
VM native-call overhead itself (arg marshalling / dispatch), which would lift ALL ~286 natives at once.
Dev to choose. Not a correctness issue; interp ≡ VM≡php byte-identical throughout.

**✅ FIX LEVER #2 — per-op JIT VERTICALS CAMPAIGN (dev-ruled 2026-07-19, DEC-311; flip the losers one at a time):**
- **RATCHET ARMED 2026-07-19** (quiet box, load-avg 1.7, all cores 90-98% idle; `microbench-gate.sh --emit` K=7,
  core-7-pinned/interleaved): `bench/micro-baseline.json` now records maphas **1.522** and setcontains **1.024** as WINS
  (were 0.03/0.02 losses) → both are WIN→LOSS-ratchet-protected. Gate re-run at the pre-push default K=3 PASSED
  (maphas 1.516, setcontains 1.022; 26 WIN / 14 loss; 0 blocking flips; all output-identical). ⚠ **setcontains is
  marginal (1.02×) — a LOADED pre-push box could dip its best-of-3 below 1.0 and trip a spurious flip** (same boundary
  class as floatloop 1.009); re-`--emit` on a quiet box if that ever blocks a push, or the dev may bump pre-push K.
- **`Map.values`/`Map.keys` = FLAGGED (NO vertical built), verified 2026-07-20.** Byte-identity is structurally
  FEASIBLE (the `UB_TAG_FLAT_MAP` PAIR region at `base+2i`/`base+2i+1` is insertion-ordered = `m.iter()` order; a
  helper composing `rt_u_list_new`/`push_int`/`seal` would match the interpreter exactly). But TWO blockers make the
  flip not worth a standalone vertical: (1) the missing vertical itself; (2) **`List<Map>` is not JIT-eligible** — the
  `MakeList` analyze arm (`src/jit/analyze/kinds.rs`) accepts only all-`Str`/all-`Int` elements, so the shipped benches'
  `List<Map<string,int>> maps=[…]` (used to defeat php hoisting) fails the WHOLE `bench()` function → it never JITs
  (probe: hits=0 even with NO Map.values call). Fixing (1) alone leaves the shipped-bench loss (0.07×/0.08×) untouched.
  A real flip needs a **major front-end expansion** (a list-of-map `Kind` + `MakeList` arm + `Op::Index`→`StrIntMap`
  arm + boxed emit) = a DEV-RULED slice, not a vertical — AND even then the per-iteration O(N) list materialization is
  alloc-bound vs php's tuned-C `array_keys`/`array_values` ([[native-call-in-loop-overhead]]), so a WIN is not assured.
  **Campaign decision: FLAG both; `List<Map>` JIT support is a separate dev-ruled slice (Invariant 15).**
- **`Math.min`/`abs`/`sign` FLIPPED to robust WINS** (DEC-311 line, scalar-flip sweep) — `min` 2.18× (`smin`), `abs` 1.89×
  (`iabs` with an `i64::MIN`→code-5 fault-guard matching `checked_abs`, proven by 2 JIT-path tests), `sign` 2.11×
  (branchless `(n>0)-(n<0)`). All zero new unsafe, 4-way byte-identical, K=9 pinned identical:true, --all-features gate
  green (2330), armed same commit. All beat mathmax — the inline-scalar class is a clean sweep of robust wins.
- **`Math.max(int,int)` FLIPPED 0.03× → 1.69× WIN** (DEC-311 line) — inline Cranelift `smax` on two unboxed i64s
  (the 2-arg analog of the `toFloat`/`truncate` inline-scalar class), ZERO new unsafe. Byte-identical to `i64::max` =
  php `max()` by construction; non-Int operands fail closed to VM. Strongest flip in the campaign; robust (not marginal).
  4-way byte-identical, full --all-features gate green (2324), K=9 flip 1.665×, armed in baseline same commit.
- **`Map.has` FLIPPED 0.03× → 1.50× WIN** (`b2f927a4`, DEC-311) — int-keyed packed-hash probe, `rt_u_map_has` helper.
- **`Set.contains` FLIPPED 0.02× → 1.05× WIN** (FORK-D, `rt_u_set_seal` building helper) — `Set<int>` is now
  resealed as an int-keyed packed OPEN-ADDRESSED hash table (the maphas mirror: `Set<int>` ≡ `Map<int,()>`),
  probed inline in O(1). ~64× VM→JIT; 1.03–1.08× WIN vs release php:8.5-cli+JIT (docker, core-7-pinned,
  interleaved, 5 rounds; main-session re-confirmed 1.03–1.07× across 3 K=9 runs at core-7 95%+ idle); 4-way
  byte-identical (interp≡VM≡JIT≡php-8.5.8) incl. needle-0-member/absent, dedup, negatives, collision walk.
  ⚠ **MARGINAL WIN (honesty):** ~1.05× is barely above parity and FRAGILE — under core-7 contention it reads
  as a loss (measured 0.68× at 11% idle), so it only registers a WIN on a genuinely quiet core. Unlike maphas's
  robust 1.50×, php's `in_array` over a small int set is already cheap in C, so the hash + fibonacci probe
  overhead nearly cancels the O(1) benefit at this set size. Real WIN, but small-regime + load-sensitive. The building unsafe helper carries an explicit bucket-write/arena-alloc/probe-
  termination safety argument (`src/jit/handles/`). Bucket = 16B `{occupied,key}` (occupancy word SEPARATE
  from the key because an int 0 is a valid member, unlike a map's never-0 canon) — probe tests occupancy first.
  Hash = fibonacci high-bits (robust vs adversarial clustering). **FORK-D1 (dev to rule):** identity `key&mask`
  measured 1.15–1.19× (+~10pp) but degrades to O(n) on hostile int sets (all-multiples-of-a-power-of-two
  collide) — shipped the robust fibonacci default.
- **`List.contains` — FLAGGED as an ACCEPTED loss (dev-ruled 2026-07-19, structural flip-or-flag): NO vertical.**
  It is **linear-vs-tuned-C** — a `List` has no structure to exploit (order + duplicates matter), so a JIT
  vertical could only inline a linear scan, which LOSES to php's C `in_array` (the Set.contains LINEAR
  vertical, same shape, only reached 0.45×). Per the perf mandate (WIN where structural, MATCH-not-beat on
  20-yr-tuned C) + WIN-OR-FLAG, listcontains stays a documented ~0.02× loss rather than spending a
  building-unsafe cycle for a still-losing result. **STRUCTURAL FINDING (the campaign's lesson):** the
  per-op JIT verticals eliminate the catastrophic ~188 ns dispatch overhead; phorj then WINS only where it
  can hash-STRUCTURE against php's hash (maphas 1.50×), reaches PARITY where a reseal helps (setcontains
  ~1.05×), and MATCHES-or-loses on genuinely linear/alloc-bound natives vs tuned C. So the campaign is
  selective from here, not exhaustive.
- **`Map.keys` / `Map.values` (0.07×/0.08×)** — QUEUED for a measure-first assessment (FRESH context): they
  are map-structured (a flat-map walk + a flat-list build, both existing JIT machinery), so a vertical is
  PLAUSIBLY parity+ (unlike listcontains) — but it's allocation-touching, so BUILD + MEASURE before keeping;
  drop/flag if it can't reach ≥parity. `mathmax` (0.03×) similar (scalar reduce over a list). NOT auto-built.

Related: the un-benched-stdlib COVERAGE gap — only **28 of 286 natives** are perf-benched (Invariant 18
wants all with a php equivalent); these losses were hidden precisely because they weren't benched until now.

## VALIDATION-regex-trailing-newline — FIXED 2026-12-06: the 5 original `Core.Validation` preg_match predicates diverged on a trailing `\n` (FLAGGED 2026-07-19, DEC-310)

**FIXED 2026-12-06** (regression `validation_predicates_reject_a_trailing_newline_on_every_leg`): the five patterns
carry the `D` flag, like the char-class predicates; a trailing `\n` or `\r` and an inner `\n` are `false` on every
leg. The original entry follows.

The 5 original predicates (`isInt`/`isNumber`/`isAlpha`/`isAlnum`/`isHex`) transpile to `preg_match('/^…$/', $s)`.
PHP's `$` (without the `D` flag) matches at end-of-string **OR immediately before a final `\n`** — so
`isAlpha("abc\n")` is **`false` on the Rust legs** (interp+VM: `\n` is not alphabetic) but **`true` under the
transpiled PHP**. [Verified 2026-07-19: `preg_match("/^[A-Za-z]+$/", "abc\n") === 1` → `bool(true)` on
php-8.5.8.] A interp ≡ VM≡PHP byte-identity divergence (Invariant 1), latent because no example/test feeds a
trailing newline. **Not yet fixed** — the fix is a one-char-each `/…$/D` (PCRE_DOLLAR_ENDONLY) flag, exactly
what the DEC-310 char-class predicates (`isLower`…`isPrintable`) already do (they emit `preg_match(/…$/D)`
and are NOT affected). Own small slice: add the `D` flag to the 5 + a differential case with a trailing-`\n`
input proving the fix.

## F-029 — namespaced (multi-package) transpile byte-identity gaps (FLAGGED 2026-07-16, DEC-263 build; PRE-EXISTING, not introduced by DEC-263)

Surfaced while building DEC-263: two distinct **transpile-leg-only** divergences that break the
`interp ≡ VM ≡ PHP` spine (Invariant 1) for **multi-package** programs (any file in a non-`Main`
package — even a single-segment one like `Acme` — produces a `\`-bearing mangled name that flips
`self.namespaced` on: `src/transpile/program_emit.rs:214`). Both are
**latent/untested** — no multi-package example exercised an injected type or a `Debug.dump` until now
(the new `examples/project/secretdump/` gates only the DEC-263 Secret path, which IS fixed). Neither
is a plaintext/secret leak. Each deserves its own fresh-context slice.

1. **Injected types mis-namespaced as field/param types in a non-`Main` package (correctness — PHP
   TypeError).** An injected type (`Secret`, `Json`, `Option`, `Result`, …) referenced as a type
   annotation inside package `Acme` transpiles to `Acme\<Type>` (namespace-relative), but the value is
   the injected `Main\<Type>` — so PHP fatals: *"Argument must be of type `Acme\Vault\Secret`,
   `Main\Secret` given."* The Rust legs are unaffected (injected types stay bare — `resolve_type_ref`
   returns `None`, so `inst.class == "Secret"` everywhere). Root: injected types are emitted under
   `namespace Main` and cross-package references aren't fully-qualified to it. Fix direction: emit
   injected types in the GLOBAL namespace (leading `\`, like `foreign` items) and qualify all references
   to them as `\<Type>`. Repro: a `Secret<string>` field on a class in a non-`Main` package + a
   multi-package build.

2. **`__phorj_debug_render` diverges for `Main`-package bare classes/enums in namespaced mode
   (byte-identity).** The PHP twin uses `get_class($v)` (FQN) while the Rust renderer uses the bare
   Phorj class name. In namespaced mode a `Main`-package class dumps as `Foo {}` (Rust) vs `Main\Foo {}`
   (PHP); the twin's enum table `__phorj_debug_enums()` is keyed by BARE variant names, so a `Main`
   enum's variant is missed on the PHP leg too. (Cross-package non-bare classes DO match — both carry
   the FQN. DEC-263 fixed the `Secret` case specifically by matching the trailing `\Secret` segment.)
   Fix direction: render the trailing segment of `get_class` (strip the namespace) uniformly in the
   twin, and/or key the debug tables by FQN. Repro: `Debug.dump` a `Main`-package class or enum in any
   multi-package program.
   The same root reaches `Reflection.className` and `typeName` (REFLECT-CLASSNAME-MAIN-NAMESPACE, 2026-12-10):
   a `Main` class prints `Local` on the Rust legs and `Main\Local` on PHP in a multi-package project.

   Sub-note (same family, from the DEC-263 fix): the DEC-263 twin now matches the trailing `\Secret`
   segment, so a *user* class literally named `Secret` in a non-`Main` package (`Acme\Secret`) would be
   redacted on the PHP leg but NOT on the Rust legs (bare-name mismatch) — a latent byte-identity
   divergence. NOT a plaintext leak (a user `Secret` carries no `.expose()`-protected value); it dissolves
   when bug #2's general fix (trailing-segment rendering) lands. Over-redaction stays the safe direction.

## Fable overnight run — morning triage (2026-07-15/16, AUTO-RULED under bounded autonomy; every entry REOPENABLE — full rulings + alternatives in `C-decisions.md` §"2026-07-15 fable overnight run")

> The developer ruled (pre-sleep, 2026-07-15) that mid-run design questions are implemented on the
> recommended option and queued HERE for morning review. Reversing any entry = reopen the DEC row.
>
> ⚠ **CLOSED** — that protocol was scoped to the one run and is not a standing rule; Invariant 15 governs.
> Status of these entries: the register's "2026-07-15 fable overnight run" section note (annotated 2026-09-28).

- **DEC-227 · `db` is now a DEFAULT cargo feature** (+ `E-EXTENSION-DISABLED` on feature-less builds (DEC-273; formerly `E-MODULE-UNAVAILABLE`),
  + `E-TRANSPILE-DB` ladder gate). Was: stock binary couldn't run any `Core.Database` program (unknown-ident
  wall); transpile of Db programs emitted the same wall instead of a ladder error. Severity: P0 UX.
  Repro (pre-fix): `cargo build && ./target/debug/phg run examples/database/basic.phg`.
- **DEC-228 · Db streaming (item H) shipped as `RowStream` + `DatabaseStream<T>`** (hydrate-on-pull closure;
  turbofish + contextual sinks). Disclosed limit: both drivers MATERIALIZE the result set at
  `stream()` (self-referential-lifetime constraint under `#![deny(unsafe_code)]`) — the surface is
  row-at-a-time delivery + lazy hydration; true incremental stepping is a driver-internal upgrade
  (Postgres portals first). QUEUED REAL ADJUDICATION: `for (x in stream)` — the general Iterator
  protocol (Data-pillar lazy-streams) — needs your ruling on the protocol shape.
- **DEC-229 · MySQL/MariaDB driver shipped (`db-mysql`, `mysql` crate v28 `minimal-rust`) + slice-K
  Postgres array mapping** (`int[]`→`List<int>` etc. via strict `getXList[OrNull]` accessors +
  `List<scalar>` hydration fields). Footgun killed en route: `Db.withPassword` was a SILENT NO-OP on
  mysql DSNs, and a `mysql://` DSN previously fell through to the SQLite bare-path driver (creating a
  local FILE named like the DSN). Live round-trip is opt-in: run
  `PHORJ_MYSQL_TEST_DSN='mysql://developer:developer@localhost:42708/<db>' cargo test --features
  db-mysql --test db_mysql` against the stack MySQL in the morning. Temporal columns + `numeric[]`
  read via CAST/`::text[]` (documented steering, not silent).
- **DEC-230 · Core.Mail BUILT** (twin-of-Db; four transports; typed taxonomy; DKIM; ladder-gated).
  Morning items: (a) run the live legs against the stack — Mailpit
  (`PHORJ_MAILPIT_SMTP=localhost:<port> cargo test --features mail --test mail`) and MySQL
  (`PHORJ_MYSQL_TEST_DSN=... --test db_mysql`); (b) LANGUAGE GAP: constructors take NO default
  params (functions do) — SmtpConfig needed a `withAuth` factory; consider ctor defaults in the
  sugar wave; (c) implicit-TLS/`Tls::Required` config knob on SmtpConfig = queued adjudication.
- **DEC-238 · Core.DebugModule PHP twin SHIPPED — gate lifted, with the ERASED-SHAPE disclosure:** dump
  output is three-backend byte-identical on the detectable domain (scalars/strings/lists/maps/
  instances/enums/closures — conformance-pinned). DISCLOSED divergences on the PHP leg (types that
  ERASE to indistinguishable PHP shapes): a dumped `Set` renders as its list shape; a dumped
  `decimal`/`bytes` as its string shape; an int-like STRING map key (`"1"`) as an int key (PHP
  array-key coercion). Any example hitting these fails the differential loudly — nothing ships
  silently. Queued niceties: TTY-colorized rendering; `dd`/`exit` PHP semantics note (exit maps to
  PHP exit($code) — finally blocks skipped on both, matching). **Corrected 2026-12-09 (deep review, SLICE-STATE DEFECT QUEUE § E):** not matching: the tree-walker runs `finally` on `Runtime.exit` and on a fault, the VM and PHP skip it (EXIT-RUNS-FINALLY).
- **DEC-233 · Core.SessionModule SHIPPED** (TOP-20 #3; secure-by-default cookies; fixation defense;
  worker-shared store). QUEUED: (a) SessionStore contract + swappable backends (file/external —
  layered-openness v2); (b) cookie-attribute config (incl. `; Secure` auto-when-TLS); (c) the
  session_start() transpile lift; (d) SESS parity rows flip at the NEXT §4 recompute (not re-run
  tonight — recompute-at-milestone-close protocol). DEBUG TRAP found: prelude parse failures are
  SILENT (inject_core_modules skips them → "unknown type" at use sites; a keyword-collision like
  the `open` native cost a debugging round) — consider a debug_assert/loud log on prelude parse
  failure.
- **DEC-232 · Core.FileSystemModule SHIPPED** (typed filesystem; sorted listings; loud removeDirAll). QUEUED
  ADJUDICATIONS for you: (a) `Core.File` deprecation/migration (its write/delete failures are
  UNCATCHABLE faults — the pre-taxonomy era; Core.FileSystemModule is the typed successor, additive for now);
  (b) a sandboxed `new Fs(root)` scoped-filesystem instance (security v2); (c) ~~the E-TRANSPILE-FS
  lift~~ ✅ DONE 2026-07-22 (DEC-313 — the `__phorj_fs_*` emitter; FS transpiles, 3-leg parity).
- **DEC-231 · Core.HttpClientModule SHIPPED** (sync HTTP/1.1 + rustls; security defaults beyond PHP curl;
  native-only ladder). QUEUED ADJUDICATION for you: the cross-prelude ERROR-CLASS NAMESPACE smell —
  injected-class dedup means two preludes declaring the same error name silently share one class
  (wrong catch semantics); tonight's convention is name-prefixing (HttpTimeoutError/MailTimeoutError vs Db's
  bare TimeoutError). Options to rule on: (a) per-module member-error syntax (`catch (Db.TimeoutError e)`),
  (b) bless the prefix convention as the standing rule, (c) prelude-injection collision = compile
  error. Also queued: curl-mapping transpile lift; HTTP/2/pooling/cookies as future slices.
  FIXED en route: the quarantine substring hole (sweep batch 1 item 2) — Core.XSys impure modules
  now quarantine `import Core.X` programs generically.
- **PERF FLAGS (spine 8, WIN-OR-FLAG — measured pinned+interleaved vs fresh docker php:8.5-cli+JIT,
  quiet box, 2026-07-16):** the two NEW macro benches ship as honest LOSSES with anatomy:
  (1) `jsonround` **0.25×** — per-iteration Json parse→match→build→stringify. Anatomy: phorj's Json
  is an enum TREE (one Rc allocation per node, enum-payload matching) vs PHP's C json_decode into
  packed zval arrays. Levers: arena/SSO for Json nodes · a native "extract scalar by path" fast
  path (kills tree churn for the common read) · JIT coverage of enum-match pipelines (the match
  micro is 7.4× — the loss is allocation, not dispatch).
  (2) `dbwork` **0.63×** — 50 insert/iter + aggregate read on identical embedded SQLite. Anatomy:
  per-call prelude wrapping (DatabaseResult match + throw plumbing) + per-op handle Rc churn + per-row
  prepare; PDO's prepare/bindValue are thin C. Levers: statement-handle cache keyed by SQL ·
  native fast-path for the bind→exec chain (skip DatabaseResult boxing on the hot path) · JIT'ing the
  prelude wrapper bodies. All 21 original micros HOLD ≥1.0 (gate PASS, no flips, output-identical);
  baseline re-emitted with the 2 new pairs (LOSS baselines — a future improvement ratchets them).
- **SWEEP BATCH 2 (spine 7, structure + gates)** —
  (1) P1 M-DECOMP BACKLOG (Invariant 13, hard cap 1000): 10 files over cap — jit/analyze.rs 2957 ·
  <!-- CORRECTION 2026-07-19: the cap is now soft-300/HARD-500 (DEC-262), NOT 1000 — this dated
  entry predates the amendment. Under the 500 cap the backlog is ~20 files (add ext/db/natives.rs
  2360, ext/mail/natives.rs 1000, vm/exec.rs 987, checker/calls/methods.rs 957, parser/stmts.rs 935,
  ext/json/natives.rs 924, cli/pipeline.rs 888, ast/walk.rs 800, native/text.rs 586, …). Wave-B
  overnight slices ADDED to two already-backlogged files without splitting (native/text.rs via the
  String tail; cli/preludes.rs via DEC-300 Deque) — split deferred to M-Decomp per the "don't spend
  the risk budget on a spine-adjacent refactor mid-run" call; CORE_MODULES ordering in preludes.rs is
  load-bearing, so its split is FRESH-context work. Not a NEW violation (both files were already on
  this backlog); flagged here per the standing "flag rule-breaks you can't correctly fix now" rule. -->
  checker/desugar_db.rs 2703 · native/db/mod.rs 2267 · jit/handles.rs 2104 · jit/emit_unboxed/mod.rs
  1952 · jit/tests/verticals.rs 1847 · cli/explain.rs 1696 · cli/preludes.rs 1360 · transpile/
  runtime_php.rs 1028 · jit/emit_unboxed/verticals.rs 1025. Each needs its own cohesion split
  (JIT ones in FRESH context — spine-sensitive). mail.rs was split tonight (936 + sibling tests,
  the *_tests.rs convention).
  (2) NOTE (per-feature perf gate): tonight's features are I/O-bound native modules (Db streaming,
  MySQL driver, Core.Mail) — no ≥1.0× micro landed with them, matching the earlier DB slices'
  treatment (network/disk-bound work is not micro-gateable against php in-process). Developer to
  confirm this standing carve-out or demand I/O-fixture benches.
  (3) NOTE: microbench-gate ratchet SKIPPED at load 4.2 (its own guard); retry queued for a quiet
  moment tonight — perf-gate PASSed (vm_speedup 2016 vs floor 10.8).
- **SWEEP BATCH 1 (spine 7, code+repo hygiene)** — findings from the full review sweep:
  (1) FIXED: the mail commit swept `outbox/phorj-mail-0.eml` INTO the repo (`git add -A` after a
  featured test run — the file-transport example writes cwd-relative). Removed; `outbox/`
  gitignored; `examples/mail/` excluded from the sweep glob like `examples/database/`.
  (2) P2 LATENT: `uses_impure_native` (tests/differential.rs) substring-matches `import <module>`
  against NATIVE module names — an example importing only `Core.Database` (natives live in `Core.Native.Database`)
  or `Core.Mail` (`Core.Native.Mail`) is INVISIBLE to the impure check; today only the directory
  exclusions mask this. Proposed fix: also map prelude modules → their Sys twins (or prefix-match).
  (3) P2: parser (~61) + lift (~42) `unwrap()`s on user-input paths — a malformed source could
  panic instead of erroring. Queued: targeted audit + a fuzz pass (`cargo-fuzz` is a new dep —
  adjudicate before adding).
  (4) P3: `var/phorj-app/` sits untracked in the repo (benchforge dogfood leftovers from a prior
  session) — developer to keep/relocate/delete.
  (5) FIXED: FEATURES.md had NO Core.Database/Core.Mail rows (the flagship batteries absent from the
  surface SSOT); examples/README said "needs --features db" post-DEC-227. Both updated.
  (6) NOTE: with `db` default, `examples/database/` could enroll in the interp ≡ VM glob (deterministic
  in-memory SQLite) for extra coverage — blocked only by postgres/mysql server examples in the same
  dir; consider a per-file quarantine marker instead of the dir exclusion.
- **DEC-224/225/226 · the three reopened items RULED** (all: keep shipped state + upgrade path now
  on record): Mongo = admission shape ruled (mongodb sync crate, postgres precedent), build deferred
  behind value-ordered packs; concurrency PHP leg = PHP-8.1-FIBERS identified as the first faithful
  byte-identity candidate (spike queued: 3 hand-mapped programs byte-compared before any emitter);
  unchecked-overflow transpile = hard error stands, pack/unpack emulation rejected-with-reason
  (slower than checked — defeats the attribute). Full rulings + alternatives in C-decisions.md.
- **FIXED en route · `rewrite_html` walker missed `Expr::New`** — any throws-`?` / `html"…"` / tagged
  template nested in `new C(args)` was silently left un-rewritten (VM compile error / interpreter
  runtime fault). Severity: P0 correctness (pre-existing, latent). Pinned by
  `conformance/errors/lambda-in-ctor.phg` (interpreter + VM + PHP). Sibling walkers audited clean.

## Design forks — ADJUDICATED 2026-07-12 (developer via AskUserQuestion; full rulings + alternatives in `docs/research/full-audit/raw/C-decisions.md` §"2026-07-12 adjudication batch")

> Every fork below is now RULED and queued for its wave slot; the original analyses are kept
> for context. **DEC-201** empty literals → SUPERSEDED by **DEC-214** (empty collections via `new List<T>()`/`new Map<K,V>()`, mandatory `new`; bare `[]` rejected `E-EMPTY-LITERAL`; `List.empty`/`Map.empty` and `[]` contextual typing dropped) — SHIPPED (part-1 the `new` capability, part-2 the `[]` rejection + repo codemod).
> **DEC-202** reserved top-level names → reject `E-RESERVED-NAME` (full keyword set + PHP builtin classes). **Corrected 2026-12-09 (deep review, SLICE-STATE DEFECT QUEUE § E):** the set is not full: a type named after a PHP hard keyword, or after a PHP core class missing from the list, checks clean and transpiles to a PHP fatal (TRANSPILE-PHP-KEYWORD-CLASS-NAME, PHP-BUILTIN-CLASS-LIST-INCOMPLETE).
> **DEC-203** scope guard → `using` block + `Closable` contract (PHP try/finally) — **SHIPPED as DEC-364** (2026-07-31; `using (T h = e) { … }`, `Core.ClosableModule`, `Connection` is `Closable`).
> **DEC-204** shutdown → `Runtime.onShutdown(fn)` (lands with Ω-2 Core.Process).
> **DEC-205** cycles → BOTH, PHASED: PHP-style threshold collector first, `Weak<T>` (→ PHP WeakReference) second.
> **DEC-206** bare `DateTime` → gated (`E-INJECTED-TYPE-BARE`) like its siblings.

- **RESOLVED (DEC-214): empty collections are constructed with `new`.** A fresh empty collection is
  `new List<T>()` / `new Map<K,V>()` (mandatory `new`, self-typed from the type arguments). A bare
  empty `[]` is rejected with `E-EMPTY-LITERAL` ("an empty collection needs its type") — there is no
  contextual "type from later use" inference and no `List.empty`/`Map.empty` factory (the DEC-201
  ruling was superseded). Non-empty literals `[1, 2, 3]` / `["a" => 1]` are unchanged.
  Was: `List<int> xs = [];` failed with "cannot infer element type"; now write
  `List<int> xs = new List<int>();`.
  - **Lifter caveat (DEC-214):** the PHP→Phorj lifter still emits `[]` for an untyped PHP empty
    array (`[]`) — PHP source carries no element type to spell `new List<T>()`, so lifted code with
    an empty array will now fail the checker with `E-EMPTY-LITERAL` and must be typed by hand. The
    lifter is best-effort (Tier-1) and its output is not gate-exercised; a type-inferring empty-array
    lift is deferred.

- **RULED as DEC-205 (2026-07-12: BOTH, PHASED — threshold cycle collector first, `Weak<T>`
  second) — build queued: the Rc CYCLE-LEAK answer (§15 fork — the representation slice's design
  half, 2026-07-12 session 5).** Instances are `Rc`-shared mutable handles: `a.next = b; b.next = a`
  leaks until process exit (see "No cycle collector" below). Run-once CLI = fine; **`phg serve`
  is long-lived** — a request handler that builds one cyclic object graph per request leaks
  per-request memory forever. Failing program (leaks one cycle per loop turn under `serve`):
  `class Node { mutable Node? next; } … while (true) { Node a = new Node(null); Node b = new
  Node(a); a.next = b; }`. Options for adjudication: (a) **php-style backup cycle collector**
  (trial-deletion over suspected roots, runs at thresholds — heaviest, exact PHP parity,
  collection is semantically invisible since no finalizers exist — RECOMMENDED for serve
  parity); (b) **weak references** (`Weak<T>` surface type — lighter, but pushes the burden to
  the user and adds surface area PHP doesn't have); (c) **both** (collector for safety, weak
  refs for idiomatic graphs). Deferred-not-ruled per the ADJUDICATION rule; reopen with the
  parked items at run end.

- **SHIPPED 2026-07-31 as DEC-364 (`using` + `Core.ClosableModule`) — option (a) was built; `defer` stays rejected on its own merits (DEC-371 re-examination): scope-guard
  construct (`using`/`defer`) — the Ω-0 audit's one genuinely
  uncovered capability residue (from SYN-126 `__destruct`, 2026-07-12 session 5).** Rc/Drop has
  no deterministic finalization (the `__destruct` exclusion is confirmed), but deterministic
  SCOPE-EXIT cleanup for resources (files, locks, DB connections — Ω-1 makes this pressing) has
  no Phorj form today. Failing program (the handle stays open until process exit on the early
  return): `function f(): int { File h = File.open("x.log"); if (cond()) { return 1; } // no
  close on this path … }`. Options for adjudication: (a) **`using (h = expr) { … }` block**
  (C#-style — closes at block exit on EVERY path incl. throw; type implements a `Closable`
  contract — RECOMMENDED: explicit, static, transpiles to PHP try/finally); (b) **`defer expr;`
  statement** (Go-style — flexible but execution order is a new footgun surface); (c) both.
- **RULED as DEC-204 (typed `Runtime.onShutdown(fn)`) — build queued: graceful-shutdown
  surface (from the Ω-0 pcntl-family audit, 2026-07-12
  session 5).** Raw signals stay excluded; `serve` handles SIGINT internally (vetted `ctrlc`
  dep). A long-lived program (worker loop, serve handler holding state) cannot flush/close on
  SIGTERM today — the process just dies. Options for adjudication: (a) **typed
  `Runtime.onShutdown(fn)` hook** (single registration point, runs on SIGINT/SIGTERM before
  exit — RECOMMENDED, pairs with the `using` construct for resource cleanup); (b) fold into
  `serve` only (narrower); (c) stay excluded (run-once CLI posture). Lands naturally with Ω-2
  `Core.Process`.

- **V3b single-alloc `Instance` — PARKED with anatomy (Order-A representation slice,
  2026-07-12 session 5).** The spike-gate evaluation concluded: **no measurable protocol
  target remains** — all 21 micros are ≥ 1.0× via the unboxed JIT (objalloc 9.3× runs native;
  a boxed-VM allocation change cannot move any protocol number). V3b's beneficiaries are
  VM-only surfaces (playground/wasm, iOS, non-subset functions — all disclosed VM-speed).
  Additionally, the co-allocated Rc-header DST needs `unsafe` outside `src/jit/` (breaching
  `#![deny(unsafe_code)]`'s single-island invariant) or a thin-Rc dependency (breaching the
  std-only policy) — either is an adjudication question, not a self-ruling. Reopen if a
  VM-side representation win becomes measurable (e.g. a JIT-coverage metric shows real
  programs falling off the subset) or the invariants are re-adjudicated.

## Language features not yet implemented

These are designed but not in the current surface; using them produces a clean compile-time error,
not a panic:

- **`String.format` (W3-5, DEC-199) — slices 1+2+3a+3b+3c+4a+4b shipped (Wave C conversion set complete).**
  Syntax = **PHP-style `%` sprintf** (superseding DEC-198's `{}`); rendered **strictly** (a `%d`/`%f`/`%e`/`%g`
  given the wrong type is a clean fault, not PHP's silent coercion). **Shipped:** `%s` (any scalar), `%d` (int),
  `%f` (int/float, round-half-to-even matching PHP), scientific `%e`/`%E` (int/float — PHP's always-signed
  min-1-digit no-leading-zero exponent), shortest-repr `%g`/`%G` (int/float — C-printf `%g` branch/strip rules,
  precision = significant digits; `-0.0` is signed by `%g`, unlike `%e`/`%f`), integer-radix `%x`/`%X`/`%o`/`%b`
  (unsigned, 64-bit two's-complement for negatives), `%%`; flags `-`/`0`/`+`, a width, and a `.precision` on the
  float conversions `%f`/`%e`/`%E`/`%g`/`%G` (default 6) **and on `%s`** (slice 4a — truncate to N chars, never
  splitting a UTF-8 char) — e.g. `%-8s`, `%08.2f`, `%+d`, `%.4f`, `%.2e`, `%012.4e`, `%.3g`, `%05x`, `%.3s`,
  `%8.3s`. Qualified `String.format` or bare `import Core.String.format;`; a (possibly heterogeneous) value list.
  **`%s`-precision multibyte = LADDER divergence:** all three Phorj backends char-truncate identically (byte-identical
  to each other, and to PHP `sprintf` for ASCII), but PHP's native `sprintf` byte-truncates a multibyte string to
  mojibake — Phorj deliberately keeps whole chars (legible), documented, never silent. **Deliberately unsupported
  (developer-ruled, Invariant 15):** precision on `%d` — PHP silently ignores it, exactly the surprise Phorj's strict
  renderer removes, so `%.Nd` is `E-FORMAT-UNSUPPORTED` rather than a silent no-op. **`%N$` positional (slice 4b)
  is STRICT** (developer-ruled): `%N$` picks value N (1-based) so reorder + reuse work (`%2$s %1$s`, `%1$s %1$s`),
  but — unlike PHP — mixing positional with sequential is `E-FORMAT-MIXED-POSITIONAL`, an unreferenced value is
  `E-FORMAT-ARG-COUNT`, and an out-of-range/zero index faults. **Not yet supported (clean errors, not crashes):**
  precision on radix (`%x`/…) and the `%c` char conversion — a LITERAL spec using one is `E-FORMAT-UNSUPPORTED` at
  compile time; a dynamic (runtime) spec faults cleanly at render time. **A `decimal` is NOT yet formattable by
  `%f`/`%d`/`%e`/`%g`** — it faults cleanly on all backends (consistent, not a divergence); use `%s` for a
  decimal (`19.99d` → "19.99"), or convert it first. **Non-finite float divergence (deferred, not a
  byte-identity claim):** `%f`/`%e`/`%E`/`%g` of a non-finite float (`inf`/`-inf`) renders Rust's `inf`/`-inf`
  on the backends but PHP `sprintf`'s `INF`/`-INF` — a divergence on `inf` only (`NaN` matches both). This
  mirrors the existing math non-finite print divergence below; non-finite values are unreachable in
  deterministic examples, so it is kept out of the example set and never claimed byte-identical. Remaining
  slices are each a byte-match-PHP-`sprintf` increment. `{}` remains interpolation-only; interpolation
  specifiers (`"{x:>8}"`) are a separate future decision (W5-1).

- **`Output.capture` with a THROWING closure — not a gated byte-identity claim (DEC-220-S3).**
  `Output.capture(fn)` (the opt-in output-buffering primitive) is `run`≡the VM≡real-PHP byte-identical
  for the ONLY shape a lambda can take here: a `() -> void` closure that prints and returns (a lambda
  literal cannot declare `throws` — parse error — and a lambda body that throws is
  `E-THROW-UNDECLARED`). A *named* throwing function CAN still be passed by reference
  (`Output.capture(boomer)` where `boomer(): void throws Boom`), and that DOES type-check. On such a
  mid-capture throw, `run`≡the VM still holds on every path (both backends leave the partial output in
  the main buffer and never `split_off` on a fault); the transpile leaves PHP's `ob_start` buffer
  dangling until script-end auto-flush, which happens to byte-match in the simple propagate-and-catch
  case but is NOT guaranteed identical for arbitrarily nested capture/output shapes. This path is
  therefore kept out of the byte-identity example set and never claimed byte-identical — exactly like
  the non-finite `sprintf` divergence above. The shipped example
  (`examples/web/response-capture.phg`) exercises only the gated happy path.

- **Static method call sites — shipped corners + deferrals.** `ClassName.method(args)` calls a `static`
  method directly on the class (the static-factory pattern, e.g. `Greeter.make("w")`); calling an
  *instance* method this way is `E-STATIC-CALL`. **Inherited / trait static methods now work**
  (Statics-A, 2026-06-28): `Child.parentStatic()` resolves the declaring class's body via the shared
  `method_origins` dispatch table, and a `trait`-supplied static is callable on the using class —
  byte-identical interp ≡ VM≡real PHP. **Overloaded static methods now work too** (Statics-B, 2026-06-28):
  `ClassName.m(args)` over an overloaded `static` selects the matching body at runtime via the VM's
  `Op::CallStaticOverload` (a dummy receiver below the args + the shared `dispatch::select_overload`),
  the same selector the interpreter and the transpiled PHP `static` dispatcher use — byte-identical
  interp ≡ VM≡real PHP (`examples/guide/overloaded-statics.phg`). All overloads of one name must agree on
  `static`-ness (`E-OVERLOAD-STATIC-MIX`), matching PHP. **Remaining deferrals** (each rejected cleanly,
  never a runtime divergence): (1) A static method using the **class's own type parameter** (a static on
  a generic class) is out of scope — no instance binds the class type argument. (2) **Late static
  binding** (`static::` / `new static()`) is a deliberate non-feature (decision: statics-research
  design §C, M-RT S2.5). LSB threads a *runtime called-class* through static dispatch — the first static
  feature that isn't pure compile-time resolution — and `new static()` has type "the called class", an
  `F`-bounded-polymorphism shape Phorj lacks; together with the classic `self::`-vs-`static::` footgun it
  cuts against Phorj's legible/no-surprises stance. **Clean path** (explicit > magic): the everyday cases
  are covered by inherited + overloaded statics (A+B, shipped); for the *factory-returns-subclass* idiom
  (`Base::create()` yielding the right subclass), **override the static factory in each subclass** so each
  returns its own type — the same behavior, named explicitly at each site instead of resolved by a hidden
  runtime class. Revisit LSB as its own milestone only if a concrete need appears.

- **PHP-reserved identifiers as symbol names — now guarded (F-m, kind-aware).** Phorj and PHP have
  different keyword sets, so a Phorj identifier that is a *PHP* reserved word would transpile to
  invalid PHP when it names a symbol (a free `function`/`class`/`enum`/`interface`/`trait`/`type`).
  `is_php_reserved_symbol_name(name, kind)` now rejects the full empirically-verified set with a clean
  **`E-RESERVED-NAME`**: the function-illegal words (`var`/`list`/`print`/`array`/`unset`/`empty`/
  `eval`/`echo`/`clone`/`callable`/… — verified vs PHP 8.5) for a `function`, plus the type words
  (`int`/`float`/`bool`/`string`/`object`/`readonly`/… — legal PHP function names but illegal class
  names) for a `class`/`enum`/`interface`/`trait`, plus `Is`/`Let`, which PHP 8.6 deprecates as a type name (DEC-594,
  2026-11-23; a function named `let`/`is`/`readonly` is renamed `let_` instead, like a builtin). All remain usable as value/parameter/field/method
  names (legal PHP `$list` / `->list()`). A *type alias* only guards `var` (the contextual-keyword
  collision); the built-in type words are already rejected by the alias arm. **Deferred corner:** a
  *method* named after a word PHP forbids as a method (none in the function/class sets are — PHP
  semi-reserves allow method names) is not specially handled; no known case.
  **Guard status (F-m, updated 2026-07-06).** (1) **Enum *variant* names — CLOSED.** A variant
  transpiles to `final class <V> extends <Enum>`, so a variant named after a PHP-reserved word would
  emit invalid PHP while `run`/`run --tree-walker` succeeded (a G-1.1 byte-identity break). This is
  fixed by *invisible mangling* (not rejection) in `php_variant_name` (`src/transpile/mod.rs`), which
  now covers all three groups verified-rejected vs PHP 8.5.8 — value-type words (`Int`→`Int_`),
  language keywords (`Empty`→`Empty_`, `Match`→`Match_`), and always-present builtin class names
  (`Exception`→`Exception_`, `Closure`→`Closure_`). Transpile-only (the Rust backends address a variant
  by its Phorj name), so `run ≡ run --tree-walker ≡ real PHP` (`examples/guide/enum-reserved-variants.phg`).
  (2) **Top-level type names after a PHP-reserved-as-class word — OPEN, deferred to adjudication.** The
  checker guard `is_php_reserved_symbol_name` rejects a top-level `class`/`enum`/`interface`/`trait`
  named after the reserved words **in its lists** (`Empty`/`Echo`/`Print`/`int` → `E-RESERVED-NAME`),
  but **misses two groups that PHP also rejects as class names** (verified vs PHP 8.5.8): (a) a keyword
  subset outside the guard (e.g. `Fn`/`Match`/`Static`/`Null`/`True`/`False` — derive the full set
  empirically at implementation); and (b) all PHP *builtin class names*
  (`enum ParseError`/`class Exception` → `abstract class …`, which PHP rejects "cannot redeclare
  class"). For both, `run`/`run --tree-walker` succeed while the transpiled PHP fails to parse/load.
  Unlike variants, the fix is user-visible and three-way (reject like the guarded keywords / mangle
  like the injected `RoundingMode` / namespace all output as `\Main\…`). **RULED as DEC-202 and
  SHIPPED 2026-07-13:** `E-RESERVED-NAME` rejects top-level types named after ~100 always-loaded PHP
  builtin classes (`is_php_builtin_class_name`) as well as PHP-reserved keywords. The builtin-class
  space is extension-dependent (unbounded); the guard covers the always-loaded engine core, with the
  tail oracle-caught. The old avoid-naming guidance is obsolete — the compiler enforces it
  (`examples/guide/core-result.phg` predates the guard: `ParseFault`, not `ParseError`).

- **`Core.Database` typed-generic hydration (DEC-208 S2) — shipped + disclosures.** `List<T> = stmt.queryInto()`
  and `T? = stmt.queryOneInto()` map result rows into a class, by field NAME, STRICT (a missing column /
  type mismatch / SQL-NULL-into-non-optional throws `DatabaseError`; a `T?` field admits NULL; extra columns
  ignored). Lowered PRE-check to plain `new T(row.getX("col")?)` construction over the S1 primitives
  (`src/checker/desugar_db.rs`), so there is no runtime reflection and `interp ≡ VM` is automatic.
  **Surface deviation (developer-authorized):** contextual inference, NOT the `<T>` turbofish DEC-208/
  MASTER-PLAN wrote — `T` comes from the binding's declared type (a typed `var` decl, a `return`, or a
  lambda expr-body return), exactly like DEC-201 empty collections. A `queryInto()` with no inferable sink
  type is `E-DB-INTO-NO-TYPE`. **Disclosures:** (1) under `import Core.Database`, `queryInto`/`queryOneInto` are
  reserved method names (like `inject` under `Core.DependencyInjection`) — a user method of either name on a non-`Statement`
  receiver is rewritten and then fails as an argument-type error (the generated helper takes a `Statement`).
  (2) The row class must have a promoted-field constructor (`E-DB-HYDRATE-UNPROMOTED`/`-NO-CTOR`); each
  hydrated field must be `int`/`string`/`float`/`bool` or their `?` forms (`E-DB-HYDRATE-FIELD-TYPE`).
  (3) The sink type must be a literal `List<Class>` / `Class?` — an *aliased* sink (`type Users =
  List<User>`) is not resolved (this pass runs before alias expansion, same limitation `desugar_di`
  discloses). (4) A hand-written `phorjQueryIntoList…`/`phorjQueryOneInto…` free function could collide
  with a synthesized helper name (astronomically unlikely; matches the `phorjInject…` convention).

- **`Core.Database` transactions & correctness (DEC-208 slice C) — shipped subset + one PENDING adjudication.**
  Shipped (`examples/database/transactions.phg`, `tests/database.rs`): manual PDO-faithful transaction control
  `db.begin()` / `db.commit()` / `db.rollback()` — **savepoint-aware** (a nested `begin()` opens
  `SAVEPOINT phorj_sp_<depth>`, so an inner rollback leaves the outer transaction intact), depth tracked
  in the native (`src/ext/database/natives/`, shared across handles); `db.rollbackQuiet()` (a rollback that never
  throws — the auto-rollback idiom `try { …; commit(); ok = true; } finally { if (!ok) rollbackQuiet(); }`
  in a **named** function); a **typed error taxonomy** — `open class DatabaseError` subtyped `UniqueViolationError` /
  `ConstraintViolationError` / `ConnectionError` / `SerializationFailureError` / `TimeoutError` / `SyntaxError`, each
  `extends DatabaseError` so `catch (DatabaseError e)` still catches all, mapped from SQLite (extended) result codes
  at the native boundary and classified at the single `DatabaseError.fail` throw-helper (every existing method —
  incl. the S2 `queryInto` helpers — auto-upgrades to the precise type with no call-site change); and
  deterministic idempotent `db.close()` (further use of the connection or a derived `Statement` faults
  with `ConnectionError`).
  - **SHIPPED (unblocked by DEC-222) — the closure form `db.transaction(fn)` + retry**
    (`examples/database/transaction-closure.phg`, `tests/database.rs`). DEC-222 (throwing-closure function types,
    `() => T throws E`) lifted the block: `db.transaction(function(): T throws DatabaseError { … })` runs the
    closure inside a transaction — COMMIT on a normal return (returning the closure's VALUE),
    auto-ROLLBACK + **re-throw the ORIGINAL typed error** on a throw. Mechanism: a `HigherOrder` native
    (`NativeDatabase.transaction`, `src/ext/database/natives/`) begins, invokes the closure re-entrantly on the calling
    backend, commits on `Ok`, and on the invoker's `Err` rolls back and re-propagates the *unchanged*
    error — `rollback_inner` is pure `rusqlite` and never re-enters the backend, so the thrown value in
    `pending_throw` survives and the caller catches the exact `DatabaseError` (not a generic one). A nested
    `db.transaction` is a SAVEPOINT (composable partial rollback, reusing the slice-C depth). The manual
    `begin`/`commit`/`rollback`/`rollbackQuiet` stay (developer ruled BOTH). **Retry:**
    `db.transaction(fn, int retries = 0)` re-runs the whole transaction on the transient
    `SerializationFailureError` only (DEC-249 — the former distinct `transactionRetry` is retired);
    the retry loop lives in the prelude (only phorj source can `catch` the
    TYPED error — `pending_throw` is invisible to a native).
    - **RESOLVED by DEC-249 — retry SURFACE.** The spec (§5) illustrated one method
      `db.transaction(retries: N, fn)` while the language then had NO method default params; DEC-249
      built method default parameters, so the retry surface is `db.transaction(fn, int retries = 0)`
      and `transactionRetry` is retired. Isolation-level retry (`db.transaction(Isolation.Serializable, fn)`)
      still rides with the isolation slice below (deferred).
  - **Deferred (not blocked):** (1) ~~**`using`/`Closable` auto-close (DEC-203)**~~ — **SHIPPED
    2026-07-31 (DEC-364)**: `Connection implements Closable`, so `using (Connection db = new
    Connection(dsn)) { … }` closes on every exit path. Explicit `db.close()` still works and stays
    idempotent. (2) **Isolation levels** (`Isolation` enum + `db.begin(Isolation)`)
    — SQLite has effectively one isolation, so it is minimally meaningful until the Postgres driver lands;
    deferred to keep the overload set arity-distinguished and the slice tight.

- **`Core.Database` writes & robustness (DEC-208 slice D) — shipped + disclosures.** Shipped
  (`examples/database/writes.phg`, `tests/database.rs`): `db.lastInsertId(): int` + `stmt.execReturningId(): int`
  (SQLite `last_insert_rowid()`); `stmt.executeMany(rows): int` (prepare once, run all bind-sets inside
  one `phorj_bulk` savepoint → atomic + fast, returns total affected); `stmt.bindList(values): Statement`
  (the single `?` in `… IN (?)` expands in place to a comma placeholder list — empty → `IN (NULL)`,
  matches nothing; interleaves left-to-right with `bind()`; a `?` inside a string literal is not a
  placeholder); `db.timeout(ms): Database`; `db.onQuery((string, int) => void): Database` (a per-query hook, invoked
  after each query/exec — `query`/`exec`/`executeMany`/`execReturningId` are therefore `HigherOrder`
  natives that call back into the backend to run the stored closure).
  - **Disclosures / deviations:** (1) **`bindList<T>` / `executeMany<T>` are generic over the element
    type, not `List<bindable-union>`.** phorj generics are invariant, so a `List<int>` is not a
    `List<string | int | float | bool>`; bindability is therefore enforced at RUNTIME (`to_sql` → a
    catchable `DatabaseError` on a non-scalar), not at compile time. (2) **`executeMany` rows are homogeneously-
    typed lists** — a phorj list literal must share one element type, so a mixed-column bulk row is written
    with a per-row typed binding (`List<string | int> r = [1, "x"]; …executeMany([r, …]);`) rather than a
    bare mixed literal `[1, "x"]`. (3) **`db.timeout(ms)` bounds LOCK-WAIT only** (SQLite `busy_timeout`),
    not a CPU-bound runaway query (a statement-runtime cap needs a progress-handler/interrupt, not wired).
    While a timeout is armed, a transient `busy`/`locked` is reclassified `SerializationFailureError` →
    `TimeoutError`, so `SerializationFailureError` (the class the closure-`retry` of
    `db.transaction(fn, int retries = 0)` targets — DEC-249) is not observed
    with a timeout set. (4) The hook's `ms` is
    wall-clock and NON-deterministic across the two backends, so no byte-identity example/test prints it
    raw (only the SQL text, or `ms >= 0`).

- **`Core.Database` typed hydration completion (DEC-208 slice B) — shipped + disclosures.** Three shape-directed
  extensions of the S2 desugar (`src/checker/desugar_db.rs`), same PRE-check lowering to S1 primitives, so
  `interp ≡ VM` stays automatic. (1) **Nested hydration:** a field that is itself an entity is hydrated
  eagerly (one query) from columns aliased with a DOTTED prefix (`"order.total"`, a quoted identifier),
  recursing to arbitrary depth; an OPTIONAL entity field (`Order? order`) is `null` when ALL its columns
  are NULL (a LEFT-JOIN miss, tested via the new `Row.isNull` accessor), else it hydrates strictly (a NULL
  in a *non*-optional subfield still throws). (2) **`queryScalar<T>()`** — one typed value; more than one
  row OR more than one column throws `DatabaseError` (the sole column name, e.g. `COUNT(*)`, is read via the new
  `Row.columnNames`). (3) **`queryMap<K, V>()`** — rows keyed by the FIRST selected column (`K`, `int` or
  `string` only); `V` is the SECOND column (scalar — a result of `<2` columns throws) or an entity hydrated
  by field name. **Disclosures:** (a) `queryScalar`/`queryMap` join `queryInto`/`queryOneInto` as reserved
  method names under `import Core.Database`. (b) A self-referential row class (`class Employee { …, public
  Employee? manager; }`) is a compile error `E-DB-HYDRATE-CYCLE`, not a stack overflow — eager whole-graph
  hydration cannot bound a cycle; graph/recursive loading is deliberately ORM territory (DEC-208). (c) The
  synthesized helper names extend to `phorjQueryScalar<Label>` / `phorjQueryMap<KLabel><VLabel>` (same
  astronomical-collision disclosure). (d) A **column naming strategy** (snake_case-DB ↔ camelCase-phorj,
  the 4th slice-B item) **SHIPPED** as slice B2 + **DEC-258**'s COMBINED model — `Naming.Exact` (default) /
  `Naming.SnakeToCamel`, a promoted `naming` field on the connection, `.namingStrategy(…)` copy-builder,
  baked into column literals when statically traceable and runtime-dispatched when not
  [Verified: `src/checker/desugar_db.rs:8-23`]. The label above was stale; flipped 2026-07-29. **The DEFAULT was FLIPPED by DEC-403
  (2026-07-29): `Naming.SnakeToCamel` — camelCase model, snake_case columns — with strict `Naming.Exact`
  becoming the opt-in; supersedes DEC-258's polarity, carries a show-your-work diagnostic requirement.**
  **Also open:** a PER-FIELD override for schemas matching
  neither strategy — ruled as **DEC-398** (field attributes as a general capability; attribute name pending).

- **`Core.Database` value mapping (DEC-208 slice E) — shipped subset (enum/decimal/JSON) + `DateTime` deferred.**
  Three column→type conversions the hydration desugar performs at compile time, composing with the
  flat/nested/optional shapes (`src/checker/desugar_db.rs`; `interp ≡ VM` stays automatic). (1) **enum** — a
  phorj-`enum` field maps from a TEXT column by matching the value against the variant NAME (case-sensitive,
  `'Active'` → `Status.Active()`), **zero-payload variants ONLY** (a data-carrying variant → the compile
  error `E-DB-HYDRATE-ENUM-PAYLOAD`); an unknown value → catchable `DatabaseError`; `enum?` admits NULL. (2)
  **decimal** — a `decimal`/`decimal?` field maps via the new `Row.getDecimal`/`getDecimalOrNull` accessor:
  **exact money, never float** — a TEXT column is parsed with the exact `…d`-literal grammar (`'0.10'` is
  exactly `0.10`), an INTEGER is exact, a REAL is best-effort via its shortest round-trip string (store
  decimal columns as TEXT for guaranteed exactness); NULL-into-non-optional / a non-decimal value →
  `DatabaseError`. (3) **JSON** — a `Json`/`Json?` field parses a TEXT column via `Json.parse` (needs the
  program's own `import Core.Json` — nothing in the wind); invalid JSON → `DatabaseError`; `Json?` admits NULL.
  **Disclosures / boundaries:** (a) **timestamp → `DateTime` is DEFERRED** — gated on DEC-206, which has not
  built `DateTime`; not implemented. (b) enum/Json are FIELD-level mappings, not scalar column accessors, so
  a *direct* `queryScalar<Status>()` / `queryMap<_, Status>()` (a bare enum/Json as the whole scalar/map
  value) is out of scope — a lone scalar column cannot name its target enum, and it stays
  `E-DB-SCALAR-BAD-TYPE` / `E-DB-MAP-VALUE-TYPE`; `decimal` IS a scalar and works as a direct
  `queryScalar<decimal>` / map value. (c) The `Json` field type is matched by NAME; a user-declared
  `class Json` (DEC-202 permits it — `Json` is not a PHP builtin) used as a row field is respected (it
  hydrates as an ordinary entity), but a user-declared `enum Json` without `import Core.Json` would be
  routed to the JSON-parse path and fail loud (`Json.parse` unresolved) — pathological and non-silent.
  Example `examples/database/mapping.phg`; fixtures in `tests/database.rs`.

- **`Core.Database` compile-time safety (DEC-208 slice F) — SQL-injection lint shipped; arity check DEFERRED.**
  **Shipped:** the `W-SQL-INJECTION` compile-time lint (`src/checker/calls/methods.rs`,
  `lint_sql_injection`). It is TYPE-DIRECTED and import-gated ("nothing in the wind"): it fires only when
  the receiver types to the `Core.Database` `Connection` class AND the program imports `Core.Database` (module or member
  form) AND the method is `prepare` AND the SQL argument is a string-INTERPOLATED literal with at least
  one NON-constant hole (a variable / field / call / index / … — anything but a literal scalar, or a
  string whose holes are all literal, recursively). A fully-constant interpolation and a plain
  non-interpolated literal never warn; a coincidental user class named `Connection` with a `prepare` method never
  warns (no `Core.Database` import). It is a WARNING (rides the warning channel, never fails the build) so a
  deliberately-built constant query still compiles. `phg explain W-SQL-INJECTION`; checker fixtures in
  `src/checker/tests/db_lint.rs`. (The shipped `examples/database/transactions.phg` was migrated from an
  interpolated `WHERE id = {id}` to a bound `WHERE id = ?` + `.bind(id)` — the correct fix the lint
  steers to; output byte-identical, verified by `tests/database.rs`.)
  - **Disclosures / boundaries:** (a) The lint is SYNTACTIC on the direct `prepare` argument — a SQL
    string built in a variable and passed as `prepare(sql)`, or interpolated at a helper's call site and
    laundered through a `string` parameter into `prepare`, is not flagged (it is not an interpolated
    literal at the `prepare` call). The type-directed literal case is the high-signal one; laundered
    dynamic SQL is out of scope (same shape as the `W-SECRET` laundering boundary). (b) String
    CONCATENATION into `prepare` (`prepare("… " + userVar)`) is likewise out of scope — the spec scopes
    slice F item 1 to interpolation; a `+`-concatenated variable is a `Binary` node, not an interpolated
    `Str`. (c) A named/class `const` interpolated into SQL still warns (the "constant" test is literals
    only) — a conservative simplification; steering a constant to a bind is harmless.
  - **DEFERRED — the placeholder/bind arity check (`E-BIND-ARITY`).** Not shipped: a sound compile-time
    `?`-count-vs-`.bind()`-count check cannot be built without false positives, and per the slice's own
    ruling *a false positive is worse than not having it*. Three blockers: (1) **the runtime count is
    not always naive.** With ≥1 `.bind()` the positional path uses `expand_placeholders` (a naive
    quote-aware `?` scan a compile-time check could mirror exactly), but with ZERO binds the `Binds::None`
    path hands the SQL straight to rusqlite, whose parser is comment- and numbered-param-aware — so a
    naive `?` scan false-positives on `SELECT 1 -- huh?` (a `?` in a comment) or `?1`/`?2`/stray `:name`.
    (2) **the sound case is narrow.** Only a fully-INLINE closed chain `db.prepare("…").bind(a)…query()`
    is statically complete; the common `Statement s = db.prepare(…); s.bind(…); s.query();` staged form,
    loops, `bindList` (one `?` → N), and `bindNamed` (`:name`) all defeat static counting. (3) **desugar
    interaction.** The check would hook after `desugar_db` rewrites `queryInto`/etc. into synthesized
    `query()` calls, so a terminal-walker risks misreading generated chains. The runtime ALREADY throws a
    clean, catchable `DatabaseError` on any `?`/bind mismatch (`expand_placeholders` and rusqlite both error),
    so this is a convenience lint, not a correctness gap — deferred until a schema-aware or turbofish
    (slice A) foundation makes a sound check cheap. See `docs/archive/specs/2026-07-14-core-db.md` slice F.

- **`Core.Database` multi-driver + Postgres (DEC-208 slice I) + credential Secret (slice G) — shipped subset +
  disclosures.** `new Connection(dsn)` dispatches on the DSN scheme behind a `DriverConn` trait
  (`src/ext/database/{mod,sqlite,postgres}.rs`): `sqlite:` → the unchanged rusqlite driver (byte-identical,
  all shipped `db` tests green); `postgres://`/`postgresql://` → the sync `postgres` crate under the new
  non-default `db-postgres` feature (`db-all` = both). `Database.withPassword(dsn, Secret<string>)` (slice G)
  keeps the password out of plaintext user code and out of every error/log (the driver retains only a
  redacted DSN). Deterministic driver coverage (dispatch, `?`/`:name`→`$n` translation, SQLSTATE→taxonomy,
  redaction) is in `src/ext/database/natives/postgres.rs`; the LIVE round-trip is `tests/database_postgres.rs`, opt-in via
  `PHORJ_PG_TEST_DSN` (skip-loudly if unset — the standard gate never requires a server).
  - **Disclosures / boundaries:** (a) **No oracle.** There is no clean pure-Rust *synchronous* Postgres
    driver to differential the PHP-PDO leg against, so Postgres (like all of `Core.Database`) is
    spine-quarantined (`pure:false`); correctness rests on `interp ≡ VM` (shared eval) + the unit/gated
    tests. (b) **Value-mapping subset.** Fetched columns are read by the binary protocol on the column's
    type OID: bool, int2/int4/int8, float4/float8, text/varchar/bpchar/name, bytea. Richer types
    (`numeric`, `json`/`jsonb`, `timestamp`/`timestamptz`, arrays) are NOT read directly — select them
    with a `::text` cast (a clear `DatabaseError` guides you), which is also exactly slice E's "store decimal
    columns as TEXT for exact money" path (`Row.getDecimal` then parses the text). A `decimal` BIND is
    likewise written as text + a `::numeric` cast (no arbitrary-precision numeric dependency admitted).
    Postgres array → `List<T>` is slice K (not yet). (c) **`execReturningId` / `lastInsertId`.** Postgres
    has no `last_insert_rowid()`: `execReturningId` reads the FIRST column of a `RETURNING` clause (so you
    write `INSERT … RETURNING id`) and falls back to `lastval()` when the statement has no `RETURNING`;
    `lastInsertId` is `lastval()` (errors if no sequence was advanced on the session → a catchable
    `DatabaseError`). Never a silent assumption of `RETURNING id`. (d) **NULL bind** is sent as a text-typed
    `NULL` (Postgres coerces it in context); an unusual context could need an explicit `$1::type` cast.
    (e) **tokio transitively.** The sync `postgres` crate wraps `tokio-postgres` (a single internal
    blocking runtime); this is the crate's impl detail (feature-gated behind `db-postgres`, non-default,
    non-wasm) — the phorj-facing driver API is fully synchronous, consistent with the dependency policy's
    SQL-domain admission. (f) **MySQL/MariaDB (slice J)** is not built; the `DriverConn` seam is ready for
    it (one impl + one dep admission). See `docs/archive/specs/2026-07-14-core-db.md` slices G/I/J/K.

- **Default parameter values (M4) — shipped corners + deferrals.** A trailing parameter may declare a
  literal default (`function f(int x, int y = 10)`); a call that omits it is filled to full arity before
  the backends. Deferrals (each a clean compile error, never a panic): (1) **free functions only** — a
  default on a method or constructor parameter is `E-DEFAULT-PARAM-CONTEXT` (the fill pass resolves
  free/native calls, not method dispatch); (2) **literal defaults only** — a non-literal default
  (`x = f()`) is `E-DEFAULT-PARAM-EXPR`; (3) **direct calls only** — a function **value** (closure /
  named-fn ref) called with missing args is the ordinary arity error, not filled (closures carry no
  default metadata). (4) `String.parseFloat`'s `(float)` cast matches Rust `f64::from_str` for typical
  decimals; an extreme-precision input could differ in the last ULP (examples use simple values), and
  `inf`/`nan` are **rejected by design** in both strict and permissive modes (byte-identity — PHP's
  cast can't produce them).

- **`decimal` primitive (M-NUM S1) — shipped corners + deferrals.** The exact fixed-point `decimal`
  ships with `19.99d` literals, `Decimal.of(string): decimal?`, `+ - *`, scale-insensitive
  comparison/equality, unary `-`, and BCMath transpile. Notes: (1) **`%` and `/` are operators**
  (2026-06-27): bare `decimal % decimal` is the exact remainder (`Op::RemD` → `value::decimal_rem` →
  `bcmod`), no rounding, result scale = `max(operand scales)`, zero divisor faults. Bare `decimal /
  decimal` is **exact-or-fault** (`Op::DivD` → `value::decimal_div_exact`): a terminating quotient
  returns the exact value in minimal form (`10.0d/4.0d → 2.5`); a **non-terminating** quotient
  (`1d/3d`) faults `"decimal division is not exact"`, a zero divisor faults, and a result past i128
  range faults `"decimal overflow"`. Use `Decimal.div(a, b, scale, mode)` for an explicit *rounded*
  quotient. (The non-terminating/zero faults are fault-domain, excluded from the example oracle; the
  exact paths are byte-identity-gated through `decimals.phg`.) (2) **i128 overflow is
  a runtime fault, not a compile error** — an exact `+ - *` result (or a scale alignment) that leaves
  the `i128` range faults `"decimal overflow"` (byte-identical on interp/VM and in the emitted
  BCMath — **Corrected 2026-12-09 (deep review, SLICE-STATE DEFECT QUEUE § E):** not for `%` and `Decimal.divide`, which fault natively where the result fits while PHP succeeds, DECIMAL-INTERMEDIATE-OVERFLOW, and `<`/`>` across very different scales is wrong natively, DECIMAL-CMP-ALIGN-OVERFLOW — which bounds-checks the result against i128 range and `throw`s the same body). Because every
  shipped example must produce identical *Ok* output, the fault is **not** a runnable example — it is
  exercised by the kernel unit tests (`value::decimal_overflow_is_a_clean_fault`); a program that
  overflows simply faults identically on all three backends. (3) **No `decimal`↔`float` coercion** — by
  design (`E-DECIMAL-FLOAT-MIX`); the only operator-level widen is `decimal ⊕ int`. (4) **No
  arbitrary-precision decimal / `BigInt` / `Money`+currency** — those are M-NUM-2 (they share a
  hand-rolled bignum core); the i128 range (~10^36 at scale 2) covers all realistic money.
  (5) **Transpiled decimal output requires the PHP BCMath extension** — `decimal` arithmetic emits
  `bcadd`/`bcsub`/`bcmul`/`bcdiv`/`bcmod`, so the generated PHP must run under a `php` with BCMath
  enabled (it ships in PHP's standard distribution and is on by default in most builds). The
  byte-identity oracle runs `php -n` (hermetic, no ini); since BCMath is usually a *shared* extension
  that `-n` disables, the test harness loads it explicitly via `-d extension=bcmath`
  (`tests/differential.rs::php_n_args`) and CI installs it (`setup-php` `extensions: bcmath`). This is
  the one deliberate exception to the "transpiled output uses only `-n`-available core" rule.

- **Decimal division + rounding (M-NUM S2) — shipped corners + deferrals.** `Decimal.div`/`Decimal.round`
  ship with the full seven-mode `RoundingMode` enum (injected on `import Core.Decimal`), single-sourced
  in `value::round_div` and mirrored by BCMath. Deferrals/corners: (1) **The fault cases are not runnable
  examples** — a zero divisor (`"decimal division by zero"`), a negative `scale`
  (`"decimal scale out of range"`), and an intermediate i128 overflow (`"decimal overflow"`) are clean
  faults, byte-identical on interp/VM (FaultKind parity) and the emitted PHP helper `throw`s the same
  body; but because every shipped example must produce identical *Ok* output, the faults are exercised by
  the kernel + native unit tests (`value::decimal_div_by_zero_is_a_clean_fault`, …) and the differential
  `agree_err` cases, not the example set. (2) **No default-scale division** — `Decimal.div` always takes
  an explicit `scale` (the whole point: no silent precision choice); there is no `Decimal.div(a, b)`
  overload. (3) **Decimal modulo SHIPPED** (2026-06-27) — `decimal %` is the exact remainder operator
  (`Op::RemD`); the result keeps `max(operand scales)` and a zero divisor faults `"decimal modulo by
  zero"`. (4) **A `scale` past 255** (`u8::MAX`) faults `"decimal scale out of range"` —
  far beyond any realistic money use, and an i128 decimal can carry at most ~38 significant digits anyway.

- **Float predicates + numeric conversions (M-NUM S3) — shipped corners + deferrals.** `Core.Math`'s
  `isNaN`/`isFinite`/`isInfinite`/`nan`/`infinity`/`negativeInfinity`/`integerDivide` and `Core.Conversion`'s
  `toFloat`/`toInt`/`intToDecimal`/`decimalToFloat`/`decimalToInt` ship as additive natives.
  Corners: (1) **`integerDivide` faults are not runnable examples** — a zero divisor (`"division by zero"`) and
  the `integerDivide(i64::MIN, -1)` overflow (`"integer overflow"`) are clean faults, byte-identical on
  interp/VM (FaultKind parity) and PHP `integerDivide` throws the matching class; but every shipped example
  must produce identical *Ok* output, so the faults are exercised by the `value::int_intdiv_truncates_and_faults`
  kernel test + the `math_intdiv` native test, not the example set. (2) **`Math.nan()`/`infinity()`/`negativeInfinity()`
  must not be *printed*** — Rust renders `NaN`/`inf`/`-inf` while PHP `echo`es `NAN`/`INF`/`-INF`
  (the pre-existing float-display divergence, also noted for `Core.Json`); the example exercises them
  only through the `bool`-returning predicates, never `Output.printLine(infinity())`. The `interp ≡ VM`
  spine is always byte-identical (both Rust); only printing a special value would diverge from PHP.
  (3) **`toInt(float): int?` / `decimalToInt(decimal): int?` return `null` on out-of-range / special
  inputs** — `toInt` is `null` for NaN/±∞/out-of-i64-range (deliberately avoiding PHP's `(int)NAN == 0`);
  `decimalToInt` is `null` when the integer part is outside i64. The i64 *edge* is closed with a shared
  exclusive upper bound (`9.2233720368547758E18`) on both sides because `i64::MAX` is not exactly
  f64-representable — verified by a near-edge probe (`value::float_to_int_guards_the_edge`). (4) **No
  `floatToDecimal`** — by design (float→decimal is lossy/surprising; use `Decimal.of(string)`); for a
  *rounded* decimal→int, compose `Decimal.round(d, 0, mode)` then `decimalToInt`. (5) **`decimalToFloat`
  is lossy by nature** — examples keep printed results to exactly-representable values (`12.5d`).

- **Math breadth + number formatting (M-NUM S4) — shipped corners.** `Core.Math` gains `sign`/`clamp`/
  `gcd` (int), `log`/`log10`/`exp`/`sin`/`cos`/`tan`/`pi`/`e` (float), and `numberFormat(float, int):
  string`. Corners: (1) **transcendentals are not printed *raw*** — `log`/`exp`/`sin`/… erase to PHP's
  libm, and a non-representable result would diverge between Rust's shortest-round-trip and PHP, so the
  guide exercises them at their *exact* IEEE-defined points (`exp(0)`=1, `sin(0)`=0, `cos(0)`=1, …) and
  prints real values through `numberFormat`, which collapses any last-ULP libm difference. The
  `interp ≡ VM` spine is always identical (both Rust). (2) **`numberFormat` rounding is byte-identical**
  (fixed 2026-06-27) — both `value::number_format` and `__phorj_number_format` now **digit-string
  round** the *shortest-round-trip* decimal (`__phorj_float`, identical to Rust's `{}` Display)
  half-away-from-zero by carry, NOT `(value * 10^d).round()`. So a half-way money value rounds the
  intended decimal identically on all three backends (`numberFormat(0.285, 2) == "0.29"`); the old
  `f64::round`-vs-PHP-`round` boundary divergence is gone. (3) **`gcd` with the
  `i64::MIN` magnitude faults** — `gcd(i64::MIN, i64::MIN)`/`gcd(i64::MIN, 0)` would be `2^63`, outside
  i64, so it is a clean `"integer overflow"` fault (EV-7), exercised by the `math_gcd` unit test, not the
  example set.

- **`Core.Json` — shipped corners + deferrals.** (1) **Float magnitude divergence from native
  `json_encode`:** Phorj renders a float with the positional shortest-round-trip form (`__phorj_float`)
  for consistency with interp/VM everywhere, so an extreme magnitude (`1e20`) stringifies as
  `100000000000000000000`, not json's `1.0e+20`. `interp ≡ VM ≡ real PHP` is always byte-identical (the
  PHP leg uses the same helper); only the comparison to PHP's *native* `json_encode` differs at
  magnitude extremes. (2) **Multi-package now works** (validated 2026-06-29): a multi-package project
  that `import`s `Core.Json` round-trips byte-identically `interp ≡ VM ≡ real PHP`
  (`examples/project/jsonmulti/`). The injected `Json` enum is a `package Main` type, so in a namespaced
  program its variant classes live in `\Main\`; the JSON runtime helpers (emitted in the global block)
  now reference them as `\Main\Object` etc. instead of bare names. (The companion fix: the loader's
  `Expr::Map` resolution arm — a cross-package call/type nested in a map literal `[k => v]` was
  previously left unresolved.) (3) **Reserved-variant collision
  edge:** an enum literally declaring both `Int` and `Int_` would collide after mangling — adversarial,
  not hit by any first-party code. (4) `NaN`/`Infinity` (non-JSON) stringify to `NaN`/`inf` tokens
  (consistent across backends, not standard JSON).

- **Stack traces — slice 1 (reporting) shipped; deferrals:** (1) catching/handling faults — a
  `try`/`catch` or `Result<T, E>` model — is a separate later slice; this slice only *reports* faults
  that abort. (2) Method/constructor/closure frames show `line`-only (no `file:line`) — their frame
  names are backend-synthesized, not in the loader's function→file map; free functions + `main` get
  full `file:line`. (3) Frame lines are statement-granularity, so a fault inside a multi-line
  expression may report the statement's start line. (4) Trace text is intentionally uncolored
  (matches Phorj's plain-diagnostic convention). (5) Stack traces do not yet print a "caused by"
  cause chain — the *data* exists (M-faults 2c: a `cause` field is preserved and, on transpile, populates
  PHP's native `$previous`), but the Phorj fault renderer does not walk it; folding the cause chain into
  the trace output is a later refinement.

- **Multiple inheritance — S6b/S6c shipped; deferrals:** `class C extends A, B` with `use`/`rename`/
  `exclude` resolution, diamond auto-merge, and `abstract` classes/methods are in. (1) **Decomposed-ancestor
  type/`instanceof` references — SHIPPED (S6c.3).** A multi-parent class lowers to `implements I…/use T…`,
  so the transpiler emits an ancestor type reference (a `Swimmer s = duck;` binding, an ancestor-typed
  parameter, or `duck instanceof Swimmer`) in its **interface form** (`ISwimmer`); full subtyping across the
  lattice is observable on all three backends byte-identically (`guide/inheritance-lattice.phg`).
  (2) **Field-collision detection shipped (S6c.1):** a
  same-named instance field inherited from ≥2 distinct parents is `E-MI-FIELD-CONFLICT` (no `insteadof`
  for PHP properties; resolve by redeclaring in the child). (3) **Constructor inheritance shipped (S6c.2a + S6c.2b):** a class with **no own
  constructor** inherits its parents' — single-parent runs the (transitively chained) ancestor's ctor;
  **multi-parent** runs a synthesized orchestrating ctor whose params are the parents' ctor params
  concatenated in `extends` order, executing each parent's ctor (with its arg slice) on the one instance.
  A class that declares **its own** constructor *under inheritance* now initializes inherited parent
  state by forwarding with **`parent.constructor(…)`** (B1b shipped — see (5)). Also a
  *non-promoted* ctor-param **name collision across two parents** would emit a duplicate PHP parameter
  (rare; promoted-field collisions are already `E-MI-FIELD-CONFLICT`). (4) A class that is **both a multi-parent leaf and an ancestor of another multi-parent
  class** ("multi-of-multi") takes the `implements/use` path and is not also emitted as a trait — a deep
  edge case outside S6's `package Main` scope. (5) **`super`/`parent` dispatch — B1a shipped (methods, single inheritance).** `parent.m(…)`
  (nearest declaring ancestor) and `parent(A).m(…)` (jump to a named transitive ancestor) invoke the
  inherited method an override shadows; resolution is lexical + non-virtual + single-sourced
  (`ast::resolve_parent_method`), one new `Op::CallParent`, transpiles to native PHP `parent::m`/`A::m`,
  byte-identical interp ≡ VM≡real PHP (`guide/parent-dispatch.phg`). Errors
  `E-PARENT-OUTSIDE-METHOD`/`-NO-PARENT`/`-NOT-ANCESTOR`/`-NO-METHOD`/`-AMBIGUOUS`.
  **B1b shipped (parent-constructor forwarding, single inheritance):** `parent.constructor(…)` (immediate)
  and `parent(A).constructor(…)` (named ancestor) run the parent constructor's effect — parameter
  bindings, promotions, field initializers, body — on the existing instance, lowered by *front-end
  inlining* before any backend (NO new `Op`/`Value`), byte-identical interp ≡ VM≡real PHP
  (`guide/parent-constructor.phg`). Statement-only inside a constructor body; codes
  `E-PARENT-CTOR-OUTSIDE`/`-STMT`/`-MI`.
  **B2 shipped (multiple-inheritance parent-*method* dispatch, transpiler trait aliasing):**
  `parent(A).m(…)` / `parent.m(…)` inside an MI class (or a decomposed-ancestor trait body) lower to a
  `private` trait alias — `use … { T<dp>::m as private __super_<dp>_<m>; }` ⇒ `$this->__super_<dp>_<m>(…)`
  (in a multi-package program `T<dp>` is namespaced and `<dp>` in the alias has each separator as `_`)
  (the interp/VM backends already dispatched MI via `Op::CallParent`; B2 fixes only the PHP emission).
  Byte-identical interp ≡ VM≡real PHP (`guide/parent-dispatch-mi.phg`). **Deferred:**
  (a) **multiple-inheritance constructor forwarding** via the bare form (`E-PARENT-CTOR-MI`) — the
  idiomatic per-parent `parent(P).constructor(…)` already works on all three backends (B1b inline);
  (b) a parent-method jump to a **non-direct** ancestor under MI (`parent(G).m()` through an MI arm) —
  PHP cannot alias a transitively-`use`d trait method, so this is a **clean transpile error** (the
  interp/VM backends handle it); (c) the **multi-of-multi** trait lowering — a class that is both an
  MI leaf and an MI ancestor takes the `implements`/`use` path and is not also emitted as a trait (a deep
  edge outside `package Main` scope); (d) an **overloaded** parent method (the compiler resolves via the
  `methods` table, which doesn't carry the overload set — single-method parents only for now).
  **(e) Cross-package single inheritance + parent calls now ship** (validated 2026-06-29): a
  `package Main` class may `extends` a library-package class (imported via `import`), inherit its
  constructor + fields, override its `open` methods, and call up with both `parent.m(…)` and the named
  `parent(Ancestor).m(…)` form — the loader mangles the `extends` parent name and the
  `parent(Ancestor)` reference to the library FQN, the transpiler emits `extends \Acme\Zoo\Animal` +
  `parent::m()`. Byte-identical `interp ≡ VM ≡ real PHP` over a two-level chain
  (`examples/project/inherit/`). Cross-package **multiple** inheritance (a class decomposed to PHP
  traits across packages) is still out of scope (the MI transpile path is `package Main`-only).

- **Interactive debugger — interpreter-only, tight v1 (M-DX S5).** `phg debug` (REPL) and
  `phg debug --dap` (editor DAP) step/inspect on the tree-walking interpreter only — the bytecode VM
  has no source-line/local-name table, so stepping it would need a debug-symbol subproject (the parity
  spine makes an interpreter session faithful to the VM/PHP anyway, the same rationale as the S3
  value-dump). Deferred to a later slice: **conditional breakpoints**, **watchpoints**, async `pause`
  (break into a running program), **multiple threads** (green-task debugging), and **VM stepping**.
  `quit` detaches and lets the program finish (rather than aborting — no new interpreter `Signal`).
  The DAP server runs the interpreter inline (not the 256 MB deep-stack worker — single-threaded so
  the `Rc`-heap `Value` never crosses threads), so extremely deep recursion in a *debugged* program
  runs on the default stack.

- **Value-dump on fault — interpreter-rich, VM backtrace-only (M-DX S3).** `phg run --dump-on-fault`
  prints the faulting frame's named locals; `phg run --dump-on-fault` prints the byte-identical
  backtrace but no locals section. The bytecode VM stores slot-indexed locals with no runtime
  slot→name table, so a byte-identical *named* dump would need a per-scope debug-symbol table —
  deliberately not built (the same interpreter-only rationale as the S5 debugger: the parity spine
  guarantees the backends agree, so a dump on the interpreter faithfully reflects a VM fault). Also
  deferred: the *faulting expression's operands* (only frame locals are captured — the offending
  sub-values are usually among them); a Release artifact emits nothing by design.

- **LSP diagnostics do not inject the Core preludes (pre-existing; affects every injected-type program).**
  `phg lsp`'s `diagnostics_for` (`src/lsp/mod.rs`) runs the *raw* checker (`checker::check`) directly on
  the parsed program — it does **not** run the `check_and_expand` front-end that injects the compiler
  types (`Core.Json`'s `Json`, `Core.Decimal`'s `RoundingMode`, `Core.Option`/`Core.Result`,
  `Core.Http`/`Core.Time` types). So an editor shows spurious `E-UNKNOWN-TYPE`/`E-UNKNOWN-IDENT` squiggles
  on `Option<T>`/`Result<T,E>`/`Json`/`Router`/… even though `phg check`/interp/VM and the differential
  are all clean on the same file. This is a **diagnostic-surface gap only** — the compiler is correct; the
  editor is over-reporting. It predates the Wave B work (it hits B-1's `core-result.phg` and B-2a's
  `option-combinators.phg` identically). Corrects the earlier "LSP DoD satisfied by construction" note:
  that holds for the combinator **natives** (registry-driven, resolved by the raw checker) but NOT for the
  injected **types**. **Same class, added by DEC-196 Q3 (2026-07-05):** the fault-intrinsic import
  discipline (`resolve_intrinsic_imports`) also lives only in `check_and_expand`, so the LSP raw checker
  never runs it — a valid QUALIFIED intrinsic call (`Assert.assert(x)` after `import Core.Assert;`) shows
  a spurious squiggle in-editor (the raw checker tries to resolve `Assert.assert` as a member/native and
  fails), even though `phg check`/interp/VM/differential are clean. The BARE form (`panic(...)` after
  a member import) is unaffected (the intrinsic resolves in the raw checker at `calls.rs`). So DEC-196 Q3's
  "editors free by construction" holds only for the bare form, not the qualified one — folded into the same
  dedicated LSP slice (route `diagnostics_for` through `check_and_expand`).
  Fix (a dedicated LSP slice): route `diagnostics_for` through the same prelude
  injection the CLI uses, with a test asserting an injected-type program is LSP-clean, on both editors.
  **Same class, DEC-197 (2026-07-05):** a bare member-imported module function (`printLine(x)` after
  `import Core.Output.printLine;`) resolves in the raw checker (`calls.rs` bare-call arm, driven by the
  `fn_imports` map built in `collect`), so it is LSP-clean; but the qualified whole-module form
  (`Output.printLine(x)`) resolves through the shared `import_map` and IS clean too — no new LSP gap
  beyond the injected-type one already listed. Folded into the same dedicated LSP slice.

- **DEC-197 — a non-callable local shadowing an imported function name resolves to the import.** The
  resolution order is `local > user fn > imported native`, but `check_call` only diverts a bare `name(…)`
  to a local when that local has a **function** type (`self.lookup(name) == Some(Ty::Function(..))`). A
  local of a *non-callable* type with the same spelling as a member-imported function
  (`import Core.Output.printLine; var printLine = 5; printLine("x");`) therefore falls through to the
  import and resolves to the native, rather than erroring "cannot call a non-function local". This is a
  narrow naming edge (a non-callable local named exactly like an imported function) and is **not a
  byte-identity divergence** — the bare→qualified rewrite is recorded once and every backend sees the
  same AST. The clean fix threads the full lexical binding set (not just function-typed locals) into the
  bare-call arm; it is deferred with the same scope as the loader-layer version below.

- **DEC-197 slice 2 (user-package function imports) — the loader layer inherits the same pre-scope
  shadow limitation.** Slice 2 resolves a bare member-imported cross-package function
  (`import App.Text.banner; banner(…)` / `var f = banner;`) in the loader (`build_function_imports` +
  `resolve_call`/`resolve_expr`), rewriting it to the same mangled FQN a qualified `Text.banner(…)` call
  produces (byte-identity inherited from the proven qualified cross-package path — interp ≡ VM structural,
  PHP manually verified since the project differential is interp ≡ VM-only). The loader is **pre-scope**, so
  it cannot honor `local > imported` for a local that shadows an imported function name — but this is the
  SAME limitation the loader already has for **same-package** function calls (a local `foo` shadowing a
  same-package `function foo` is likewise rewritten), so slice 2 is no worse than the status quo, and for
  `package Main` the mangle is identity (bare name preserved). Deliberately resolved at the loader layer
  for consistency with the existing same-package/qualified function resolution; the checker-layer full fix
  (threading lexical scope) would close both this and the slice-1 native gap above together.

- **Qualified injected names skip import-enforcement (pre-existing, shared by every injected type).**
  The "nothing in the wind" discipline (`enforce_injected::check_name`) enforces that a **bare** injected
  name is member-imported, but **early-returns on any dotted name** — so a QUALIFIED injected reference is
  accepted even with no covering import. This applies uniformly: `#[Integer.UncheckedOverflow]` (perf-wave)
  works without `import Core.Runtime.Integer;`, exactly as `#[Http.Route]` / `Http.Router` work without
  `import Core.Http;`. It is **not a byte-identity divergence** (recognition is single-sourced and every
  backend agrees) — only an under-enforcement of the import rule for the qualified form. Closing it means
  verifying the qualifier resolves to an actual module import, a general change touching all injected
  types (Http/Time/Decimal/Runtime.Integer) — deferred as one focused task, not chased per-feature.

- **Override signature checking — shipped; one PENDING ruling.** An override must accept every call the
  overridden method accepts (`E-OVERRIDE-SIG`): a return type that is the overridden one or a subtype
  (M-DX S1), parameters that are the overridden ones or wider (DEC-251(a)), the SAME number of parameters,
  and, when the parent overloads the name or is generic, an answering overload for each parent overload
  (a class that declares the name replaces the whole inherited overload set) with a fitting return. The
  check runs on every name of the class's resolved method table (declared, picked by a two-parent
  `use`/`exclude`/`rename` clause, or supplied by a trait) against every ancestor that carries the name
  (each `extends` branch, a trait-supplied parent method), and against every method a used trait declares
  (an `abstract function` requirement, a concrete method the class replaces, or the winner a
  `use`/`exclude`/`rename` clause picks from another trait or a parent; the trait's own bodies still
  call it with the trait's signature) (OVERRIDE-ARITY-UNCHECKED, 2026-12-10; until then another arity checked clean and the
  legs split, the VM reading the caller's operand stack). PENDING: **DEC-666** — a two-parent class that
  resolves a name with `use A.m;` and `exclude`s or `rename`s the other parent's `m` of another signature
  is refused, since a call through the other parent dispatches to `A`'s `m`.
  PENDING: **DEC-665** — PHP lets an override add trailing parameters that have defaults; Phorj refuses
  any arity change today, because defaults are filled from the static receiver's signature, so a
  `phg lift` draft with such an override fails `phg check` there. A default value an override drops,
  keeps or changes is filled from the static receiver on all three legs alike (PHP itself would use the
  callee's). Generic overrides are compared with the child's type parameters matched to the parent's
  by position, so some sound overrides are refused (conservative): a child generic type parameter with
  no counterpart in the parent in a return position, type parameters declared in another order, and a
  concrete parent position widened to a child type parameter (`m<U>(U a, U b)` over
  `m<T>(int a, T b)`). Since 2026-12-10 the VM also checks a virtual call's argument count against
  the dispatched method, with the tree-walker's fault (VM-VIRTUAL-CALL-ARITY-UNGUARDED), so an arity
  mismatch the checker misses faults on every native leg instead of reading the caller's stack. The
  guard covers arity only: an override that narrows a parameter's type or shape is still caught by the
  checker alone. No example ships for it: no program that checks clean reaches the guard.

- **Traits — S8 shipped; deferrals (all clean compile-time, or transpile-oracle-gated):** `trait`/`use`
  composition (methods, `mutable`/`static` state, a trait constructor, abstract requirements, property
  hooks) is in, byte-identical across backends + real PHP 8.4. Deferred: (1) **traits as types** —
  intentional and permanent; a trait is reuse, not a type (`E-USE-AS-TYPE`/`E-INSTANCEOF-TYPE`). Use an
  interface for the type side. (2) **generic traits** (`trait T<X>`) — mirror the generic-method gate;
  not yet parsed. (3) **cross-package traits now ship** (validated 2026-06-29) — a `trait` declared in a
  library package is imported with `import Pkg.Path.Trait [as A];` (it is still NOT a type —
  `Trait x` as an annotation stays `E-USE-AS-TYPE`) and composed with `use Trait;`. The loader registers
  the trait in the type symbol table and mangles both the declaration and the `use` clause to the same
  FQN, so the checker's by-name trait flatten lines up; the transpiler emits a native PHP `trait` in its
  package namespace and the using class composes it via `use \Acme\Mix\Greet`. Method reuse, a private
  helper, and an abstract requirement satisfied by the using class all work byte-identically
  `interp ≡ VM ≡ real PHP` (`examples/project/mixins/`). Narrower remaining edge: a cross-package
  trait-vs-trait *conflict-resolution* clause (`use P.m` across packages) is not yet exercised, and a
  trait whose member calls another *cross-package* free function inside its own body inherits the same
  loader-rewrite scope as a class. (4) **trait-vs-trait
  conflict-resolution transpilation — SHIPPED (Wave 1.3).** A collision resolved by `use P.m`/`rename`/
  `exclude` now lowers to a combined PHP `use P, Q { P::m insteadof Q; P::m as n; }` block (mirroring the
  MI-decomposition path), byte-identical interp ≡ VM≡real PHP (`guide/trait-conflicts.phg`). Narrower
  remaining edge: a collision where one trait supplies the method only via its *own* nested `use`
  (not a direct declaration) isn't detected by the clause builder — caught by the PHP oracle if it
  arises. (5) An immutable trait instance field takes an initializer (`int k = 9;`, run for every
  using class — row 4c, 2026-10-27) or a trait constructor (promotion); like a plain class, it can't be
  assigned via `this.f = …`, even in the using class's ctor. (6) `const`
  *class/trait* members are a pre-existing non-feature (`E-FIELD-INIT`), unrelated to traits.

- **Declaration visibility** (`public`/`internal`/`private`) ships for top-level declarations, but a
  few related cases are deliberately deferred: a visibility keyword **on a `type` alias**
  (`private type X = …` is a parse error — aliases are file-local and erased, so they cannot re-export
  a type across files anyway); and a visibility keyword on an `import` re-export. **Member-level**
  `Modifier` visibility (`private`/`protected` on instance fields, promoted ctor params, and methods)
  is now **checker-enforced** (Wave 1.1, `E-FIELD-VISIBILITY`/`E-METHOD-VISIBILITY`): an out-of-scope
  read/write/call is rejected up front so `interp ≡ VM ≡ transpiled PHP` all agree. Remaining
  *not-yet-enforced* corners (still PHP-only, narrower than before): a `private`/`protected` **static
  field** read externally (`ClassName.field`), and a member reached through an **intersection-typed**
  receiver. Both are rare and tracked for a follow-up; instance-field/method access — the documented
  hole — is closed.

- Tuples / map iteration, and `Set` union & intersection. The erased-generics *mechanism* ships in
  M-RT S7; the **generic stdlib natives** — `Core.Map` `keys`/`values`/`has`/`size`, `Core.List`
  `reverse`/`sum`, `Set` `of`/`contains`/`size`, and the **higher-order** `Core.List` `map`/`filter`/
  `reduce` (a closure run from a native, M-RT S7b-3) — all ship in M-RT S7b (see the *Maps*/*Generic
  natives* notes below). Set union/intersection and map iteration build on that path next. `Map<K,V>`
  literals + `m[k]` indexing ship in M-RT S3 — see the *Maps* note below.
- ~~`instanceof` against a **union**~~ — **now supported** (M-RT S4): a union-typed value is a valid
  `instanceof` left operand, and `if (s instanceof Circle)` narrows it. A union-typed *operand* and an
  intersection-typed *operand* are both accepted; what is still deferred is `instanceof` whose **right
  side** is an intersection (`x instanceof (A & B)`) — `Op::IsInstance` carries a single name, so this
  needs a new op or a lowering to `x instanceof A && x instanceof B` (M-RT S5 deferral).
- **The checked `as` cast (M4 casting axis 2) — deferred corners** (each rejected cleanly, never a
  panic). The cast **target** is a single class/interface *name* — exactly like `instanceof`'s right
  side — so a **union/intersection target** (`x as (A | B)`, `x as (A & B)`) and an explicit **generic
  argument** (`x as Box<int>`) are not parsed; a generic target erases its args (`x as Box` ≡
  `x as Box<…erased…>`, no runtime type arguments, same as `instanceof`). The cast **scrutinee** must
  be a class/union/intersection value (a primitive or an `Optional` left operand is `E-CAST-TYPE`), so
  a **chained cast on the optional result** (`(x as A) as B`, where `x as A` is `A?`) is rejected —
  bind/if-let the first cast, then cast the narrowed value. **Primitive targets** (`x as int`) are
  rejected by design (value *conversion* is the `Core.Conversion` axis).
- **Intersection types (M-RT S5) — deferred corners** (each rejected cleanly, never a panic): **two or
  more concrete classes** (`Cat & Dog` → `E-INTERSECT-MULTI-CLASS`; a value has exactly one class — this
  becomes meaningful only once class `extends` lands in S6), **primitive/enum/optional/function members**
  (`E-INTERSECT-MEMBER`), a **shared method with conflicting signatures** across members
  (`E-INTERSECT-SIG`; uninhabited because Phorj has no overloading **yet** — overloading is the next
  M-RT slice, after which this rule is revisited), `instanceof` with an **intersection right side**
  (above), and the **whole-intersection optional** `(A & B)?`. There is no match-over-intersection
  (an intersection is not a sum type).
- **Union types (M-RT S4) — deferred corners** (each rejected cleanly, never a panic): **enum members**
  in a union (`Color | Circle` → `E-UNION-MEMBER`; an enum is already a closed sum — match its variants
  directly), **optional/function members** (`E-UNION-MEMBER`),
  **common-member access on a raw union** (`(A|B).foo()` without narrowing — narrow first),
  and the **whole-union optional** `(A|B)?` (`?` is postfix on a single member; `A | B?` parses as
  `A | (B?)`). Use `T?` for nullability. (Else/negative flow-narrowing now *does* narrow the else-branch
  — see the flow-narrowing row below.)
- **Sealed hierarchies (W5-3) are whole-program.** A `sealed class`/`sealed interface`'s permitted
  subtype set is *every* subtype declared in the compilation — sound because Phorj flat-merges all
  files (first-party + vendored) into one program before checking (there is no separate compilation).
  Consequence/boundary: sealing is a **compile-time** guarantee for the program being built; a sealed
  base carries no runtime "closed" marker (it erases to a plain PHP interface/class), so a *different*
  program that extended it would not be constrained — Phorj does not ship pre-compiled libraries, so
  this is a design property, not a runtime hole. A `permits`-style explicit set and cross-package
  sealing enforcement are deliberately out of scope (the implicit whole-program set is the ruled model).
- **Flow-narrowing (M-RT pattern cluster S5.3) — what narrows and what doesn't.** Narrows: `if (x
  instanceof T)` / `if (x is T)` — **`is` and `instanceof` are full synonyms and both test/narrow
  primitives AND classes** (DEC-184: `x is int`, `s is Circle`) — (then → `T`, else → the remaining
  union members for a **class** union), `!(…)` / `&&` (true side) / `||` (false side) composing those,
  and an **early-return guard** (`if (!(x instanceof T)) { return … }` narrows the rest of the block).
  A **primitive** then-branch narrows the tested variable to a first-class arithmetic operand
  (`if (x is int) { x * 2 }` — real integer arithmetic on the VM, byte-identical). **`is null`**
  narrows an optional to its non-null inner. **Not narrowed** (deferred): the **primitive complement**
  — `if (x is int)`'s *else*, and the union-minus-tested-type in general — is NOT narrowed for
  primitives (a union local is opaque on the VM, so narrowing it would be checker-accepts/VM-rejects);
  reach it with a nested `is`/`match`. The general "erased/union value as a first-class VM operand" fix
  is tracked as **W2-12**. (Classes narrow both directions; only the *primitive* complement is bound.)
  Also not narrowed (deferred): the *true* side of `a || b` (a
  disjunction implies no single fact); **common-member access on a raw union** without narrowing;
  **`x == null` / equality-literal refinement** — Phorj rejects comparing an optional/union to a
  literal (`T? == null`, `int|string == "ok"`), so there is no such narrowing source (use if-let /
  `??` / match-over-optional / match-over-union instead); **post-match scrutinee narrowing** — a
  `match` is an expression and its arms are expressions (no statement-match with diverging arms), so
  there is no fall-through to narrow. (**if-let and while-let `when` guards both ship** — see the
  pattern-cluster note below.)
- ~~interfaces/classes/enums in a library (non-`main`) package~~ — **now supported** (M-RT
  cross-package types): a library package exports types, consumed via `import Pkg.Path.Type [as
  A]`; `E-PKG-TYPE` is retired. Remaining limits: the **module-qualified** type form (`import
  acme.geometry;` then `Geometry.Point`) is deferred (the terminal `import` is the shipped form);
  variant/type names must be unique across all merged packages; generic *types* (`Box<T>`) are a
  separate pending slice.
- Operator overloading (method/function overloading, traits, and property accessors/hooks **now ship** —
  exceptions `try`/`catch`/`throw` ship too)
- Sized integers (`i8`..`u64`), top-level `const` declarations (the `decimal` primitive now ships — M-NUM S1;
  `final` **is** enforced — classes/methods are final-by-default)
- `match` outside return / variable-declaration-initializer position (a bare `match` statement is a parse
  error; use it in a `return` or a variable initializer)

## Pattern cluster (M-RT S5.1 / S5.2) — deferred refinements
- **Match-arm guards ship** (`pat when <cond> => …`, contextual `when`, byte-identical, no new `Op`).
  **if-let `when` guards ship** (S5.3 — `if (var u = opt when u.active) { … } else { … }`: the guard is
  the if-let node's own `guard` field, evaluated once after the bind with `u` in scope; the else runs on
  bind-fail and guard-false alike) and **while-let `when` guards ship** (S2.4 — `while (var x = opt
  when g) { … }`, desugared to `while (true) { if (var x = opt when g) { … } else { break; } }`).
  Byte-identical interp ≡ VM ≡ real PHP. (Until 2026-12-09 the if-let guard was a parser desugar that
  copied the else-block, which made a guarded `else if` chain grow exponentially and made `phg format`
  write the expansion back: IFLET-GUARD-EXPONENTIAL, fixed.)
- **Struct destructuring ships** (S5.2: shorthand `Point { x, y }`, rename `Point { x: px }`, full
  nesting, plus nested type patterns in variant payloads `W(Circle c)`). Deferred corners:
  (1) a struct pattern reads instance fields by name, and a field is unset only while a constructor
  runs. Every leg runs a pattern's tests first: a literal or nested sub-pattern over an unset field
  faults like a direct read, in written order, and a binding the arm uses faults once the whole
  pattern has matched (so a pattern whose later test fails takes the next arm). `phg check` rejects
  such a read when the pattern is a
  `match (this)` or `var R { … } = this` in the constructor or an initializer (INIT-READ-VIA-STRUCT-PATTERN,
  fixed 2026-12-09: the tree-walker used to treat it as a silent no-match). A `_` step reads nothing on
  any leg. One asymmetry is left: a binding the arm never uses, or one before a false guard that ignores
  it, faults on the tree-walker and in PHP but not on the VM, which loads it only when used
  (STRUCT-PATTERN-UNUSED-BINDING-READ, waiting on DEC-660). (2) A
  refutable nested pattern never discharges its variant/struct's exhaustiveness, even when it is in
  fact total over a concrete payload type (`W(Circle c)` on a `Circle`-typed payload still needs a
  fallback) — the checker doesn't prove payload-subtype totality. A struct pattern counts likewise: `Circle { r: 0 }` discharges `Circle` only with every field a binding or `_`, so `Circle { r: 0 } => …, Square q => …` alone is refused as missing `Circle` (fixed 2026-12-10, STRUCT-PATTERN-REFUTABLE-FIELD-DISCHARGES: it used to check clean and fault `non-exhaustive match` at run time on every leg). (3) Struct patterns on **generic
  classes** bind fields at their declared (un-substituted) type. (4) Flow-narrowing (negative/else,
  early-return, post-match, equality) is the remaining **S5.3** sub-slice.
- **Fixed-length lists `[T; N]` ship** (Phase 1 types slice: compile-time length, static literal-index
  bounds, `[T; N]` → `List<T>` assignability, length-preserving element-set; erases to a PHP array).
  Deferred: (1) the **irrefutable-destructuring payoff** (`var [a, b] = pair`) lands with
  let-destructuring (slice 5); (2) a **zero-length `[T; 0]`** can't be initialized from a literal (the
  empty `[]` has no inferable element type — "cannot infer element type of empty list literal"); (3)
  static bounds cover only **literal** indices — a constant-folded expression index (`p[1 + 1]`) is left
  to the runtime check; (4) the length is invariant and not assignable from a `List<T>` (a list has
  unknown length) — round-trip through a typed local if you need to narrow.
- **Or-patterns ship** (Phase 1 operators slice: `1 | 2 | 3 => …`, `Red() | Yellow() => …`, parser-
  desugared to one arm per alternative, no backend change). Deferred: alternatives must be
  **binding-free** (`E-OR-PATTERN-BIND`) — `Some(_) | None()` is fine but `Some(n) | None()` is
  rejected, since the shared body cannot know which alternative matched. Same-binding-across-
  alternatives (Rust's `Some(n) | Other(n)`) would need a binding-consistency check; split into
  separate arms for now. Or-patterns are also only available at the **arm top level** (not as a
  nested sub-pattern inside a variant/struct payload).

## Mutation milestone — deferred corners

In-place mutation ships incrementally (immutable-by-default, `mutable` opt-in): mutable locals +
reassignment (M-mut.1), compound-assign + `++`/`--` + `??=` (M-mut.2), condition loops (M-mut.3),
`clone with` (M-mut.4a), value-type element set `xs[i]=e`/`m[k]=e` (M-mut.5), **shared-mutable
instance fields `o.f=e`** (M-mut.6 — instances are handles; see `examples/guide/mutable-fields.phg`),
**`static`/`static mutable` class fields** `ClassName.field` (M-mut.7a), and **property hooks**
`T name { get => …; set(T v) { … } }` (M-mut.7b — virtual get/set, subsumes the old get-hook plan;
see `examples/guide/property-hooks.phg`). The milestone is **feature-complete**. Each slice is
byte-identical `interp ≡ VM ≡ real PHP`. Still deferred (each is either a clean compile-time error or
an explicit non-goal, never a panic):

- **No cycle collector.** Instances are shared-mutable handles, so `a.next = b; b.next = a` forms a
  reference cycle that `Rc`/`Drop` cannot reclaim — it **leaks until process exit** (the HHVM
  per-process model, Fork-3). Fine for a run-once CLI; a trial-deletion collector lands only if a
  long-lived-cycle need appears (e.g. `serve`). `==` on a cycle is *safe* (cycle-guarded `eq_val`,
  F4) — it terminates rather than overflowing the stack.
- **No identity `===`.** Only structural `==` exists; an `Rc::ptr_eq`-based identity operator is an
  optional future addition.
- **Nested place-stores — partly shipped.** A **local-rooted nested value index** `grid[i][j] = e` /
  `m[k1][k2] = e` (any depth) **now works** (Spec `2026-07-01-nested-value-index-assign`; `value::set_nested`
  + `Op::SetPathLocal`, COW root-to-leaf, byte-identical). Still deferred: a **field-base** indexed target
  `this.f[i] = e` / `obj.f[i] = e` (`E-ASSIGN-TARGET` — "a field base lands in the next slice", slice 1b),
  and a field-set on an intersection-typed object. A plain field path `a.b.c = e` *is* supported.
- **Property hooks are virtual-only** (M-mut.7b). A hook declares no storage of its own — its get/set
  bodies read and write *other* fields. **Backed hooks** (a hook with its own slot + the PHP
  `$this->name` self-reference), **hooks on `static` fields**, **hooks in interfaces**, and
  **abstract/overridable hooks** are deferred. Promoted/declared fields with no explicit visibility
  transpile to PHP `public` (Phorj does not enforce field visibility at runtime; `readonly`/`final`
  emission is not done — immutable fields are already write-prevented by the checker).

## Dogfood findings (M-DOGFOOD — porting a real PHP OOP benchmark suite)

Porting the PHP `benchforge` suite surfaced these characteristics (see the demo at
`/stack/projects/phorj-app/`). None is a bug — they are the value-semantics design showing through —
but they shape how imperative code ports:

- **No by-reference / `mutable` parameters.** A parameter cannot be declared `mutable` (parse error),
  and lists/maps/sets are value-type (COW), so mutating a container passed to a function never
  propagates back to the caller. Combined with the nested-place restriction above, **in-place
  imperative array algorithms that mutate a container across a call boundary cannot be expressed** —
  e.g. PHP's `quicksort(array &$arr, …)`. The Phorj idiom is **functional** (return a new container;
  `List.map`/`filter`/`reduce`, `List.sort`) or **keep the mutation in one scope on a `mutable` local**
  (a local `xs[i]=e` is O(1) since the W8 fix). A decision to support in-place cross-call mutation
  (by-ref/`inout` params) is a future language question, not a defect.
- **Group-by / accumulator patterns DO work — via a shared-mutable class instance, not nested value
  arrays.** PHP's `$groups[$cat]['sum'] += …` (nested value-array) has no direct equivalent, but the
  idiomatic Phorj form does: a `Map<K, AccClass>` where the accumulator is a **class** (instances are
  shared-mutable handles), so `groups[cat].sum = groups[cat].sum + v` mutates the held instance in
  place — verified `interp ≡ VM` in the ported `AggregationBenchmark`. Only a **nested *value*-container**
  index-assign (`grid[i][j]=e` for a `List<List<int>>` matrix, `m[k1][k2]=e` of value types) hits the
  nested-place wall. So of the benchforge suite, Fibonacci/PrimeSieve/**Aggregation** are ported;
  Sorting (in-place recursive quicksort) needs by-ref params. **Matrix's nested-value index-assign
  (`grid[i][j]=e`) is now IMPLEMENTED** (Spec `2026-07-01-nested-value-index-assign`), so the only
  remaining genuine blocker is Sorting's by-ref recursion — not group-by, not matrix.
- **No empty `Map`/`Set` literal.** `[]` is always an empty *list* (its element type resolved from the
  expected type since W0). There is no `[:]`-style empty-map literal, and `[]` cannot stand in for an
  empty `Map<K,V>`/`Set<T>` binding (the runtime value would be a list). Build a non-empty literal, or
  a one-entry map, or use a constructor. (Empty-`[]`-as-Map/Set would need a backend signal — deferred.)
- **`instanceof` rejects an enum variant** (`E-INSTANCEOF-TYPE`) — it accepts only a class/interface.
  Dispatch on an enum variant with a `match` (there is no statement-`match`, so a `match` **expression**
  returning e.g. `bool` behind an `if` is the idiom).

## Error model Slice 2a (M-faults) — deferred refinements

The value tier (`Result<T, E>` + `?`) and the panic tier (`panic`/`todo`/`unreachable`/`assert`) ship in
2a, byte-identical `interp ≡ VM ≡ real PHP`. The enforced `throws E` exception tier (with `try`/`catch`/
`finally`) is Slice 2b. Deliberately deferred (each rejected cleanly, never a crash):

- **`?` is allowed only as a whole let-initializer** (`int a = f()?;`). Nested (`g(f()?)`) or
  `return f()?` is `E-PROPAGATE-POSITION` — bind to a local first. [Verified: PHP cannot caller-return
  from inside an expression; a general A-normal-form hoist is deferred.]
- **`?` works on `Result` only this slice** — the `throws`-call propagation mode lands with 2b.
- **A fault intrinsic's message must be a string literal** (`E-INTRINSIC-LITERAL`) — it is baked into the
  fault at compile time. Interpolated/computed panic messages are deferred (would need a runtime-string
  fault path).
- ~~**`?`-unwrapped payloads are not specialized arithmetic operands on the VM**~~ — FIXED 2026-11-20
  (TRY-UNWRAP-OPERAND, plan `docs/plans/2026-11-20-try-unwrap-operand.plan.md`): `var h = f()?; h + 1` failed
  `` `h` is not numeric `` on `phg run` alone; the checker now hands the unwrapped `Success` type to the compiler at
  the `?`'s span. Regression `try_unwrapped_var_is_an_arithmetic_operand`. A bare-`T` payload of a generic
  function stays unknown, as any `T` does.

## Error model Slice 2b (M-faults) — deferred refinements

Checked exceptions — `throws`/`throw`/`try`/`catch`/`finally` and `?`-throws — ship in 2b, byte-identical
`interp ≡ VM ≡ real PHP` (`examples/guide/errors.phg`). Notes and deliberate deferrals:

- **Panics/faults are uncatchable by design.** A `panic`/`todo`/`unreachable`/failed `assert`, or a
  runtime fault (division by zero, index out of range, …), is a separate tier from a `throw`: it passes
  straight through every `catch` and aborts the program with a stack trace. Only a `throw` of an `Error`
  subtype is catchable. This is intentional — panics signal bugs, not recoverable conditions.
- **Multi-type catch is supported** — both multiple sequential `catch (X e) catch (Y e)` clauses and a
  union `catch (A | B e)`. A clause shadowed by an earlier (broader/equal) one is `W-CATCH-UNREACHABLE`
  (a non-fatal lint, like the dead-code lints).
- **A raw union catch binding cannot read a common member** — `catch (A | B e) { e.message }` is rejected
  because `e: A | B` and common-member access on a raw union is itself deferred (pre-existing S4 gap).
  Catch the types in separate clauses, or narrow with `instanceof`, to read a field.
- **Throw-across-a-higher-order-native is implemented but not yet source-reachable.** The runtime unwinds
  a `throw` out of a closure passed to `Core.List.map`/`filter`/`reduce` correctly on both backends, but
  a lambda **cannot declare `throws`** yet, so an uncaught `throw` inside such a closure is
  `E-THROW-UNDECLARED` at compile time. The mechanism is in place ahead of lambda-`throws`. **Corrected 2026-12-09 (deep review, SLICE-STATE DEFECT QUEUE § E):** it is reachable: a checked exception escapes a clean-checking program through a lambda (CHECKED-THROW-ESCAPES-VIA-LAMBDA).
- **`throws` on a *method* or *interface* is parsed and checked inside the body, but not discharged at
  the call site**, and **`?`-throws works on a free-function call only** (not a method call). Both are
  follow-ups; free-function `throws` is fully enforced.
- **`finally` cannot return a value**: a `return`, a Result-mode `?` (a `return` of the `Failure`), a
  `break` or a `continue` that would leave a `finally` is the check error `E-FINALLY-EXIT` on every leg
  (DEC-595, DEC-596, DEC-659) — a deliberate non-goal (PHP allows the `return` but deprecates it on 8.6, and it
  silently loses the error in flight).
- **Cause-chains ship in Slice 2c** (`examples/guide/cause-chain.phg`): a conventional `cause` field of
  type `Error?` on an `Error` subtype is routed into PHP's native exception chain
  (`parent::__construct($message, 0, $cause)` → `getPrevious()`); the Phorj backends read it back as a
  plain field, byte-identical `interp ≡ VM ≡ real PHP`. Two deliberate deferrals remain: **reading a
  cause through PHP's `getPrevious()` accessor** (a `.cause()` method form, as opposed to the field read)
  is only meaningful for a *foreign* PHP exception, so it folds into **PHP interop (M8.5)**; and
  **catching PHP-thrown exceptions across the interop boundary** now ships in **M8.5 S3a** —
  `declare class … implements Error` makes a foreign exception catchable (`catch (\Name $e)`,
  PHP-target-only). Still open: reading a cause via `getPrevious()` as a method, and a typed `?` catch
  over a foreign throw.

## Interop (M8.5) — deferrals

`declare function`/`declare class` (S1/S2), `.d.phg` ambient declaration files + foreign-exception
`catch` (S3) all ship — PHP-target-only, validated via transpile → real PHP golden (`tests/interop.rs`).
Open corners (each is a documented bridge limit, never a crash):

- **A `.d.phg` symbol is a global** (`\strlen`) with no package, so it is not in the package symbol
  table — a bare call to a foreign name that also exists as a package function is resolved foreign-first
  by the transpiler. Keep foreign declaration names distinct from your package function names.
- **Vendored declaration bundling is deferred** — a `*.d.phg` is collected only from the project's own
  source root, not from a dependency's `vendor/<name>/` tree.
- **`phg build` stays single-file** — it does not merge a project's `.d.phg` (or any multi-file project).
- **No `.d.phg` generation from PHP source**, no namespaced foreign symbols beyond a single leading `\`,
  no foreign *generic* PHP types, and **running** a foreign program on the Rust backends (needs a PHP
  FFI — out of scope; `E-FOREIGN-RUNTIME` refuses it, transpile instead).

## Totality cluster (M-RT) — deferred refinements

Return-on-all-paths (`E-MISSING-RETURN`), the `never` bottom type, and the `W-UNREACHABLE` /
`W-MATCH-UNREACHABLE` dead-code lints ship and are byte-identical `interp ≡ VM ≡ real PHP` (see
`examples/guide/totality.phg`). The termination analysis is deliberately **structural and
conservative** — it claims divergence only for shapes it can prove, so it never rejects a function
that does return on every path. The corners below are deferred (each is sound, never a crash):

- **`never` is only usefully inhabited by infinite loops today.** A `: never` function must diverge;
  the only divergence producers in the current language are an infinite loop (`while (true) {}` /
  `for (;;) {}`) and a call to another `never` function. The natural producer — `throw`/`panic` — lands
  with the error model (**M-faults Slice 2**), at which point `never` lights up fully. The type, its
  PHP `never` emission, and the divergence analysis are wired correctly ahead of that.
- **`expr_is_never` recognises only free-function `never`-calls.** A method or closure call that
  returns `never` is not yet treated as a divergence point (it needs receiver typing in the structural
  pass). Workaround: none needed — the only effect is a possible (over-strict) `E-MISSING-RETURN` after
  such a call, not unsoundness; in practice no shipped code hits it.
- **No flow-typing beyond structural termination.** An exhaustive `match` *statement* (not in `return`
  position) whose every arm diverges is not recognised as divergent, and a `break`/`continue` inside a
  conditionally-true loop is analysed only for the `while (true)`-with-no-`break` shape. Restructure to
  a trailing `return` if the checker asks for one.

## Method & function overloading (M-RT) — deferred refinements

Dynamic multiple dispatch over free functions and class methods ships and is byte-identical
`interp ≡ VM ≡ real PHP` (`examples/guide/overloading.phg`). Deliberate deferrals:

- **Overloaded constructors** are not supported (PHP cannot overload a constructor either; Phorj has
  constructor promotion and — when it lands — default arguments). Overload a static factory method.
  **CTOR-OVERLOAD-ACCEPTED** (found 2026-12-09, P0 proposed, PENDING DEC-634): nothing rejects a second
  constructor. `class P { int q = 3; constructor() {} constructor(int y) {} }`, then `new P(4)` checks clean; the VM gives an int (`cannot read .q on int` at `p.q`), the
  tree-walker faults `constructor of P expects 0 args, got 1`, PHP fatals `Cannot redeclare P::__construct()`
  [Verified: release binary and PHP 8.6, 2026-12-09].
- **Return-type overloading SHIPPED for free functions** (M-RT Slice C1, 2026-06-29): free functions
  may share a name AND parameter signature, differing only in return type, resolved at compile time by
  an explicit `<Type>f(args)` selector and mangled per return before any backend
  (`examples/guide/return-overloading.phg`, byte-identical `interp ≡ VM ≡ real PHP`). Remaining C1
  deferrals: (1) **methods SHIPPED** (M-RT S2.2, 2026-06-29): a class method may now return-overload too
  (`examples/guide/method-return-overloading.phg`), resolved by a `<Type>receiver.m(args)` selector and
  mangled per return (`read__ret_int`), byte-identical `interp ≡ VM ≡ real PHP`, no new `Op`. Method
  scope is **C1-equivalent** (deliberately tighter than free fns): the selector is the ONLY resolving
  context — a bare method overload call is `E-OVERLOAD-NO-CONTEXT` even at a typed binding/`return`
  (no C2 sink for methods yet); a **single declaring class** only — a return-overloaded method
  overridden across an `extends`/interface hierarchy (a base-typed receiver resolving the mangled name
  through a subclass) is handled as follows since 2026-12-10 (DEC-676): a set overriding or implementing a single method, or a single method overriding a set, is `E-OVERRIDE-SIG` (it used to check clean and run the BASE body on every leg, RETURN-OVERLOAD-OVERRIDE-BYPASSED); a full set overriding a full set works; and a return-overloaded method on a
  *generic* class works for concrete-return members (the type param is substituted at the selector) but
  a member returning the bare class param is not selectable; (2) **C2 sink-widening is partial** — a *typed
  binding* and a *`return`* now resolve a selector-less call from their declared type, but the remaining
  sinks (typed *reassignment* `x = f()`, typed *field write* `this.f = f()`, *argument* to a
  non-overloaded typed parameter) still need a `<Type>` selector, and `E-OVERLOAD-SELECT-CONFLICT`
  (selector disagrees with a sink) is still reserved (a selector at a sink currently just type-checks
  its result against the declared type); (3) **mixing** parameter- and return-overloading in one name is rejected (`E-OVERLOAD-RETURN`) —
  a name is either parameter-overloaded (distinct params, shared return) or return-overloaded (identical
  params, distinct returns); (4) the per-return mangled name (`f__ret_int`) is a slug of the return
  type's display, so two return types with the same slug (pathological — e.g. a user type literally
  named like another type's slug) could collide — not observed in practice.
- **Generic overloads** are rejected (`E-OVERLOAD-GENERIC`): a generic declaration must be the sole one
  of its name. A first-class *value* of an overloaded function is also rejected (`E-OVERLOAD-FN-VALUE`)
  — call it directly or wrap the intended overload in a lambda.
- **Ambiguity is detected at runtime, not compile time.** A cross-cutting multi-argument overload set
  with no unique most-specific match for some call faults cleanly *when that call runs*
  (`ambiguous overloaded call to …`, byte-identical on both backends). A compile-time ambiguity check
  is a future refinement; identical signatures are already rejected at declaration
  (`E-OVERLOAD-DUPLICATE`).
- **PHP-erasure overload collisions are REJECTED at declaration** (`E-OVERLOAD-ERASE`, 2026-06-27):
  overloads that differ *only* by `string`-vs-`bytes`, or *only* among `List`/`Map`/`Set` (both erase
  to PHP `string` / `array`), are caught at compile time rather than producing a transpile-only
  divergence on an ambiguous call. Differentiate by another parameter or merge them. (The general
  runtime-ambiguity case for distinguishable multi-arg sets is still a runtime fault — see above.)
- **Overload × intersection types**: the S5 `E-INTERSECT-SIG` agreement check uses the first overload
  as the representative when an intersection member's method is itself overloaded — a full
  overload-aware intersection check is a follow-up.

## Generics (M-RT S7) — deferred refinements

Erased generics ship for **free functions, class methods, classes, and enums**: `function id<T>(T x)
: T`, `class U { function id<T>(T x): T … }`, `class Box<T> { … }` / `class Pair<A, B> { … }`, and
`enum Option<T>` / `enum Result<T, E>`, inferred at the call site / at construction / at the variant
constructor, byte-identical `interp ≡ VM ≡ real PHP` (see `examples/guide/generics.phg`,
`generic-methods.phg`, `generic-types.phg`, `generic-enums.phg`). There is no monomorphization — type
parameters are erased to PHP `mixed` before any backend; a generic class/enum value carries no runtime
type argument (`instanceof Box<int>` ≡ `instanceof Box`). These refinements are deliberately deferred
(each rejected cleanly or simply unavailable, never a crash):

- **Narrowing to a generic class takes its type arguments from the static type, when that is sound**
  (since 2026-12-10). A type pattern (`Box b =>`), `instanceof Box` and `x as Box` over `Box<int> | Other`
  give `Box<int>`, so `b.v + 1` is an `int` sum on every leg and over `Box<string> | Other` it is refused at
  check. When the static type does not name the arguments (`Shape s` narrowed to `Bag`, two different
  `Box<…>` members, a member some subclass of `Box` could also be), the members stay erased and every check
  accepts them: a wrong assumption about the payload is then a disagreement between the legs (the VM refuses
  the program, the tree-walker faults, PHP coerces). What those members should be is PENDING as DEC-667.
- **A subclass of a generic class cannot fix its type arguments.** `class IntBox extends Box<int>` is a
  parse error, and `class IntBox extends Box` keeps `T` unbound, so `parent.constructor(7)` is refused
  (`argument 1 expects `T``). Extend a non-generic class, or hold a `Box<int>` in a field. A refusal, so a
  missing feature rather than a defect; not scheduled.

- **Turbofish (DEC-208 slice A) — call-site scope.** Explicit type arguments (`identity<int>(5)`,
  `obj.method<T, U>(…)`) are supported on **user generic free functions and user generic methods**
  (instance and static), byte-identical to the inferred form (see `examples/guide/turbofish.phg`).
  Explicit type arguments on any *non-generic* callee, and on a **native/built-in** function
  (`List.reverse<int>(…)`), a **UFCS-dispatched** free function called method-style, a **constructor**
  / enum-variant construction, a **lambda value**, or a **return-type-overloaded** call are rejected
  (`E-TURBOFISH-NON-GENERIC`) — natives carry no ordered type-parameter list, so native turbofish is a
  clean follow-up, not a crash. Wrong type-argument count is `E-TYPE-ARG-COUNT`.

- **A generic-typed *result* is a specialized operand only when the return *echoes a parameter*
  (S2.1 — partial).** A generic free function whose declared return is *exactly* one of its own
  parameters (`id<T>(T x): T`, `firstOr<T>(List<T>, T): T`) now records that parameter index
  (`FunctionDecl::generic_ret_from_param`, set in `erase_generics`); the VM compiler's `ctype` recovers
  the erased result's operand type from that argument, so **`identity(7) + 1` and `firstOr(xs, -1) * 2`
  now specialize on the VM** exactly as the interpreter evaluates them (byte-identical, gated by
  `examples/guide/generics.phg`). [Verified: both `run` and the VM print `8`.] **Generic *methods*
  echoing a param now work too** (S2.1-methods, 2026-06-29): `erase_generics` computes the echo index
  for class methods, threaded into the compiler as `method_generic_ret_from_param` and recovered in the
  method-call `ctype` arm, so **`u.pick(7, 8) + 1`** (a method `pick<T>(T a, T b): T`) specializes on
  the VM (`examples/guide/generic-methods.phg`, differential `generic_method_result_echoing_param_is_vm_operand`).
  [Verified: `run` ≡ the VM ≡ real PHP.] **S2.1-broad CLOSED** (2026-06-29) — the general fix shipped:
  the checker records a **reified-operand side-table** (`expr span.start → Ty` for `Call`/`Member`/`Index`
  results whose resolved type is concrete) returned from `check_resolutions`, threaded to the VM compiler
  via `check_and_expand_reified` + `compile_with`, and consulted FIRST in `ctype` (entries that map to
  `CTy::Other` are dropped at the compile boundary, so a non-operand result never overrides the normal
  path). This closes **every** previously-deferred case: a method returning the *class* `T` via a field
  (`box.get() + 1`), a generic **field** read (`box.value + 1`), a `List<T>`/`Map`-typed return
  (`List.sum(g.all()) + 1`), and a multi-param-derived return — all specialize on the VM exactly as the
  interpreter evaluates them (the checker is authoritative on the runtime type; erasure doesn't change
  it). `examples/guide/generic-types.phg`, differential `generic_class_member_results_are_vm_operands`;
  byte-identical `interp ≡ VM ≡ real PHP`. The field-based `generic_ret_from_param` paths still work (the
  side-table just wins first). No new `Op`/`Value`.
- **Generic *interface* methods** are a non-parse — an interface method's signature is built with an
  empty type-parameter list, so a `<T>` there is never consumed. Generic methods on *classes* work.
- **Cross-package generic *library* types now ship** (validated 2026-06-29) — a generic class
  (`Box<T>`, `Pair<A, B>`) declared in a library package is consumed from another package via
  `import Pkg.Path.Type`, inferred at construction and recovered at each use site, with invariant
  type arguments enforced across the package boundary. The loader leaves the type parameter untouched
  and `erase_generics` removes it before any backend, so it rides the same erasure path as a
  `package Main` generic class — byte-identical `interp ≡ VM ≡ real PHP`
  (`examples/project/genericbox/`). Generic *enums* in a library package are the same erasure path but
  not yet covered by a shipped example; cross-package generic *methods* on a non-generic library class
  likewise ride the existing method machinery.
- **Explicit type arguments at construction** (`Box<int>(7)`) are not parsed — the type argument is
  inferred from the constructor arguments. An explicit *annotation* (`Box<int> b = Box(7)`) does work.
  A type argument the arguments do not mention (`new Bag()` for `class Bag<T>`) comes from the declared
  type of the place the value goes (`Bag<int> b = new Bag();`, a `return`, a parameter, a field, an
  assignment target), or is refused with `E-GENERIC-UNINFERRED` (since 2026-12-10,
  GENERIC-WILDCARD-ALIAS); a generic function's parameter is not a declared type, so
  `wrap(new Bag())` is refused too, and so is a construction nested in another generic construction's
  argument (`Cell<Bag<int>> c = new Cell(new Bag());`: the outer parameter is still being inferred) and
  one passed to a generic native (`bags.append(new Bag())`, whose parameter is the native's own `T`).
  DEC-668 (2026-12-10) admits `new Bag<int>()`, which lifts both; queued as GENERIC-NEW-EXPLICIT-ARGS.
- **Generic enums** (`enum Option<T>` / `enum Result<T, E>`) ship, with the same scope as generic
  classes: `package Main`-only, inference-only construction (no `Some<int>(7)` explicit-argument form —
  use an annotation, `Option<int> n = None();`), invariant, no bounds, no generic *enum methods* (enums
  have no methods). A match-bound payload is reified at the scrutinee's concrete type (`Some(n)` over an
  `Option<int>` binds `n: int`), but — like every erased generic — that payload is `mixed` to the
  backend, so it is **not a specialized VM arithmetic operand** (the operand limitation above); since
  match arms are single-expression, return the payload into a typed local for arithmetic.
- **Same-head generic types ARE now invariant at an assignment boundary** (fixed — Soundness Batch B,
  finding #2). `Box<string>` / `Option<string>` is correctly **rejected** where `Box<int>` /
  `Option<int>` is expected. The nominal assignability arm now splits same-head (invariant type-arg
  comparison) from a true subtype edge, so the reflexive-name short-circuit no longer smuggles a
  mismatched type argument through. An enum variant's un-inferred type arg (`new None()` ⇒
  `Option<Error>`) still binds via the per-arg `Ty::Error` wildcard (harmless: the value never
  changes and holds no value of the missing argument); where two types merge (`match` arms, `if`
  branches, literal elements, a generic binding) the wildcard takes the other side's argument, so
  `None()` and `Some("x")` are an `Option<string>`; a `var` cannot take one where it could
  later hold another type: `mutable var o = new None();` and `var xs = [new None()];` are
  `E-GENERIC-UNINFERRED`; and a class construction never leaves one. (A nested un-inferred placeholder under another generic
  head — e.g. `Box<Option<Error>> -> Box<Option<int>>` — is conservatively rejected rather than bound;
  a rare, safe over-rejection.)
- **A generic function used as a first-class *value*** (`var f = id;` then `f(x)`) is not supported —
  call a generic function directly so the call site can infer its type parameters. (A monomorphic
  named function as a value already works — M3 S3.)
- **An empty list literal `[]` passed straight to a generic parameter** (`firstOr([], x)`) cannot
  infer the element type and is rejected — pass a non-empty list, or bind it to a typed local first.
- **No bounds and no variance** — a type parameter is unconstrained, and generic instantiations are
  invariant (matching the rest of the type system; sound variance needs in/out annotations and carries
  no runtime information under erasure).

## Lambdas & first-class functions (M3 S3) — deferred refinements

Lambdas (expression + statement body), higher-order functions, first-class named-function
references, and the pipe operator `|>` all ship in M3 S3 and are byte-identical on interp/VM
and round-trip through real PHP. These refinements are deliberately deferred (each rejected cleanly
or simply unavailable, never a crash):

- **No bare field access — `this.field` is required everywhere** (2026-06-27, PHP-faithful — PHP has no
  bare field access, always `$this->field`). A bare name in a method resolves to a parameter, local, or
  captured variable, *never* a field; an instance field referenced without `this.` is `E-BARE-FIELD`
  (`E-STATIC-THIS` in a static method, where there is no instance). This removes the refactor footgun
  where adding a local silently rebinds a field reference, and makes method bodies and lambdas
  consistent (the old "bare field works in a method but not its lambda" gap is gone). Diagnostic-quality
  limitation: a bare field used *inside a string interpolation* (`"{name}"`) reports the error at line
  `1:1` rather than the real position (the interpolation sub-expression's span) — the error fires
  correctly, only the location is imprecise; a follow-up. Backend note: the three legs no longer carry
  any bare-field resolution path (DEC-573, 2026-12-07). The ones they kept until then were NOT
  unreachable: a bare name only a subclass stores passed the checker and reached them (BARE-NAME-SUBCLASS).
- **Lambdas and first-class function references now work inside library (non-`main`) packages**
  (validated 2026-06-29). The loader's name-mangling pass rewrites a same-package function reference in
  every position — at a call site, inside a lambda body (`function(int x) => dbl(x)`), AND in value position
  (`var f = dbl;` / passing `dbl` to a higher-order call) — to its package FQN, so the backends resolve
  the mangled function. For `package Main` the mangle is a no-op, so single-file programs are
  byte-identical. Verified `interp ≡ VM ≡ real PHP` (`examples/project/funcvalues/`). Still deferred:
  **qualified / cross-package function *values*** — passing `Acme.Calc.dbl` itself (the dotted member as
  a value, vs. *calling* it `Acme.Calc.dbl(x)`) is not yet rewritten; call it, or wrap it in a local
  same-package function and pass that.
- **Statement-body lambdas require an explicit `: T`** — the return type of a block-body lambda is
  not inferred (expression-body lambdas infer it from the expression). This is by design this slice.
- **Function-type assignability is exact structural equality** — no parameter/return variance
  (`(int) => int` is not assignable to `(int) => int?` etc.).
- **`core.list` higher-order helpers (`map`/`filter`/`reduce`) — ✅ BUILT** (`src/native/list_registry.rs`;
  this file's own PERF-native-call-in-loop tables list them as shipped). The historical blocker
  (`List<T>`-generic native signatures) was resolved.

## Core.Html (Waves 1–3 — escape kernel + element builders + `html"…"` sugar)

- **An `html"…"` hole cannot contain a string literal with quotes.** Like every Phorj
  interpolation (`"…{e}…"`), the lexer scans to the first closing `"`, so a `"` inside a `{e}` hole
  ends the literal early — `html"<a href={url}>"` is fine, but `html"{f("x")}"` is not. Bind the
  value to a local first (`var v = f("x"); html"{v}"`). This is the shared interpolation model, not
  specific to html.
- **Named element helpers cover a curated set, not every HTML tag.** `html.div`/`html.p`/`html.br`/…
  are a hand-picked common subset (flow + sectioning + list + table + inline + the void elements);
  for a tag outside the set use the generic `el(tag, attrs, children)` / `voidEl(tag, attrs)`. The
  set is macro-driven (each tag is monomorphized), so extending it is a one-line addition — not a
  limitation, just a scope choice. (The earlier "no named helpers at all" deferral is resolved.)
- **Tag and attribute *names* are not escaped — only values and text are.** `element`/`voidElement` tags and
  `attribute`/`booleanAttribute` names are treated as trusted author literals (like the surrounding markup);
  only attribute **values** (via `attribute`) and **text** (via `text`) pass through
  `htmlspecialchars(_, ENT_QUOTES)`. Do not build a tag or attribute name from untrusted input.
- **Escaping covers text and attribute-value contexts only.** `html.text` / `attribute` are correct for
  HTML text and quoted attribute values via `htmlspecialchars(_, ENT_QUOTES)`. They are **not** safe
  for URL contexts (`href="javascript:…"`), inline CSS, or `<script>` bodies — those need
  context-specific escaping and are out of scope until a later wave. Use `html.raw` only for markup
  you have audited.

## Git dependencies (M5 S3)

> Historical (M5-S3-era). DEC-282/DEC-316 retired `phorj.toml`/`[require]`/`phg vendor`; today's
> equivalents are `phorj.json` + `phg add`/`install`/`update`/`remove` (still no transitive
> resolution).

- **Transitive dependencies are not resolved.** `phg vendor` fetches the direct `[require]` set;
  a dependency's *own* `[require]` is not walked. Vendor flat-named leaf libraries for now (the
  shipped `examples/project/withdeps/` does exactly this).
- **`phg build` is single-file and does not merge `vendor/`.** A program that imports a vendored
  (or any cross-package) dependency runs via interp/VM/`transpile` (which go through the project
  loader) but cannot yet be compiled to a standalone executable. `build` embeds one source file only
  (M2.5 Phase 1 scope), unchanged by S3.
- **Resolution is offline by design.** `run`/`check`/`transpile` never fetch — they read the
  committed `vendor/`. Only `phg vendor` touches the network; commit `vendor/` + `phorj.lock` so
  builds stay deterministic and reproducible (the same determinism rule that defers URL/network to M6).

## M6 W2 router & `#[Route]` attributes (in progress)

- **Route patterns with `{param}` must be raw strings.** Write `r"/users/{id}"`, not `"/users/{id}"` —
  a normal string interpolates `{id}` as a variable (`E-UNKNOWN-IDENT`). Applies to both the
  hand-written `.route(...)` pattern and the `#[Route("GET", r"/users/{id}")]` argument.
- **Attributes are free-function-only.** `#[Route]` (or any `#[…]`) on a class, enum, interface,
  method, or import is `E-ATTR-TARGET`. Attributes on methods/classes are a later slice.
- **Only `#[Route]` has semantics.** The grammar parses any `#[Name(args)]`, but every name other than
  `Route` is a hard `E-UNKNOWN-ATTRIBUTE` (no silent ignore). A general attribute/annotation facility
  is future work.
- **M6 W2 extensions complete** (middleware, route groups, regex constraints, `#[Route]` on methods).
  `router.use(mw)`, `router.group(prefix, build)`, `{name:regex}` constraints, and `#[Route]` on
  **static** methods all work. Still deferred: optional segments / wildcards, **instance-controller
  routing** (a `#[Route]` method must be `static` — `E-ROUTE-METHOD-STATIC` — there is no
  controller-instance lifecycle yet). **W3 concurrency shipped:** `phg serve --workers N` is a bounded
  OS-thread pool (one request per worker, each its own heap), default = CPU cores, `--workers 1` =
  single-threaded; remaining serve work is refinement (HTTP keep-alive — today is `Connection: close`
  one request per connection; graceful shutdown/join; per-worker metrics).
- **`Core.Random` under `--workers > 1` shares one global stream.** The RNG state is a process-wide
  `RwLock<u64>` (thread-safe — no data race), but concurrent requests draw from the *same* advancing
  stream, so a given request's random values are not per-request reproducible under the pool (they are
  with `--workers 1`). This is benign — and usually desirable — for a server (distinct randomness per
  request). `Core.Regex`'s compiled-pattern cache is `thread_local`, so each worker compiles its own
  (correct; a small per-worker memory cost). No other native holds unsynchronized global state. A group's
  middleware is
  composed into its routes at merge time; deeply-nested group middleware ordering beyond one level is
  not specially tested.
- **Route constraints depend on `Core.Regex`** — importing `Core.Http` now also pulls in `Core.Regex`
  (the prelude matches constraints with it). With the `regex` cargo feature disabled (e.g. a custom
  playground build), a program that imports `Core.Http` would fail to resolve `Core.Regex`. Constraint
  matching is byte-identical interp ≡ VM≡PHP for ASCII patterns; exotic patterns inherit `Core.Regex`'s
  documented regex-crate-vs-PCRE caveats.
- **Router lives on the injected `Core.Http` types.** A program that declares its *own* `Request`/
  `Response` (the W1 examples) does not get the injected `Router`; import `Core.Http` to use it.

## M6 W4 green threads (`spawn` / channels) — S4.3 cooperative cutover **DONE**

The concurrency *surface* and value model (`docs/specs/2026-06-29-m6-w4-green-threads-design.md` —
deleted; see git history):
`spawn <call>` → `Task<T>`, `t.join()`, typed `Channel<T>` (`Channel.create()` / `ch.send(v)` /
`ch.receive()`). Both backends run it **byte-identically** (`interp ≡ VM`); it is **quarantined from the PHP
oracle** (PHP has no green threads — the transpiler emits `E-CONCURRENCY-NO-PHP`, never a misleading
synchronous lowering).

- **Cooperative scheduling is LIVE (S4.3 cutover).** A `spawn`ned single-overload free-function call is
  **deferred** (it does NOT run at `spawn`); tasks run on stackful coroutines (`corosensei`, native) or
  the eager model (wasm) driven by the single deterministic `green::sched` scheduler — both backends, so
  interleaving is byte-identical. A `receive` on an **empty** channel (or a `join` on an unfinished task)
  **suspends** the task until a `send`/completion wakes it. Programs that need true interleaving (a `receive`
  *before* the matching `send`) now work instead of fault. **wasm keeps the eager model** (corosensei has
  no native stack to switch); the playground concurrency demo is synchronous-degenerate until a wasm
  frame-swap executor (tracked).
- **Cooperative `spawn` defers only a single-overload free-function call.** A spawned *method* call, an
  *overloaded* free function, a *closure* value, or a *variant* constructor runs **inline** in the
  spawning task (synchronous-degenerate) on both backends — identical `interp ≡ VM`, but not yet truly
  concurrent. True deferral for those forms is a follow-up (the VM needs an overload-dispatching /
  receiver-bound spawn op).
- **A cooperative task fault renders without its stack-trace frames.** The cooperative driver propagates
  a task fault as a bare message (the coroutine boundary doesn't yet thread the interpreter's
  `trace_stack` / the VM's frame attribution out). Fault *kind* + message are byte-identical `interp ≡ VM`;
  only the rendered backtrace is absent (follow-up). The synchronous path's traces are unchanged.
- **`Channel`/`Task` are reserved built-in type names** (like `List`/`Map`/`Set`/`Error`) — a user
  program cannot declare a `class`/`enum`/`interface`/`type` named `Channel` or `Task`.
- **`Channel.create()` requires a `Channel<T>` annotation** to fix its element type (the static
  constructor has no argument to infer `T` from): `Channel<int> ch = Channel.create();` — a bare
  `var ch = Channel.create();` is `E-CHANNEL-ANNOTATION`, and a context-less `return Channel.create();`
  likewise. Bind it to an annotated local first.
- **`spawn` requires a value-returning call.** `spawn f()` where `f` returns `void`/`never` is
  `E-SPAWN-VOID` (a `Task<void>` whose `join` is uncapturable) — fire-and-forget void tasks are a
  follow-up.
- **Unbounded channels.** `send` never blocks (the buffer grows without limit this slice); a
  bounded/closeable channel is a follow-up.
- **`spawn` roots a task at the function's own frame (no thunk frame).** A free-function `spawn f(x)`
  lowers to `Op::SpawnCall(func_idx, argc)` (VM) / defers `f`'s body as the coroutine root
  (interpreter) — *not* a thunk closure — so a fault inside a spawned call traces through the real call
  (`f → …`) **identically** on `run` and the VM. (A thunk lambda would surface as a synthetic
  `<lambda@N>` frame on the VM only — closures are real call frames there but invisible in the
  tree-walker — a `run`≢the VM trace divergence, the reverted `b5053a4` bug.) This sits on a **broader pre-existing asymmetry**: a
  fault inside *any* lambda/closure call shows the closure frame (`<lambda@N>`) on the VM but not on
  `run` (the interpreter pushes no trace frame for closure calls). The differential `agree_err` oracle
  classifies faults by *kind* (body substring), so it tolerates this trace-text difference; the
  emitted output and fault kind stay byte-identical. Making closure-call traces fully identical on both
  backends is a separate follow-up.

## `phg build` limitations (M2.5, in progress)

- **Cross-builds: source checkout OR a published registry (Phase 3a).** `--target`/`--all` compile a
  stub from source via `cargo-zigbuild` only when the running `phg` was built in a phorj checkout
  (it lives under `<dir>/target/`) and is run from that checkout's root, whose `Cargo.toml` names the
  `phorj` package. Until 2026-10-08 (audit A4) any directory holding a `Cargo.toml` qualified, so a
  cross-build inside an unrelated Rust project ran that project's cargo build and cached the result as
  the stub. Every cached stub now has a `.sha256` sidecar and is re-hashed on each reuse; off a
  checkout it must also match the baked manifest, so a cache entry changed after download is refused
  and re-downloaded. Downloads are https-only, redirects included. A `phg` installed outside its
  checkout's `target/` (e.g. `cargo install --path .`, or a build with `CARGO_TARGET_DIR` pointing elsewhere) takes the download branch, and so does a checkout whose `target` is a symlink (panel 2026-10-08: such a link could point into another checkout). A *distributed* (sourceless)
  phg instead **downloads** a prebuilt stub from the release registry and sha256-verifies it against its
  baked manifest. So a sourceless cross build works **once a tagged release has published the stubs**
  (the `stub-registry.yml` workflow); before the first such release, a sourceless binary still errors
  with the "no prebuilt stub … cross-building from source needs the `phg` built in a phorj
  checkout" message (its baked manifest is empty). Host builds always work
  offline (the running binary is the stub).
- **No code signing (Phase 3b deferred).** Downloaded/produced binaries are unsigned. Windows
  Authenticode + macOS codesign/notarize (and the macOS stub itself) need certs + a Mac SDK the
  maintainer does not currently have; `--sign` is not a flag yet. Integrity rests on the sha256 manifest
  (tamper-evident), not signatures.
- **macOS `--target` is rejected.** The Mach-O/fat section *reader* ships and is tested, but producing a
  macOS *stub* needs a macOS SDK for zig (Phase 3b). An apple/darwin `--target` errors with a clear
  message rather than emitting a broken binary.
- **The manifest is baked only into the `x86_64-linux-gnu` primary.** Cross-building *from* a Windows or
  aarch64 host isn't supported in v1 (those binaries carry an empty manifest → the same "no prebuilt
  stub" message); the primary dev host is the only cross-build origin needed now.
- **Built binaries honor argv + the exit code (Batch-1 B).** A standalone built binary passes its
  real command-line arguments to `Core.Process.arguments()` / `main`'s `List<string>` parameter and exits
  with `main`'s `int` return. (`--version`/`--help` remain features of the `phorj` CLI itself, not of
  built binaries — a built binary's argv belongs entirely to its embedded program.)
- **Process exit codes follow the OS 8-bit convention (0–255).** `main`'s `int` return is passed
  verbatim to the OS exit (`std::process::exit` / PHP `exit($n)`), so a value outside 0–255 wraps the
  same way on every backend (all defer to the OS); a value outside `i32` range from the Rust backends
  becomes exit 1. Use small, conventional codes.
- **aarch64 / Windows artifacts aren't executed in CI here.** They're validated by an object-section
  round-trip; native execution is verified for the host-runnable `x86_64-musl` target.

## `as` → primitives (M4 as-matrix) — deferred cells

The primitive `as` matrix (Unified, fallibility-typed) ships S1–S4: every concrete-primitive
conversion, primitive-union assertion, the bool cells, and `float`/`string as decimal?`. Deferred
(each rejected cleanly with `E-CAST-TYPE`, never a crash):

- **`as decimal` on a *union* source is unsupported.** A decimal's PHP carrier is a string, so
  `is_*` cannot distinguish a `decimal` union member from a `string` one at runtime — the assertion
  would diverge between the Rust backends and PHP. Convert the concrete arm explicitly instead.
- **Erased-generic / `mixed` sources are not assertable.** `as` on a primitive target requires a
  concrete primitive or a primitive *union* source; an erased generic value (`mixed`) has no
  distinguishable static shape. Bind it to a typed local first.
- **`float as decimal?` captures the *displayed* value, not the exact binary.** It parses the float's
  shortest round-trip string (`2.5 → 2.5`, `0.1 → 0.1`), so it matches what the float prints, not the
  exact IEEE-754 value. A float whose shortest string overflows i128 → `null` (the overflow boundary
  is not guaranteed byte-identical to PHP at the extreme edge — examples stay in range).
- **`string as bool` is strict** (`"true"`/`"false"` only) — `"1"`, `"yes"`, `""`, `"false"`-as-true
  are all `null`. This is deliberate: Phorj never inherits PHP's string truthiness.

## Maps (M-RT S3 — foundation)

`Map<K, V>` ships its **foundation** this slice: literals `[k => v, …]` and indexing `m[k]`,
byte-identical on interp/VM and round-tripped through real PHP. These are deliberately deferred
(each rejected cleanly or simply unavailable, never a crash):

- **No empty map literal yet.** `[]` is the empty *list*; a map literal needs at least one `k => v`
  pair (the parser can't tell an empty map from an empty list, and there's no element to infer `K`/`V`
  from). An empty/growable map awaits a builder native — which, like the query ops below, needs
  generics. Mixing forms in one literal (`[a, b => c]`) is a clean parse error.
- **Keys are the hashable subset only — `int`/`bool`/`string`.** A `float`, list, instance, or other
  composite key is `E-MAP-KEY` (`phg explain E-MAP-KEY`). This mirrors the runtime `HKey` set.
- **A missing key faults (`"map key not found"`).** Like list out-of-range, `m[k]` on an absent key is
  a clean, byte-identical fault on both backends; the present-key path is byte-identical to PHP
  `$m[$k]`, and the differential harness excludes the fault case by design. A safe `has`/`get`
  accessor awaits generics.
- **`keys` / `values` / `has` / `size` now ship as `Core.Map` natives (M-RT S7b).** They are generic
  (`keys(Map<K,V>): List<K>`, `has(Map<K,V>, K): bool`, …), inferred at the call site like a
  generic free function, and erase to `array_keys`/`array_values`/`array_key_exists`/`count`. **Map
  *iteration* and `Set` itself are still pending** (Set construction is the next S7b sub-slice). Key
  coercion caveat: PHP arrays coerce integer-like string keys (and bools) to int keys, so `keys()`/
  `values()` over such a map render differently under PHP than on the Rust backends — use plain
  (non-numeric) string keys when transpiling, which PHP keeps verbatim. The interp/VM spine is
  always byte-identical.
- **A string-literal index inside a `"{…}"` interpolation nests quotes.** `"{m["k"]}"` ends the
  string early (the shared interpolation rule — see Core.Html). Bind the lookup to a local first:
  `var v = m["k"]; "{v}"`. An `int`/identifier index inside `{…}` is fine.
- **Bool map keys: PHP coerces `true`/`false` to `1`/`0` as array keys; Phorj keeps them distinct.**
  A `Map<bool, V>` is byte-identical for value-only access, but any op that RENDERS the *key* diverges
  under PHP: `Map.entries` (DEC-288) yields `array_keys`-coerced int keys (`1`/`0`) where the Phorj
  backends keep `true`/`false` — e.g. `for ((k, v) in Map.entries(boolMap))` prints `1=…` under PHP
  vs `true=…` on interp/VM. This is the same PHP array-key coercion as `Map.keys`/`values`; PHP arrays
  simply cannot hold a bool key. **Use string/int keys** for byte-identical PHP round-tripping (the
  `interp ≡ VM` spine is always identical; this is a transpile-leg-only edge on a rare key type).

## Generic natives (M-RT S7b — `Core.List` / `Core.Map`)

The first generic stdlib natives ship this slice: `Core.List` `reverse`/`sum` and `Core.Map`
`keys`/`values`/`has`/`size`. Their signatures carry `Ty::Param` and unify at the call site exactly
like a generic free function; the parameter is registry-only and never reaches a backend. Two PHP-leg
caveats (the interp/VM spine is always byte-identical):

- **`List.sum`/`List.sumBy` fault on i64 overflow; PHP `array_sum` promotes to float instead.** The checked
  sum keeps EV-7 (never panics), so a sum exceeding `i64::MAX` is a clean Phorj fault, whereas PHP would
  silently widen to float. Keep sums within i64 range when transpiling (examples do). ⚠ `sumBy` has a subtly
  BROADER divergence than `sum` (it takes a projection fn): if the running sum overflows at element N but the
  projection would fault at a LATER element M>N, Phorj (interp≡VM) faults with the overflow at N (it stops early),
  while PHP's `array_sum(array_map($fn,$xs))` evaluates the whole map first and surfaces the fn-fault. Both legs
  are inside this already-excluded overflow caveat, so it is not a new correctness surface — noted for completeness.
  **Perf (flip-or-flag, DEC-311): `sumBy` is FLAGGED at 0.36× vs php** (K=9 pinned, `bench/micro/sumby`) — a
  higher-order native (a re-entrant VM callback per element), the same structurally-un-JIT-flippable class as
  `listfilter` 0.22× / `listreduce` 0.27× (php's `array_map` closure dispatch is tuned C). Recorded LOSS-armed in
  the baseline; no per-op JIT vertical applies (the callback can't be inlined). Accepted loss.
- **`List.minBy`/`maxBy`** — the projection siblings of `List.min`/`max` (return the ELEMENT whose selector value
  `fn(x)` is extreme; `T?`, empty→null; `natural_cmp` on the selector RESULT, same comparator as min/max). **TIE-BREAK
  = FIRST-wins** (Kotlin convention) enforced BYTE-IDENTICALLY on both legs: the Rust fold replaces the best only on a
  STRICTLY-better key (NOT `Iterator::max_by`, which is last-wins), and `__phorj_min_by`/`__phorj_max_by` use strict
  `<`/`>` keeping the first — proven by a tie differential test (two distinct elements sharing the extreme key → the
  first is returned on all three backends). Inherits min/max's non-scalar-key caveat (`natural_cmp` vs php loose `<=>`;
  use scalar selector keys). **Perf (flip-or-flag): FLAGGED — minBy 0.16× / maxBy 0.17× vs php** (higher-order, the
  sumBy/listfilter class; LOSS-armed, no vertical applies).
- **`Map.keys`/`values`/`entries` key coercion** — see the *Maps* note above: PHP coerces integer-like
  string keys and bools to int keys, so use plain string keys for byte-identical PHP round-tripping
  (`entries` renders the key, so a bool-keyed map diverges on the transpile leg — DEC-288).

`Core.Set` now ships too (M-RT S7b): `of(List<T>): Set<T>` (insertion-ordered dedupe),
`contains(Set<T>, T): bool`, `size(Set<T>): int`. `Value::Set` is an insertion-ordered
`Rc<Vec<HKey>>` (the Map discipline, not a `HashSet`), so it round-trips byte-identically as a deduped
PHP array (`array_values(array_unique($xs, SORT_STRING))` / `in_array(_, _, true)` / `count`).
Element type is the hashable subset (`int`/`bool`/`string`); homogeneous by typing, so the
SORT_STRING dedupe matches `HKey` equality. Set union/intersection and iteration are follow-ups.

Still pending on this path: the higher-order `Core.List` `map`/`filter`/`reduce` (the
closure-from-native mechanism — `NativeEval::HigherOrder` + a re-entrant VM closure invoker).

## Iteration protocol (B1) — deferred

`for (x in …)` walks a `List<T>`, a `Set<T>`, an integer range, a `string` (its characters, ASCII
domain), and a `Map<K, V>` via the two-binding `for (K k, V v in map)` form; `List.enumerate(xs)`
gives the Pythonic `for (int i, T x in enumerate(xs))` (index→element `Map<int, T>`). Deferred:

- **`zip(a, b)`** — canonically yields heterogeneous `(A, B)` pairs, whose natural representation is a
  tuple. Deferred to **B3 (tuples + multiple return values)**; a `Map<A, B>` interim was rejected (it
  requires `A` hashable *and* unique, which a general `zip` does not guarantee). Once tuples land, `zip`
  returns `List<(A, B)>` and `enumerate` may gain a tuple-returning form alongside the `Map` one.
- **String iteration is ASCII-domain** (Unicode scalars on the Rust backends; PHP `str_split` is
  byte-wise) — they agree for ASCII. Non-ASCII char iteration would diverge run-vs-PHP, consistent with
  the rest of the String stdlib's tier-1 ASCII contract.

## Core.String breadth (M4) — Unicode-correct trim/reverse; ASCII-fold case ops; byte length

`String.reverse` and the `trim`/`trimStart`/`trimEnd` family are **Unicode-correct** (UA-1.1/1.2):
`reverse` reverses by Unicode code point, and `trim*` strip Rust's full Unicode White_Space set. Both
stay byte-identical on the PHP leg via emitted helpers (`__phorj_text_reverse` /
`__phorj_text_trim*`) that use PCRE `/u`, so no mbstring is needed under `php -n` — a byte reversal
(`strrev`) or PHP's ASCII-ish `trim()` would diverge on multibyte input. PHP's own set is the separate
native `String.trimAscii` (DEC-545/549, 2026-09-27), which `phg lift` maps `trim($s)` onto; its
character-list form `trim($s, $chars)` and `ltrim`/`rtrim` have no mapping yet.

**TRIM-FORM-FEED-LIFT-85 (disclosed, DEC-588 ruled 2026-11-23).** `String.trimAscii` strips PHP 8.6's
default set, form feed included, on every leg (the transpiled `trim()` passes the list explicitly, so
PHP 8.5 agrees). PHP 8.5's own default keeps the form feed, so a `trim($s)` lifted from code that runs
on 8.5 changes meaning when its input starts or ends with `\f`: `strlen(trim("\x0Cx\x0C"))` is 3 in
the original on 8.5 and 1 after `phg lift` (measured on 8.5.13 and 8.6.0, 2026-11-23). On 8.6 the two
agree. Pinned by `tests/lift_roundtrip.rs` `trim_of_a_form_feed_follows_php_8_6`, which asserts the
split below 8.6 and the agreement from 8.6 on.

Still ASCII-scoped: `equalsIgnoreCase`/`containsIgnoreCase` fold only ASCII letters
(→ `strcasecmp`/`stripos`); Unicode case-folding is deferred to W4-4 (a known landmine —
`strtoupper("straße")` diverges from Rust, a LADDER-quarantine candidate). And **`String.length`
returns the byte length, not the code-point count**, until W4-4 (`length("café")` = 5, not 4).

## Public-surface file-naming rule — scope

The rule (`E-FILE-NAME`/`E-FILE-MULTI-PUBLIC`/`E-FILE-MIXED-PUBLIC`) is enforced by the loader in
**project mode** only.

- A file declaring `main` is fully exempt (programs mix freely). Loose single-file (`phg run x.phg`) and
  `-e`/stdin are `main`-only ⇒ exempt. So the rule shapes multi-package projects, not single-file guides.
- `private`/`internal` helper types and functions ride along free (no PSR-4 micro-file tax); only the
  *public* surface is constrained.
- **Deferred:** a per-project opt-out; applying the rule inside `package Main` (entry files stay exempt
  by design); auto-rename tooling (`phg format --rename-files`).

## Foreign PHP interop (M8.5) — scope + deferrals

`declare function …;` (S1) describes a foreign PHP function so Phorj can type-check calls and transpile
to `\name(...)`. Interop is a **migration bridge**, transpile-target-only by nature.

- **A program using `declare` cannot run on the Rust backends** (`E-FOREIGN-RUNTIME`) — foreign PHP needs
  the PHP runtime. `check`/`transpile` work; run it via `phg transpile app.phg > app.php && php app.php`.
  This is by design (the byte-identity spine covers pure Phorj only); such programs are quarantined from
  the `differential.rs` oracle and gated by `tests/interop.rs` (transpile → real PHP golden).
- **`declare class` (foreign PHP classes) shipped (S2):** constructor / instance methods / static
  methods / public fields → `new \Name`, `$o->m`, `\Name::s`, `$o->f`. Scope: `package Main`, no
  `extends`/`implements` on a foreign class, no foreign generics.
- **`.d.phg` declaration files and foreign-exception `catch` are not yet implemented** (M8.5 S3). Inline
  `declare` in the program covers the core today.
- **No foreign generics, no namespaced foreign imports beyond a single leading `\`**, no automatic
  `.d.phg` generation from PHP, no Composer-package declaration bundling.
- A `declare`d function's parameter *names* are never emitted, so they are not casing-checked; the
  function *name* is emitted verbatim (snake_case PHP names are intended).

## Core.Time (M-TIME) — determinism + scope

`Core.Time` models `Instant`/`Duration` (S1) as an injected pure-Phorj prelude, so all arithmetic is
byte-identical by construction. The clock is the one non-deterministic surface, deliberately quarantined.

- **Unfrozen `Instant.now()` is non-deterministic** and therefore cannot appear in a byte-identity-gated
  example/conformance program — it reads the real wall clock, which differs per run and per backend. A
  program that wants reproducible output calls `Time.freeze(ms)` first (the `Core.Random` pattern); all
  shipped examples freeze. `Time.unfreeze()` restores real-clock behavior. The frozen clock is
  process-global, so under `phg serve --workers > 1` it is shared across worker threads (same caveat as
  `Core.Random`).
- **UTC-only today; zones are RULED and queued.** Civil breakdown (S2/S3) is always UTC. Zones are
  not out of scope (this line said so until 2026-12-09, against the register): DEC-466 rules them as
  pinned IANA data (`Instant.at(Zone.of("Europe/Paris"))`, a pure function of instant and tzdata,
  byte-identical on all legs; DEC-499 emits the same table into PHP), and DEC-651 (2026-12-09) amends
  it with an impure `Zone.system()`, quarantined like `Instant.now()`. Unbuilt: plan
  `docs/plans/2026-12-09-first-real-app-readiness.plan.md` row R2.
- **Millisecond precision; no sub-millisecond.** `Instant` is integer epoch-millis; nanos are not modeled.
- **No locale-aware or arbitrary-format parsing** (S3 ships fixed ISO-8601 output only). The ISO-8601
  parse (DEC-290) is ruled and queued with the zones (plan row R2).

## Core.Regex (Fork A) — documented edges + deferrals

`Core.Regex` is backed by the `regex` crate (RE2-style, linear-time, ReDoS-immune). The byte-identity
spine (`interp ≡ VM ≡ real PHP`) holds on the **regular subset** the engine accepts; the items below
are deliberate edges, each either rejected cleanly or kept inside ASCII where the three backends agree.

- **PCRE-only syntax is rejected by `Regex.compile` on EVERY leg, and available through
  `Regex.compileBacktracking` (DEC-461, 2026-09-02).** The linear engine's reject list (look-around,
  back-references, atomic groups, possessive quantifiers, conditionals/recursion, `(*VERB)`s,
  `\R \Z \G \K`) is applied at CHECK time to a literal pattern (`E-REGEX-UNSUPPORTED`) and at run
  time to a dynamic one, with the PHP twin porting the same scan. **Round 4 (2026-09-02) widened this to
  a second scan applied to BOTH constructors** — syntax the native engines and PCRE read DIFFERENTLY,
  or that only one side accepts, all of which used to pass every leg silently: class-set operators and
  nested classes (`[a-z&&[^aeiou]]`, `[[ab]]`), POSIX classes (`[[:alpha:]]` — ASCII natively, Unicode
  under PCRE's UCP; write `\p{…}`), `\v`/`\V`, `\h`/`\H` (a hex digit to `fancy-regex`, horizontal whitespace
  under PCRE — moved here from the linear-only list on 2026-10-06, after `compileBacktracking("a\\h")` was
  found answering the opposite of PHP; `\u`/`\U` are NOT yet in the scan — `Regex.compile("a\\u0041")` passes `phg check`, matches natively and faults under PCRE: scout plan row 4l-b8b, open), `\<` `\>` `\b{…}`, the inline `u`/`R` flags, and
  `\Q…\E` `(?#…)` `(?|…)` `(?'n'…)` `(?P=n)` `(?P>n)` `(?C…)` `\X` `\N` `\0` `\e` `\c`, plus `\O` and
  `(?~…)` (accepted by `fancy-regex` since 0.15/0.18, refused by PCRE; added 2026-09-13 with the 0.19 upgrade), and the brace quantifiers PCRE2 10.43 re-read (DEC-522, added the same day after CI's PCRE2 10.42 redded master): `{,n}` and spaces or tabs inside `{n,m}` (`x{ 2}`, `x{1 , 2}`) are a quantifier from PCRE2 10.43 and literal text before, so the PHP leg's reading depended on the host's PCRE2 build — PHP 8.3.33 / PCRE2 10.42 prints `0` for `x{,2}y` on `xxy` where PHP 8.5.10 / PCRE2 10.44 prints `1` (both measured). `{,}` and `{ }` hold no digit, are literal under every PCRE2, and stay accepted by `compileBacktracking`. Spaces inside an ESCAPE's braces (`\x{ 41}`, `\g{ 1}`) are not in the scan: the native crates refuse them, so they fall in the dynamic-pattern gap disclosed below. A value built
  directly (`new Regex(p, e)`) is validated at first USE on every leg. **Disclosure (Invariant 14):** the
  scans are NOT the `regex` crate's grammar. A LITERAL pattern is gated exactly on every leg except for the open `\u`/`\U` gap above (the crate
  itself validates it at check time); a DYNAMIC pattern is gated by the ported reject lists, which cover
  the known divergence classes — a further construct the crate refuses and PCRE accepts would still
  fault natively and run under PHP. `compileBacktracking` runs PCRE-class patterns on `fancy-regex`
  under a STEP BUDGET: `regex step budget exceeded` is a typed fault on every leg (PHP's
  `PREG_BACKTRACK_LIMIT_ERROR` maps to it), never a hang — **for patterns that USE PCRE-class syntax**,
  the only ones the backtracking VM runs. A catastrophic pattern that stays inside the REGULAR subset
  (`^(a+)+$`) runs in linear time natively on BOTH constructors (fancy-regex delegates it) while PCRE
  backtracks and may trip its limit: the PHP helper then raises a loud, named fault (`PCRE backtrack
  limit exceeded on a pattern the native engines match in linear time …`) instead of the silent `false`
  it returned before 2026-09-02 — "ReDoS-immune by construction" is a NATIVE-leg property; the PHP leg
  inherits PCRE. This is the remaining engine-level edge beside empty-match placement (below).
  **Widened 2026-09-13 by the `fancy-regex` 0.19.2 upgrade (DEC-521):** the "only PCRE-class patterns
  reach the budget" rule above no longer holds exactly. The newer crate resolves some PCRE-class
  catastrophic patterns WITHOUT backtracking — measured: `^(?=a)(a|a)+$`, `^(a+)+\1$` and
  `^(?:(?=a)(a|a))+$` on `"aaa…ab"` print the correct `false` natively, while PCRE exhausts its limit
  and the PHP helper faults with `regex step budget exceeded`. Before the upgrade all three legs
  faulted. The PHP leg is loud, never silent; pinned by
  `pcre_class_patterns_the_crate_resolves_without_backtracking_are_a_loud_php_leg_limitation`. No
  builder option restores the old behaviour (0.19.2 exposes no switch for the passes involved), and
  patterns with a look-ahead inside the repeated group (`^((?=a)a|a)+$`) or a back-reference inside
  it (`^(a|a)+(\1)$`) still fault on every leg.
- ~~`\d` / `\w` / `\s` are Unicode-aware natively, ASCII-only in transpiled PCRE~~ — **that edge did
  not exist** (panel C11): the helper's `u` modifier turns on PCRE's UCP for `\d\w\s`, so all three
  legs agree on Unicode subjects. The real edges were C1–C3, all fixed with DEC-461.
  **CORRECTED 2026-10-01 (row 4l-b3, round-3 differential fuzz): that conclusion was too broad.** The
  classes agree on the COMMON Unicode text the panel probed, not on every code point. Under `u` PCRE's
  `\w` / `\s` / `\b` differ from the `regex` crate's on a handful of marks, enclosing characters and
  separators (U+24B6 Ⓐ and U+20DD are not `\w` in PCRE; U+180E is `\s` in PCRE), `\p{Ll}` / `\p{Lu}` /
  `\P{Lu}` under `i` are case-folded natively and not by PCRE, and the crate's Unicode 16.0 tables
  against PHP 8.5's PCRE2 10.44 (Unicode 15.0) disagree on every character added in 16.0 (U+11380:
  `\p{L}`). The native legs agree with each other; only the transpiled-PHP leg differs [Verified by
  the fuzz, 2026-10-01: `preg_match('/\W/u', 'xⒶ')` → PHP `Ⓐ`, native none]. `phg lift` inherits
  this for `preg_*` over Unicode classes — whether to refuse them is a PENDING design question
  (Q-1001-1 in the scout plan).
- **`$` means end of subject on every leg** (panel C3): the PHP helper emits `D` (PCRE_DOLLAR_ENDONLY),
  so `a$` no longer matches `"a\n"` under PHP alone.
- **Named captures only** — `findGroups`/`findAllGroups` return `Map<string,string>` keyed by group
  name (the latter one map per match); numbered groups are intentionally not exposed. A named group
  that does not participate in the match is omitted.
  ⚠ **Optional non-participating named groups diverge on the PHP leg** (inherited, both APIs): the Rust
  backends OMIT a non-matching named group, but transpiled PCRE fills a non-trailing unmatched group
  as `""` — so interp/VM yield `{b:"bar"}` while transpiled PHP yields `{a:"",b:"bar"}` for
  `(?<a>foo)?(?<b>bar)` on `"bar"` [Verified: `phg run` has_a=false vs `transpile|php` has_a=true].
  Shipped examples use only mandatory named groups (all participate), where all three agree. A future
  alignment would filter `""`-valued non-participating keys in the PHP helper.
  ✅ **`replaceCallback`'s `RegexMatch` does NOT have this divergence** (DEC-295): its PHP twin uses
  `PREG_UNMATCHED_AS_NULL` + a null-filter, so a non-participating group is omitted on every backend and
  `RegexMatch.group(name)` returns `null` identically on interp ≡ VM≡php. The same fix could be back-ported
  to `findGroups`/`findAllGroups` (they predate it) if/when it's worth a change.
- **Always Unicode (`/u`), case-sensitive.** Inline flags / case-insensitivity (`Regex.compileWith`)
  are deferred — add when requested.
- **`replace`'s replacement grammar is phorj's OWN, expanded identically on every leg** (panel C1;
  `src/ext/regex/replace.rs` + `__phorj_regex_expand`): `$1`/`${1}` numbered, `$name`/`${name}` named,
  `$$` a literal `$`; everything else — `\1` included — is literal. Before DEC-461 the crate's and PCRE's
  expansions disagreed on `\1-`, `$$`, `$1a` and `${x}` with every leg exiting 0.
- ⚠ **Empty/zero-width matches diverge between the `regex` crate and PCRE** (affects every
  match-iterating API: `replace`, `replaceCallback`, `findAll`, `split`, and — since DEC-554 — `Regex.all`,
  which the VM and tree-walker answer differently from the transpiled `preg_match_all` on an empty-matchable pattern
  [Verified by the row 4l-b3 panel, correctness lens, 2026-10-01: 1/2 vs 2/3]; `phg lift` refuses such a
  `preg_match_all` by name, but a hand-written `Regex.all` over one is on the same footing as `findAll`). For an empty-matchable pattern
  like `\d*`, the two engines disagree on where empty matches land: `replaceCallback(compile("\\d*"),
  "a1b22c", …)` yields `[]a[1]b[22]c[]` on the Rust backends but `[]a[1][]b[22][]c[]` under transpiled
  PCRE [Verified: `phg run` vs `transpile|php`]. This is an engine-level difference, not a Phorj bug.
  Shipped examples use **non-empty** matches, where all three backends agree. Prefer `+` over `*` at a
  pattern's top level when byte-identity across the transpile leg matters.
- **Patterns must use raw strings** `r"..."`: a normal `"\d{4}"` parses `{4}` as `{expr}` string
  interpolation (silently yielding `\d4`) — both backends agree, but the pattern is wrong. Not a bug in
  Regex; a consequence of interpolation. The guide example and docs use raw strings throughout.
- **Multi-package transpile is a follow-up** (same boundary as `Core.Json`): the injected `Regex`
  class lives in the entry package, so a *namespaced* multi-package program emitting `new Regex(...)`
  inside another package block is untested. Single-package `interp ≡ VM ≡ real PHP` is gated green.

## Secret<T> (Fork B) — scope

`Secret<T>` is an opaque wrapper whose guarantee is by construction: a `Secret` is non-printable
(`Output.printLine(s)` / interpolation is a type error) and its value is private (`.expose()` is the
only read path). Deliberate scope edges:

- **`W-SECRET` is syntactic on the direct sink argument.** It flags `sink(secret.expose())` (where
  the sink is `Output.printLine`/`print` or `Core.File.write`) but **not** a value laundered through a
  local (`var p = s.expose(); printLine(p);`). Full taint/flow analysis is out of scope — the
  type-system non-printability is the real guarantee; the lint is a convenience for the common slip.
- **No runtime `***` redaction.** Path 1 (opaque + non-printable) was chosen over a runtime-redacting
  wrapper, so there is no `Value::Secret` and a Secret never renders as `***` — it simply can't be
  printed. (PHP gets `#[\SensitiveParameter]` for *trace* redaction; Phorj's own traces don't dump
  local values, so there is no in-Phorj leak vector to redact.)
- **The lint keys on the type name `Secret`.** A user-defined class also named `Secret` with an
  `expose()` method would be linted too (harmless — the signal still applies).
- **Multi-package transpile is a follow-up** (same boundary as `Core.Json`/`Core.Regex`): the injected
  `Secret` class lives in the entry package; namespaced multi-package emission is untested.

## `phg format` width-canonical wrapping (DEC-187) — deferred wrap scope

The formatter lays out from the AST at a 100-column budget: it breaks a form that overflows and
collapses one that fits, deterministically (idempotent + meaning-preserving; author line breaks are
not preserved — see `examples/format/README.md`). The first slice wraps **call/`new`/`parent` argument
lists, collection & map literals, `match` arms, and `.`/`?.` method chains** (≥2 links). The following
constructs still stay on one line even past 100 columns — each is a self-contained extension of the
same `src/format/doc.rs` document IR (add a `group`/`line` break group at that AST node), tracked here:

- **Binary-operator chains** (`a + b + c + …`, `x && y && z`) — would break before each operator.
- **Declaration parameter lists** (`function f(int a, …)`, `constructor(…)`) — would break one param
  per line; note the arg-list already wraps, only the *declaration* side is deferred.
- **Class / interface headers** (`class C extends A, B implements X, Y`) — would break the
  `extends`/`implements` lists.
- **Control-flow conditions** (`if (…)`, `while (…)`, `for (…)`, `do … while (…)`) — the head is
  rendered flat; a long condition does not wrap.
- **`var … = …` destructuring initializers** and **value-position `if`/lambda-block bodies** — the
  initializer / inlined body stays flat.

None affects correctness: an over-long line is still valid, idempotent, and byte-identical across
backends; it is only a cosmetic budget miss. Interpolation holes are **intentionally never** broken
(a newline inside `"{…}"` would change the string value) — that is a correctness rule, not a deferral.

Two maintenance notes for the next session:

- **The formatter printer grew to ~1680 lines** (was 1475; one of the G-6 over-cap files, gate
  W1-6 not yet built at the time). The cohesive split — move the whole expression layer (`expr_doc` +
  `operand_doc`/`postfix_doc`/`args_doc`/`chain_doc`/`render_expr` + the free layout helpers) into a
  sub-module (`pub(super)`) — has since SHIPPED: the printer now lives at `src/format/printer/`
  (`mod.rs` + `exprs.rs`/`stmts.rs`/`items.rs`/`atoms.rs`).
- **The corpus dogfood now asserts `fmt(src) == src`** (UA-0.8). Any *new* break rule (param lists,
  binary chains, class headers, control-flow conditions) MUST reformat every affected file under
  `examples/` + `selftest/` **in the same commit** — otherwise `every_repo_phg_formats_idempotently_and_safely`
  goes red. Run `phg format examples selftest` as the last step of any such change.

## Native fault text differs from PHP's error text on builtin paths — NOT a divergence (B-2d, 2026-07-05)

Some user-facing native faults lower to a **raw PHP builtin**, so the Phorj fault text and PHP's own
`ValueError`/`TypeError`/`Fatal` differ (`List.chunk(xs,0)`→`array_chunk` `ValueError`; `Hash.hkdf(len>8160)`
→`hash_hkdf` `ValueError`; `Conversion.toString(closure)`→`(string)$v` `Fatal`). **This is NOT a
byte-identity divergence.** The fault-parity rule is: where Phorj faults, PHP must also **fault** (not
silently succeed) — the *text need not match* (`agree_err` compares interp ≡ VM only; faults aren't
byte-identity examples, Invariant 9 / G-1.1; the `__phorj_clamp` comment states this). All three DO fault
in PHP → **behaviourally consistent**. (An earlier B-2d note called these "latent divergences" using the
wrong text-match lens — retracted; see `docs/research/b2d-rich-error-audit.md`.)

**The REAL hazard (untested, pass NOT yet run):** a faulting native that lowers to a PHP builtin which
**returns a value instead of throwing** on bad input → Phorj faults but PHP silently succeeds (what
pre-helper `Math.clamp` was). The correct-lens audit — transpile each fault-trigger and check PHP's
**exit status** (non-zero=consistent, zero=real divergence needing a `__phorj_*` guard helper) — has not
been performed. Tracked for a fresh-context pass.

These are **DEC-180 reclassification candidates** (normal-input failure → `Result`/`T?`, or a
`__phorj_*` guard helper that throws the Phorj string so both legs agree, or match PHP's error). Each is
a user-visible-surface §15 decision — surface to the developer, do not self-rule. The full method +
regime table is in the B-2d audit. (Contrast: helper-regime faults like `Math.clamp`/`Random.intBetween`
are byte-identical by construction — the helper throws the same string on both legs.)

## Behavioral quirks

- **`List.append` copies — building a list by repeated append is O(n²).** Lists are immutable (COW),
  so `List.append(xs, v)` returns a *fresh* list (it clones the elements); appending N times to grow a
  list from empty is therefore O(n²). For a hot build loop prefer a list literal `[a, b, c]` when the
  size is known, or `List.fill` + index-set (O(1) per write) / `List.map(range, fn)`.
- ✅ **FIXED 2026-09-02 — errors inside string interpolation no longer report line 1 (W0-5 / H §5;
  INTERP-LINE-RESET in the readiness plan §5e).** The cause was in the PARSER, not the VM: the
  interpolation sub-tokenizer restarts at 1:1 and `segments_to_parts` re-based only `start`. It now
  re-bases `line`/`col` too (the tokenizer hands it the interpolation's own position in `StrSeg::Interp`),
  so check-time diagnostics inside `"{…}"` name the real line and column and the VM's fault lines
  agree with the interpreter — `interpolation_fault_line_matches_between_backends` is un-ignored and
  green, and W5-13 (VM debug symbols) is no longer its prerequisite. Historical text follows. Two cases:
  - **Front-end type errors** inside interpolation report line 1 on *both* backends (the checker is
    shared) and the caret underlines column 1 — a diagnostic-quality issue, not a backend divergence.
  - **Runtime faults** inside interpolation are a real `run` ≡ the VM **divergence**: `run` (the
    interpreter, via its stack-trace frames) reports the **true** line, but the VM reports **line 1**
    (stack-trace frames likewise). Message, `FaultKind`, and exit code still agree, so the differential
    harness stays green — only the line diverges. Pinned by the `#[ignore]`d
    `interpolation_fault_line_matches_between_backends` gate in `tests/differential.rs`; the fix needs
    VM debug symbols (scope IP ranges) and is scheduled **W5-13**.

  Errors *outside* interpolation are located and underlined accurately on both backends.
- **Recursion is depth-limited.** Recursion runs on a fixed-size (256 MB) worker stack with explicit
  depth caps (`src/limits.rs`); extremely deep recursion faults cleanly rather than overflowing the
  native stack.
- **Empty list literal `[]` is only inferred in call-argument position.** An empty list has no
  element to infer a type from, so it adopts its type from the **expected parameter type** of a call
  (`el("p", [], […])` works). In a declaration initializer (`List<int> xs = [];`) or a `return`, an
  empty `[]` still errors with "cannot infer element type" — use a non-empty literal there. (This is
  the one place an expected type is threaded into expression checking; full bidirectional inference
  is deliberately out of scope.)
- **Expected-type threading into `List`/`Map` literals is statement-position only (UA-1.6, partial).**
  A `List<A | B>` / `Map<K, A | B>` literal threads the declared element/value union in both a
  **declaration initializer** (`Map<string, int | string> m = ["a" => 1, "b" => "two"]`,
  `List<Shape> xs = [new Sq(), new Tri()]`) and a **`return`** (`function f(): List<A|B> { return
  [a, b]; }`) — heterogeneous/subtype-upcast members type-check. NOT yet threaded (bottom-up
  first-element/first-pair inference still applies, so a union literal errors "must share one type"):
  **call-argument position** (`g([a, b])`; `Set<A|B>` via `Set.of([a, b])` — Set has no literal form)
  and a **lambda expression body** (`function(): List<A|B> => [a, b]`). The call-argument case for a
  **generic** callee (`Set.of`, `String.format`) needs bidirectional inference through the callee's
  type params and is sequenced with **W3-5 / Wave C** (which rides this exact mechanism). Until then,
  bind a union literal to a typed local first, or annotate.
- **Zero-payload enum variants need call form.** A nullary variant `V` must be written `V()` both to
  construct **and** in a `match` pattern. A bare `V =>` arm is parsed as a catch-all *binding*, not a
  variant match — so it silently matches everything. Always use `V()` in patterns for nullary
  variants.
- **`instanceof` is the type-test operator (M-RT S1); the value-equality `is` alias is retired.**
  `value instanceof ClassName` parses (the right operand is a class *type name*, not an expression),
  evaluates to `bool` on interp/VM, and transpiles to PHP `$value instanceof ClassName` —
  byte-identical across all three backends (see `guide/instanceof.phg`). Inside
  `if (x instanceof T) { … }` the checker smart-casts `x` to `T` in the then-block. As of **M-RT S2**
  the right operand may be a **class or an interface** (`guide/interfaces.phg`); a class that
  `implements` an interface is a *subtype* of it, so an instance flows into an interface-typed slot
  and `x instanceof SomeInterface` is true for every implementer. Union (**S4**) and intersection
  (**S5**) *left* operands are now both accepted; only an intersection on the **right** is deferred
  (above). The old `is` keyword is gone — `is` is now an
  ordinary identifier. *(Literal
  `match` patterns and expression-position `match` — previously listed here as transpile gaps — were
  **completed in M11**: both now transpile and are PHP-oracle byte-identity-gated, so
  `examples/guide/enums-match.phg` and `examples/guide/match-expr.phg` are enrolled in the oracle, not
  deferred. The empty/reversed-range and integer-division transpile divergences were fixed earlier in
  M7.)*
- **Float display is byte-identical across all three backends.** A finite `float` renders identically —
  the transpiler's `__phorj_float` runtime helper reproduces Rust's shortest-round-trip,
  always-positional `f64` Display exactly (so `sqrt(2.0)` → `1.4142135623730951`,
  `1234567890123456.0` → `1234567890123456`, and `0.00001` → `0.00001` all match, with no PHP
  `precision=14` rounding or scientific-notation switch — see `guide/floats.phg`, which round-trips
  every magnitude through real PHP). **Float division by zero now FAULTS** (resolved 2026-06-27, the
  "any division by zero throws" rule): `1.0 / 0.0` → `"division by zero"` and `1.0 % 0.0` → `"modulo by
  zero"` on interp/VM (no IEEE `inf`/`NaN`), and the transpiled PHP throws `DivisionByZeroError`
  to agree (`/` throws natively; float `%` routes through `__phorj_rem`, which guards `$b == 0`). A
  finite overflow-to-`inf` (huge ÷ tiny non-zero) is *not* a zero division and stays `inf`;
  `__phorj_float` renders `inf`/`-inf`/`NaN` the Rust way if one is reached through other means.
- **`opt!`-on-null fault: message body matches across backends; only the source location differs.**
  A null force-unwrap faults with the body `force-unwrap of null` on **all three** backends — `run`/
  the VM (located, classified `FaultKind::ForceUnwrap`) and the transpiled PHP, which throws
  `RuntimeException("force-unwrap of null")` (same body, verified 2026-06-27). The only residual
  difference is the *location*: PHP's exception carries the generated `.php` file:line, not the Phorj
  source line — inherent to transpilation (a PHP exception has no Phorj source position) and
  fault-domain (the differential harness excludes fault cases by design), so it never affects the
  byte-identity spine. The *present-value* case is fully byte-identical.
- **RESOLVED — a function named after a PHP builtin (`serialize`, `strlen`, `getOpt`, …).** It used to
  transpile to `Cannot redeclare function …`. Since DEC-420 (2026-07-31) the PHP output renames it with a
  trailing `_` (`serialize_`), at the definition and every use. Since PHP-BUILTIN-FN-COLLISION
  (2026-12-03) the set is every PHP internal function, and the rename also applies inside a project's
  namespaces. Library packages were NOT immune: an unrenamed namespaced `intDiv` captured the `intdiv(`
  the emitted code writes for `/`. The one visible effect is the PHP name a split build's host app calls
  (`\Acme\Util\serialize_`), which DEC-601 (PENDING) may change.
- **Member visibility is enforced (Wave 1.1 — was a byte-identity hole).** An external read/write of a
  `private`/`protected` instance field (incl. a promoted ctor param), or an external call of a
  `private`/`protected` method, is now a **compile error** (`E-FIELD-VISIBILITY`/`E-METHOD-VISIBILITY`)
  — so interp/VM/transpiled PHP all reject it instead of the Phorj backends accepting what PHP
  would throw on (`Cannot access private property`). Declare the member `public` (the default) when it
  is accessed from outside, or expose it through a public accessor (`obj.valueOf()`). A `private` member
  used only inside the declaring class — and a `protected` one inside that class or a subclass — is
  fine. (Remaining narrower corners — `private` *static* fields and intersection-typed receivers — are
  noted near the declaration-visibility entry above.)

- **`Core.Reflection.traits` is not provided.** `Reflection.interfaces`/`parents`/`methods`/`fields` are
  available, but there is no `traits` enumeration native. A Phorj `trait`'s members are *folded into*
  the using class before any backend runs (a trait is reuse, not a runtime type — unlike an
  interface), so there is no runtime trait identity to report, and PHP's `class_uses` is direct-only,
  which would not match the folded model. Use `Reflection.methods`/`fields` to inspect what a trait
  contributed. Also unprovided: reflection over enum variants (`interfaces(variant)` etc. return `[]`)
  and `Reflect.*` across packages with namespaced (FQN) class names.

- **Bare `Core.Time.DateTime` is not import-gated, unlike its siblings (discovered UA-L2, 2026-07-10).**
  The `Core.Time` prelude injects four classes — `Duration`, `Date`, `DateTime`, `Instant` — but the
  injected-type discipline (`module_of` / `E-INJECTED-TYPE-BARE`) gates only `Duration`/`Date`/`Instant`.
  So a bare `DateTime` type reference is accepted without a member-import while a bare `Date` is rejected —
  a latent inconsistency in the "nothing in the wind" rule. UA-L2 preserved this byte-identically (the
  registry's `bare_types` is seeded to exactly the pre-UA-L2 `module_of` set); whether to also gate
  `DateTime` is a separate design ruling (adjudicate before the DB/HTTP waves grow the injected-type set).

- **`phg test` — known limitations (M-Test).** The test runner is intentionally minimal this
  milestone. (1) **Tests run on the interpreter only** — there is no `--vm` mode yet to also run each
  test on the bytecode VM as a free parity check. (2) **No fixtures / setup-teardown, no parameterized
  (table) tests, no TAP/JUnit output, and no PHPUnit-emitting bridge** — each is an additive follow-up
  on top of the core runner. (3) A failing test's **stack-trace frame is named `main`** (the test body
  is lowered into a synthetic `main` to reuse the normal check/expand/run pipeline) — the test's own
  name is on the result line, not in the trace. (4) **A project whose entry is a class `static main`**
  could collide when a test file is loaded in project mode (the runner drops a *top-level* `main` when
  synthesizing the per-test entry, not a class-static one) — keep test files self-contained or use a
  library project. `Core.Test` is `pure` but only meaningful under `phg test`; its PHP emission exists
  only for a future `--emit-phpunit` bridge and is **not** byte-identity-gated.

- **`phg format` — v1 limitations (M-fmt).** The formatter is *tidy + comment-safe*, not yet opinionated.
  (1) **No line-wrapping / width reflow** — a long line stays long; canonical indentation, spacing,
  and blank-line collapse only. (2) **Comment reattachment is position-based**, not a full lossless
  CST: an own-line comment formats above the following declaration/statement, but a **trailing
  same-line comment** (`x = 1; // note`) reattaches as a *leading* comment of the next node, and a
  comment **above the `package` line** moves just below it. Comments are never lost, and the result is
  idempotent — just occasionally relocated. (3) A **statement-body lambda** (`function(x): T { … }`) is
  rendered on a single line (a lambda is an expression; no reflow yet). All three are additive
  follow-ups; the hard guarantee — formatting never changes program meaning (`parse(fmt(x))`
  preserved) — holds today, gated by a dogfood test over the whole example corpus.

- **Dependency injection (DI v1, `Core.DependencyInjection`) — disclosed limitations.** (1) **`inject` is a freed
  identifier**, so a user *variable* literally named `inject` cannot be the left operand of `<` in the
  exact shape `inject < Type >(…)` — the parser takes that as the explicit composition root
  (`inject<T>()`). Any other use of the name is unaffected, and the collision is impossible once
  `Core.DependencyInjection.inject` is member-imported (the name is then the verb). Astronomically unlikely; mirrors
  slice-1's synthetic-factory name (`phorjInject<T>`) collision disclosure. (2) **Annotation-driven
  `inject()` draws its target only from a typed `var` declaration, a `return`, or a lambda return
  type** — a **call-argument** (`f(inject())`) or a **parameter default** (`f(Database d = inject())`) is not
  an annotation source; name the type there (`inject<Database>()`). (3) An annotation position whose type is
  **`Optional`/generic** (`App? a = inject();`, `Repo<User> r = inject();`) reports `E-DI-MISSING`
  (a concrete injectable class/interface is required) — matching the explicit form's strictness.
  (4) A **bare `inject()` with no `Core.DependencyInjection.inject` member-import** is an ordinary call to an undefined
  function `inject` (an unknown-function error), not a DI-specific diagnostic — the correct consequence
  of freeing the identifier; the explicit `inject<T>()` still gives the clean `E-DI-NO-IMPORT`.
  (5) **Field injection** (slice 3) folds an injectable-typed, no-initializer instance field into the
  constructor as a promoted param. Consequence: it applies to EVERY `#[Injectable]` class program-wide
  (not only those reached by an `inject`), so a direct `new Injectable(…)` of a class with injected fields
  must supply them (the arity grows), and a class that instead sets such a field in its constructor BODY
  (no initializer) will double-assign — give the field an initializer, or don't type it as an injectable,
  to opt out. (6) `#[Transient]` (slice 4b) is a **class-level** marker only; `#[Transient]` on a
  `#[Provides]` method (a transient-lifetime factory result, mentioned in the design) is not yet wired —
  it currently errors `E-UNKNOWN-ATTRIBUTE` (a clean rejection, not a silent downgrade). Multi-impl
  qualifiers, generic injectables, and `#[Singleton]` are v2.

## Parked perf — the string/array/collection speed-beat (Fable / end-stage)

**Status: REOPENED (developer-ruled 2026-07-11, Fable session — supersedes the 2026-07-10 end-stage
park).** Fresh-eyes attempt now, target faster-or-at-least-equal to PHP, evidence-gated: pure-Rust
ceiling spike FIRST (can any candidate representation beat PHP's per-iter cost at all?), then build
only what the spike proves winnable; WIN-OR-FLAG per slice. Prior context: Phorj already WINS on
numeric/recursion/control-flow speed via the unboxed JIT; the string/array/collection speed-WIN was
previously assessed **evidence-proven unreachable at reasonable cost** — this run re-tests that
assessment with fresh eyes rather than assuming it. This section is the durable engineering scoping, folded from the
retired `docs/plans/perf-wave.plan.md` (deleted; see git history — its day-by-day narrative lives in `CHANGELOG.md`/`HISTORY`).

**CEILING SPIKE RESULT (2026-07-11, Fable run) — the red flag below is REFUTED at the representation
level [Verified: interleaved best-of-5, pure-Rust candidates vs fresh docker php:8.5.8+opcache.jit
(tracing), identical checksums].** Winning representations EXIST: stringconcat — SSO inline ≤23B
zero-alloc **14.9ms vs php 26.0ms = 1.74× WIN** (Rc-operands+String-result 21.8ms = 1.19× WIN;
strict-`Rc<str>`-result 47.1ms = 1.8× LOSS — the old V1 scoping would indeed have FLAGged); mapget —
cached-hash string handles (zend_string model) **7.8ms vs php 10.1ms = 1.30× WIN**, compile-time
interned keys **2.9ms = 3.5× WIN**; std-HashMap/SipHash 3.6× LOSS. Condition: these are JIT-leg
ceilings (no VM dispatch) — the WIN requires (1) the representation change AND (2) JIT string/collection
helper ops; the VM-only path still narrows-not-wins. Spike artifacts: session scratchpad `spike/`
(ceiling.rs + php legs + results.tsv). Prior red-flag text kept below for history:

**Winnability RED FLAG [Verified: interleaved best-of-5, phorj-VM `--no-jit` vs fresh docker php:8.5+JIT]:**
`stringconcat` 688ms vs 25ms = **27.6×**; `mapget` 645ms vs 9.6ms = **67.1×** (per-iter ≈344ns vs
≈12.5ns). Allocation reduction alone lands ~12–15× (still a FLAG) — a 27–67× gap is NOT closable by
representation/allocation changes alone; it needs JIT-compiling string/collection ops NATIVELY
(reimplementing PHP's C engine in Cranelift = enormous + uncertain).

**V0 profile [Verified, throwaway allocator]:** `size_of::<Value>()=32B` (driven by `Str(String)`),
`Instance=56B`. allocs/iter: `stringconcat` **9.0**, `mapget` **3.0**, `objalloc` **2.98** (rep-addressable);
`methodcall`/`listindex` **0.0** (dispatch-bound — a SEPARATE JIT-inlining lever, not rep).

**Value-representation overhaul — scoped slice sequence (dormant; the recipe for any future push):**
- Blast radius [Verified grep]: `Value::` 40+ files; `Value::Str(` 368 sites / 56 files; `.fields` 61/28.
- **V1 — `Str(String)`→`Str(Rc<str>)`.** Byte-identity-safe [Verified: no in-place `Str` mutation in
  `src/` — every `Rc::make_mut` is List/Map]. `stringconcat` 9 allocs/iter = 2× Index clone (`exec.rs:245`)
  + 2× `as_display` clone (`value.rs:481` in `Op::Concat`) + result build → ~2 with `Rc<str>` + a fused
  builder. `string+string` AND `"{…}"` both lower to `Op::Concat` (`compiler/expr.rs:450`) — one builder
  fix covers both. Migration: ~209 constructions (`.into()`), ~82 pattern reads (deref to `str`), const
  pool `Str`→`Rc<str>`, `as_display_str -> Cow<str>` at `exec.rs:196`; interp+VM+natives+const-pool;
  transpile/lift unaffected. NARROWS-not-WINS (still a FLAG per the red flag above).
- **V2** box `Decimal` (i128). **V3 — packed `Instance`:** construction = `Rc::new` + `RefCell::new(vec![None;len])`
  = 2 allocs. **V3a** drop per-field `Option` (−8B/field) — RESOLVE-FIRST open question: is a `None` slot
  ever observable by `GetField` (fault "no field", `exec.rs:679`)? A Null placeholder turns that fault
  into a read = byte-identity change → only safe if the checker proves no read-before-def (verify
  `checker/common.rs`). **V3b** single-allocation Instance (co-alloc field storage with the Rc header,
  2→1 alloc — the real objalloc win; needs in-house DST or a vetted thin-Rc dep). Maps = parallel
  `Value::Map(Rc<Vec<(HKey,Value)>>)` lever. **V4** NaN-boxed/tagged end-state (after an accessor-abstraction pass).
- **String/collection rebuild — per-component profile [Verified]:** gap decomposition interp 8.9× /
  stringconcat 27.6× / mapget 67.1×; alloc ≈3× of the string gap, residual ~9× floor = VM per-op dispatch
  + int→string + build. Relative split: stringconcat ≈42% alloc / ≈58% dispatch+build; mapget ≈26/74;
  `intadd` (0 alloc) = the VM dispatch FLOOR ≈ same order as the string residual. Unit costs: small-String
  alloc+drop ≈17ns, clone ≈28ns. **The dispatch floor alone is ~7–12× PHP's total per-iter.** Sub-levers:
  (1) allocation (V1 — necessary-not-sufficient); (2) JIT op-inlining for string/collection ops — SAME
  CLASS as the reverted boxed-JIT → **spike-first gate: prove ONE op beats PHP on a micro BEFORE the full
  build** (the ② lesson: wire-first/measure-after cost a session); (3) interning + packed arrays (mapget
  67× worst).

**Perf-parity register (2026-07-12 session-5 snapshot — 3× best-of-7 protocol MEDIANS, pinned +
interleaved, fresh docker php:8.5-cli+JIT, output-identity on all; the gate-ratcheted SSOT is
`bench/micro-baseline.json`): ALL 21 micros ≥ 1.0×.** trycatch 33.4 · objalloc 9.1 · match 7.1 ·
hofpipe 6.47 · floatarith 4.0 · methodcall 2.9 · interp 2.75 · webish 2.29 · strbuild 2.17 ·
closurecall 2.08 · forin 2.05 · stringconcat 2.04 · fibrec 1.79 · enum 1.66 · listappend 1.65 ·
listindex 1.61 · intadd 1.46 (checked-DEFAULT beats php's unchecked; `#[UncheckedOverflow]` ~2×) ·
mapget 1.10 · mapinsert 1.08 · floatloop 1.00 · floatmul 1.00 (ruled PARITY). The historical
VM-only losses below this line describe the `--no-jit` path only. Disclosed JIT-path caps: boxed
(non-flattenable / >4096-slot) collections take a code-5 VM redo in the HOF/pointer-walk/builder
verticals; the JIT-coverage-of-real-programs metric is still unmeasured (parked). Debug lens:
`PHORJ_JIT_DISASM=1` prints each JIT-compiled function's native disassembly to stderr
(`src/jit/compile/mod.rs`; zero cost when unset).

**range-analysis (`21465d8`):** sound + byte-identity-preserving but produces ZERO measured WIN on any
current micro (the induction counter was off the critical path); kept as the safe-by-proof half of the
counter/accumulator split. "Will matter when the counter is on the critical path" is [Speculative].

## Reporting

Found something not listed here — especially a panic, hang, or crash on any input? That's a bug.
Please report it (see [SUPPORT.md](SUPPORT.md); for security, [SECURITY.md](SECURITY.md)).

## FIXED — §span-collision: injected-prelude spans shared the user file's span space (P1, 2026-07-17 → prelude axis fixed 2026-07-31, user-file axis 2026-09-02)

**STATUS 2026-09-02 — BOTH axes are now closed; this entry is history.** (1) The injected-prelude
axis described below was closed on 2026-07-31 by `cli::prelude_spans::lex_parse_injected`: every
prelude fragment is lexed into its own window at `INJECTED_SPAN_BASE` (256 MiB) and above, pinned by
`injected_prelude_spans_cannot_collide_with_user_file_offsets`. (2) The user-file axis this entry did
NOT cover — two ordinary project files sharing an offset — was the separate P0 §default_fills below,
closed today by `loader::fs::SpanWindows`. The "one known-colliding file carries a deliberate padding
line" sentence below is stale: no such padding exists in the tree (`grep padding src/` → nothing) and
none is needed. What remains true: every rewrite map is still keyed by `Span.start` alone; that is now
safe because every source that reaches the checker — entry, sibling files, decl files, preludes —
occupies a disjoint window. A NEW parse path that feeds the checker must reserve a window
(`SpanWindows::reserve`) or lex above `INJECTED_SPAN_BASE`; that rule is the invariant this entry
now records.


Every checker rewrite map (`ufcs_resolutions`, `default_fills`, `for_iter_lowerings`, …) keys on
`Span.start` byte offsets, and injected Core preludes are parsed with their OWN offsets — so a
user-code span can numerically COLLIDE with a prelude-internal span, making a rewrite recorded
for one site splice at the other. Reproduced 2026-07-17: adding one 9-byte line
(`#[Entry]\n`, the DEC-191 codemod) to `examples/database/transaction-closure.phg` shifted a user call
onto a prelude `transaction` span — the VM leg failed (`transaction` is not a function) while
the interpreter ran (interp ≠ VM). ANY padding change escapes the collision, which is what makes
it latent-and-random rather than deterministic. REAL FIX (owed, its own slice): re-base every
injected module's `Span.start` into a per-module high offset window at injection time (line/col
stay original for diagnostics), so prelude and user span keys can never meet. Until then the
one known-colliding file carries a deliberate padding line + pointer here.

## ✅ FIXED — Doc drift: `Process.args()` vs the live `Process.arguments()` (panel-found backlog, 2026-07-17)

**FIXED 2026-11-20 (with R9-G-1):** `examples/process/README.md` (signature, prose and the walkthrough
output, which the example prints as `matches Process.arguments() = true`) and the `E-MAIN-SIGNATURE` explain
text now say `Process.arguments()`; the same README's `Core.Env` / `Env.get` / `Env.all` now read `Core.Environment`
(PROCESS-ARGS-PHP-SCOPE follow-up). Historical text follows.

`examples/process/README.md` and the `E-UNKNOWN-IDENT`-adjacent explain text still say
`Process.args()`, but the shipped native is `Core.Process.arguments()` (the runnable example uses
the correct name; `args()` fails `E-UNKNOWN-IDENT`). Pre-existing drift found by the DEC-273
wave-1 panel (correctness lens) — docs-only fix, its own small slice.

## ✅ FIXED — `phg test <dir>` whole-file validation used to run the RAW checker (panel-found, pre-existing)

**FIXED 2026-09-02 (8a83ada6 + DEC-486 — see §TEST-RAW-CHECKER):** the runner goes through
`cli::check_and_expand_tests`, the same front end as `phg check` and the LSP. Historical text follows.

`test_runner.rs`'s per-file validation called `checker::check_tests` without the CLI prelude
expansion, so injected-type files (e.g. anything using `Option`) fail `<check>` under `phg test`
while `phg check` on the same file is clean — the same family as the LSP raw-checker gotcha
(since fixed for the LSP by DEC-282's same-loader rule). Found by the DEC-273 wave-1 panel
(round 5); predates the wave. Fix = route the test runner through the same front-end pipeline.

## Log-v2 v1 limits: userland sinks/formatters deferred (DEC-317, 2026-07-22; processors ✅ SHIPPED — DEC-329.4)

The shipped Log-v2 core (channels/levels/handlers/formatters) has one remaining deferral,
recorded in the DEC-317 register row: ~~processors~~ ✅ SHIPPED 2026-07-22 (DEC-329.4:
`LineFormatter(true)`/`JsonFormatter(true)` opt into the OUT-OF-CONTRACT tail — `| ts=… pid=…` /
trailing `"ts"`/`"pid"` json keys; the deterministic prefix stays the parity contract, tails are
stripped by the parity test) and **userland
`LogSink`/`LogFormatter` implementations** (`Log.configure` refuses unknown handler/formatter
classes LOUDLY rather than dropping records — natives cannot yet call back into phorj code; the
interfaces exist in the prelude as the SPI seam). A custom formatter whose `kind()` returns
`"line"`/`"json"` still composes on the PHP leg but is refused at configure time on the native
legs for symmetry.

## Transpile P1s exposed by the FS de-quarantine (audit 2026-07-22 — queued slices)

1. **Flat enum-variant class names collide** — ✅ FIXED 2026-07-22 (DEC-329.3): variant classes are
   now enum-SCOPED (`Shape.Circle` ⇒ `final class Shape_Circle extends Shape`), so two enums sharing
   a variant name coexist on the PHP leg; the refusal now covers only the pathological composed-name
   collision (`class Shape_Circle` beside `enum Shape { Circle }`). The same slice fixed the RUST
   legs' bare-name maps (a qualified use of a shared name could construct/match the WRONG enum) via
   the `qualify_variants` pass + (ty, variant)-precise keying on every backend. Residual (accepted):
   the duck-typed `?` under the unboxed JIT declines (VM fallback) when a program shares the
   `Failure` variant name across enums — fail-closed, never wrong.
2. **Injected prelude classes land only in `namespace Main`** — ✅ FIXED 2026-07-22: every non-Main
   namespace block now opens with `use \Main\<name>;` aliases for the Main-bucket top-level names
   (inert when unused; skipped when the block declares the name), so `FileSystem.exists` from
   `package Acme.Fs` runs on the PHP leg. Verified on the recorded reproduction (FS + Uri shape).

## `phg --help` omits the four package-manager verbs (P1, task #71)

`phg add`, `phg install`, `phg update` and `phg remove` (DEC-316) all work and each answers
`<verb> --help` with its own description, but **none of them appears anywhere in `phg --help`**, which
lists 16 commands and stops at `explain`. A user cannot discover the package manager from the CLI.
Invariant 17 (always-current surfaces).

[Verified 2026-08-06: `./target/release/phg --help | grep -E 'add|install|update|remove'` returns
nothing; `./target/release/phg add --help` prints *"add — add a dependency to phorj.json and install it
(DEC-316)"*.]

First recorded **2026-07-25** as §H6 of `docs/research/2026-07-25-global-review/H-docs-consistency.md`
and re-found on 2026-08-06 by applying `/qa-sweep` journey 0 by hand. It rotted for twelve days because
its only home was a dated research file — never SLICE-STATE, never here. That is the actual failure, not
a gap in the gates, and it is why this entry exists.

Fix: add the four verbs to the commands block in the CLI help string, **plus a test asserting every
dispatchable verb appears in `--help`**, so the class cannot recur. Rust change → full correctness gate.


## ✅ FIXED 2026-08-06 — `new Module.Class(...)` skipped defaults/named args and the VM PANICKED (was P0)

Constructing a prelude/module class through its **qualified** name silently bypasses both DEC-236
default-filling and DEC-297 named-argument normalization. The `Expr::NamedArg` node then survives into
the backends, which assert it cannot exist, so the VM and the transpiler **panic** — on valid user code.

Reproduced on clean `903384f` (no local changes), against the SHIPPED `Http.Cookie`:

```
new Http.Cookie("sid", "abc")          # positional, 4 of 6 defaults omitted
  run --tree-walker : runtime error at 9: constructor of `Cookie` expects 6 args, got 2
  run              : PANIC  src/vm/exec.rs:178:35

new Http.Cookie(name: "sid", value: "abc")
  run              : PANIC  src/compiler/expr/core.rs:124:17
                     "internal error: entered unreachable code: Expr::NamedArg is normalized to
                      positional before backends (DEC-297)"
  transpile        : PANIC  src/transpile/expr.rs:254:17  (same assertion)
```

The unqualified spelling with only `import Core.Http;` is correctly refused by the wind rule
(`E-INJECTED-TYPE-BARE`).

**CORRECTION (DEC-268 panel, 2026-08-06):** an earlier version of this paragraph said there was
"**no working way**" to construct such a class with defaults omitted or arguments named. That was
FALSE. **Member-import works and always did** — `import Core.Http.Cookie;` then `new Cookie("sid",
"abc")` routes through `check_call`'s `Expr::Ident` arm, whose `record_pending_fill` at
`src/checker/calls/core.rs:75` predates all of this and was never touched. Verified against the
parent commit as well as HEAD. The false claim mattered: it was used to justify deferring the
Invariant-9 example on the grounds that no workaround existed to write one against.

**Three invariants at once.** (1) **EV-7** — a panic reached from valid input; the same class as the
`html"…"`-inside-a-tuple case that widened Invariant 3. (2) **Invariant 1** — the tree-walker emits a
clean error while the VM panics, so the legs disagree on *failure behaviour*, which the spine covers.
(3) **DEC-297's register row overstates its scope**: it claims `BUILT FULL SCOPE (free fns +
constructors + methods incl. static)` with "8 rejects (all unhandled paths)" including
`E-NAMED-ARG-UNSUPPORTED`. Qualified classes are a ninth unhandled path and they panic instead of
reaching that clean reject — the guard has a hole precisely where coverage is claimed.

**Root cause — ⚠ THE PARAGRAPH BELOW IS THE WRONG DIAGNOSIS, RETRACTED. See "RESOLVED" further
down for the real one.** Kept because it was plausible and its host is real (`variants.rs:77` IS
`self.classes.get(name)`), which is exactly what would make a reader trust it. ~~`src/checker/calls/variants.rs:77` resolves the constructor with
`self.classes.get(name)`, but `self.classes` is keyed **bare** while `name` here is dotted~~
(`Http.Cookie`). The branch misses, so the whole DEC-297 + DEC-236 path inside it is skipped. This is
the same "classes are keyed bare" fact LIFT-ATTR hit from the other direction (`#[App.Meta.Tag]`
matching nothing).

**Found by** building S3.2: DEC-331 D4's ruled surface is
`new Http.ServeConfig(host: "0.0.0.0", port: 8443, cert: …, key: …)` — named arguments on a qualified
prelude class, i.e. exactly the broken path. `Http.ServeConfig` and `Http.RequestParsing` ship in the
same commit as this entry and are **correct as written but not yet reachable through that surface**;
~~the S3.2 example and its differential case are deliberately deferred to the fix~~ — **SHIPPED WITH
THE FIX.** `examples/guide/named-args.phg` now constructs `new Http.Cookie(value: …, name: …)`, putting
the qualified surface inside `all_examples_transpile_and_match_php`. The panel measured that the
deferral argument did not survive contact: nothing in `examples/` had ever constructed a qualified
injected CLASS with named args (only qualified enum VARIANTS), so the byte-identity corpus had a hole
exactly where this defect lived (Invariant 9 — a feature with no example has zero parity coverage).

**Fix + sequencing — RULED by the developer, 2026-08-06.** Three options were put to them (fix as
its own commit before S3.2 resumes / fold into S3.2 / deliberately REJECT the qualified-construction
surface, which is user-visible and therefore theirs under Invariant 15). They chose **option 1**, in
the words *"Okay go with your recommendation"* against a message that named option 1 as the
recommendation. So the surface stays supported and the fix shipped standalone as DEC-452. Recorded
here explicitly because the panel found this paragraph still reading "PENDING" underneath a ✅ FIXED
heading, with no trace of who decided — exactly the ambiguity Invariant 15 exists to prevent.

**RESOLVED** — `record_pending_fill` is now called in BOTH qualified-construction branches of
`src/checker/calls/core.rs`. Root cause, corrected from the first diagnosis written here: it was NOT a
bare-vs-dotted key miss (the qualified path already passes the bare name, so the class lookup always
succeeded). `try_variant_or_class_call` COMPUTES the fill into `pending_named` / `pending_fill` and
relies on its caller to splice the rewrite into `default_fills`; every other call path does that, and
these two branches did not — so the work was done and silently dropped. Ordering is safe:
`apply_default_fills` runs FIRST, ahead of `resolve_html`/`unwrap_new`, so the replacement keeps the
qualified `Member` callee and `unwrap_new` erases it afterwards exactly as before.

Pinned by `tests/differential.rs::qualified_class_construction_fills_defaults_and_named_args` (three
cases: omitted defaults, out-of-order named args, and both together on `Http.ServeConfig`). Verified on
the shipped binary across `run` ≡ `--tree-walker` ≡ `--no-jit` ≡ php-8.5.8.

## FIXED — interpolation sub-expression spans were not unique: an interpolated call could take ANOTHER call's UFCS rewrite, silently, on every leg (P0, found and fixed 2026-09-14) {#interpolation-spans}

The span-window fix below (2026-09-02) made every *token* unique, but not the offset that a string
token's interpolation segment carries (`StrSeg::Interp`'s second field). The parser re-lexes each
`{…}` body from offset 0 and adds that stored offset to the sub-tokens. So an interpolated
sub-expression was only as unique as the stored offset, and four paths failed to rebase it:

| Shape | Why it collided | Reach |
|---|---|---|
| `"{…}"` in a NON-ENTRY project file | `parse_at_rebased` shifted each token but not its segment offsets | the entry file's site at the same file-relative offset |
| a string nested inside an interpolation, `"{ "{…}" }"` | the nested token's segment offsets stayed relative to the sub-source | any nested interpolation of the same shape, in ONE file |
| a tagged-template hole, `html"…{…}…"` | `split_interpolation` re-lexed the hole with no rebase at all | every hole of the same shape, anywhere — position-independent |
| an injected `Core.*` prelude string | `lex_parse_injected` had the first row's gap | latent: no prelude interpolates a call today |

**Reproducer** (one file; every leg agreed on the wrong answer, so Invariant 1's harness was blind):

```
string a = "Hi"; string b = "Yo";
Output.printLine(Html.render(html"{a.upperCase()}") + Html.render(html"{b.lowerCase()}"));
// VM, --tree-walker and php-8.5.10 all printed `yoyo`; correct is `HIyo`
```

The cross-file shape failed loudly rather than silently, but only by accident of the receiver name:
`undefined variable \`a\`` inside `return "{b.lowerCase()}";`. A same-named receiver would have run the
wrong method with no error.

**Fix.** A single `Token::shift_start` shifts `Span.start` *and* every interpolation-segment offset. It
is used at all four sites (`loader::span_windows::parse_at_rebased`, `cli::prelude_spans::lex_parse_injected`,
and both parser re-lex paths). A tagged-template hole is now based at its approximate source position,
`tag start + tag + quote + body index + 1`: escapes only shrink the body, so the offset stays inside
the literal's own bytes and is distinct per hole. This is the same "approximate but unique" rule the
text-block path already follows.

**Tests.** Pinned by `tests/differential.rs`:
- `interpolated_ufcs_calls_in_two_project_files_at_one_offset_keep_their_own_receivers`
- `nested_interpolations_in_one_file_keep_their_own_ufcs_receivers`
- `html_template_holes_in_one_file_keep_their_own_ufcs_receivers`

Each runs all three legs against a stated expected output, and all three were confirmed red first for
the stated reason. `cli::tests::prelude_spans` asserts every span of an injected probe sits at or above
`INJECTED_SPAN_BASE`.

**Sabotage** (each mutation reverts one site, and the restore was checked byte-for-byte):

| Mutation | Red | Green |
|---|---|---|
| loader window back to `span.start += base` | cross-file only | the other three |
| nested re-lex back to `span.start += base` | nested, prelude unit | cross-file, html |
| prelude rebaser back to `span.start += base` | prelude unit only | the three differential tests |
| `shift_start` stops shifting segment offsets | cross-file, nested, prelude unit | html (holes carry no segment offset) |
| template hole rebased by `(… ) * 0` | html only | the other three |

So each test pins its own site. A first draft of the template-hole mutation (`shift_start(0)`) did
not compile under `deny(warnings)`, because it left `body_start` and `at` unused, so it tested
nothing. The `* 0` form keeps both used.

**Not changed:** a tagged-template hole's diagnostics still report the literal's own `line`/`col` rather
than the hole's.

**Covered by construction, not by a pinned test:**
- An `html"…"` hole in a NON-ENTRY file: the literal's `sp.start` is already rebased before
  `split_interpolation` computes the hole base.
- A text-block `"""…"""` interpolation in a non-entry file: the lexer adds the block's `start`, and
  `shift_start` then adds the window base.

**Uncertified:** LSP features that map a cursor to a token inside an `html"…"` hole. Those tokens
moved from offset 0 to an approximate in-literal offset, and their `line`/`col` are unchanged.
Before the fix the offsets were already wrong, so this is not a regression. It has not been probed
on a running server.

## FIXED — `default_fills` was keyed by a per-file byte offset: two files could COLLIDE and silently swap call arguments (P0, 2026-08-06 → fixed 2026-09-02)

**FIXED 2026-09-02 (harness-trust step 1, panel round-3 C6).** The loader now gives every project
file after the entry its own disjoint `Span.start` window (`loader::fs::SpanWindows` +
`parse_at_rebased`, threaded through `assemble`'s two parse loops — project files AND ambient
`*.d.phg` files); the entry keeps base 0 so single-file runs, `phg format`, the LSP's own-buffer
handlers and the `rewrite_new` codemod are byte-for-byte unchanged, and `line`/`col` are never touched.
Windows are cumulative (`prev_base + prev_len + 1`) and refused before they could reach
`INJECTED_SPAN_BASE`. Pinned by `tests/differential.rs::two_project_files_with_the_same_byte_offset_keep_their_own_default_fills`
(THREE files with `new Box(…)`/`new Cookie(…)` at one computed offset; the expected output is stated,
not derived from a leg; interpreter ≡ VM ≡ php-8.5.9) and
`a_checker_error_in_a_rebased_project_file_still_reports_its_own_line_and_col`. Sabotage: forcing a
non-entry base to 0 → file B prints A's arguments; giving every non-entry file the SAME base → file C
prints B's — each red on exactly that test, so the DISJOINTNESS is what the suite proves, not merely
"a base was applied". The free-function form was never reproduced and is not claimed. The record
below is kept as the history of the defect.


**Silently wrong output on all four legs**, so Invariant 1's harness cannot see it: every leg agrees,
and they agree on the wrong answer.

`record_pending_fill` stores its replacement as `default_fills.insert(span.start, replacement)`
(`src/checker/calls/args.rs:256`). `Span.start` is a byte offset into **its own file**
(`src/token.rs`), and each project file is lexed with its own offsets (`src/loader/fs.rs`). Two calls
in two different files of one project can therefore share a `span.start`; one `insert` overwrites the
other, and `apply_default_fills` splices file A's replacement over file B's call.

**Reproducer** (two files identical except a padding comment that aligns the offsets to 197):

```
src/main.phg     Cookie a = new Cookie("AAA", "111");   // offset 197
src/App/Two.phg  Cookie b = new Cookie("BBB", "222");   // offset 197 after padding

control (no padding):  A AAA=111 p=/   B BBB=222 p=/     <- correct
aligned:               A AAA=111 p=/   B AAA=111 p=/     <- file B got file A's arguments
```

**PRE-EXISTING — verified, not assumed.** Reproduced at `903384f`, before both DEC-452 and the
`ServeConfig` commit, on the member-import path (`import Core.Http.Cookie;` → `check_call`'s
`Expr::Ident` arm → `record_pending_fill` at `src/checker/calls/core.rs:75`), which neither commit
touches. DEC-452 does **widen the exposed surface**: qualified constructions (`new Http.Cookie(…)`)
now enter `default_fills` where they previously panicked instead, so a shape that used to crash loudly
can now, in the aligned case, be silently wrong. That is still the right trade — a panic on every use
is worse than a collision that needs byte-offset alignment — but it is a real widening and is recorded
as such rather than left implicit.

**NOT a duplicate of § span-collision (P1, 2026-07-17)**, and this is the important part. That entry
names `default_fills` but scopes the problem to *injected Core preludes* ("parsed with their OWN
offsets"), and its owed fix is to "re-base every **injected module's** `Span.start` into a per-module
high offset window at injection time". **That fix does not close this axis** — two ordinary user files
in one project would still share the offset space. Its recorded symptom is also `interp ≠ VM`, which
the spine can catch; this one is all-legs-agree-and-all-wrong, which it cannot.

**Fix direction** (not built): key the side-tables by `(file_id, offset)` rather than a bare offset, or
carry a file discriminator in `Span`. That is a broad change across every span-keyed rewrite map
(`default_fills`, `ufcs_resolutions`, `reflect`, `cast`, `overload`, `variant_resolutions`,
`for_iter_lowerings`, …), so it wants its own slice and a ruling — not a fold-in.

**One caveat on the reproducer's reach:** the analogous probe on a defaulted **free function** did NOT
collide for me under the same alignment, so the axis may be narrower than "any two calls". The
constructor and member-import forms are confirmed; the free-function form is not. Do not widen the
claim beyond what is reproduced here.


## §LSP-PRELUDE-DEFINITION — go-to-definition on a stdlib symbol opens nothing (P2, 2026-08-23)

⊳ **Extended 2026-09-02 (panel round 4, completeness R7):** HOVER has the same gap for the whole
NATIVE surface — `src/lsp/mod.rs` resolves user declarations only, so hovering `Regex.compile`,
`Regex.compileBacktracking` or any `Output.*` returns `null` (live `phg lsp` probe; the control hover
on a user `main` renders its signature). Invariant 17's hover row is therefore NOT met for natives
and prelude statics; completion is (the catalog reads `native::registry()`). One fix serves both:
a hover/definition provider over the registry + prelude catalog.

**S3.3e closed the COMPLETION half of this and deliberately left the NAVIGATION half open**, so the
boundary is worth stating rather than discovering. `catalog::prelude_class_members` now answers member
completion for every prelude class (`cfg.port`, `req.headers`, `Date`/`Instant`/`Uri`/`Session`…), and
`prelude_class_statics` already answered `Http.serve`. But `textDocument/definition` on a stdlib symbol
still resolves through `resolve_decl` over the USER program only, so it returns nothing.

**This is a design question, not an oversight.** A prelude declaration has no file to open: it lives in
a `&'static str` inside `src/cli/*_prelude.rs`, injected as a virtual module. Serving a location for it
means choosing one of:

  * synthesize a read-only virtual document (`phorj-stdlib:/Core.Http/ServeConfig.phg`) and answer with
    a URI the client must then be able to fetch — the LSP has no such `textDocument/content` route today;
  * point at the Rust source line that holds the string, which is honest but opens a `.rs` file in a
    `.phg` editing session;
  * answer with the injected span, which lands at a byte offset **inside the user's own buffer** — the
    hazard §span-collision already records. Never do this.

**Same gap, same reason, for hover and signature help on a prelude symbol.** Hover currently shows
nothing for `cfg.port`; the fix rides whichever answer the definition question gets, since both need a
location or a rendered declaration for a decl that has no file.

**Not a regression** — it predates S3.3e and no shipped behaviour changed. Recorded so the next slice
there starts from the ruling, not from re-deriving the three options.

## §SERVE-CONFIG-PROVENANCE — a `ServeConfig` field written AT its class default reads as unset (P2, 2026-08-23) — **FIXED 2026-09-05 (DEC-475)**

**Was:** S3.2 Part C made the registered `Http.ServeConfig` the default source for what `phg serve`
binds, with a passed flag overriding it loudly — but it could not tell which fields the program had
actually SET. On the flag side provenance is observable (`Option::is_some`); on the config side
`new ServeConfig()` filled `port` with `8080`, indistinguishable from a program that wrote
`port: 8080` by hand. `serve::settings` therefore approximated "set" as *differs from the declared
class default*, with two accepted consequences: `new ServeConfig(timeout: 0)` could not express "no
timeout" (`0` WAS the class default, so it read as unset and the CLI's 30s default applied — the one
thing the field exists for), and a field written at its default got no override notice. A negative
value fell back to the default as a deliberate stopgap, because refusing it would have meant
refusing the class default too.

**Fixed by DEC-475:** every `ServeConfig` field is nullable and defaults to `null`, so `null` means
unset and every other value was stated on purpose. The effective defaults moved to where each value
is consumed (`DEFAULT_HOST` / `DEFAULT_PORT` / `DEFAULT_TIMEOUT_SECS` / `DEFAULT_TLS_MIN_VERSION`,
pinned against the prelude's documented defaults by
`the_effective_defaults_match_what_the_prelude_documents` so the two cannot drift). `timeout: 0` now
means no timeout; an explicitly-written default is observably set and its override IS announced.
Range validation landed with it as `E-SERVE-CONFIG-RANGE` — `port` 1..=65535, `workers` >= 0,
`timeout` >= 0, `maxBodySize` >= 1 — checked before the socket binds, which the value-comparison
rule could never have done.

`tlsMinVersion` had already left this list in S3.5 (`E-SERVE-TLS-MIN-VERSION`), and still resolves
its floor at the READ site, so a plain-HTTP server is never refused over a field it does not use.

## PLAYGROUND-PHP-WASM — the in-browser PHP leg is PHP 8.4.1 with 32-bit integers, and CLI-only constants are undefined there (2026-09-29)

`php-wasm@0.1.0` reports `PHP_VERSION 8.4.1`, `PHP_INT_SIZE 4`, `PHP_INT_MAX 2147483647` [Verified 2026-09-29, in Node and in
Chromium], while the transpile floor is PHP 8.5 and phorj's `int` is 64-bit. Of 192 transpilable playground examples, 9 do not
match `phg run` [Verified: sweep 2026-09-29; each cause below read from the pane text]:
- **32-bit ints:** `checked-arithmetic` (`safeSum(): Argument #1 ($a) must be of type int, float given`), `time`
  (`Instant::__construct(): Argument #1 ($ms) must be of type int, float given`), `datetimes` (`OverflowException` from
  `__phorj_checked_mul(19675, 86400000)`), `string-format` (`ffffffff` where phg prints `ffffffffffffffff`).
- **PHP 8.5-only:** `clone-with` (parse error, `clone … with`) and `uri` (`Class "Uri\Rfc3986\Uri" not found`).
- **`STDERR` undefined:** `logging` and `logging-v2` die with `Undefined constant "STDERR"` — NOT a version or int-width issue.
  `src/transpile/log_php.rs:105,124` emit `STDOUT`/`STDERR`, which exist only in the command-line PHP runtime, so the same
  transpiled programs also fail under php-fpm / mod_php. Not disclosed anywhere before this entry; whether to emit
  `fopen('php://stderr', 'w')` instead is a transpile-design question (Invariant 14/16), left OPEN.
- **`dates`:** differs; the cause was not read [Unverified].

The agreement badge therefore reports "outputs differ" for these. The strict_types fix (`playground/web/php-run.js`) does not
touch any of it; a php-wasm build on PHP 8.5 with 64-bit ints would clear all but the `STDERR` pair.

## LSP-INSTANCE-MEMBER-HOVER — hover and go-to-definition answer `null` on a user instance member (P2, found 2026-11-17)

Found while checking Invariant 17 for HOOK-INHERITANCE (plan `docs/plans/2026-11-17-hook-inheritance.plan.md`), by a
live `phg lsp` session on the release binary. With `open class Dog { … int label { get => this.raw; } function m(): int
{ … } }`, `class Puppy extends Dog {}`, `Puppy p = new Puppy(1);` and `Dog d = new Dog(2);`, hover and definition
return `null` on `p.m()`, `p.label`, `p.raw` and `d.label` alike: an inherited method, an inherited hook, an inherited
stored field, and an own hook on a class nothing extends. The control hover on the type `Puppy` renders
`class Puppy extends Dog`. Completion lists every one of those members (`catalog::class_members` walks the supertypes),
so only the navigation half is missing. It predates the hook fix (an own hook and an inherited method answer the same).
Invariant 17's hover and go-to-definition rows are therefore not met for instance members; the class-qualified form
`Class.member` was fixed by LSP-CLASS-QUALIFIED-MEMBERS. Not a defect under the north star's rule 1 (no program output
changes); queued here for the LSP work.

## MI-TRANSPILE-COMPOSITION — two multi-parent shapes transpile to PHP that fails while the native legs agree (found 2026-11-17)

Found by the 6C probes of plan `docs/plans/2026-11-17-hook-inheritance.plan.md` (release binary, PHP 8.5 oracle). Both
programs check clean, and neither involves an inherited hook in its first form:

| program | interpreter = VM | PHP |
|---|---|---|
| `open class R { constructor(public mutable int raw) {} … }`, `open class A extends R {}`, `open class B extends R {}`, `class C extends A, B {}`; `new C(4, 5)` | runs (`6 6` with a hook on `R`) | `Fatal error: Redefinition of parameter $raw` (the concatenated constructor repeats the diamond's shared param) |
| `trait T { mutable int store = 3; }`, `open class A { use T; }`, `open class B { use T; }`, `class C extends A, B {}`; `new C().store` | `3` | `Deprecated: Creation of dynamic property C::$store`: the trait's field is not composed into `C` |
| the same with `trait T { int label { get => 7; } }`; `c.label` | `7 7` | `Warning: Undefined property: C::$label` |

Queued as MI-TRANSPILE-COMPOSITION (P1 proposed) in the SLICE-STATE defect queue. Cause not read [Unverified]: the
multi-parent composition in `src/transpile/classes_synth.rs` is where both would start.

**2026-12-07, DECOMPOSED-PARENT-TRAITS's fix:** the second row is FIXED (each parent's `T<P>` now composes the trait, and
PHP merges the field reached through both; mutable and immutable fields are pinned in
`a_decomposed_or_multi_parent_class_keeps_its_traits_on_every_leg`). The third row now fails at composition instead of
printing a blank line: `TA and TB define the same hooked property ($label) in the composition of C. Conflict resolution
between hooked properties is currently not supported` (PHP 8.6 and 8.5). It stays open: a hooked trait reached
through two parents would have to be composed once, in the multi-parent class, not in each `T<P>` [Inferred]. The
same trait's hook through ONE parent works (`dpt_trait_hook_through_one_parent`). The first row (the diamond's
repeated constructor parameter) is unchanged.

**2026-12-07, CTOR-PLAN-SHARED-SCOPE's fix (below):** the first row's constructor is FIXED: the unhooked diamond
`new C(4, 5)` prints `5` on every leg, pinned in `each_parent_constructor_body_has_its_own_scope_on_every_leg`
(`cps_diamond_promoted_param`). With the hook the row names (`int view { get => this.raw + 1; }` on `R`), PHP now gets
past the constructor and stops at the third row's cause instead: `TA and TB define the same hooked property ($view)
in the composition of C` (8.6 and 8.5; native `6 6`). Open: a hooked property reached through two parents, rows 1
and 3.

## CTOR-PLAN-SHARED-SCOPE — FIXED 2026-12-07: each parent constructor body of a multi-parent class has its own scope

Found 2026-12-07 tracing MI-TRANSPILE-COMPOSITION's first row (plan `docs/plans/2026-12-07-ctor-plan-shared-scope.plan.md`).
A class with no own constructor and two or more parents runs a constructor plan, each parent's constructor in
`extends` order (`ast::ctor_plan`). The tree-walker (the oracle) runs each entry as its own call. The VM compiled every
entry into one frame and `resolve_local` searches from the end, so a body read a LATER entry's same-named parameter, or
an earlier body's local named like its own parameter; PHP emitted one `__construct` whose parameter list repeated a
shared name (a compile fatal), where an earlier body's local overwrote a later entry's parameter and an early `return`
skipped every later body. With `open class A { constructor(int x) { Output.printLine("a{x + 1}"); } }`,
`open class B { constructor(string x) { Output.printLine("b{x}"); } }` and `class C extends A, B {}`, `new C(4, "s")`
printed `a5 bs` on the tree-walker, `as1 bs` on the VM (the default engine: P0) and `Redefinition of parameter $x` on PHP.

Fixed: the VM hides, while entry k's body compiles, every local of the shared frame except entry k's own parameters and
`this` (`compile_constructor`, `src/compiler/ctors.rs`). PHP gives each entry with a body its own `private function
__phorj_ctor_<Class>_<k>(<its params>): void`, called from `__construct` after promotion and the initializers, in
plan order; a parameter name two entries share is `__phorj_ctor<k>_<name>` in `__construct` (`src/transpile/synth_ctor.rs`,
split out of `classes_synth.rs`). A one-entry plan emits what it did. Regression: `each_parent_constructor_body_has_its_own_scope_on_every_leg`, eleven shapes with
expected output on the three legs (PHP 8.6 and 8.5): the diamond's promoted parameter, the same name with an int, a
string and a decimal, a diamond body reading its parameter, a body local against the next entry's parameter, a closure
over a parameter, three entries, an early `return`, a subclass inheriting the plan, and the promoted field after
construction.

## PARENT-CTOR-INTO-MULTI-PARENT — FIXED 2026-12-07: `parent.constructor(…)` into a multi-parent parent runs only its first entry (found 2026-12-07)

FIXED 2026-12-07 by PARENT-CTOR-AS-CALL (plan `docs/plans/2026-12-07-parent-ctor-as-call.plan.md`): `parent.constructor(…)` now calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's constructor plan, after the argument temps, the promotions and the initializers. Regression: `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg` (`pcc_into_multi_parent`).

Found probing CTOR-PLAN-SHARED-SCOPE. With `open class A { constructor(int x) { Output.printLine("a{x + 1}"); } }`,
`open class B { constructor(string x) { Output.printLine("b{x}"); } }`, `open class C extends A, B {}` and
`class D extends C { constructor() { parent.constructor(4, "s"); } }`, `new D()` prints `a5` on all three legs: the
checker accepts both arguments (C's plan takes `int, string`), and `B`'s body never runs (`bs` is missing), where a
plain `new C(4, "s")` prints `a5 bs`. The legs agree on output the plan says is wrong, a north-star rule-1 defect of
the second kind. Queued as PARENT-CTOR-INTO-MULTI-PARENT (P1 proposed).

Cause [Verified: read 2026-12-07]: `parent.constructor(…)` is lowered by the front-end pass `inline_parent_ctors`
(`src/checker/inline_parent_ctor/`), which splices ONE constructor body: `find_owner` walks `extends.first()` from the
target to the nearest class with its own constructor (`A` here), while the checker types the arguments against the
target's whole effective constructor (`C`'s concatenated plan). The second argument is evaluated nowhere.

## PARENT-CTOR-RETURN-ESCAPES — FIXED 2026-12-07: a `return` in a forwarded parent constructor ends the child's constructor (found 2026-12-07)

FIXED 2026-12-07 by PARENT-CTOR-AS-CALL (plan `docs/plans/2026-12-07-parent-ctor-as-call.plan.md`): `parent.constructor(…)` now calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's constructor plan, after the argument temps, the promotions and the initializers. Regression: `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg` (`pcc_return_ends_the_parent_body_only`, `pcc_nested_forward_and_return`).

Found probing CTOR-PLAN-SHARED-SCOPE. With `open class A { constructor(int x) { if (x > 0) {
Output.printLine("a-early"); return; } Output.printLine("a-late"); } }` and `class D extends A { constructor() {
parent.constructor(1); Output.printLine("d-after"); } }`, `new D()` prints `a-early` and never `d-after`, on all three
legs; PHP's `parent::__construct(1)` returns to the child, and Phorj's own rule for a constructor plan is that an early
`return` ends that body only (`compile_constructor`). Cause [Verified: read 2026-12-07]: `inline_parent_ctors` splices
the parent's body, `return` included, into the child's constructor body, so the `return` is the child's. The legs
agree on wrong output (north-star rule 1, second kind). Queued as PARENT-CTOR-RETURN-ESCAPES (P1 proposed). It shares
its root with PARENT-CTOR-INTO-MULTI-PARENT (the forwarded constructor is spliced, not called).

## PARENT-CTOR-SCOPE-LEAK — FIXED 2026-12-07: in PHP a forwarded parent constructor's parameters and locals overwrite the child's (found 2026-12-07)

FIXED 2026-12-07 by PARENT-CTOR-AS-CALL (plan `docs/plans/2026-12-07-parent-ctor-as-call.plan.md`): `parent.constructor(…)` now calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's constructor plan, after the argument temps, the promotions and the initializers. Regression: `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg` (`pcc_parent_param_does_not_overwrite_the_childs`, `pcc_parent_local_does_not_overwrite_the_childs`).

Found probing CTOR-PLAN-SHARED-SCOPE. `open class A { constructor(int x) { Output.printLine("a{x}"); } }` and `class D
extends A { constructor(int x) { parent.constructor(x + 1); Output.printLine("d{x}"); } }`: `new D(4)` prints `a5 d4`
on both native legs and `a5 d5` in PHP. With `constructor() { int y = 3; parent.constructor(2);
Output.printLine("d{y}"); }` and a parent body `int y = x * 10;`, the native legs print `d3`, PHP `d20`. Cause
[Verified: read 2026-12-07]: `inline_parent_ctors` splices the parent's parameter bindings and body as a block, and a
PHP block has no scope of its own, so the parent's `$x` and `$y` are the child's. The legs disagree (north-star rule
1, first kind). Queued as PARENT-CTOR-SCOPE-LEAK (P1 proposed: wrong output on the PHP leg, silent); same root as
PARENT-CTOR-INTO-MULTI-PARENT.

## PARENT-CTOR-PARENT-CALL — FIXED 2026-12-07: `parent.m()` in a forwarded parent constructor resolves against the child's parent (found 2026-12-07)

FIXED 2026-12-07 by PARENT-CTOR-AS-CALL (plan `docs/plans/2026-12-07-parent-ctor-as-call.plan.md`): `parent.constructor(…)` now calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's constructor plan, after the argument temps, the promotions and the initializers. Regression: `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg` (`pcc_parent_in_the_forwarded_body_is_the_owners_parent`).

Found probing CTOR-PLAN-SHARED-SCOPE. `open class P { open function m(): string { return "p"; } }`, `open class A
extends P { function m(): string { return "a"; } constructor(int x) { Output.printLine("in-a:{parent.m()}"); } }` and
`class D extends A { constructor() { parent.constructor(1); } }`: `new A(1)` prints `in-a:p`, `new D()` prints
`in-a:a` on all three legs. Cause [Verified: read 2026-12-07]: the spliced body sits in `D`'s constructor, where
`parent` is `A`. The legs agree on output PHP's own `parent::__construct` would not give (north-star rule 1, second
kind). Queued as PARENT-CTOR-PARENT-CALL (P1 proposed); same root as PARENT-CTOR-INTO-MULTI-PARENT.

## PARENT-CTOR-DEFAULT-ARGS — `parent.constructor(…)` refuses to omit a defaulted parameter (found 2026-12-07)

Found probing the plan of PARENT-CTOR-AS-CALL. `open class A { constructor(int x, int y = 4) { … } }` and `class D
extends A { constructor() { parent.constructor(1); } }` is refused on every leg (`` `A` expects 2 argument(s), found
1``), where `new A(1)` runs and prints `a14`. The forwarding call is checked against the parameter count with no
default and no fill (`check_parent_ctor_call`, `src/checker/calls/overloads.rs`). Queued as PARENT-CTOR-DEFAULT-ARGS
(P2 proposed: a valid program is refused; no program's output differs).

## FIXED — MI-CROSS-PACKAGE-TRANSPILE — in a multi-package program a multi-parent class transpiles as single inheritance (found 2026-12-07, fixed 2026-12-07)

Found probing CTOR-PLAN-SHARED-SCOPE across packages. `Lib/A.phg` (`open class A { public constructor(public int n)
{ Output.printLine("a{n + 1}"); } }`), `Lib/B.phg` (`open class B { public constructor(string n) {
Output.printLine("b{n}"); } }`), `Lib/C.phg` (`class C extends A, B {}`) and `main.phg` printing after `new C(4,
"s")`: both native legs print `a5`, `bs`, `ok 4`; PHP prints `a5`, `ok 4`, silently, because the class is emitted as
`final class C extends \Lib\A` and `B` is dropped. Cause [Verified: read 2026-12-07]: the namespaced emit path
(`src/transpile/program_emit.rs`, the per-namespace `runs` loop) calls `emit_class` for every class; only the flat
single-package path dispatches to `emit_decomposed_class` / `emit_multi_class`. Every multi-package program that uses
multiple inheritance is affected. Native legs pinned in
`a_multi_parent_constructor_plan_faults_alike_and_runs_across_packages`. Queued as MI-CROSS-PACKAGE-TRANSPILE (P1
proposed: wrong output on the PHP leg, silent).

Fixed: both emit paths share one dispatch (`emit_class_dispatch`), and the multiple-inheritance companions are
namespaced like any type reference: a parent `Lib.A` lowers to `interface IA` + `trait TA` in the `Lib` block, and
every reference to them, from any block, is `\Lib\IA` / `\Lib\TA` (`mi_companion_ref`); a single-package program
emits the same bytes as before. The `parent` trait alias takes the parent's name with every separator as `_`.
Tests: the test above now runs the PHP leg too, and
`a_multi_parent_class_across_packages_runs_alike_on_every_leg` adds four shapes (the multi-parent class in `Main`
with `parent(B)` and `instanceof`; a multi-parent parent of a multi-parent class; an own constructor forwarding
across packages; parents from two packages, the class in a third using a trait from a fourth file), green on
PHP 8.6 and 8.5.

## FIXED — XPKG-STATIC-NAME — a static field or class constant of a namespaced class transpiles to a relative PHP name (found 2026-12-07, fixed 2026-12-08)

**Fixed 2026-12-08:** `static_ref` and `const_ref` now name the class through `php_type_ref`, so a packaged class's
static field and class constant transpile to `\Lib\A::$count` and `\Lib\A::MAX`, from another package and from the
class's own methods. Regression `a_packaged_class_static_field_and_constant_run_alike_across_packages` (an inherited
static and constant read through a subclass included); a single-package program emits the same bytes as before. The
original report follows.

Found probing MI-CROSS-PACKAGE-TRANSPILE; it predates it (no multiple inheritance needed). `Lib/A.phg`
(`open class A { public static mutable int count = 0; public const int MAX = 5; public function am(): int {
A.count = A.count + 1; return A.count + A.MAX; } }`) and `main.phg` (`import Lib.A;` … `A a = new A(); A.count = 3;
Output.printLine("{a.am()} {A.count} {A.MAX}");`): both native legs print `9 4 5`; PHP stops with `Class
"Main\Lib\A" not found`. The transpiler writes `Lib\A::$count` and `Lib\A::MAX`, a relative name, so PHP
resolves it against the current namespace block (`Main\Lib\A`, and `Lib\Lib\A` inside `A`'s own methods). Cause
[Verified: read 2026-12-07]: `static_ref` and `const_ref` (`src/transpile/types.rs`) format the class name raw
where every other class reference goes through `php_type_ref`. Every multi-package program that reads a static
field or a class constant of a packaged class is affected. Queued as XPKG-STATIC-NAME (P1 proposed: the PHP leg
fails on a program both native legs run).

## STATIC-INIT-PACKAGE-SCOPE — a static field initializer in a package cannot name a class (found 2026-12-08)

Found certifying XPKG-STATIC-NAME. In `Lib/A.phg`, `open class A { public static mutable int seed = A.base() + 1;
public static function base(): int { return 41; } }` is refused on every leg with ``unknown identifier `A` ``
(E-UNKNOWN-IDENT), and `public static Box box = new Box(4);` (with `import Lib.Box;`, `Box` in `Lib/Box.phg`) with
``unknown function `Box` ``, while the same `new Box(4)` inside a method of `A` runs (`8` on the VM and in PHP). The
same two classes declared in package `Main` run on every leg (`4 8`). Cause [Inferred: probed 2026-12-08, not traced]:
the static initializers are checked without the declaring file's package and imports, so a name resolves only when the
class is in `Main`. Note for the fix: the PHP leg's static-initializer block (`src/transpile/program_emit.rs`, the
`{cls}::${field} = …` lines) still writes the class name raw, as XPKG-STATIC-NAME did; it is unreachable for a
packaged class today because the checker refuses first, and needs `php_type_ref` in the same change. Queued as
STATIC-INIT-PACKAGE-SCOPE (P2 proposed, table D: a valid program is refused, no program's output differs).

## XPKG-TYPE-PATTERN — a match type pattern cannot name an imported class (found 2026-12-07)

Found probing MI-CROSS-PACKAGE-TRANSPILE. `Lib/P.phg` (`open class P {}`), `Lib/K.phg` (`class K extends P {}`)
and `main.phg` (`import Lib.P; import Lib.K;` … `function kind(P x): string { return match (x) { K k => "K",
default => "P" }; }`) is refused on every leg: ``type pattern `K` must name a class or interface`` (E-MATCH-TYPE),
where `x instanceof K` checks and runs. Cause [Inferred: read 2026-12-07, not traced]: the type-pattern check in
`src/checker/matches.rs` looks the written name up in the class and interface tables, which are keyed by the
qualified name (`Lib.K`), without resolving it through the file's imports first. Queued as XPKG-TYPE-PATTERN (P2
proposed: a valid program is refused, no program's output differs).

## LIFT-PROPERTY-HOOKS — `phg lift` refuses any PHP property hook (found 2026-11-17)

Found walking `/phg-ship-slice` for HOOK-INHERITANCE (plan `docs/plans/2026-11-17-hook-inheritance.plan.md`). A PHP 8.4
class with a hooked property, `public int $balance { get => $this->raw; set(int $v) { … } }`, fails to lift with
`lift parse error: expected ';', found LBrace` at the hook's opening brace; `php -n` runs the same file. The refusal is
loud (exit 1, no draft), so no program is mis-lifted. Hooks are deliberately outside the lift subset: the PHP parser
stops at the hook body, and the printer says so for a Phorj hook (`printer: property hooks are outside the lift subset`,
`src/lift/printer/items.rs`). Property hooks shipped (M-mut.7b) with transpile support and no lift support, against
Invariant 17's same-change rule, and inherited hooks (DEC-572) inherit the gap. Migration axis (north star,
axis 8): a PHP 8.4 codebase that uses hooks cannot be lifted. Not a rule-1 defect (no program output changes); a lift
feature row.

## OWN-TRAIT-HOOK-SPLIT — a class's own hook vs its trait's hook of the same name: the legs disagree (found 2026-11-18)

`trait T { int label { get => 7; } }` and `class A { use T; int label { get => 1; } }`, then `new A().label`: `phg check`
is clean, the tree-walker prints `1` (the class's own hook wins, as an own method wins over a trait's), the VM prints `7`,
and PHP fatals ("A and T define the same hooked property ($label) in the composition of A. Conflict resolution between
hooked properties is currently not supported"). No inheritance is involved, so this predates DEC-572 [Inferred: a single
class, which the hook-origin change does not reach; the pre-fix binary was not rebuilt]. Cause not traced
[Unverified]: the compiler registers `label$get` under `A` for both the own member and the folded trait member
(`src/compiler/program.rs`, the hook interning near the `$get` / `$set` names), so whichever registers last wins.
Queued as OWN-TRAIT-HOOK-SPLIT (P1 proposed). Whether to reject the shape as PHP does is an Invariant-15 question;
making the VM agree with the oracle is not (Invariant 2).
