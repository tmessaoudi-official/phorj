//! Checker tests — inheritance (M-Decomp W2b, by language feature).

use super::support::*;

#[test]
fn subclass_is_assignable_and_inherits_methods() {
    // S6a.3: Dog <: Animal (assignability) + Dog inherits Animal's method.
    let errs = errors_of(
        "open class Animal { function name() -> string { return \"a\"; } } \
             class Dog extends Animal {} \
             function f() -> string { Animal a = new Dog(); return a.name(); } \
             function g() -> string { Dog d = new Dog(); return d.name(); }",
    );
    assert!(errs.is_empty(), "expected clean, got {errs:?}");
}

#[test]
fn extending_a_non_open_class_errors() {
    let errs = errors_of("class Animal {} class Dog extends Animal {}");
    assert!(
        errs.iter().any(|e| e.code == Some("E-EXTEND-FINAL")),
        "got {errs:?}"
    );
}

// ── M-DX S1: override return-type covariance (soundness hole B) ──
// A return-type-incompatible override used to type-check clean and then either store a wrong-typed
// value on the Rust backends or fatal in transpiled PHP (`Sub::k(): string` vs `Base::k(): int`).

#[test]
fn override_incompatible_return_type_errors() {
    let errs = errors_of(
        "open class Base { open function k() -> int { return 1; } } \
             class Sub extends Base { function k() -> string { return \"x\"; } }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERRIDE-SIG")),
        "got {errs:?}"
    );
}

#[test]
fn override_same_return_type_is_ok() {
    let errs = errors_of(
        "open class Base { open function k() -> int { return 1; } } \
             class Sub extends Base { function k() -> int { return 2; } }",
    );
    assert!(errs.is_empty(), "expected clean, got {errs:?}");
}

#[test]
fn override_covariant_return_type_is_ok() {
    // A narrower return type (a subtype) is sound — `Dog <: Animal`.
    let errs = errors_of(
        "open class Animal {} class Dog extends Animal {} \
             open class Base { open function make() -> Animal { return new Animal(); } } \
             class Sub extends Base { function make() -> Dog { return new Dog(); } }",
    );
    assert!(errs.is_empty(), "expected clean, got {errs:?}");
}

// ── DEC-251(a): override parameter contravariance (the transpile-fatal twin of return covariance) ──
// Narrowing a parameter type-checks clean today but stores a wrong-typed value on the Rust backends
// and *fatals* in transpiled PHP ("Declaration must be compatible"). Parameters are contravariant.

#[test]
fn override_narrowing_a_parameter_errors() {
    let errs = errors_of(
        "open class Animal {} class Dog extends Animal {} \
             open class Base { open function k(Animal a) -> int { return 1; } } \
             class Sub extends Base { function k(Dog a) -> int { return 2; } }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERRIDE-SIG")),
        "narrowing a parameter (Animal->Dog) must be rejected, got {errs:?}"
    );
}

#[test]
fn override_widening_a_parameter_is_ok() {
    // Contravariance: accepting a SUPERtype (Dog -> Animal) is sound and PHP-legal.
    let errs = errors_of(
        "open class Animal {} class Dog extends Animal {} \
             open class Base { open function k(Dog a) -> int { return 1; } } \
             class Sub extends Base { function k(Animal a) -> int { return 2; } }",
    );
    assert!(
        errs.is_empty(),
        "widening a parameter is sound, got {errs:?}"
    );
}

#[test]
fn override_same_parameter_type_is_ok() {
    let errs = errors_of(
        "open class Base { open function k(int a) -> int { return a; } } \
             class Sub extends Base { function k(int a) -> int { return a + 1; } }",
    );
    assert!(errs.is_empty(), "expected clean, got {errs:?}");
}

// ── DEC-251(c): visibility through intersection-typed receivers ──
// A private field/method resolved through an `I & C` receiver bypassed visibility (the intersection
// member-access arms returned the member without enforcing it — unsound + PHP-divergent).

#[test]
fn intersection_receiver_does_not_bypass_private_field() {
    let errs = errors_of(
        "interface Labeled { function label() -> string; } \
             open class Widget implements Labeled { \
                 constructor(private int secret) {} \
                 function label() -> string { return \"w\"; } } \
             function peek(Labeled & Widget x) -> int { return x.secret; }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-FIELD-VISIBILITY")),
        "private field through an intersection receiver must be rejected, got {errs:?}"
    );
}

#[test]
fn intersection_receiver_does_not_bypass_private_method() {
    let errs = errors_of(
        "interface Labeled { function label() -> string; } \
             open class Widget implements Labeled { \
                 private function hidden() -> int { return 7; } \
                 function label() -> string { return \"w\"; } } \
             function peek(Labeled & Widget x) -> int { return x.hidden(); }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-METHOD-VISIBILITY")),
        "private method through an intersection receiver must be rejected, got {errs:?}"
    );
}

