//! Checker tests — an override may not widen `throws` (OVERRIDE-WIDENS-THROWS, ruled DEC-701 (a)).
//! A call through the base type is checked against the base's `throws`, so a wider override let a
//! checked exception end the program uncaught on every leg.

use super::support::*;

const ERRS: &str =
    "open class BadError implements Error { function message(): string { return \"bad\"; } } \
    class SubError extends BadError { } \
    class OtherError implements Error { function message(): string { return \"other\"; } } ";

fn widens(src: &str) -> bool {
    errors_of(&format!("{ERRS}{src}"))
        .iter()
        .any(|d| d.code == Some("E-OVERRIDE-SIG") && d.message.contains("declares `throws"))
}

#[test]
fn an_override_that_adds_a_throws_is_refused() {
    assert!(widens(
        "open class Base { open function get(): int { return 1; } } \
         class Child extends Base { function get(): int throws BadError { throw new BadError(); } }"
    ));
}

#[test]
fn an_override_that_throws_another_exception_is_refused() {
    assert!(widens(
        "open class Base { open function get(): int throws BadError { return 1; } } \
         class Child extends Base { function get(): int throws OtherError { throw new OtherError(); } }"
    ));
}

#[test]
fn an_override_may_keep_narrow_or_drop_the_throws() {
    for child in [
        "function get(): int throws BadError { return 2; }",
        "function get(): int throws SubError { return 2; }",
        "function get(): int { return 2; }",
    ] {
        let src = format!(
            "{ERRS}open class Base {{ open function get(): int throws BadError {{ return 1; }} }} \
             class Child extends Base {{ {child} }}"
        );
        let errs = errors_of(&src);
        assert!(errs.is_empty(), "{child}: {errs:?}");
    }
}

#[test]
fn a_grandchild_is_held_to_the_nearest_declaration() {
    assert!(widens(
        "open class A { open function get(): int { return 1; } } \
         open class B extends A { } \
         class C extends B { function get(): int throws BadError { throw new BadError(); } }"
    ));
}

#[test]
fn an_overload_set_override_is_held_member_by_member() {
    assert!(widens(
        "open class Base { open function m(int x): int { return 1; } \
                           open function m(string s): int throws BadError { return 2; } } \
         class Child extends Base { function m(int x): int throws BadError { throw new BadError(); } \
                                    function m(string s): int throws BadError { return 3; } }"
    ));
    let src = format!(
        "{ERRS}open class Base {{ open function m(int x): int {{ return 1; }} \
                                   open function m(string s): int throws BadError {{ return 2; }} }} \
         class Child extends Base {{ function m(int x): int {{ return 2; }} \
                                    function m(string s): int throws BadError {{ return 3; }} }}"
    );
    let errs = errors_of(&src);
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn a_trait_requirement_is_held_too() {
    assert!(widens(
        "trait T { abstract function get(): int; function twice(): int { return this.get() * 2; } } \
         class C { use T; function get(): int throws BadError { throw new BadError(); } }"
    ));
}
