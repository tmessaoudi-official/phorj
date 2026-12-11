//! Checker tests: GENERIC-NARROW-ERASED-ARGS-UNCHECKED. A type test carries no type arguments at
//! run time, so narrowing to a generic class (`Box b =>`, `x as Box`, `x instanceof Box`) takes
//! them from the value's static type. Before, they were erased to the poison type, which every
//! check accepts: `b.v + 1` on a `Box<string>` checked clean, the VM refused the program, the
//! tree-walker faulted and PHP printed `8`. Arguments no static type names stay erased (DEC-667).

use super::support::*;

const DECLS: &str = "class Box<T> { constructor(public T v) {} } \
                     class Other { constructor(public int n) {} } \
                     interface Shape {} \
                     open class Bag<T> implements Shape { constructor(public T v) {} }";

fn errs(body: &str) -> Vec<String> {
    errors_of(&format!("{DECLS} {body}"))
        .into_iter()
        .map(|d| d.message)
        .collect()
}

/// The three narrowing forms, each reading `v` as an `int` operand.
fn forms(scrut: &str) -> [String; 3] {
    [
        format!("function f({scrut} x) -> int {{ return match (x) {{ Box b => b.v + 1, default => 0, }}; }}"),
        format!("function f({scrut} x) -> int {{ if (x instanceof Box) {{ int r = x.v * 2; return r; }} return 0; }}"),
        format!("function f({scrut} x) -> int {{ var b = x as Box; int r = b!.v + 1; return r; }}"),
    ]
}

#[test]
fn a_narrowed_generic_member_keeps_the_arguments_its_static_type_names() {
    // `instanceof` and `as` refuse an optional operand, so `Box<…>?` is tested through `match`.
    let opt = |t: &str| {
        format!("function f(Box<{t}>? x) -> int {{ return match (x) {{ Box b => b.v + 1, default => 0, }}; }}")
    };
    for scrut in ["Box<string> | Other", "Box<string> | int"] {
        for body in forms(scrut).into_iter().chain([opt("string")]) {
            let e = errs(&body);
            assert!(
                e.iter().any(|m| m.contains("string")),
                "`v` is a string here, so `{body}` must be refused, got {e:?}"
            );
        }
    }
    for scrut in ["Box<int> | Other", "Box<int> | int"] {
        for body in forms(scrut).into_iter().chain([opt("int")]) {
            let e = errs(&body);
            assert!(e.is_empty(), "`{body}` must check clean, got {e:?}");
        }
    }
}

#[test]
fn a_member_that_can_hold_another_instance_keeps_the_arguments_erased() {
    // Each scrutinee can hold a `Box` whose `T` is not `string`: through a second `Box` member, or
    // through a subclass of `Box` that implements the other member. Reading `v` as an `int`
    // must not be refused on the strength of the `Box<string>` member alone.
    let open = "open class Box<T> { constructor(public T v) {} } interface Tag {} \
                class Both extends Box implements Tag {}";
    for (decls, scrut) in [
        (DECLS, "Box<string> | Box<int>"),
        (open, "Box<string> | Tag"),
    ] {
        // `v` is read both as an `int` and as a `string`: only erased arguments accept both, so the
        // test fails whichever single argument list the narrowing wrongly kept.
        let src = format!(
            "{decls} function f({scrut} x) -> int {{ if (x instanceof Box) {{ int r = x.v * 2; string s = x.v; return r; }} return 0; }}"
        );
        let e: Vec<String> = errors_of(&src).into_iter().map(|d| d.message).collect();
        assert!(
            e.is_empty(),
            "`{scrut}` must not narrow to `Box<string>`, got {e:?}"
        );
    }
}

#[test]
fn an_intersection_naming_the_class_fixes_its_arguments() {
    let body = |t: &str| {
        format!(
            "interface Tag {{}} function f(Bag<{t}> & Tag x) -> int {{ if (x instanceof Bag) {{ int r = x.v * 2; return r; }} return 0; }}"
        )
    };
    let e = errs(&body("string"));
    assert!(e.iter().any(|m| m.contains("string")), "got {e:?}");
    let e = errs(&body("int"));
    assert!(e.is_empty(), "got {e:?}");
    // An intersection that does not name `Bag` leaves its arguments erased.
    let e = errs(
        "interface Tag {} function f(Shape & Tag x) -> int { if (x instanceof Bag) { int r = x.v * 2; return r; } return 0; }",
    );
    assert!(e.is_empty(), "got {e:?}");
}