#[test]
fn implementing_a_public_interface_method_as_private_errors() {
    // DEC-251(c) root cause: reducing an interface method's (public) visibility is a PHP-fatal and
    // was the enabler for the intersection-receiver bypass — reject it at conformance.
    let errs = errors_of(
        "interface Aa { function m() -> int; } \
             open class Zz implements Aa { private function m() -> int { return 7; } }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-IFACE-VIS")),
        "a private implementation of a public interface method must be rejected, got {errs:?}"
    );
}

#[test]
fn intersection_receiver_enforces_private_class_method_even_when_an_interface_shadows_the_name() {
    // Sort-order robustness (round-2): `intersection_of` sorts members by name, so the interface
    // `Aa` (< `Zz`) is resolved first. The class `Zz` does NOT implement `Aa` (so no E-IFACE-VIS at
    // declaration), yet both declare `m` — the access must enforce the CLASS member's private
    // visibility regardless of resolution order (the first-found-only bug would let this through).
    let errs = errors_of(
        "interface Aa { function m() -> int; } \
             open class Zz { private function m() -> int { return 7; } \
                 function other() -> int { return 1; } } \
             function peek(Aa & Zz x) -> int { return x.m(); }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-METHOD-VISIBILITY")),
        "a private class method must be enforced through an intersection even when an interface \
         shadows the name, got {errs:?}"
    );
}

#[test]
fn implementing_interface_via_a_public_overload_beside_a_private_one_is_ok() {
    // Round-2 over-rejection guard: E-IFACE-VIS must key on the overload that CONFORMS, not the
    // first-declared. A private no-arg `m()` beside the public `m(int)` that satisfies `I.m(int)`
    // must NOT be rejected (the interface is satisfied by the public overload).
    let errs = errors_of(
        "interface I { function m(int x) -> int; } \
             class C implements I { \
                 private function m() -> int { return 0; } \
                 function m(int x) -> int { return x; } }",
    );
    assert!(
        !errs.iter().any(|e| e.code == Some("E-IFACE-VIS")),
        "a conforming public overload beside a private one must not trip E-IFACE-VIS, got {errs:?}"
    );
}

/// DEC-379 — the visibility BYPASS: the CONFORMING overload is private.
///
/// Reproduced before the fix with the release binary: `phg check` accepted it and all three legs
/// printed `secret:world`, i.e. a `private` method reached through a plain interface-typed receiver.
/// The `overloads == 1` guard meant that ANY second overload disabled the check entirely, so adding a
/// throwaway `m(int)` next to a `private m(string)` turned E-IFACE-VIS off.
///
/// Note the pairing with `implementing_interface_via_a_public_overload_beside_a_private_one_is_ok`
/// directly below: that test requires a private NON-conforming overload to stay legal. The two together
/// pin the rule to "the overload that CONFORMS must be public" — which is why the fix keys on
/// conformance rather than rejecting every overload.
#[test]
fn implementing_an_interface_via_a_private_conforming_overload_errors() {
    let errs = errors_of(
        "interface I { function m(string s) -> string; } \
             class C implements I { \
                 private function m(string s) -> string { return s; } \
                 function m(int n) -> string { return \"n\"; } }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-IFACE-VIS")),
        "the overload CONFORMING to the interface is private — it must be rejected even though a \
         second, unrelated overload exists (DEC-379: the `overloads == 1` guard was a bypass), \
         got {errs:?}"
    );
}

/// The bypass was order-independent: the private conforming overload declared SECOND is the same hole,
/// and would be missed by any fix that only inspects the first-declared overload.
#[test]
fn the_private_conforming_overload_is_caught_when_declared_second() {
    let errs = errors_of(
        "interface I { function m(string s) -> string; } \
             class C implements I { \
                 function m(int n) -> string { return \"n\"; } \
                 private function m(string s) -> string { return s; } }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-IFACE-VIS")),
        "declaration order must not matter, got {errs:?}"
    );
}

#[test]
fn intersection_receiver_allows_public_members() {
    // The fix must not over-reject: public members through an intersection stay accessible.
    let errs = errors_of(
        "interface Labeled { function label() -> string; } \
             open class Widget implements Labeled { \
                 constructor(public int shown) {} \
                 function label() -> string { return \"w\"; } } \
             function peek(Labeled & Widget x) -> int { return x.shown; } \
             function name(Labeled & Widget x) -> string { return x.label(); }",
    );
    assert!(
        errs.is_empty(),
        "public members must stay accessible, got {errs:?}"
    );
}

#[test]
fn extending_an_unknown_name_errors() {
    let errs = errors_of("class Dog extends Bogus {}");
    assert!(
        errs.iter().any(|e| e.code == Some("E-EXTEND-UNKNOWN")),
        "got {errs:?}"
    );
}

