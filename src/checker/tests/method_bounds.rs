//! Checker tests — a `<T: Interface>` bound on a generic METHOD or CLASS is enforced where `T` is bound,
//! exactly as a generic free function's bound is: every method-call route (instance, static, `this`,
//! intersection receiver, turbofish, defaulted trailing parameter, null-safe `?.`) and construction.

use super::support::*;

const PRELUDE: &str = "interface Named { function name(): string; } \
     class Cat implements Named { public function name(): string { return \"tom\"; } } \
     class Dog { public function bark(): string { return \"woof\"; } } \
     interface Tag { function tag(): string; } \
     class G implements Tag { \
       public function tag(): string { return \"g\"; } \
       public function greet<T: Named>(T x): string { return \"hi \" + x.name(); } \
       public static function hail<T: Named>(T x): string { return \"yo \" + x.name(); } \
       public function wave<T: Named>(T x, int n = 1): string { return x.name(); } \
     } ";

const ROUTES: [(&str, &str); 6] = [
    ("instance", "G g = new G(); string s = g.greet(new ARG());"),
    ("static", "string s = G.hail(new ARG());"),
    (
        "turbofish",
        "G g = new G(); string s = g.greet<ARG>(new ARG());",
    ),
    ("defaulted", "G g = new G(); string s = g.wave(new ARG());"),
    (
        "null-safe",
        "G? g = new G(); string? s = g?.greet(new ARG());",
    ),
    (
        "intersection",
        "Tag & G g = new G(); string s = g.greet(new ARG());",
    ),
];

fn main_with(body: &str) -> Vec<crate::diagnostic::Diagnostic> {
    errors_of(&format!("{PRELUDE} function main(): void {{ {body} }}"))
}

#[test]
fn a_generic_method_bound_is_enforced_on_every_call_route() {
    for (route, body) in ROUTES {
        let errs = main_with(&body.replace("ARG", "Dog"));
        assert!(
            errs.iter().any(|d| d.code == Some("E-BOUND-NOT-SATISFIED")
                && d.message.contains("`Dog`")
                && d.message.contains("Named")),
            "{route}: expected E-BOUND-NOT-SATISFIED naming `Dog`, got {errs:?}"
        );
    }
}

/// `parent.m(…)` binds the parent method's own type parameter, and holds it to its bound.
#[test]
fn a_parent_call_binds_and_bounds_a_generic_method() {
    let decls = "open class P { open function f<T: Named>(T a): string { return a.name(); } \
                   open function id<T>(T a): T { return a; } } ";
    for (method, code) in [
        ("function g(): string { return parent.f(new Cat()); }", None),
        ("function g(): int { return parent.id(3) + 1; }", None),
        (
            "function g<U: Named>(U a): U { string s = parent.f(a); return parent.id(a); }",
            None,
        ),
        (
            "function g(): string { return parent.f(new Dog()); }",
            Some("E-BOUND-NOT-SATISFIED"),
        ),
        (
            "function g<T>(T a): string { return parent.f(a); }",
            Some("E-BOUND-NOT-SATISFIED"),
        ),
    ] {
        let errs = errors_of(&format!(
            "{PRELUDE} {decls} class Q extends P {{ {method} }}"
        ));
        let got: Vec<_> = errs.iter().map(|d| d.code).collect();
        let want: Vec<_> = code.iter().map(|c| Some(*c)).collect();
        assert_eq!(got, want, "{method}: {errs:?}");
    }
}

#[test]
fn a_conforming_argument_to_a_bounded_generic_method_is_clean_on_every_route() {
    for (route, body) in ROUTES {
        let ok = main_with(&body.replace("ARG", "Cat"));
        assert!(
            ok.is_empty(),
            "{route}: a conforming call must be clean, got {ok:?}"
        );
    }
}

#[test]
fn a_generic_method_bound_is_enforced_on_a_this_call() {
    let src = PRELUDE.replace(
        "public function tag(): string { return \"g\"; }",
        "public function tag(): string { return this.greet(new Dog()); }",
    );
    let errs = errors_of(&format!("{src} function main(): void {{}}"));
    assert!(
        errs.iter().any(|d| d.code == Some("E-BOUND-NOT-SATISFIED")),
        "`this.greet(new Dog())` must be refused, got {errs:?}"
    );
}

