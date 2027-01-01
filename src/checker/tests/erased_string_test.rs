//! `E-MATCH-ERASED-AMBIG`: a test for `string` on a value PHP may not tell from one.

use super::support::*;

/// DEC-833: a type parameter may stand for a `decimal`, which PHP holds as a string.
#[test]
fn a_string_test_on_an_erased_type_is_refused() {
    for (ty, test) in [
        ("T", "return x is string;"),
        ("T", "return x instanceof string;"),
        ("T?", "return x is string;"),
        ("T | int", "return x is string;"),
        (
            "T",
            "return match (x) { string s => true, default => false };",
        ),
        ("decimal", "return x is string;"),
        (
            "decimal?",
            "return match (x) { string s => true, null => false, default => false };",
        ),
        ("bytes?", "return x is string;"),
    ] {
        let errs = errors_of(&format!("function f<T>({ty} x): bool {{ {test} }}"));
        assert!(
            errs.iter().any(|e| e.code == Some("E-MATCH-ERASED-AMBIG")),
            "{ty}: {test}: {errs:?}"
        );
    }
    for (ty, test) in [
        ("T", "return x is int;"),
        ("T", "return x is null;"),
        (
            "T",
            "return match (x) { int i => true, float d => true, default => false };",
        ),
        ("string?", "return x is string;"),
        ("List<decimal>", "return x is string;"),
    ] {
        let errs = errors_of(&format!("function f<T>({ty} x): bool {{ {test} }}"));
        assert!(errs.is_empty(), "{ty}: {test}: {errs:?}");
    }
}

/// The same for what comes out of a value narrowed to a generic class: nothing says its type.
#[test]
fn a_string_test_on_a_value_of_unknown_type_is_refused() {
    let told = |test: &str| {
        errors_of(&format!(
            "interface Tag {{}}
             class Box<T> implements Tag {{ constructor(public T v) {{}} }}
             function f(Tag a): bool {{ if (a is Box) {{ {test} }} return false; }}"
        ))
    };
    for test in [
        "return a.v is string;",
        "return match (a.v) { string s => true, default => false };",
    ] {
        let errs = told(test);
        let unclear = |e: &crate::diagnostic::Diagnostic| e.code == Some("E-MATCH-ERASED-AMBIG");
        assert!(errs.iter().any(unclear), "{test}: {errs:?}");
    }
    let errs = told("return a.v is int;");
    assert!(errs.is_empty(), "{errs:?}");
}

/// DEC-913: a literal arm is the same question, asked by its text.
#[test]
fn a_literal_arm_on_a_union_php_cannot_split_is_refused() {
    for (ty, lit) in [
        ("string | decimal", "\"1.50\""),
        ("string | decimal", "1.50d"),
        ("string | bytes", "\"a\""),
        ("decimal | bytes | int", "1.50d"),
    ] {
        let errs = errors_of(&format!(
            "function f({ty} x): bool {{ return match (x) {{ {lit} => true, default => false }}; }}"
        ));
        assert!(
            errs.iter().any(|e| e.code == Some("E-MATCH-ERASED-AMBIG")),
            "{ty}: {lit}: {errs:?}"
        );
    }
    for (ty, lit) in [
        ("string | int", "\"1.50\""),
        ("string | decimal", "1.50"),
        ("decimal | int", "1.50d"),
        ("string", "\"a\""),
        ("bytes | int", "7"),
    ] {
        let errs = errors_of(&format!(
            "function f({ty} x): bool {{ return match (x) {{ {lit} => true, default => false }}; }}"
        ));
        let unclear = errs.iter().any(|e| e.code == Some("E-MATCH-ERASED-AMBIG"));
        assert!(!unclear, "{ty}: {lit}: {errs:?}");
    }
}