#[test]
fn class_extends_cycle_errors() {
    let errs = errors_of("open class A extends B {} open class B extends A {}");
    assert!(
        errs.iter().any(|e| e.code == Some("E-MI-CYCLE")),
        "got {errs:?}"
    );
}

#[test]
fn overriding_a_final_method_errors() {
    // S6a.4: Animal.kind is final-by-default; Dog redefining it is E-OVERRIDE-FINAL.
    let errs = errors_of(
        "open class Animal { function kind() -> string { return \"a\"; } } \
             class Dog extends Animal { function kind() -> string { return \"d\"; } }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERRIDE-FINAL")),
        "got {errs:?}"
    );
}

#[test]
fn overriding_an_open_method_is_allowed() {
    // S6a.4: marking the parent method `open` permits the override.
    let errs = errors_of(
        "open class Animal { open function kind() -> string { return \"a\"; } } \
             class Dog extends Animal { function kind() -> string { return \"d\"; } }",
    );
    assert!(errs.is_empty(), "got {errs:?}");
}

#[test]
fn instantiating_an_abstract_class_errors() {
    // S6b.3: an abstract class cannot be constructed.
    let errs = errors_of(
        "abstract class Shape { abstract function area() -> int; } \
             function main() -> void { Shape s = Shape(); }",
    );
    assert!(
        errs.iter()
            .any(|e| e.code == Some("E-ABSTRACT-INSTANTIATE")),
        "got {errs:?}"
    );
}

#[test]
fn concrete_subclass_missing_abstract_impl_errors() {
    // S6b.3: a non-abstract subclass must implement every inherited abstract method.
    let errs = errors_of(
        "abstract class Shape { abstract function area() -> int; } \
             class Blob extends Shape {}",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-ABSTRACT-UNIMPL")),
        "got {errs:?}"
    );
}

#[test]
fn abstract_method_in_concrete_class_errors() {
    // S6b.3: a non-abstract class may not itself declare an abstract method (same check, origin is
    // the class itself).
    let errs = errors_of("class Shape { abstract function area() -> int; }");
    assert!(
        errs.iter().any(|e| e.code == Some("E-ABSTRACT-UNIMPL")),
        "got {errs:?}"
    );
}

#[test]
fn concrete_subclass_implementing_abstract_is_ok() {
    // S6b.3: providing the body satisfies the abstract contract — no error.
    let errs = errors_of(
        "abstract class Shape { abstract function area() -> int; } \
             class Square extends Shape { constructor(public int side) {} \
                 function area() -> int { return this.side * this.side; } }",
    );
    assert!(
        !errs
            .iter()
            .any(|e| matches!(e.code, Some("E-ABSTRACT-UNIMPL") | Some("E-OVERRIDE-FINAL"))),
        "got {errs:?}"
    );
}

#[test]
fn the_hint_for_a_closed_static_method_does_not_say_open() {
    let errs = errors_of(
        "open class P { static function s(): int { return 1; } } \
         class C extends P { static function s(): int { return 2; } }",
    );
    let hints: Vec<_> = errs.iter().filter_map(|e| e.hint.as_deref()).collect();
    assert!(
        hints.iter().any(|h| h.contains("cannot be `open`")),
        "{errs:?}"
    );
}

#[test]
fn open_static_method_errors() {
    // S6b.3: a method cannot be both `open` and `static` (statics are not virtual).
    let errs = errors_of("class C { open static function f() -> int { return 1; } }");
    assert!(
        errs.iter().any(|e| e.code == Some("E-OPEN-STATIC")),
        "got {errs:?}"
    );
}

#[test]
fn unresolved_cross_parent_collision_errors() {
    // S6b.2: two parents each declare `move`; `Duck` neither resolves nor overrides it.
    let errs = errors_of(
        "open class Swimmer { open function move() -> string { return \"s\"; } } \
             open class Flyer { open function move() -> string { return \"f\"; } } \
             class Duck extends Swimmer, Flyer {}",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-MI-CONFLICT")),
        "got {errs:?}"
    );
}

#[test]
fn use_clause_resolves_the_collision() {
    // S6b.2: `use Swimmer.move` picks a winner — no conflict.
    let errs = errors_of(
        "open class Swimmer { open function move() -> string { return \"s\"; } } \
             open class Flyer { open function move() -> string { return \"f\"; } } \
             class Duck extends Swimmer, Flyer { use Swimmer.move }",
    );
    assert!(
        !errs.iter().any(|e| e.code == Some("E-MI-CONFLICT")),
        "got {errs:?}"
    );
}

