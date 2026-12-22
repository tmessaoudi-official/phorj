# Members: private names, overloads, several parents

> Build spec, written 2026-12-22. One specification for the family (DEC-825 asks for one before more fixes): DEC-779,
> DEC-816, DEC-818, DEC-819, DEC-820, DEC-824, DEC-825, DEC-827, DEC-852, and the assumed DEC-853 and DEC-854. DEC-780, DEC-821 and
> DEC-823 (member clauses) are built. Order of work: `docs/plans/MASTER-PLAN.md`, section 2.
>
> The *Today* columns were run on 2026-12-22 on the VM, the tree-walker, PHP 8.6 and PHP 8.5. The design has not been compiled.

## 1. What the program means

1. **A private member belongs to the class that holds it.** A subclass does not see it and may declare the name again,
   as another field or another method (DEC-818, DEC-827). A private member of a trait belongs to each class that uses
   the trait; the trait itself holds nothing.
2. **Reading a member**: on a value of static type `T`, read inside class `C`, a name means the nearest declaration at or
   above `T` that `C` may see. Inside `Q`, `r.x` on an `R extends Q` is `R`'s `x` when that one is public, and `Q`'s own when
   `R`'s is private.
3. **An override** may not be narrower than what it overrides (DEC-819). A private method of a parent is not overridden.
   `open private` means nothing and is refused, and so is `abstract private` in a class. In a trait `abstract private`
   states what the using class must provide, and stays.
4. **One name, one kind.** Over the whole chain a name is not both static and per object, private parents aside (DEC-779).
   A field is not declared again with a narrower visibility or another type (DEC-852). A class's plain field against the
   hook of a trait it uses is refused (DEC-816).
5. **Several parents** are preview (DEC-825). A visible member that arrives from two sources is refused until the class
   settles it: a clause, or its own declaration. Private members do not count: each parent keeps its own.
6. **The overload is chosen at check time**, by the types the checker gives the arguments at the call (DEC-824).
   A type narrowed by `is` counts as narrowed (DEC-853): `if (a is Dog) { f(a); }` calls `f(Dog)`, and already has to when
   the set is `f(Dog)` beside `f(Cat)`. Visibility, `throws` and the result type are those of that one member (DEC-820).
   The object still decides which class's override runs.
7. **Two members fit and neither is more specific**: refused at the call. An overriding set in which no single member
   answers a parent's signature best is refused at the class.
8. A PHP program calling the generated class still reaches the run-time dispatcher.

## 2. Programs

Every step of section 5 starts by turning the programs it names into failing tests.

| | Program | Today | Expected |
|---|---|---|---|
| A | `trait V { private function h() { "V.h" } public function call() { this.h() } }`, `open class K { use V; }`, `class R extends K { public function h() { "R.h" } }`, `class M { use V; public function h() { "M.h" } }`: `call()` on `K`, `R`, `M` | natively `V.h R.h M.h`, PHP `V.h V.h M.h` | `V.h V.h M.h` |
| B | two traits each with `private mutable int x = 1` and a method that adds 1 and returns it, in `open class A`, `open class B`; `class C extends A, B {}`: both methods | `23` everywhere | `22` |
| C | `open class Q { private int x = 1; public function qx() }`, `class R extends Q { public int x = 2; }`: `r.qx() r.x` | natively `2 2`, PHP `1 2` | `1 2` |
| D | `Q` with a private `h()` that `call()` uses, `R extends Q` with `h(string)` | two errors, one advising `open` | `Q.h R.h a` |
| E | `open class Q { constructor(private int x) { Output.printLine("{x}"); } public function qx() }`, `R extends Q` with `public int x = 2` | natively `1`, `2 2`; PHP `1`, `1 2` | `1`, `1 2` |
| F | a private override of a public method | `90` everywhere | refused |
| G | a public field declared again as private | natively `2`, PHP fatal | refused |
| H | `open private function` | accepted | refused |
| I | `log(int): void` beside `log(string): void` | natively fine, PHP fatal at load | runs on PHP |
| J | `m(int)` and `m(string)` in a parent, `m(int \| string)` in the child | natively `WW`, PHP fatal at load | runs on PHP |
| K | `g(Animal)` beside `g(Dog)`; `Animal a = new Dog(); g(a)` | `dog` | `animal` |
| L | `P` with `m(Animal)`; `C extends P` with `m(Animal)` and `m(Dog)`; `P p = new C(); p.m(new Dog())`, and `c.m(a)` with `Animal a` | `C.D`, `C.D` | `C.A`, `C.A` |
| M | `f(Animal, Dog)` beside `f(Dog, Animal)`; `f(new Dog(), new Dog())` | a fault at run time | refused at the call |
| N | two parents each with a private `h()` | refused | each runs its own |
| O | two parents each with `private mutable int x` | refused | two fields |

## 3. Private members: rename after the check

The checker decides which declaration each use means. A pass that runs after it gives a private member an internal name when,
and only when, its name meets another declaration in one object. The three engines then see distinct names and need no change.

- **When**: for each class, collect the declarers of a name over its own members, its traits, and every ancestor with its
  traits. Two or more declarers, at least one private: every private one is renamed. Method names compare without case,
  because PHP does. One chain is not the test: in B and O no chain holds both declarers.
