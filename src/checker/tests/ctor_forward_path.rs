//! Checker tests — a forwarding constructor must reach `parent.constructor(…)` on every path that
//! returns (CONDITIONAL-FORWARD-LEAVES-ANCESTOR-UNSET, ruled DEC-697 (a)).

use super::support::*;

const BASE: &str = "open class Base { public int x = 5; } \
    class OopsError implements Error { function message(): string { return \"oops\"; } } ";

fn refused(ctor: &str) -> bool {
    errors_of(&format!("{BASE}class D extends Base {{ {ctor} }}"))
        .iter()
        .any(|d| d.code == Some("E-PARENT-CTOR-PATH"))
}

fn clean(ctor: &str) {
    let errs = errors_of(&format!("{BASE}class D extends Base {{ {ctor} }}"));
    assert!(errs.is_empty(), "{ctor}: {errs:?}");
}

#[test]
fn a_forward_in_one_arm_only_is_refused() {
    assert!(refused(
        "constructor(bool b) { if (b) { parent.constructor(); } }"
    ));
    assert!(refused(
        "constructor(bool b) { if (b) { parent.constructor(); } else { int y = 1; } }"
    ));
}

#[test]
fn a_forward_only_in_a_loop_is_refused() {
    assert!(refused(
        "constructor(int n) { mutable int i = 0; while (i < n) { parent.constructor(); i = i + 1; } }"
    ));
}

#[test]
fn a_return_before_the_forward_is_refused() {
    assert!(refused(
        "constructor(bool b) { if (b) { return; } parent.constructor(); }"
    ));
}

#[test]
fn every_path_forwarding_is_accepted() {
    clean("constructor() { parent.constructor(); }");
    clean(
        "constructor(bool b) { if (b) { parent.constructor(); } else { parent.constructor(); } }",
    );
    clean("constructor(bool b) { int y = 1; parent.constructor(); if (b) { return; } }");
    // A path that throws constructs nothing, so it needs no forward.
    clean(
        "constructor(bool b) throws OopsError { if (b) { parent.constructor(); } else { throw new OopsError(); } }",
    );
    // A forward reached before a loop still counts after it.
    clean("constructor(int n) { parent.constructor(); mutable int i = 0; while (i < n) { i = i + 1; } }");
}

#[test]
fn a_constructor_that_never_forwards_is_not_this_rule() {
    clean("constructor(int y) { }");
}

/// Shapes the differential pinned before the rule: DEC-613's shape 2 (two forwards in one arm), a
/// forward in an `if` with no `else`, and a forward in a `try` whose `catch` does not forward (the
/// catch path is a path; whether a forward that threw counts as forwarded is PENDING DEC-772).
#[test]
fn the_formerly_pinned_conditional_shapes_are_refused() {
    let errs = errors_of(
        "open class A { mutable int a = 5; constructor(int x) { this.a = x; } } \
         open class B { mutable int bb = 0; constructor(int y) { this.bb = y; } } \
         class C extends A, B { constructor(bool f) { if (f) { parent(A).constructor(1); parent(B).constructor(2); } } }",
    );
    assert!(
        errs.iter().any(|d| d.code == Some("E-PARENT-CTOR-PATH")),
        "{errs:?}"
    );
    assert!(refused(
        "constructor(bool c) { if (c) { parent.constructor(); } int z = 1; }"
    ));
    let errs = errors_of(
        "class BoomError implements Error { constructor(public string message) {} } \
         open class A { constructor(int x) throws BoomError { if (x == 0) { throw new BoomError(\"zero\"); } } } \
         class D extends A { constructor(int x) { try { parent.constructor(x); } catch (BoomError e) { int q = 1; } } }",
    );
    assert!(
        errs.iter().any(|d| d.code == Some("E-PARENT-CTOR-PATH")),
        "{errs:?}"
    );
}