const BOX: &str = "interface Named { function name(): string; } \
     class Cat implements Named { public function name(): string { return \"tom\"; } } \
     class Dog { public function bark(): string { return \"woof\"; } } \
     class Box<T: Named> { constructor(public T v) {} public function show(): string { return this.v.name(); } } ";

#[test]
fn a_generic_class_bound_is_enforced_at_construction() {
    for (route, body) in [
        ("inferred", "Box<Dog> b = new Box(new Dog());"),
        ("expression", "string s = new Box(new Dog()).show();"),
    ] {
        let errs = errors_of(&format!("{BOX} function main(): void {{ {body} }}"));
        assert!(
            errs.iter()
                .any(|d| d.code == Some("E-BOUND-NOT-SATISFIED") && d.message.contains("`Dog`")),
            "{route}: expected E-BOUND-NOT-SATISFIED naming `Dog`, got {errs:?}"
        );
    }
    // An unbounded type parameter forwarded into the bounded class does not satisfy the bound either.
    let fwd = errors_of(&format!(
        "{BOX} function make<U>(U u): Box<U> {{ return new Box(u); }} function main(): void {{}}"
    ));
    assert!(
        fwd.iter().any(|d| d.code == Some("E-BOUND-NOT-SATISFIED")),
        "forwarded unbounded `U` must be refused, got {fwd:?}"
    );
    let ok = errors_of(&format!(
        "{BOX} function make<U: Named>(U u): Box<U> {{ return new Box(u); }} \
         function main(): void {{ Box<Cat> b = new Box(new Cat()); string s = make(new Cat()).show(); }}"
    ));
    assert!(
        ok.is_empty(),
        "conforming constructions must be clean, got {ok:?}"
    );
}

#[test]
fn a_generic_enum_bound_is_enforced_at_construction() {
    let src = "interface Named { function name(): string; } \
         class Cat implements Named { public function name(): string { return \"tom\"; } } \
         class Dog { public function bark(): string { return \"woof\"; } } \
         enum Slot<T: Named> { Full(T value), Empty }";
    for (route, body) in [
        ("bare", "Slot<Dog> a = new Full(new Dog());"),
        ("qualified", "Slot<Dog> b = new Slot.Full(new Dog());"),
    ] {
        let errs = errors_of(&format!("{src} function main(): void {{ {body} }}"));
        assert!(
            errs.iter()
                .any(|d| d.code == Some("E-BOUND-NOT-SATISFIED") && d.message.contains("`Dog`")),
            "{route}: expected E-BOUND-NOT-SATISFIED naming `Dog`, got {errs:?}"
        );
    }
    let ok = errors_of(&format!(
        "{src} function main(): void {{ Slot<Cat> a = new Full(new Cat()); Slot<Cat> b = new Slot.Full(new Cat()); }}"
    ));
    assert!(
        ok.is_empty(),
        "conforming enum constructions must be clean, got {ok:?}"
    );
}

#[test]
fn a_bounded_free_function_called_through_ufcs_checks_its_bound() {
    let src = "interface Named { function name(): string; } \
         class Cat implements Named { public function name(): string { return \"tom\"; } } \
         class Dog { public function bark(): string { return \"woof\"; } } \
         function greet<T: Named>(T x): string { return \"hi \" + x.name(); }";
    let errs = errors_of(&format!(
        "{src} function main(): void {{ string s = new Dog().greet(); }}"
    ));
    assert!(
        errs.iter()
            .any(|d| d.code == Some("E-BOUND-NOT-SATISFIED") && d.message.contains("`Dog`")),
        "expected E-BOUND-NOT-SATISFIED naming `Dog`, got {errs:?}"
    );
    let ok = errors_of(&format!(
        "{src} function main(): void {{ string s = new Cat().greet(); }}"
    ));
    assert!(
        ok.is_empty(),
        "a conforming UFCS call must be clean, got {ok:?}"
    );
}