- **Name**: `<name>__phorj_of_<Holder>`, with `_` and `\` of the holder escaped so that two holders cannot give one name.
  A member name that contains `__phorj` is refused, since nothing reserves it today.
- **Traits are copied, not renamed.** When class `K` uses trait `V` and a private member of `K` that `V` declares, requires or
  mentions is renamed, the pass copies `V` as `V__phorj_in_K`, points `K`'s `use` and clauses at the copy and renames there.
  A name per trait would rename `V.h` for `M` too, and `M`'s own `h` would no longer replace it (program A).
  A trait is not a type (`E-USE-AS-TYPE`), so nothing else can name the copy.
- **Uses**: the checker records, where it checks visibility, the holder of each member read, written or called. The key is
  the start of the span, the kind of node and the source name. Definitions are renamed by class and name, never by span.
  Uses that are not a plain `a.b`: the fields of a struct pattern (one span for the whole pattern), `with { x = … }`,
  `parent.h()`, compound assignment (checked twice), and the constructor parameters dependency injection writes, whose
  spans are not unique. Two different records for one key stop the compiler.
- **Promoted parameters**: parameter and field are renamed together, and a body that reads the old name starts with
  `T x = x__phorj_of_Q;`. A named argument is ordered before this pass. Two parents that promote one private name: a
  named argument for it is refused, positions work.
- **PHP**: a renamed field inside a decomposed trait `T<Class>` is `public`. A renamed method is left out of `I<Class>`.
- **What a user sees**: one function gives back the source name and the holder. It serves traces, faults, the debugger,
  `Debug.dump` (native and PHP) and `Reflection`. `Debug.dump` prints a renamed field as `Q.x`, sorted by name, then holder:
  `R { x: 2, Q.x: 1 }` (DEC-854). `Reflection` prints source names, once each, as now. `==` still compares the field.

Rejected: keying every table of the engines by class and name (about forty places, a trait body still needs the copy, PHP
still needs the rename); PHP's own rule, the running class first (it reads `Q`'s `x` where the checker gave `R`'s).

## 4. Overloads: name the call, not the definition

Definitions keep their names, so clauses, `foreach`, `using`, reflection, traces and PHP callers see what they see today.

- **The call** gets a key, made from the written parameter types of the member the checker chose: `m` becomes `m$<key>` in
  the checked tree. `$` cannot be typed in a name. Only a call whose name is a set at or below the receiver's static type
  is keyed; other programs do not change.
- **The definition** lists the keys it answers: its own, and each inherited, interface or trait signature it is the best
  match for. A class that declares `m` already has to answer every signature of its parents, so a class never mixes
  answers from two levels.
- **The engines** get one extra table entry per key, built from `class_method_origins`: `(class, m$key)` runs that body. The
  call is then an ordinary call and the JIT can compile it.
- **PHP** keeps the members (`m__ovl_…`) and the dispatcher, and adds one method per key in use,
  `m__sel_<key>(<the types of the key>)`, which calls the member. A static, `parent.` or private call names the member directly.
  A call through an interface goes through a helper that uses the selector when the object has one and `m` when a
  hand-written PHP class implements the interface.
- A key made from a type parameter carries the type that declares it. One definition with two answers for one key is an
  error at check time.
- A set over a method of a foreign PHP class (`declare class`) is refused.

Rejected: renaming the definitions. The clauses name `m`, `using` looks for `close`, the dispatcher groups by name, and a set in
one subclass would rename every class of the family.

## 5. Steps

Every step ends with the legs agreeing and is committed alone.

| Step | Change | Programs |
|---|---|---|
| 0 | Refusals: `open private`, class-level `abstract private`, a narrower override, a narrower or retyped field, one name static and per object over the chain, a plain field against a used trait's hook. Remove the widening in `src/transpile/method_vis.rs` | F, G, H, and those of DEC-779 and DEC-816 |
| 1 | The trait copy, with a test switch that copies every used trait: the whole corpus must print the same | the corpus |
| 2 | The lookup rule, the records, private fields, promoted parameters, patterns, `with`, injection; the source name in every output | B, C, E, O, and a subclass hook over a private field |
| 3 | Private methods: left out of overriding, conformance, clauses, `parent.`, static and role tables; `E-MI-CONFLICT` counts visible methods | A, D, N |
| 4 | Two PHP fatals: sets that return nothing; one method over a parent's set | I, J |
| 5 | One selection function for every call form; ambiguity refused. `for` and `using` judge the member without parameters, not the first | M; `k(int, int?)` beside `k(int?, int)` with `k(5, 5)`; `close(int)` before `close() throws E` |
| 6 | Keyed calls for functions, statics and `parent.` | K |
| 7 | Keyed calls on objects: answers, tables, selectors; `throws` and visibility of the chosen member; `#[Invoke]` | L; the programs of DEC-820 and DEC-824 |
| 8 | Dead run-time selection removed; hover, go to definition and completion name the member; explanations, docs, example | an example whose static and run-time types differ |

1 comes before 2, or K and R break M. 2 comes before 3: they share the records. 3 comes before 7: a private member leaves
the set first. The `throws` hole of DEC-824 closes in step 7, not before.

**Watch**: `spawn f(d)` defers only a function with one member, so keying makes a set defer: do it on every leg or on none.
The return kind the transpiler looks up by method name needs the key cut off first. Generated JIT programs need
overloads in them (`src/jit/tests/generated/`).

**Sabotage**: leave one kind of use out of the records (pattern, `with`, `parent.`, promoted parameter) and see its own
test fail; rename per trait instead of per user and see A fail; answer a key from the wrong level and see L fail.
