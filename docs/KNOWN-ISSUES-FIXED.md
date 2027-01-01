# Known issues — fixed entries (archive of `KNOWN_ISSUES.md`)

Entries of `KNOWN_ISSUES.md` whose heading says FIXED and whose text names no open remainder are moved here
verbatim, so every citation of them still resolves and `KNOWN_ISSUES.md` lists only what is still true.
An entry with an open remainder (a PENDING ruling it pins, an OWED measurement, a shape that still declines)
stays in `KNOWN_ISSUES.md` until that remainder closes. The claims below are the entries' own, unchanged:
most name the regression test that holds them. Started 2026-12-10
(`docs/archive/plans/2026-12-10-disk-and-docs-cleanup.plan.md`, row 9); newest moves are appended at the end.

## Moved 2026-12-10

### FIXED — SET-HOOK-DURING-CONSTRUCTION — PHP runs a subclass's set hook during construction and `with`; the native legs did not (found 2026-10-26, fixed 2026-12-07)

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

**Fixed 2026-12-07** (plan `docs/archive/plans/2026-12-07-set-hook-during-construction.plan.md`, regression
`a_subclass_set_hook_runs_at_construction_and_with_on_every_leg`; the pin above now expects `set:d` / `set:w` on every
leg): construction writes each promoted parameter through the runtime class's set hook after every promotion and before
the body of the constructor that promotes it (at the call, through an explicit `parent.constructor(…)`), and each field
initializer likewise; `with` evaluates every override first, then writes each in
source order through the set hook (the tree-walker's `construct`/`run_field_inits`/`with`, the VM's constructor and
`compile_clone_with`). The VM decides the constructor's calls, and a `with` on a class nothing extends, from that
class's own hooks, so such a class with no hook compiles to the same instructions as before; a `with` on a class that is
extended writes a field through `SetFieldOrHook` when any class in the program hooks its name. A hook body that reads its own property, which construction now reaches, is the
separate defect HOOK-SELF-ACCESS below.

### FIXED — PARENT-IN-LAMBDA — `parent` inside a lambda checks clean and the legs disagree (found 2026-12-07, fixed 2026-12-07)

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

### FIXED — IFLET-GUARD-EXPONENTIAL — a guarded `else if` chain grew exponentially at compile time (found 2026-12-09, fixed 2026-12-09)

Security (compile-time memory exhaustion from an ordinary program). The parser rewrote `if (var x = e when g) A else B`
into `if (var x = e) { if (g) A else B } else B`, copying `B`. In an `else if` chain each link's `B` is the rest of the
chain, so the tree doubled at every link: 16 links (a 52-line file) took 1.6 s and 800 MB to check on the pre-fix
release binary, and each further link doubles it. `phg format` printed that expansion back, deleting the `when` and
writing the else body twice. The guard is now the if-let node's own `guard` field, evaluated once after the bind with
`x` in scope, and lowered once per leg; 200 links check in 0.03 s and 26 MB.

### FIXED — DISASSEMBLE-OVERLOAD-ORDER — `phg disassemble` numbers overload sets nondeterministically (found 2026-10-26, fixed 2026-12-09)

Running `phg disassemble examples/guide/overloading.phg` six times on one binary gave four different listings: the
overload-set indices in `CallOverload(set, argc)` are permuted from run to run. The program's output is stable, and
every leg runs it the same way. But the listing is user-facing, and Invariant 10 requires any list derived from
`HashMap` iteration to be sorted before it is rendered. This predates the 2026-10-26 work. Likely cause [Inferred]:
overload sets are numbered by iterating a `HashMap` in the compiler. Confirmed and fixed 2026-12-09: the compiler
numbered both the free-function sets and the method sets in `HashMap` order; it now numbers them in the order their
first declaration appears; two tests pin it (the listing of `examples/guide/overloading.phg` over 17 compiles in one
process, and the method-set ids, which no listing shows).

### FIXED — NULL-SAFE-UNKNOWN-MEMBER — `null?.foo` on a receiver typed `null` fails to compile on the VM (found 2026-10-26, fixed 2026-12-07)

