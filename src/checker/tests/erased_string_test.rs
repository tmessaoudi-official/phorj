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
