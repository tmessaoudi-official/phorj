//! Checker tests — an override must accept every call its overridden method accepts
//! (OVERRIDE-ARITY-UNCHECKED). A call is type-checked against the static receiver's signature and
//! dispatched at run time to the subclass's method, so an override with another parameter count, or
//! an overload set that drops one of the parent's overloads, checked clean and then split the legs:
//! the VM ran the callee on a frame that read the caller's operand stack (silent wrong output), the
//! tree-walker faulted on the argument count, and PHP refused the class declaration.

use super::support::*;

fn sig_err(errs: &[crate::diagnostic::Diagnostic], want: &str) -> bool {
    errs.iter()
        .any(|d| d.code == Some("E-OVERRIDE-SIG") && d.message.contains(want))
}

fn clean(src: &str) {
    let e = errors_of(src);
    assert!(e.is_empty(), "expected clean, got {e:?}");
}

#[test]
fn an_override_with_more_or_fewer_parameters_is_refused() {
    let more = errors_of(
        "open class Base { open function m(int a) -> int { return a; } } \
         class Sub extends Base { function m(int a, int b) -> int { return a + b; } }",
    );
    assert!(sig_err(&more, "takes 2 parameter(s)"), "got {more:?}");
    let fewer = errors_of(
        "open class Base { open function m(int a, int b) -> int { return a + b; } } \
         class Sub extends Base { function m(int a) -> int { return a; } }",
    );
    assert!(sig_err(&fewer, "takes 1 parameter(s)"), "got {fewer:?}");
    // A default on the extra parameter does not help: defaults are filled from the STATIC
    // receiver's signature, so a call through `Base` never passes `b`.
    let defaulted = errors_of(
        "open class Base { open function m(int a) -> int { return a; } } \
         class Sub extends Base { function m(int a, int b = 5) -> int { return a + b; } }",
    );
    assert!(
        sig_err(&defaulted, "takes 2 parameter(s)"),
        "got {defaulted:?}"
    );
}

#[test]
fn an_abstract_or_grandparent_method_keeps_its_arity() {
    let abs = errors_of(
        "abstract class Base { abstract function m(int a) -> int; } \
         class Sub extends Base { function m(int a, int b) -> int { return a + b; } }",
    );
    assert!(sig_err(&abs, "takes 2 parameter(s)"), "got {abs:?}");
    let grand = errors_of(
        "open class G { open function m(int a) -> int { return a; } } open class Base extends G {} \
         class Sub extends Base { function m(int a, int b) -> int { return a + b; } }",
    );
    assert!(sig_err(&grand, "takes 2 parameter(s)"), "got {grand:?}");
}

#[test]
fn a_generic_override_keeps_its_arity_and_stays_generic() {
    let arity = errors_of(
        "open class Base { open function m<T>(T a) -> int { return 1; } } \
         class Sub extends Base { function m<T>(T a, T b) -> int { return 2; } }",
    );
    assert!(sig_err(&arity, "no overload of `m`"), "got {arity:?}");
    // `m<T>(T)` accepts a string through `Base`; `m(int)` would then add `1` to it.
    let narrowed = errors_of(
        "open class Base { open function m<T>(T a) -> int { return 1; } } \
         class Sub extends Base { function m(int a) -> int { return a + 1; } }",
    );
    assert!(sig_err(&narrowed, "no overload of `m`"), "got {narrowed:?}");
    // A generic override may not change the return type: `b.m(1) + 1` would add to a string.
    let ret = errors_of(
        "open class Base { open function m<T>(T a) -> int { return 1; } } \
         class Sub extends Base { function m<T>(T a) -> string { return \"s\"; } }",
    );
    assert!(sig_err(&ret, "returns `string`"), "got {ret:?}");
}

#[test]
fn an_overload_set_must_answer_every_overridden_overload() {
    let base = "open class Base { open function m(int a) -> int { return a; } \
                open function m(int a, int b) -> int { return a + b; } } ";
    for (child, missing) in [
        (
            "function m(int a) -> int { return 100 + a; }",
            "m(int, int)",
        ),
        (
            "function m(int a, int b) -> int { return 200 + a + b; }",
            "m(int)",
        ),
        (
            "function m(int a, int b, int c) -> int { return 9; }",
            "m(int)",
        ),
    ] {
        let e = errors_of(&format!("{base} class Sub extends Base {{ {child} }}"));
        assert!(sig_err(&e, missing), "{child}: got {e:?}");
    }
    // Overloaded by type at one arity: dropping the `string` overload leaves `b.m("x")` reaching
    // the `int` body.
    let by_type = errors_of(
        "open class Base { open function m(int a) -> int { return a; } \
         open function m(string a) -> int { return 7; } } \
         class Sub extends Base { function m(int a) -> int { return 100 + a; } }",
    );
    assert!(sig_err(&by_type, "m(string)"), "got {by_type:?}");
}

