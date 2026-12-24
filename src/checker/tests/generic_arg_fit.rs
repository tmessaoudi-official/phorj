//! Checker tests — every argument of a generic call must fit its parameter once the type parameters
//! are fixed (UNIFY-KEEPS-NARROW-BINDING). `unify` binds a type parameter at its first occurrence
//! (DEC-053, first-binding-wins) and accepts a later occurrence that is merely related to that
//! binding, so a later argument WIDER than the binding, or one in a position where the direction
//! flips (a function parameter, a generic class argument), checked clean while the call kept the
//! narrow binding: `null` reached an `int`, a `Cat` reached a `Dog`, and every leg then faulted.

use super::support::*;

const ANIMALS: &str = "open class Animal { constructor() {} } \
     class Cat extends Animal { constructor() {} } \
     class Dog extends Animal { constructor() {} function fetch() -> string { return \"fetch\"; } } \
     class Box<T> { constructor(public mutable T value) {} } \
     function second<T>(T a, T b) -> T { return b; } ";

fn misfit(errs: &[crate::diagnostic::Diagnostic], want: &str) -> bool {
    errs.iter().any(|d| d.message.contains(want))
}

#[test]
fn a_later_argument_wider_than_the_binding_is_refused() {
    // `T` binds `int` from `5`; `int?` does not fit `int`, so `second` would hand `null` to an `int`.
    let e = errors_of(&format!(
        "{ANIMALS} function main() -> void {{ int? n = null; int x = second(5, n); }}"
    ));
    assert!(
        misfit(&e, "`second` argument 2 expects `int`, found `int?`"),
        "got {e:?}"
    );
    // The class shape: `T` binds `Dog`, an `Animal` (holding a `Cat`) would come back as a `Dog`.
    let e = errors_of(&format!(
        "{ANIMALS} function main() -> void {{ Animal c = new Cat(); Dog d = second(new Dog(), c); }}"
    ));
    assert!(
        misfit(&e, "`second` argument 2 expects `Dog`, found `Animal`"),
        "got {e:?}"
    );
}

#[test]
fn a_function_parameter_position_is_contravariant() {
    // `T` binds `Animal`; a `(Dog) -> string` cannot take every `Animal` (here a `Cat`).
    let e = errors_of(&format!(
        "{ANIMALS} function apply<T>(T x, (T) -> string f) -> string {{ return f(x); }} \
         function main() -> void {{ Animal c = new Cat(); string s = apply(c, function(Dog d): string => d.fetch()); }}"
    ));
    assert!(misfit(&e, "`apply` argument 2 expects"), "got {e:?}");
}

#[test]
fn a_generic_class_argument_position_does_not_widen() {
    // `T` binds `Animal`; a `Box<Dog>` is not a `Box<Animal>`, or `put` would store a `Cat` in it.
    let e = errors_of(&format!(
        "{ANIMALS} function put<T>(T x, Box<T> b) -> void {{ b.value = x; }} \
         function main() -> void {{ Animal c = new Cat(); Box<Dog> box = new Box(new Dog()); put(c, box); }}"
    ));
    assert!(misfit(&e, "`put` argument 2 expects"), "got {e:?}");
}

#[test]
fn a_generic_constructor_and_variant_refuse_a_wider_later_argument() {
    let e = errors_of(&format!(
        "{ANIMALS} class Pair<T> {{ constructor(public T a, public T b) {{}} }} \
         function main() -> void {{ Animal c = new Cat(); var p = new Pair(new Dog(), c); }}"
    ));
    assert!(
        misfit(&e, "`Pair` constructor expects `Dog`, found `Animal`"),
        "got {e:?}"
    );
    let e = errors_of(&format!(
        "{ANIMALS} enum Two<T> {{ Both(T a, T b) }} \
         function main() -> void {{ Animal c = new Cat(); var t = new Two.Both(new Dog(), c); }}"
    ));
    assert!(
        misfit(&e, "variant `Both` expects `Dog`, found `Animal`"),
        "got {e:?}"
    );
}