Found by row 4b's close panel (round 4, correctness lens); it predates the row. The checker types any `null?.x` as
`null`, so it accepts a member name that nothing declares: `int? a = null?.foo; int t = a ?? 3;` then printing `t`
gives `3` on the tree-walker, while `phg run` (and `--no-jit`) stop with exit 1, `compile error: unknown field
\`foo\``, because the name was never interned; `null?.foo()` fails the same way [Verified: `target/release/phg`, all
three legs, 2026-10-26]. The entry said only a literal `null` receiver reaches it; the 2026-12-07 probe refuted that:
any receiver the checker types `null` does (`(null)?.foo`, `null?.foo?.bar`, `(if (t) { null } else { null })?.foo`),
and `(null?.a ?? 7) + 1` failed even for a declared `a` (``cannot infer type of field `a` ``).

**Fixed 2026-12-07** (plan `docs/archive/plans/2026-12-07-null-safe-unknown-member.plan.md`, regression
`a_null_safe_access_to_an_undeclared_member_is_null_on_every_leg`): the access is dead, so the VM compiler emits the
`unreachable` fault for a name the program never declares (the receiver's null check skips it), and types a safe
field read or method call on an untyped receiver as untyped, so a `??` around it takes its right-hand side's type.

### FIXED — INIT-CHAIN — a subclass with its own initializers or constructor does not run its ancestors' field initializers (found 2026-10-27, fixed 2026-11-18)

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

**Fixed 2026-11-18** (plan `docs/archive/plans/2026-11-18-init-chain.plan.md`; DEC-575 refined by DEC-585 and DEC-586, both
ruled that day). `ast::field_initializers` now walks the whole chain base-first, each class's traits then its own,
stopping at a class whose own constructor forwards (`ClassDecl::ctor_forwards`, set by the inliner before it splices
the call away); a `parent.constructor(…)` call runs the target's chain at the call, as before, plus any class between
a named ancestor and the caller; a diamond's shared base ran once per arm (DEC-586; since 2026-12-19 once per construction, DEC-674 (a)). The inliner counts a composed trait
constructor as its class's. The PHP leg emits `protected __phorj_init_<Class>()` per class and a virtual
`__phorj_inits()` per class of an initializing hierarchy, called from every constructor prelude, so an inherited
constructor runs the subclass's chain in the native order and a `private` field is set in its own class's scope; the
zero-arg `__construct` that overrode an inherited constructor is gone. Regressions:
`init_chain_runs_every_class_initializers`, `init_chain_keeps_the_forwarding_and_diamond_shapes` (the kept shapes
pinned), example `examples/guide/init-chain.phg`. INIT-READ-BEFORE-SET below FIXED 2026-12-08 (FORWARD-PRIVATE-INIT, also below, FIXED 2026-12-07).
"Base-first down the chain" does not mean every ancestor is initialized before every initializer: under a constructor
that forwards, the classes from it down run their sets in the prelude and the forwarded ancestors only at the call
(DEC-585), so an initializer below that point cannot read an ancestor's field (INIT-READ-BEFORE-SET, DEC-587).

### FIXED — TRANSPILE-WITH-CALL — a method call directly on a `with` result transpiles to invalid PHP (found 2026-10-08, fixed 2026-10-26)

`int a = p with { x = 5 }.d();` prints `10` on the VM and the tree-walker. The transpiler emits
`$a = clone($p, ['x' => 5])->d();`, which php-8.5.11 rejects with `Parse error: syntax error, unexpected token "->"`.
This predates the 2026-10-07 batch. Workaround: bind the copy first (`P q = p with { x = 5 }; q.d()`). The fix
(parenthesize the `clone(…)` when it is a receiver) is queued with plan row 4b.
**Fixed 2026-10-26 (row 4b, step 1):** `Transpiler::emit_receiver` (`src/transpile/expr.rs`) wraps a `with` result
as `(clone(…))` wherever it is the receiver of `->`/`?->`, for both calls and field reads. Tests:
`src/transpile/tests_receivers.rs` and `tests/differential.rs::clone_with_as_a_receiver_agrees_on_every_leg`. Example:
`examples/guide/clone-with.phg`.

### FIXED — TRAIT-BARE-NAME — in a trait method, a bare name shared by a top-level function and the USING class's field splits the legs (found 2026-10-08, fixed 2026-10-26)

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

### SERVE-IDLE-KEEPALIVE-STARVATION — FIXED 2026-12-09 (DEC-641): an idle keep-alive connection held its worker while others waited

Found by the HTTP throughput bench: a `serve` worker owns a whole connection and waited between two requests for the
whole `--timeout`, so as many idle kept-alive clients as there are workers stalled every other client that long
(7.93 s measured at `--timeout 8` with 2 workers). Fixed by DEC-641 (a): the idle wait runs in slices and the
connection yields its worker when another one waits (`src/serve/idle.rs`; CHANGELOG). The stalled-request half is the
next entry.

### SERVE-ACCEPT-POLL-LATENCY — FIXED 2026-12-09: every new `phg serve` connection waited up to 100 ms to be accepted (found 2026-12-09 certifying SERVE-IDLE-KEEPALIVE-STARVATION)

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

### LIST-CONTAINS-INSTANCES — FIXED 2026-12-07: `List.contains` / `unique` / `difference` / `intersection` / `indexOf` used PHP identity on instances (found 2026-10-02 by the DEC-557 panel; PRE-EXISTING)

**FIXED 2026-12-07** (regressions `list_searches_use_value_equality_on_every_leg`,
`list_searches_use_value_equality_across_packages`, `list_search_comparison_follows_the_element_kind`). The defect
was wider than instances: the strict search was also scale-sensitive on two decimals (`List.indexOf([1.50d], 1.5d)`),
order-sensitive on two maps, found a closure `eq_val` says equals nothing, and covered `List.lastIndexOf` and
`Map.containsValue` too. The transpiler now picks the comparison from the element kind, by the rule `==` uses
(`src/transpile/runtime_php_search.rs`): a string or scalars on both sides keep PHP's strict `in_array`/`array_search`
byte for byte; a kind holding a `decimal` compares with `==`; anything else with `__phorj_eq`. The residuals are
`==`'s own at that time (all fixed since): a value mixing `string` and `decimal` compares loosely, a `decimal` inside an erased generic body compares
by scale (STRING-EQ-DECIMAL-ERASED, DEC-557: `has(ds, 2.00d)` in `function has<T>(List<T> xs, T v)` is `false` on
PHP, `true` natively), and two decimals that differ past ~15 significant digits compare equal (DECIMAL-EQ-PRECISION).
The original entry follows.

These helpers lower to `in_array($v, $xs, true)` / `array_search(…, true)` (`src/transpile/runtime_php.rs` ~1082-1219), and
`===` on two PHP objects is IDENTITY, while native equality is field-wise: `List.contains([new Pt(1)], new Pt(1))` is `true`
natively and `false` in the transpiled PHP. Strings are exact there (the strict flag), so DEC-557's string class is not
affected. Fix shape: route the object case through `__phorj_eq`. Not built.

### FIXED — LIFT-UNICODE-ESCAPE — a PHP `"\u{…}"` escape lifts as literal text, changing the string (found 2026-09-24 by scout row 5m; fixed 2026-09-25, scout row 5n)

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

### TEST-RAW-CHECKER — FIXED 2026-09-02 (DEC-486): `phg check` ≡ LSP ≡ `phg test` now holds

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

### PRELUDE-ALIAS-COLLISION — FIXED 2026-09-02 (DEC-459 built): prelude-internal bindings are isolated from user imports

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

### FIXED — BENCHMARK-SKIPS-LADDER-GATE: `phg benchmark --vs-php` and the playground reached the PHP emitter without the native-only refusal (PRE-EXISTING, surfaced 2026-09-02 → fixed 2026-09-02)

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

### VALIDATION-regex-trailing-newline — FIXED 2026-12-06: the 5 original `Core.Validation` preg_match predicates diverged on a trailing `\n` (FLAGGED 2026-07-19, DEC-310)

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

### ✅ FIXED — Doc drift: `Process.args()` vs the live `Process.arguments()` (panel-found backlog, 2026-07-17)

**FIXED 2026-11-20 (with R9-G-1):** `examples/process/README.md` (signature, prose and the walkthrough
output, which the example prints as `matches Process.arguments() = true`) and the `E-MAIN-SIGNATURE` explain
text now say `Process.arguments()`; the same README's `Core.Env` / `Env.get` / `Env.all` now read `Core.Environment`
(PROCESS-ARGS-PHP-SCOPE follow-up). Historical text follows.

`examples/process/README.md` and the `E-UNKNOWN-IDENT`-adjacent explain text still say
`Process.args()`, but the shipped native is `Core.Process.arguments()` (the runnable example uses
the correct name; `args()` fails `E-UNKNOWN-IDENT`). Pre-existing drift found by the DEC-273
wave-1 panel (correctness lens) — docs-only fix, its own small slice.

### ✅ FIXED 2026-08-06 — `new Module.Class(...)` skipped defaults/named args and the VM PANICKED (was P0)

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

### CTOR-PLAN-SHARED-SCOPE — FIXED 2026-12-07: each parent constructor body of a multi-parent class has its own scope

Found 2026-12-07 tracing MI-TRANSPILE-COMPOSITION's first row (plan `docs/archive/plans/2026-12-07-ctor-plan-shared-scope.plan.md`).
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

### PARENT-CTOR-INTO-MULTI-PARENT — FIXED 2026-12-07: `parent.constructor(…)` into a multi-parent parent runs only its first entry (found 2026-12-07)

FIXED 2026-12-07 by PARENT-CTOR-AS-CALL (plan `docs/archive/plans/2026-12-07-parent-ctor-as-call.plan.md`): `parent.constructor(…)` now calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's constructor plan, after the argument temps, the promotions and the initializers. Regression: `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg` (`pcc_into_multi_parent`).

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

### PARENT-CTOR-RETURN-ESCAPES — FIXED 2026-12-07: a `return` in a forwarded parent constructor ends the child's constructor (found 2026-12-07)

FIXED 2026-12-07 by PARENT-CTOR-AS-CALL (plan `docs/archive/plans/2026-12-07-parent-ctor-as-call.plan.md`): `parent.constructor(…)` now calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's constructor plan, after the argument temps, the promotions and the initializers. Regression: `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg` (`pcc_return_ends_the_parent_body_only`, `pcc_nested_forward_and_return`).

Found probing CTOR-PLAN-SHARED-SCOPE. With `open class A { constructor(int x) { if (x > 0) {
Output.printLine("a-early"); return; } Output.printLine("a-late"); } }` and `class D extends A { constructor() {
parent.constructor(1); Output.printLine("d-after"); } }`, `new D()` prints `a-early` and never `d-after`, on all three
legs; PHP's `parent::__construct(1)` returns to the child, and Phorj's own rule for a constructor plan is that an early
`return` ends that body only (`compile_constructor`). Cause [Verified: read 2026-12-07]: `inline_parent_ctors` splices
the parent's body, `return` included, into the child's constructor body, so the `return` is the child's. The legs
agree on wrong output (north-star rule 1, second kind). Queued as PARENT-CTOR-RETURN-ESCAPES (P1 proposed). It shares
its root with PARENT-CTOR-INTO-MULTI-PARENT (the forwarded constructor is spliced, not called).

### PARENT-CTOR-SCOPE-LEAK — FIXED 2026-12-07: in PHP a forwarded parent constructor's parameters and locals overwrite the child's (found 2026-12-07)

FIXED 2026-12-07 by PARENT-CTOR-AS-CALL (plan `docs/archive/plans/2026-12-07-parent-ctor-as-call.plan.md`): `parent.constructor(…)` now calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's constructor plan, after the argument temps, the promotions and the initializers. Regression: `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg` (`pcc_parent_param_does_not_overwrite_the_childs`, `pcc_parent_local_does_not_overwrite_the_childs`).

Found probing CTOR-PLAN-SHARED-SCOPE. `open class A { constructor(int x) { Output.printLine("a{x}"); } }` and `class D
extends A { constructor(int x) { parent.constructor(x + 1); Output.printLine("d{x}"); } }`: `new D(4)` prints `a5 d4`
on both native legs and `a5 d5` in PHP. With `constructor() { int y = 3; parent.constructor(2);
Output.printLine("d{y}"); }` and a parent body `int y = x * 10;`, the native legs print `d3`, PHP `d20`. Cause
[Verified: read 2026-12-07]: `inline_parent_ctors` splices the parent's parameter bindings and body as a block, and a
PHP block has no scope of its own, so the parent's `$x` and `$y` are the child's. The legs disagree (north-star rule
1, first kind). Queued as PARENT-CTOR-SCOPE-LEAK (P1 proposed: wrong output on the PHP leg, silent); same root as
PARENT-CTOR-INTO-MULTI-PARENT.

### PARENT-CTOR-PARENT-CALL — FIXED 2026-12-07: `parent.m()` in a forwarded parent constructor resolves against the child's parent (found 2026-12-07)

FIXED 2026-12-07 by PARENT-CTOR-AS-CALL (plan `docs/archive/plans/2026-12-07-parent-ctor-as-call.plan.md`): `parent.constructor(…)` now calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's constructor plan, after the argument temps, the promotions and the initializers. Regression: `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg` (`pcc_parent_in_the_forwarded_body_is_the_owners_parent`).

Found probing CTOR-PLAN-SHARED-SCOPE. `open class P { open function m(): string { return "p"; } }`, `open class A
extends P { function m(): string { return "a"; } constructor(int x) { Output.printLine("in-a:{parent.m()}"); } }` and
`class D extends A { constructor() { parent.constructor(1); } }`: `new A(1)` prints `in-a:p`, `new D()` prints
`in-a:a` on all three legs. Cause [Verified: read 2026-12-07]: the spliced body sits in `D`'s constructor, where
`parent` is `A`. The legs agree on output PHP's own `parent::__construct` would not give (north-star rule 1, second
kind). Queued as PARENT-CTOR-PARENT-CALL (P1 proposed); same root as PARENT-CTOR-INTO-MULTI-PARENT.