#[test]
fn every_parent_branch_and_a_trait_supplied_method_are_checked() {
    // Multiple parents: the second branch's `m(int, int)` is reachable through a `B` receiver.
    let mi = errors_of(
        "open class A { open function m(int a) -> int { return a; } } \
         open class B { open function m(int a, int b) -> int { return a + b; } } \
         class Sub extends A, B { function m(int a) -> int { return 100 + a; } }",
    );
    assert!(sig_err(&mi, "`B`'s"), "got {mi:?}");
    // A parent whose `m` comes from a trait.
    let via_trait = errors_of(
        "trait T { function m(int a) -> int { return a; } } open class Mid { use T; } \
         class Sub extends Mid { function m(int a, int b) -> int { return a + b; } }",
    );
    assert!(
        sig_err(&via_trait, "takes 2 parameter(s)"),
        "got {via_trait:?}"
    );
}

#[test]
fn a_trait_abstract_requirement_keeps_its_arity() {
    // The trait's own body calls `this.m(1)`; the class answers with `m(int, int)`.
    let e = errors_of(
        "trait T { abstract function m(int a) -> int; function run() -> int { return this.m(1); } } \
         class C { use T; function m(int a, int b) -> int { return a + b; } }",
    );
    assert!(sig_err(&e, "`T`'s"), "got {e:?}");
}

#[test]
fn the_sound_overrides_still_check_clean() {
    let base2 = "open class Base { open function m(int a) -> int { return a; } \
                 open function m(int a, int b) -> int { return a + b; } } ";
    // Every overload answered.
    clean(&format!(
        "{base2} class Sub extends Base {{ function m(int a) -> int {{ return 100 + a; }} \
         function m(int a, int b) -> int {{ return 200 + a + b; }} }}"
    ));
    // A child may ADD an overload of another arity beside the override.
    clean(
        "open class Base { open function m(int a) -> int { return a; } } \
         class Sub extends Base { function m(int a) -> int { return 100 + a; } \
         function m(int a, int b) -> int { return 200 + a + b; } }",
    );
    // Contravariant widening, single and overloaded.
    let animals = "open class Animal {} class Dog extends Animal {} ";
    clean(&format!(
        "{animals} open class Base {{ open function m(Dog a) -> int {{ return 1; }} }} \
         class Sub extends Base {{ function m(Animal a) -> int {{ return 100; }} }}"
    ));
    clean(&format!(
        "{animals} open class Base {{ open function m(Dog a) -> int {{ return 1; }} \
         open function m(int a) -> int {{ return a; }} }} \
         class Sub extends Base {{ function m(Animal a) -> int {{ return 100; }} \
         function m(int a) -> int {{ return 200 + a; }} }}"
    ));
    // A child may drop, keep or change a default: every call is filled from the static receiver.
    clean(
        "open class Base { open function m(int a = 1) -> int { return a; } } \
         class Sub extends Base { function m(int a) -> int { return a + 10; } }",
    );
    // Generic overrides: same shape, and a generic child widening a concrete parent.
    clean(
        "open class Base { open function m<T>(T a) -> int { return 1; } } \
         class Sub extends Base { function m<U>(U a) -> int { return 2; } }",
    );
    clean(
        "open class Base { open function m(int a) -> int { return a; } } \
         class Sub extends Base { function m<U>(U a) -> int { return 2; } }",
    );
    clean(
        "open class Base { open function m<T>(List<T> a) -> int { return 1; } } \
         class Sub extends Base { function m<U>(List<U> a) -> int { return 3; } }",
    );
    // A generic return matched by position: the child's `U` is the parent's `T`.
    clean(
        "open class Base { open function m<T>(T a) -> T { return a; } } \
         class Sub extends Base { function m<U>(U a) -> U { return a; } }",
    );
}

