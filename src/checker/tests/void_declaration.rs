//! VOID-TYPED-DECLARATION: `void` is the uncapturable nothing (DEC-086), so no field, hook or parameter
//! can hold it. Such a declaration checked clean and ran on the VM and the tree-walker, while PHP
//! refused the class or function (`Property A::$x cannot have type void`, `void cannot be used as a
//! parameter type`). It is now `E-VOID-CAPTURE`, the code a `void x = noop();` binding already has.

use super::support::*;

fn void_declarations(src: &str) -> usize {
    errors_of(src)
        .iter()
        .filter(|d| d.code == Some("E-VOID-CAPTURE"))
        .count()
}

const V: &str = "function v(): void {} ";

#[test]
fn a_field_hook_or_parameter_typed_void_is_rejected() {
    for body in [
        "class A { static void x = v(); }",
        "class A { void x = v(); }",
        "trait T { void f = v(); } class C { use T; }",
        "class C { void h { get => v(); } }",
        "function p(void a): int { return 1; }",
        "class C { function m(void a): int { return 1; } }",
        "class C { constructor(void a) {} }",
        "class C { constructor(public void a) {} }",
        "abstract class B { abstract function m(void a): int; }",
        "interface I { function m(void a): int; }",
        "trait T { function m(void a): int { return 1; } } class C { use T; }",
        "enum E { A(void x), B }",
        // An alias is followed to what it names.
        "type V = void; function p(V a): int { return 1; }",
        "type V = void; class C { static V x = v(); }",
        "type W = void; type V = W; class C { V x = v(); }",
    ] {
        let src = format!("{V}{body}");
        assert_eq!(void_declarations(&src), 1, "{body}: {:?}", errors_of(&src));
    }
}

#[test]
fn a_void_function_type_an_empty_slot_and_the_forms_that_agree_on_every_leg_are_accepted() {
    for body in [
        // `void` inside a function type is a return type, not a held value.
        "class C { () => void f = function() => v(); }",
        "function p(() => void a): int { a(); return 1; }",
        // `empty` is the holdable nothing.
        "class A { static empty x = v(); }",
        "function p(empty a): int { return 1; }",
        // These agree on every leg today; whether to refuse them is PENDING (DEC-694).
        "function p(void... a): int { return 1; }",
        "function r(): void? { return null; }",
        "function p(): int { var f = function(void a) => 1; return 0; }",
    ] {
        let src = format!("{V}{body}");
        assert_eq!(void_declarations(&src), 0, "{body}: {:?}", errors_of(&src));
    }
}