#[test]
fn a_static_of_a_bounded_generic_class_checks_the_class_bound() {
    let errs = errors_of(&format!(
        "{BOX} class Wrap<T: Named> {{ public static function show(T x): string {{ return x.name(); }} }} \
         function main(): void {{ string s = Wrap.show(new Dog()); }}"
    ));
    assert!(
        errs.iter()
            .any(|d| d.code == Some("E-BOUND-NOT-SATISFIED") && d.message.contains("`Dog`")),
        "expected E-BOUND-NOT-SATISFIED naming `Dog`, got {errs:?}"
    );
    let ok = errors_of(&format!(
        "{BOX} class Wrap<T: Named> {{ public static function show(T x): string {{ return x.name(); }} }} \
         function main(): void {{ string s = Wrap.show(new Cat()); }}"
    ));
    assert!(
        ok.is_empty(),
        "a conforming static call must be clean, got {ok:?}"
    );
}

/// A class that `use`s the trait but narrows one of its public methods (`private function speak()`)
/// does not satisfy the trait bound: the bounded body calls `x.speak()` as the trait's public method,
/// so admitting it would call a private method from outside its class (TRAIT-BOUND-PRIVATE-OVERRIDE),
/// as an interface implemented privately is refused (DEC-251(c)).
#[test]
fn a_trait_bound_refuses_a_class_that_narrows_a_trait_method() {
    let src = "trait Speaks { public function speak(): string { return \"hi\"; } } \
         class Cat { use Speaks; private function speak(): string { return \"mine\"; } } \
         open class Pet { use Speaks; private function speak(): string { return \"pet\"; } } \
         class Kitten extends Pet { } \
         function talk<T: Speaks>(T x): string { return x.speak(); }";
    for arg in ["Cat", "Kitten"] {
        let errs = errors_of(&format!(
            "{src} function main(): void {{ string s = talk(new {arg}()); }}"
        ));
        assert!(
            errs.iter()
                .any(|d| d.code == Some("E-BOUND-NOT-SATISFIED") && d.message.contains(arg)),
            "`{arg}` hides `speak`, so the bound is not met, got {errs:?}"
        );
    }
}

/// DEC-211 admits a trait as a bound (`<T: Speaks>`), and a trait is not a type, so the bound holds when
/// the type argument's class (or an ancestor) `use`s the trait, or is a type parameter bounded by that
/// trait. Before, every route refused a conforming class (TRAIT-BOUND-REFUSES-USER).
#[test]
fn a_trait_bound_accepts_a_class_using_the_trait_on_every_route() {
    let src = "trait Speaks { public function speak(): string { return \"hi\"; } } \
         class Cat { use Speaks; } \
         open class Pet { use Speaks; } \
         class Kitten extends Pet { } \
         class Dog { public function bark(): string { return \"woof\"; } } \
         function talk<T: Speaks>(T x): string { return x.speak(); } \
         function relay<U: Speaks>(U u): string { return talk(u); } \
         class Box<T: Speaks> { constructor(public T v) {} public function say(): string { return this.v.speak(); } } \
         class G { public function hear<T: Speaks>(T x): string { return x.speak(); } }";
    for arg in ["Cat", "Kitten"] {
        let ok = errors_of(&format!(
            "{src} function main(): void {{ string a = talk(new {arg}()); string b = new Box(new {arg}()).say(); \
             string c = new G().hear(new {arg}()); string d = relay(new {arg}()); }}"
        ));
        assert!(
            ok.is_empty(),
            "`{arg}` uses `Speaks`, so every route is clean, got {ok:?}"
        );
    }
    for body in [
        "string a = talk(new Dog());",
        "string b = new Box(new Dog()).say();",
        "string c = new G().hear(new Dog());",
    ] {
        let errs = errors_of(&format!("{src} function main(): void {{ {body} }}"));
        assert!(
            errs.iter()
                .any(|d| d.code == Some("E-BOUND-NOT-SATISFIED") && d.message.contains("`Dog`")),
            "`{body}`: expected E-BOUND-NOT-SATISFIED naming `Dog`, got {errs:?}"
        );
    }
}
