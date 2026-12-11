//! Checker tests — `E-OVERLOAD-ERASE` across positions: a set is refused when the transpiled PHP
//! dispatcher's test for one overload can take a call the engines give to another.

use super::support::*;

const CLASSES: &str = "open class Animal { constructor() {} } \
     class Dog extends Animal { constructor() {} } \
     interface Pet {} \
     class Cat implements Pet { constructor() {} } ";

fn erases(src: &str) -> bool {
    errors_of(&format!("{CLASSES}{src}"))
        .iter()
        .any(|e| e.code == Some("E-OVERLOAD-ERASE"))
}

#[test]
fn a_php_test_that_steals_through_another_position_is_refused() {
    // PHP's `is_string` takes `"s"` for the `decimal` overload; `instanceof Animal` takes a `Dog`, an
    // `instanceof Pet` test takes a `Cat`, and an optional or union position tests its members (a
    // `decimal?` member's `is_string` takes a string its kind refuses).
    for (a, b) in [
        ("decimal x, Animal a", "string? x, Dog d"),
        ("decimal x, Pet a", "string? x, Cat d"),
        ("decimal x, Animal? a", "string? x, Dog d"),
        ("bytes x, Animal a", "string? x, Dog d"),
        ("decimal x, int | bool n", "string? x, int s"),
        ("decimal? d", "string | int x"),
        ("decimal? d", "string? s"),
        ("int x, decimal? d", "int x, string s"),
        ("List<int> x, Animal a", "Map<int, int>? x, Dog d"),
        // The same set declared narrow-first: the rule reads both directions.
        ("string? x, Dog d", "decimal x, Animal a"),
    ] {
        let src = format!(
            "function f({a}) -> int {{ return 1; }} function f({b}) -> int {{ return 2; }}"
        );
        assert!(erases(&src), "f({a}) vs f({b}) must be E-OVERLOAD-ERASE");
    }
}

#[test]
fn a_position_php_tells_apart_keeps_the_set_legal() {
    // `is_int` refuses a string, so no call reaches the wrong body; nor can an `int` position's test
    // take a `bool`.
    for (a, b) in [
        ("decimal x, int n", "string? x, string s"),
        ("decimal x, int n", "string? x, bool s"),
        ("int x, Animal a", "string x, Dog d"),
        ("int x", "int? y"),
        ("Animal a", "Dog d"),
        // An optional position tests its members, so `is_int($x) || is_null($x)` refuses every
        // string the `string` overload takes (refused until UNION-OVERLOAD-NULL-DISPATCH closed).
        ("decimal x, int? n", "string? x, string s"),
        ("int? a", "string? b"),
        ("string? x, Animal? a", "string | int x, Animal a"),
    ] {
        let src = format!(
            "function f({a}) -> int {{ return 1; }} function f({b}) -> int {{ return 2; }}"
        );
        assert!(!erases(&src), "f({a}) vs f({b}) must NOT collide");
    }
}