#[test]
fn a_resolution_clause_cannot_hide_a_parent_signature() {
    // `use` and `exclude` pick which parent body runs under `m`, but a `B` receiver
    // still calls `m` with `B`'s two arguments and dispatches to the winner.
    let ab = "open class A { open function m(int a) -> int { return 100 + a; } } \
              open class B { open function m(int a, int b) -> int { return a + b; } } ";
    for clause in ["use A.m;", "exclude B.m;", "use A.m; rename B.m as m2;"] {
        let e = errors_of(&format!("{ab} class Sub extends A, B {{ {clause} }}"));
        assert!(sig_err(&e, "`B`'s"), "{clause}: got {e:?}");
    }
}

#[test]
fn a_class_method_replacing_a_trait_method_keeps_its_signature() {
    // The trait's own `run` calls `this.m(1)`; the class's `m` replaces the trait's.
    let e = errors_of(
        "trait T { function m(int a) -> int { return a; } function run() -> int { return this.m(1); } } \
         class C { use T; function m(int a, int b) -> int { return a + b; } }",
    );
    assert!(sig_err(&e, "`T`'s"), "got {e:?}");
}

#[test]
fn a_generic_parameter_keeps_its_shape() {
    // `m<T>(T)` accepts `5` through `Base`; `m<U>(List<U>)` would receive an `int` as a list.
    let e = errors_of(
        "open class Base { open function m<T>(T a) -> int { return 1; } } \
         class Sub extends Base { function m<U>(List<U> a) -> int { return 3; } }",
    );
    assert!(sig_err(&e, "no overload of `m`"), "got {e:?}");
}

#[test]
fn an_inherited_bad_override_is_reported_once() {
    // `C` inherits `B`'s refused `m`; the pair was reported at `B`, so `C` adds nothing. A
    // return-overloaded set (same parameters, distinct returns) answers its own copy.
    let e = errors_of(
        "open class A { open function m(int a) -> int { return a; } } \
         open class B extends A { open function m(int a, int b) -> int { return a + b; } } \
         class C extends B { }",
    );
    let n = e
        .iter()
        .filter(|d| d.code == Some("E-OVERRIDE-SIG"))
        .count();
    assert_eq!(n, 1, "got {e:?}");
    clean(
        "open class Base { open function read(string k) -> int { return 42; } \
                           open function read(string k) -> string { return \"s:{k}\"; } } \
         class App extends Base { function read(string k) -> int { return 7; } \
                                  function read(string k) -> string { return \"t:{k}\"; } }",
    );
}

#[test]
fn a_trait_method_clashing_with_a_parent_is_one_diagnostic() {
    // The class declares no `m`: the clash is `E-MI-CONFLICT`'s, not a second override error.
    let e = errors_of(
        "trait T { function m(int a, int b) -> int { return a + b; } } \
         open class Base { open function m(int a) -> int { return a; } } \
         class Sub extends Base { use T; }",
    );
    assert!(
        e.iter().any(|d| d.code == Some("E-MI-CONFLICT")),
        "got {e:?}"
    );
    assert!(
        !e.iter().any(|d| d.code == Some("E-OVERRIDE-SIG")),
        "got {e:?}"
    );
}

#[test]
fn a_resolution_clause_cannot_hide_a_trait_signature() {
    // `T2.run` calls `this.m(1, 2)` with `T2`'s signature; a clause that makes `T1`'s (or the
    // parent's) one-parameter `m` the class's `m` sends that call there.
    let traits = "trait T1 { function m(int a) -> int { return 100 + a; } } \
                  trait T2 { function m(int a, int b) -> int { return a + b; } \
                             function run() -> int { return this.m(1, 2); } } ";
    for clause in ["use T1.m;", "exclude T2.m;", "use T1.m; rename T2.m as m2;"] {
        let e = errors_of(&format!("{traits} class C {{ use T1; use T2; {clause} }}"));
        assert!(sig_err(&e, "`T2`'s"), "{clause}: got {e:?}");
    }
    let e = errors_of(
        "open class Base { open function m(int a) -> int { return 100 + a; } } \
         trait T { function m(int a, int b) -> int { return a + b; } \
                   function run() -> int { return this.m(1, 2); } } \
         class Sub extends Base { use T; use Base.m; }",
    );
    assert!(sig_err(&e, "`T`'s"), "got {e:?}");
}
