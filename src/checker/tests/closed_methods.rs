//! A method that is not `open` keeps its place: what a class writes and what a trait gives it alike.

use super::support::errors_of;

#[test]
fn the_hint_for_a_closed_static_method_does_not_say_open() {
    let errs = errors_of(
        "open class P { static function s(): int { return 1; } } \
         class C extends P { static function s(): int { return 2; } }",
    );
    let hints: Vec<_> = errs.iter().filter_map(|e| e.hint.as_deref()).collect();
    assert!(
        hints.iter().any(|h| h.contains("cannot be `open`")),
        "{errs:?}"
    );
}

/// DEC-857: a trait's method takes the place of a parent's only where a method of the class could.
#[test]
fn a_trait_method_needs_an_open_parent_method() {
    let check = |parent: &str, clause: &str| {
        let src = format!(
            "{parent}
trait T {{ function id() -> string {{ return \"T\"; }} function other() -> string {{ return \"T\"; }} }}
class B extends A {{ use T; {clause} constructor() {{}} }}
function main() -> void {{}}"
        );
        let codes: Vec<_> = errors_of(&src).into_iter().map(|d| d.code).collect();
        codes
    };
    let closed = "open class A { constructor() {} function id() -> string { return \"A\"; } }";
    let open = "open class A { constructor() {} open function id() -> string { return \"A\"; } }";
    let above = "open class G { constructor() {} function id() -> string { return \"G\"; } } open class A extends G { constructor() {} }";
    let private =
        "open class A { constructor() {} private function id() -> string { return \"A\"; } }";
    let refused = [Some("E-OVERRIDE-FINAL")];
    assert_eq!(check(closed, "use T.id;"), refused);
    assert_eq!(check(closed, "exclude A.id;"), refused);
    assert_eq!(
        check(closed, "exclude T.id; exclude A.id; rename T.other as id;"),
        refused
    );
    assert_eq!(check(above, "use T.id;"), refused);
    assert_eq!(check(closed, "use A.id;"), []);
    assert_eq!(check(open, "use T.id;"), []);
    assert_eq!(check(private, ""), []);
}

/// `open` is asked of every parent that has the method, whatever order the class names them in: a call
/// through any of them runs what the class has.
#[test]
fn every_parent_with_the_method_has_to_be_open() {
    let types = "open class P { constructor() {} open function m() -> int { return 1; } } \
         open class Q { constructor() {} function m() -> int { return 2; } } \
         trait T { function m() -> int { return 3; } } function main() -> void {} ";
    for parents in ["P, Q", "Q, P"] {
        for body in ["function m() -> int { return 3; }", "use T; use T.m;"] {
            let src = format!("{types} class C extends {parents} {{ constructor() {{}} {body} }}");
            let codes: Vec<_> = errors_of(&src).into_iter().map(|d| d.code).collect();
            assert_eq!(codes, [Some("E-OVERRIDE-FINAL")], "{parents}: {body}");
        }
    }
}
