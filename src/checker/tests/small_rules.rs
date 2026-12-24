//! Declarations that used to pass unnoticed, or were reported in the wrong place.

use super::support::errors_of;
use crate::diagnostic::Diagnostic;

fn codes(src: &str) -> Vec<Option<&'static str>> {
    errors_of(src).into_iter().map(|d| d.code).collect()
}

#[test]
fn a_bound_names_a_type_that_has_values_below_it() {
    let f = |types: &str, params: &str| {
        codes(&format!(
            "{types} function f<{params}>(T x) -> string {{ return \"a\"; }} function main() -> void {{}}"
        ))
    };
    let unknown = [Some("E-UNKNOWN-TYPE")];
    assert_eq!(f("", "T: Zork"), unknown);
    assert_eq!(f("", "T: int"), unknown);
    assert_eq!(f("", "U, T: U"), unknown);
    assert_eq!(
        f("class A { constructor() {} } type B = A;", "T: B"),
        unknown
    );
    assert_eq!(f("class A { constructor() {} }", "T: A"), []);
    assert_eq!(f("enum E { X }", "T: E"), []);
    assert_eq!(f("interface I {}", "T: I"), []);
}

#[test]
fn an_override_adds_no_bound_whatever_its_number_of_parameters() {
    let b = |method: &str| {
        codes(&format!(
            "interface Named {{ function name() -> string; }} \
             open class A {{ constructor() {{}} open function f<T>(T x) -> string {{ return \"a\"; }} }} \
             class B extends A {{ constructor() {{}} {method} }} function main() -> void {{}}"
        ))
    };
    let refused = [Some("E-OVERRIDE-SIG")];
    assert_eq!(
        b("function f<T: Named, U>(T x) -> string { return x.name(); }"),
        refused
    );
    assert_eq!(
        b("function f<T: Named>(T x) -> string { return x.name(); }"),
        refused
    );
    assert_eq!(b("function f<T>(T x) -> string { return \"b\"; }"), []);
}

#[test]
fn an_alias_takes_its_name() {
    for types in [
        "type A = int; class A { constructor() {} }",
        "class A { constructor() {} } type A = int;",
        "type A = int; type A = string;",
        "enum A { X } type A = int;",
    ] {
        let src = format!("{types} function main() -> void {{}}");
        assert_eq!(codes(&src), [Some("E-DUP-TYPE")], "{types}");
    }
}

/// The place of a repeated property is the second one's, not the class's.
#[test]
fn a_repeated_property_is_reported_where_it_stands() {
    let src = "package Main;\nclass C {\n  constructor() {}\n  int n { get => 1; }\n  int n { get => 2; }\n}\nfunction main() -> void {}";
    let errs: Vec<Diagnostic> = errors_of(src);
    assert!(!errs.is_empty());
    assert!(errs.iter().all(|d| d.line == 5), "{errs:?}");
}

#[test]
fn a_test_takes_no_attribute() {
    let toks = crate::tokenizer::lex("package Main;\n#[Foo]\ntest \"x\" { }").expect("lexes");
    let e = crate::parser::Parser::new(toks)
        .parse_program()
        .expect_err("refused");
    assert_eq!((e.code, e.line), (Some("E-ATTR-TARGET"), 2));
}

/// The rest of the loop's body needs what the pattern binds: its `else` must not fall through to it.
#[test]
fn the_else_of_a_pattern_may_not_fall_through() {
    let f = |other: &str| {
        errors_of(&format!(
            "function f(List<List<int>> all) -> int {{ for (List<int> xs in all) {{ var [a] = xs else {{ {other} }} return a; }} return 0; }} \
             function main() -> void {{}}"
        ))
        .len()
    };
    for leaves in [
        "break;",
        "continue;",
        "return 1;",
        "if (true) { break; } else { continue; }",
        "while (false) { } continue;",
        "try { continue; } finally { }",
    ] {
        assert_eq!(f(leaves), 0, "{leaves}");
    }
    for stays in [
        "",
        "while (false) { break; }",
        "for (int i in 0..2) { continue; }",
        "if (true) { break; }",
    ] {
        assert_eq!(f(stays), 1, "{stays}");
    }
}

#[test]
fn an_unknown_member_of_an_imported_module_is_named() {
    let errs = errors_of(
        "import Core.String; function main() -> void { string s = String.slice(\"abc\", 0, 1); }",
    );
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].message, "`Core.String` has no function `slice`");
}