### FIXED — MI-CROSS-PACKAGE-TRANSPILE — in a multi-package program a multi-parent class transpiles as single inheritance (found 2026-12-07, fixed 2026-12-07)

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

### FIXED — XPKG-STATIC-NAME — a static field or class constant of a namespaced class transpiles to a relative PHP name (found 2026-12-07, fixed 2026-12-08)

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

### FIXED — SET-ELEMENT-KIND — `Set<decimal>` and `Set<C>` check clean, then fault on the native legs while PHP runs (found 2026-12-07 by the 3C of LIST-CONTAINS-INSTANCES, fixed 2026-12-10)

```phorj
Set<decimal> d = Set.of([1.5d, 1.50d]);
Output.printLine("{Set.size(d)}");   // VM and tree-walker: runtime error "invalid set element: decimal"; PHP: 2
```

[Verified 2026-12-07.] The native set holds only the hashable subset (`HKey`: int, bool, string), and `build_set`'s doc
says the checker constrains a `Set<T>` element to it, but no check does: `Set.of` over a `List<decimal>` or a list of
instances checks clean. For instances both legs fault (PHP cannot stringify the object in `array_unique`), with
different messages. Whether the checker rejects such a `Set<T>` (as `E-MAP-KEY` does for a map key) or the runtime
accepts more element kinds is a language decision: PENDING DEC-606.

