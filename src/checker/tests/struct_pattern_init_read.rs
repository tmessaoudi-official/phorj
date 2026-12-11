//! INIT-READ-VIA-STRUCT-PATTERN (2026-12-09): a struct pattern over `this` reads the fields it names
//! with a sub-pattern that needs the value (a binding, a literal, a nested pattern), so the two
//! read-before-set checks count it like a `this.f` read: `E-FIELD-READ-BEFORE-INIT` in a constructor
//! body (DEC-524), `E-FIELD-INIT-FORWARD-REF` in an initializer. A `_` field step reads nothing on any
//! leg today; whether it, or an unused binding, should read is PENDING (DEC-660).

use super::support::*;

fn codes(src: &str) -> Vec<&'static str> {
    errors_of(src).iter().filter_map(|e| e.code).collect()
}

fn has(src: &str, code: &str) {
    assert!(
        codes(src).contains(&code),
        "want {code} in {:?}",
        errors_of(src)
    );
}

fn clean(src: &str) {
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

const MAIN: &str = " function main() -> void {}";

#[test]
fn a_ctor_match_on_this_binding_an_unset_field_is_a_read() {
    has(
        &format!(
            "class R {{ int x; int y; constructor(int v) {{ \
             this.y = match (this) {{ R {{ x: a }} => a, default => -1 }}; this.x = v; }} }}{MAIN}"
        ),
        "E-FIELD-READ-BEFORE-INIT",
    );
}

#[test]
fn a_ctor_match_on_this_comparing_an_unset_field_is_a_read() {
    has(
        &format!(
            "class R {{ int x; int y; constructor(int v) {{ \
             this.y = match (this) {{ R {{ x: 0 }} => 1, default => -1 }}; this.x = v; }} }}{MAIN}"
        ),
        "E-FIELD-READ-BEFORE-INIT",
    );
}

#[test]
fn a_ctor_destructure_of_this_naming_an_unset_field_is_a_read() {
    has(
        &format!(
            "class R {{ int x; int y; constructor(int v) {{ \
             var R {{ x }} = this; this.y = x; this.x = v; }} }}{MAIN}"
        ),
        "E-FIELD-READ-BEFORE-INIT",
    );
}

#[test]
fn a_ctor_match_on_this_after_the_field_is_set_is_clean() {
    clean(&format!(
        "class R {{ int x; int y; constructor(int v) {{ this.x = v; \
         this.y = match (this) {{ R {{ x: a }} => a, default => -1 }}; }} }}{MAIN}"
    ));
}

#[test]
fn a_ctor_match_on_this_whose_step_is_a_wildcard_is_clean() {
    clean(&format!(
        "class R {{ int x; int y; constructor(int v) {{ \
         this.y = match (this) {{ R {{ x: _ }} => 1, default => -1 }}; this.x = v; }} }}{MAIN}"
    ));
}

#[test]
fn an_initializer_matching_this_on_a_later_field_is_a_forward_ref() {
    has(
        &format!(
            "class R {{ int y = match (this) {{ R {{ x: a }} => a + 1, default => -1 }}; int x = 4; \
             constructor(int v) {{}} }}{MAIN}"
        ),
        "E-FIELD-INIT-FORWARD-REF",
    );
}

#[test]
fn an_initializer_matching_this_on_an_earlier_field_is_clean() {
    clean(&format!(
        "class R {{ int x = 4; int y = match (this) {{ R {{ x: a }} => a + 1, default => -1 }}; \
         constructor(int v) {{}} }}{MAIN}"
    ));
}

#[test]
fn an_inherited_initializer_matching_this_on_an_unset_field_is_rejected() {
    // DEC-587's c1 shape: C's initializer runs before A's (B forwards to A only after it), so `a` is
    // not set yet when C's set runs.
    has(
        &format!(
            "open class A {{ int a = 1; constructor(int z) {{}} }} \
             open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
             class C extends B {{ int c = match (this) {{ C {{ a: q }} => q + 10, default => -1 }}; }}{MAIN}"
        ),
        "E-INIT-READ-BEFORE-SET",
    );
}

#[test]
fn an_inherited_initializer_matching_this_on_an_unset_mutable_field_is_rejected() {
    // A `mutable` field is what an escape may set, so a match on `this` that binds no `this` must not
    // count as one.
    has(
        &format!(
            "open class A {{ mutable int a = 1; constructor(int z) {{}} }} \
             open class B extends A {{ int b = 2; constructor() {{ parent.constructor(5); }} }} \
             class C extends B {{ int c = match (this) {{ C {{ a: q }} => q + 10, default => -1 }}; }}{MAIN}"
        ),
        "E-INIT-READ-BEFORE-SET",
    );
}

#[test]
fn a_ctor_match_on_this_with_an_unrelated_class_pattern_is_clean() {
    // `this` is never an `Other`, so the arm never matches and `x` is never read.
    clean(&format!(
        "class Other {{ constructor(public int x) {{}} }} \
         class R {{ int x; int y; constructor(int v) {{ \
         this.y = match (this) {{ Other {{ x: a }} => a, default => -1 }}; this.x = v; }} }}{MAIN}"
    ));
}

#[test]
fn a_ctor_match_on_this_with_a_subclass_pattern_is_a_read() {
    // In `R`'s constructor `this` may be an `S` (constructing `S` runs it), so the arm can match.
    has(
        &format!(
            "open class R {{ int x; int y; constructor(int v) {{ \
             this.y = match (this) {{ S {{ x: a }} => a, default => -1 }}; this.x = v; }} }} \
             class S extends R {{ constructor() {{ parent.constructor(1); }} }}{MAIN}"
        ),
        "E-FIELD-READ-BEFORE-INIT",
    );
}

#[test]
fn an_initializer_matching_this_with_an_unrelated_class_pattern_is_clean() {
    clean(&format!(
        "class Other {{ constructor(public int x) {{}} }} \
         class R {{ int y = match (this) {{ Other {{ x: a }} => a + 1, default => -1 }}; int x = 4; \
         constructor(int v) {{}} }}{MAIN}"
    ));
}