#[test]
fn a_generic_method_and_a_ufcs_call_refuse_a_wider_later_argument() {
    let e = errors_of(&format!(
        "{ANIMALS} class U {{ constructor() {{}} function second<T>(T a, T b) -> T {{ return b; }} }} \
         function main() -> void {{ Animal c = new Cat(); var u = new U(); Dog d = u.second(new Dog(), c); }}"
    ));
    assert!(
        misfit(&e, "argument 2 expects `Dog`, found `Animal`"),
        "got {e:?}"
    );
    // UFCS: the receiver binds `T`, the argument is checked against it.
    let e = errors_of(&format!(
        "{ANIMALS} function main() -> void {{ Animal c = new Cat(); Dog d = new Dog().second(c); }}"
    ));
    assert!(misfit(&e, "expects `Dog`, found `Animal`"), "got {e:?}");
}

#[test]
fn the_sound_directions_still_check_clean() {
    // A later argument NARROWER than the binding, an optional first, and an explicit type argument
    // (the workaround the refused shapes have).
    let e = errors_of(&format!(
        "{ANIMALS} function main() -> void {{ Animal c = new Cat(); Animal a = second(c, new Dog()); \
            int? n = null; int? m = second(n, 5); \
            Animal w = second<Animal>(new Dog(), c); }}"
    ));
    assert!(e.is_empty(), "expected clean, got {e:?}");
}

/// A lambda whose result leaves a type argument unbound (`new Res.Ok(v)` has no `B`) carries the
/// wildcard `unify` accepts; the final re-check must accept it too (examples/guide/result-combinators).
#[test]
fn a_lambda_with_an_unbound_type_argument_still_fits() {
    let e = errors_of(&format!(
        "{ANIMALS} enum Res<A, B> {{ Ok(A a), Bad(B b) }} \
         function bind<T>(T x, (T) -> Res<T, string> f) -> Res<T, string> {{ return f(x); }} \
         function main() -> void {{ var r = bind(1, function(int v) => new Res.Ok(v)); }}"
    ));
    assert!(e.is_empty(), "expected clean, got {e:?}");
}

/// PINNED (DEC-619, PENDING): function types are invariant today, outside generics too
/// (`(Dog) -> string f = function(Animal a) …` is refused), so the generic path now refuses the
/// contravariant argument it used to wave through along with the unsound covariant one. DEC-619's
/// option (a) would accept both forms.
#[test]
fn a_contravariant_function_argument_follows_function_invariance() {
    let e = errors_of(&format!(
        "{ANIMALS} function apply<T>(T x, (T) -> string f) -> string {{ return f(x); }} \
         function main() -> void {{ string s = apply(new Dog(), function(Animal x): string => \"a\"); }}"
    ));
    assert!(
        misfit(
            &e,
            "`apply` argument 2 expects `(Dog) -> string`, found `(Animal) -> string`"
        ),
        "got {e:?}"
    );
}

/// PINNED (DEC-053 first-binding-wins, the widening question recorded PENDING): a bare `null` first
/// binds `T` to the null type, so a later `int?` is refused, though widening would accept it.
#[test]
fn a_null_first_argument_binds_the_null_type() {
    let e = errors_of(&format!(
        "{ANIMALS} function main() -> void {{ int? n = 3; int? r = second(null, n); }}"
    ));
    assert!(
        misfit(&e, "`second` argument 2 expects `null`, found `int?`"),
        "got {e:?}"
    );
}

#[test]
fn a_throwing_lambda_does_not_fit_a_non_throwing_function_parameter() {
    // CHECKED-THROW-ESCAPES-VIA-LAMBDA (review G1, DEC-068): `h` declares no `throws`, yet a lambda
    // declaring `throws BadError` passed to `List.map`'s `(T) -> U` checked clean, and the error
    // escaped `h` uncaught on every leg. The final-binding re-check refuses it.
    let e = errors_of(
        "import Core.List; \
         class BadError implements Error { public string message = \"\"; constructor() {} } \
         function g(int x) -> int throws BadError { if (x > 1) { throw new BadError(); } return x; } \
         function h() -> List<int> { \
           return List.map([1, 2], function(int x): int throws BadError => g(x)?); } \
         function main() -> void { var ys = h(); }",
    );
    assert!(
        misfit(&e, "throws BadError"),
        "a throwing lambda must not fit `(int) -> int`: {e:?}"
    );
}
