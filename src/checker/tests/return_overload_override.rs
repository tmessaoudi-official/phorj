//! Checker tests — a return-overload set and a plain method of the same name never stand in for
//! each other across an override (RETURN-OVERLOAD-OVERRIDE-BYPASSED, DEC-676). A return-overload set
//! is dispatched by the return the call site selects, under a mangled name per member; a plain
//! method by its name alone. So a call through the ancestor reached the ancestor's body on every leg
//! (a class parent), or faulted on the VM and was fatal in PHP (an interface).

use super::support::*;

fn refused(src: &str, want: &str) {
    let e = errors_of(src);
    assert!(
        e.iter()
            .any(|d| d.code == Some("E-OVERRIDE-SIG") && d.message.contains(want)),
        "expected E-OVERRIDE-SIG containing {want:?}, got {e:?}"
    );
}

fn clean(src: &str) {
    let e = errors_of(src);
    assert!(e.is_empty(), "expected clean, got {e:?}");
}

const KID_RO: &str = "function read(): int { return 2; } function read(): string { return \"s\"; }";

#[test]
fn a_return_overload_set_cannot_override_a_plain_method() {
    refused(
        &format!(
            "open class Base {{ open function read(): int {{ return 1; }} }} \
             class Kid extends Base {{ {KID_RO} }}"
        ),
        "return-overloaded here",
    );
    // Through a grandparent, and from an abstract declaration.
    refused(
        &format!(
            "open class Base {{ open function read(): int {{ return 1; }} }} \
             open class Mid extends Base {{}} class Kid extends Mid {{ {KID_RO} }}"
        ),
        "return-overloaded here",
    );
    refused(
        &format!(
            "abstract class Base {{ abstract function read(): int; }} \
             class Kid extends Base {{ {KID_RO} }}"
        ),
        "return-overloaded here",
    );
}

#[test]
fn a_plain_method_cannot_override_a_return_overload_set() {
    refused(
        "open class Base { open function read(): int { return 1; } \
         open function read(): string { return \"b\"; } } \
         class Kid extends Base { function read(): int { return 2; } }",
        "not return-overloaded here",
    );
}

#[test]
fn a_return_overload_set_cannot_implement_an_interface_method() {
    refused(
        &format!("interface R {{ function read(): int; }} class C implements R {{ {KID_RO} }}"),
        "interface `R`",
    );
    // Through an extended interface.
    refused(
        &format!(
            "interface R {{ function read(): int; }} interface S extends R {{}} \
             class C implements S {{ {KID_RO} }}"
        ),
        "interface `S`",
    );
    // A set a trait supplies.
    refused(
        &format!(
            "trait T {{ {KID_RO} }} interface R {{ function read(): int; }} \
             class C implements R {{ use T; }}"
        ),
        "interface `R`",
    );
}

#[test]
fn a_trait_requirement_is_answered_by_a_plain_method_only() {
    refused(
        &format!(
            "trait T {{ abstract function read(): int; function twice(): int {{ return 2 * this.read(); }} }} \
             class C {{ use T; {KID_RO} }}"
        ),
        "return-overloaded here",
    );
}

#[test]
fn matching_shapes_stay_allowed() {
    // The whole set overrides the whole set.
    clean(
        "open class Base { open function read(): int { return 1; } \
         open function read(): string { return \"b\"; } } \
         class Kid extends Base { function read(): int { return 2; } \
         function read(): string { return \"k\"; } }",
    );
    // A return-overload set with no ancestor of that name; a parameter-overload set over a plain one.
    clean(&format!("class Kid {{ {KID_RO} }}"));
    clean(
        "open class Base { open function f(int a): int { return a; } } \
         class Kid extends Base { function f(int a): int { return a; } \
         function f(string s): int { return 0; } }",
    );
}