FIXED 2026-12-10 (DEC-606 RULED (a)): the checker rejects a `Set<T>` whose element type is not `int`, `bool` or `string`, whether written (`Set<decimal>`, a parameter of type `Set<Pt>`) or inferred from a call (`Set.of([1.5d])`, a generic function returning `Set<T>` at `float`), with `E-SET-ELEMENT` (`src/checker/set_element.rs`). The program above is now a type error on every leg. Regressions: `src/checker/tests/set_element.rs`. The open remainder, a set built from a type parameter inside a
generic body, is SET-ELEMENT-GENERIC in `KNOWN_ISSUES.md` (PENDING DEC-691).

## Moved 2026-12-21

### FIXED — TRAIT-PROMOTED-HOOK — a hook over a trait's promoted constructor parameter was refused at transpile (found and fixed 2026-12-21)

`trait U { constructor(public mutable string name) {} }` used by `class Dog { use U; string name { get => "g"; … } }`
ran on the native legs and was refused by `phg transpile`: the promotion declared the property inside the PHP trait,
where the class's hook could not meet it. FIXED: the PHP trait's `__construct` takes such a parameter plain and assigns
it after the other promoted parameters, so only the classes using the trait declare the property and the assignment
runs the class's hook, in the native legs' order (PHP 8.6 and 8.5). Regressions: the `promoted_trait_param_*` cases of
`a_decomposed_or_multi_parent_class_keeps_its_traits_on_every_leg` and
`a_hooked_trait_field_leaves_the_trait_and_every_user_declares_it`. The reverse shape is TRAIT-HOOK-OVER-CLASS-FIELD
(open, PENDING DEC-816).

