//! Checker tests: STRUCT-PATTERN-REFUTABLE-FIELD-DISCHARGES. A struct pattern discharges its class's
//! coverage only when every field sub-pattern is irrefutable (a binding or `_`), like a variant arm
//! (KNOWN_ISSUES, "A refutable nested pattern never discharges"). `Circle { r: 0 }` alone used to
//! count `Circle` covered, so the match checked clean and every leg faulted `non-exhaustive match`
//! at run time on a `Circle` whose `r` is not 0.

use super::support::*;

const SHAPES: &str = "class Circle { constructor(public int r) {} } \
                      class Square { constructor(public int side) {} }";

fn missing_circle(arms: &str) -> Vec<String> {
    let src = format!(
        "{SHAPES} function f(Circle | Square sh) -> string {{ return match sh {{ {arms} }}; }}"
    );
    errors_of(&src)
        .into_iter()
        .map(|d| d.message)
        .filter(|m| m.contains("non-exhaustive"))
        .collect()
}

#[test]
fn a_refutable_field_does_not_cover_its_class() {
    for arms in [
        // a literal field
        "Circle { r: 0 } => \"dot\", Square q => \"square\",",
        // the other member refined and then covered: `Circle` is still missing
        "Circle { r: 0 } => \"dot\", Square { side: 1 } => \"one\", Square q => \"s\",",
    ] {
        let errs = missing_circle(arms);
        assert!(
            errs.iter().any(|m| m.contains("missing Circle")),
            "{arms}: must report `Circle` missing, got {errs:?}"
        );
    }
}

#[test]
fn an_irrefutable_struct_pattern_still_covers_its_class() {
    for arms in [
        "Circle { r } => \"c\", Square { side } => \"s\",",
        "Circle { r: radius } => \"c\", Square { side: _ } => \"s\",",
        // a refined arm before a covering one
        "Circle { r: 0 } => \"dot\", Circle c => \"c\", Square q => \"s\",",
        "Circle { r: 0 } => \"dot\", Circle { r } => \"c\", Square q => \"s\",",
    ] {
        let errs = missing_circle(arms);
        assert!(errs.is_empty(), "{arms}: must check clean, got {errs:?}");
    }
}

#[test]
fn a_guarded_struct_pattern_names_the_guard() {
    let errs = missing_circle("Circle { r } when r > 0 => \"c\", Square q => \"s\",");
    assert!(
        errs.iter()
            .any(|m| m.contains("covered only by guarded arms")),
        "got {errs:?}"
    );
}

#[test]
fn one_refined_field_among_bindings_does_not_cover_its_class() {
    // Every field must be irrefutable, not just one: `Pt { x: 0, y }` can fail on a `Pt`.
    let src = "class Pt { constructor(public int x, public int y) {} } \
               class Square { constructor(public int side) {} } \
               function f(Pt | Square v) -> string { return match v { \
               Pt { x: 0, y } => \"axis\", Square q => \"s\", }; }";
    let errs: Vec<String> = errors_of(src).into_iter().map(|d| d.message).collect();
    assert!(
        errs.iter().any(|m| m.contains("missing Pt")),
        "must report `Pt` missing, got {errs:?}"
    );
}