#[test]
fn exclude_clause_resolves_the_collision() {
    // S6b.2: `exclude Flyer.move` drops one source, leaving `move` unambiguous.
    let errs = errors_of(
        "open class Swimmer { open function move() -> string { return \"s\"; } } \
             open class Flyer { open function move() -> string { return \"f\"; } } \
             class Duck extends Swimmer, Flyer { exclude Flyer.move }",
    );
    assert!(
        !errs.iter().any(|e| e.code == Some("E-MI-CONFLICT")),
        "got {errs:?}"
    );
}

#[test]
fn child_override_resolves_the_collision() {
    // S6b.2: declaring `move` in the child overrides both parents — no conflict (and the parent
    // methods are `open`, so the override itself is legal).
    let errs = errors_of(
        "open class Swimmer { open function move() -> string { return \"s\"; } } \
             open class Flyer { open function move() -> string { return \"f\"; } } \
             class Duck extends Swimmer, Flyer { function move() -> string { return \"d\"; } }",
    );
    assert!(
        !errs.iter().any(|e| e.code == Some("E-MI-CONFLICT")),
        "got {errs:?}"
    );
}

#[test]
fn diamond_shared_base_is_not_a_conflict() {
    // S6b.2: `Mid` reaches `Base.tag` through both arms, but both resolve to the same declaring
    // method — auto-merge, never E-MI-CONFLICT.
    let errs = errors_of(
        "open class Base { open function tag() -> string { return \"b\"; } } \
             open class Left extends Base {} open class Right extends Base {} \
             class Mid extends Left, Right {}",
    );
    assert!(
        !errs.iter().any(|e| e.code == Some("E-MI-CONFLICT")),
        "got {errs:?}"
    );
}

#[test]
fn overriding_a_final_method_of_the_second_parent_errors() {
    // S6b.1: override-finality is checked against *every* parent, not just the first. `Flyer.move`
    // (the second parent) is final-by-default; `Duck` redefining it is E-OVERRIDE-FINAL even
    // though the first parent has no such method.
    let errs = errors_of(
        "open class Swimmer { open function dive() -> string { return \"d\"; } } \
             open class Flyer { function move() -> string { return \"f\"; } } \
             class Duck extends Swimmer, Flyer { function move() -> string { return \"m\"; } }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERRIDE-FINAL")),
        "got {errs:?}"
    );
}

/// A `rename` onto a name a `use` clause already settled stays a conflict: the alias is a second
/// source for that name (PHP refuses the class with a collision fatal), and taking the rename's
/// source from before the clauses ran must not let the `use` drop the alias silently.
#[test]
fn a_rename_onto_a_name_a_use_clause_settled_is_a_conflict() {
    let errs = errors_of(
        "trait A { function x(): int { return 1; } } \
         trait B { function m(): int { return 2; } function x(): int { return 3; } } \
         class C { use A; use B; use A.x; rename B.m as x; }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-MI-CONFLICT")),
        "got {errs:?}"
    );
}

/// DEC-821: a trait method renamed onto a name the class inherits collides with the inherited
/// method, also after a `use` clause (PHP lets the alias override).
#[test]
fn a_rename_onto_an_inherited_name_is_a_conflict() {
    let errs = errors_of(
        "trait T { private function tp(): int { return 7; } } \
         trait T2 { private function tp(): int { return 9; } } \
         open class Z { open public function w(): int { return 1; } } \
         class Zc extends Z { use T; use T2; use T.tp; rename T2.tp as w; }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-MI-CONFLICT")),
        "got {errs:?}"
    );
}

/// DEC-857: a trait's method takes the place of a parent's only where a method of the class could.
#[test]
fn a_trait_method_needs_an_open_parent_method() {
    let check = |parent: &str, clause: &str| {
        let src = format!(
            "{parent}
trait T {{ function id() -> string {{ return \"T\"; }} function other() -> string {{ return \"T\"; }} }}
class B extends A {{ use T; {clause} constructor() {{}} }}
function main() -> void {{}}"
        );
        let codes: Vec<_> = errors_of(&src).into_iter().map(|d| d.code).collect();
        codes
    };
    let closed = "open class A { constructor() {} function id() -> string { return \"A\"; } }";
    let open = "open class A { constructor() {} open function id() -> string { return \"A\"; } }";
    let above = "open class G { constructor() {} function id() -> string { return \"G\"; } } open class A extends G { constructor() {} }";
    let private =
        "open class A { constructor() {} private function id() -> string { return \"A\"; } }";
    let refused = [Some("E-OVERRIDE-FINAL")];
    assert_eq!(check(closed, "use T.id;"), refused);
    assert_eq!(check(closed, "exclude A.id;"), refused);
    assert_eq!(
        check(closed, "exclude T.id; exclude A.id; rename T.other as id;"),
        refused
    );
    assert_eq!(check(above, "use T.id;"), refused);
    assert_eq!(check(closed, "use A.id;"), []);
    assert_eq!(check(open, "use T.id;"), []);
    assert_eq!(check(private, ""), []);
}