### FIXED — DUMP-READS-HOOK — `Debug.dump` read property hooks on PHP only (found and fixed 2026-12-21)

`Debug.dump(new Dog("d"))`, where `Dog extends Animal` hooks Animal's `name`, prints `Dog { name: "d" }` (the
storage) on the native legs and `Dog { name: "hooked" }` on PHP; a class with a get-only virtual hook beside a plain
field prints `H { raw: "r" }` natively and `H { name: "hk", raw: "r" }` on PHP (8.6 and 8.5). The interpreter is the
oracle, so the PHP dump is the one to change.
FIXED: the PHP dump reads the stored properties through `(array)`, so no get hook runs and no virtual property is
listed, and it keeps private and protected fields (unmangling their names), which `get_object_vars` dropped from
outside the class. Regression `debug_dump_prints_stored_fields_of_every_visibility`. Left over:
DUMP-HOOK-OVER-PARENT-FIELD (PENDING DEC-817).

### FIXED — TRAIT-RENAME-NATIVE — a `rename` after a `use` or `exclude` clause made no alias natively (found and fixed 2026-12-21)

`trait Tr1 { function tr(): int { return 4; } } trait Tr2 { function tr(): int { return 5; } } class Zd { use Tr1; use Tr2; use Tr1.tr; rename Tr2.tr as tr2; }`, then `Output.printLine("{new Zd().tr2()}");` checked clean, then failed on
the VM and the tree-walker (`no method `tr2` on `Zd``), while PHP printed `5`; the same held after an `exclude` and in
a class with several parents. A rename now takes its source from before the clauses ran (they still apply in source
order), so every leg prints `5` (regression `a_trait_rename_after_a_use_clause_still_aliases_on_every_leg`). A rename
onto a name the class inherits (DEC-821's example) now has its alias, which collides with the inherited method: every
leg refuses it with `E-MI-CONFLICT`, as for such a rename with no `use` before it, where PHP lets the alias override.
Whether it should override is PENDING DEC-821, a language question, not a disagreement between the legs.

## Moved 2026-12-24

### FIXED — LIFT-TERNARY-IN-CONCAT — a PHP ternary inside a `.` concatenation lifted to a draft that does not lex (found 2026-09-24, fixed 2026-12-24)

Fixed with LIFT-ECHO-TERNARY, same test. What it was:

```php
function f(bool $b): string { return "a:" . ($b ? "yes" : "no"); }
```

lifts to `return "a:{if (b) { "yes" } else { "no" }}";` — the `if` expression lands inside a string
interpolation, whose `}` then closes the hole early: `lex error … unexpected '}' in string`. Three scout
drafts hit it (`Car/VehicleFormatter`, `Core/Notify/NtfyChannel`, `Adapters/Http/RobotsResolver`). It predates
DEC-531 (same result with no reserved word involved). Workaround: assign the ternary to a local first. Not yet
ruled or queued.

### FIXED — LIFT-ECHO-TERNARY — a ternary in an `echo` argument lifted to a draft that does not lex (found 2026-09-07, fixed 2026-12-24)

The printer escapes what a hole holds, so an `if` or a string in it lexes. Test
`a_choice_inside_a_text_lifts` in `tests/lift_samples.rs`. What it was:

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

### STRING-EQ-DECIMAL-ERASED — FIXED 2027-01-01: a decimal compared inside an erased generic body was scale-sensitive on the PHP leg (DEC-557, found 2026-10-02)

A `decimal` and `bytes` are PHP strings, so `function same<T>(T a, T b): bool { return a == b; }` gave `false` in PHP for
`same(1.50d, 1.5d)` and `true` natively; so did a decimal behind a generic call (`wrap(1.50d) == wrap(1.5d)`) and two
instances of one generic class seen through an interface. The transpiler now knows what the checker knows: the type of
every comparison, what a caller gives a type parameter, and what an instance was made with are handed to the PHP helper
(`src/checker/dump_witness/equal.rs`, `src/transpile/equal_told.rs`), as they are for `Debug.dump`. Two residuals named
here had been fixed before (a decimal beside other fields no longer loosens them). Where no PHP can answer, a value of
`string | decimal` or `string | bytes`, or an instance of a class that does not say what its parent's `T` is and was given
a decimal, `phg transpile` refuses the program: `E-TRANSPILE-EQUAL-UNCLEAR` (DEC-913). `Html` and `Attribute` are text on
every leg, so `Html | string` is answered. An instance of `Box<string> | Box<decimal>` says itself which it is, and what is
taken out of a value narrowed to a generic class is refused where one may hold a decimal or bytes. Tests: `tests/equality_php/`.
