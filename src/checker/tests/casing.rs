//! Checker tests — casing (M-Decomp W2b, by language feature).

use super::support::*;

#[test]
fn package_is_mandatory_and_core_is_reserved() {
    // M5 S1: every file is packaged, never inferred. No declaration → E-NO-PACKAGE.
    let e = errors_of_raw("function main() -> void {}");
    assert!(
        e.iter().any(|d| d.code == Some("E-NO-PACKAGE")),
        "got {e:?}"
    );
    // The `Core` root is reserved for the standard library → E-RESERVED-PACKAGE.
    let e2 = errors_of_raw("package Core; function main() -> void {}");
    assert!(
        e2.iter().any(|d| d.code == Some("E-RESERVED-PACKAGE")),
        "got {e2:?}"
    );
    let e3 = errors_of_raw("package Core.Evil; function main() -> void {}");
    assert!(
        e3.iter().any(|d| d.code == Some("E-RESERVED-PACKAGE")),
        "got {e3:?}"
    );
    // A well-formed user package (and the reserved `Main`) type-check cleanly.
    assert!(check(&prog_raw("package App.Util; function main() -> void {}")).is_ok());
    assert!(check(&prog_raw("package Main; function main() -> void {}")).is_ok());
}

#[test]
fn var_rejected_as_symbol_name_allowed_as_value() {
    // `var` is a PHP reserved word in symbol positions: a Phorj decl named `var` would transpile to
    // invalid PHP (`function var(){}`, `class var{}`). Reject it with E-RESERVED-NAME.
    for src in [
        "package Main; function var() -> int { return 1; }",
        "package Main; class var {}",
        "package Main; enum var { A() }",
        "package Main; interface var {}",
    ] {
        let e = errors_of_raw(src);
        assert!(
            e.iter().any(|d| d.code == Some("E-RESERVED-NAME")),
            "{src} → got {e:?}"
        );
    }
    // But `var` is fine as a parameter / field / local / method name (legal PHP `$var` / `->var()`).
    assert!(check(&prog_raw(
        "package Main; import Core.Output; \
         function inc(int var) -> int { return var + 1; } \
         function main() -> void { Output.printLine(\"{inc(41)}\"); }"
    ))
    .is_ok());
    let methods =
        errors_of_raw("package Main; class C { open function var() -> int { return 7; } }");
    assert!(
        !methods.iter().any(|d| d.code == Some("E-RESERVED-NAME")),
        "a method named `var` is legal PHP (->var()); got {methods:?}"
    );
}

#[test]
fn php_reserved_words_rejected_as_symbol_names_kind_aware() {
    // F-m: the general PHP-reserved-word guard. A Phorj identifier that is a *PHP* reserved word
    // (but not a Phorj keyword) transpiles to invalid PHP when it names a symbol — reject it cleanly.
    // Kind-aware (verified vs PHP 8.5): some words are illegal only as a *class* name, not a function.
    for src in [
        "package Main; function array() -> int { return 1; }", // illegal PHP function name
        "package Main; function list() -> int { return 1; }",
        "package Main; function print() -> int { return 1; }",
        "package Main; class object {}", // type words: illegal as a class name
        "package Main; class int {}",
        "package Main; enum string { A() }",
        "package Main; interface callable {}",
    ] {
        let e = errors_of_raw(src);
        assert!(
            e.iter().any(|d| d.code == Some("E-RESERVED-NAME")),
            "{src} → got {e:?}"
        );
    }
    // Case-insensitive (PHP class/function names are): `Object` is as illegal as `object`.
    assert!(errors_of_raw("package Main; class Object {}")
        .iter()
        .any(|d| d.code == Some("E-RESERVED-NAME")));

    // NOT over-rejected: a type word (`int`/`float`/…) is a legal PHP *function* name, so a function
    // named `int` is fine; only the class position is illegal.
    assert!(
        !errors_of_raw("package Main; function int() -> int { return 1; }")
            .iter()
            .any(|d| d.code == Some("E-RESERVED-NAME")),
        "`int` is a legal PHP function name — must not be rejected"
    );
    // And an ordinary symbol name is never flagged.
    assert!(check(&prog_raw(
        "package Main; class Widget {} function helper() -> int { return 1; }"
    ))
    .is_ok());
}

#[test]
fn package_and_import_segments_must_be_pascalcase() {
    // Reshape slice 2b: a lowercase package segment is rejected (E-PKG-CASE).
    let e = errors_of_raw("package app.util; function main() -> void {}");
    assert!(e.iter().any(|d| d.code == Some("E-PKG-CASE")), "got {e:?}");
    // Each non-PascalCase segment is flagged; a single-segment lowercase package too.
    let e2 = errors_of_raw("package acme; function main() -> void {}");
    assert!(
        e2.iter().any(|d| d.code == Some("E-PKG-CASE")),
        "got {e2:?}"
    );
    // A lowercase import path segment is rejected.
    let e3 = errors_of_raw(
        "package Main; import acme.util; function main() -> void { int x = util.f(); }",
    );
    assert!(
        e3.iter().any(|d| d.code == Some("E-PKG-CASE")),
        "got {e3:?}"
    );
    // A lowercase import alias is rejected (it occupies a leaf position).
    let e4 = errors_of_raw(
        "package Main; import Acme.Util as util; function main() -> void { int x = util.f(); }",
    );
    assert!(
        e4.iter().any(|d| d.code == Some("E-PKG-CASE")),
        "got {e4:?}"
    );
    // PascalCase package + import + alias type-check cleanly (no E-PKG-CASE noise).
    let ok = errors_of_raw("package App.Util; function main() -> void {}");
    assert!(
        !ok.iter().any(|d| d.code == Some("E-PKG-CASE")),
        "got {ok:?}"
    );
}

#[test]
fn snake_case_function_is_rejected() {
    // A function name with `_` is not camelCase → E-NAME-CASE, with a converted-form hint.
    let errs = errors_of("function c_to_f(int c) -> int { return c; } function main() -> void {}");
    let d = errs
        .iter()
        .find(|d| d.code == Some("E-NAME-CASE"))
        .unwrap_or_else(|| panic!("expected E-NAME-CASE, got {errs:?}"));
    assert!(
        d.hint.as_deref().unwrap_or("").contains("cToF"),
        "hint: {:?}",
        d.hint
    );
}

#[test]
fn snake_case_var_binding_is_rejected() {
    // A `var`/typed local binding with `_` is a value identifier → E-NAME-CASE.
    let errs = errors_of("function main() -> void { int my_count = 0; }");
    assert!(
        errs.iter().any(|d| d.code == Some("E-NAME-CASE")),
        "got {errs:?}"
    );
}

#[test]
fn non_pascal_type_enum_variant_is_rejected() {
    // class name, enum name, and a variant name that are not PascalCase → E-TYPE-CASE.
    let cls = errors_of("class box {} function main() -> void {}");
    assert!(
        cls.iter().any(|d| d.code == Some("E-TYPE-CASE")),
        "class: {cls:?}"
    );
    let en = errors_of("enum color { red() } function main() -> void {}");
    // both the enum name `color` and the variant `red` violate PascalCase.
    assert!(
        en.iter().filter(|d| d.code == Some("E-TYPE-CASE")).count() >= 2,
        "enum: {en:?}"
    );
    let alias = errors_of("type myInt = int; function main() -> void {}");
    assert!(
        alias.iter().any(|d| d.code == Some("E-TYPE-CASE")),
        "alias: {alias:?}"
    );
}

#[test]
fn conformant_casing_is_clean() {
    // camelCase fns/params/vars + PascalCase types/enums/variants type-check with no casing error.
    let src = "enum Shape { Circle(float r) } \
                   class Box { constructor(private int width) {} function widthOf() -> int { return width; } } \
                   function areaOf(Shape s) -> int { int localCount = 0; return localCount; } \
                   function main() -> void {}";
    let errs = errors_of(src);
    assert!(
        !errs
            .iter()
            .any(|d| d.code == Some("E-NAME-CASE") || d.code == Some("E-TYPE-CASE")),
        "expected no casing errors, got {errs:?}"
    );
}

#[test]
fn case_converters() {
    assert!(is_camel("main") && is_camel("splitOnce") && !is_camel("split_once"));
    assert!(is_pascal("Shape") && !is_pascal("shape") && !is_pascal("Http_Request"));
    assert_eq!(to_camel("split_once"), "splitOnce");
    assert_eq!(to_camel("c_to_f"), "cToF");
    assert_eq!(to_pascal("shape"), "Shape");
    assert_eq!(to_pascal("http_request"), "HttpRequest");
}

#[test]
fn php_builtin_class_names_are_rejected_at_class_positions() {
    // DEC-202: a class-position symbol colliding with a PHP builtin (Core/SPL/date/json)
    // would be a fatal "cannot redeclare" in the transpiled leg — reject with the same
    // E-RESERVED-NAME code, loudly (never an invisible rename of a user-chosen symbol).
    for src in [
        "package Main; class DateTime {}",
        "package Main; enum Exception { Boom() }",
        "package Main; interface Throwable {}",
        "package Main; class ArrayObject {}",
        // PHP class names are case-insensitive — the collision is too.
        "package Main; class DATETIME {}",
    ] {
        let e = errors_of_raw(src);
        assert!(
            e.iter().any(|d| d.code == Some("E-RESERVED-NAME")),
            "{src} → got {e:?}"
        );
    }
    // Free FUNCTIONS live in PHP's separate function namespace — `function dateTime` is fine.
    let e = errors_of_raw("package Main; function dateTime() -> int { return 1; }");
    assert!(
        !e.iter().any(|d| d.code == Some("E-RESERVED-NAME")),
        "a free function named like a builtin CLASS is legal PHP — got {e:?}"
    );
}

#[test]
fn variadic_free_fn_ok_method_and_lambda_rejected() {
    // DEC-298: variadics are free-function-only in v1.
    // A free-function variadic type-checks with no variadic error.
    let ok = errors_of_raw(
        "package Main; function sum(int ...nums) -> int { return 0; } function main() -> void {}",
    );
    assert!(
        !ok.iter()
            .any(|d| d.code.is_some_and(|c| c.starts_with("E-VARIADIC"))),
        "free-fn variadic must be clean — got {ok:?}"
    );
    // Method + lambda variadics are rejected (E-VARIADIC-UNSUPPORTED).
    for src in [
        "package Main; class C { function f(int ...nums) -> int { return 0; } } function main() -> void {}",
        "package Main; function main() -> void { var g = function(int ...xs) -> int { return 0; }; }",
    ] {
        let e = errors_of_raw(src);
        assert!(
            e.iter().any(|d| d.code == Some("E-VARIADIC-UNSUPPORTED")),
            "{src} → got {e:?}"
        );
    }
    // A variadic that is not the last parameter is rejected.
    let notlast = errors_of_raw(
        "package Main; function f(int ...xs, int y) -> int { return 0; } function main() -> void {}",
    );
    assert!(
        notlast
            .iter()
            .any(|d| d.code == Some("E-VARIADIC-NOT-LAST")),
        "not-last variadic → got {notlast:?}"
    );
    // v1 only handles the non-generic single-signature call path, so a GENERIC or OVERLOADED variadic
    // is rejected at the decl (accepted surface == working surface — no call-site arity surprise).
    for src in [
        "package Main; function mk<T>(T ...xs) -> int { return 0; } function main() -> void {}",
        "package Main; function g(int ...xs) -> int { return 0; } function g(string s) -> int { return 1; } function main() -> void {}",
    ] {
        let e = errors_of_raw(src);
        assert!(
            e.iter().any(|d| d.code == Some("E-VARIADIC-UNSUPPORTED")),
            "generic/overloaded variadic must be rejected — {src} → got {e:?}"
        );
    }
}

#[test]
fn php8_reserved_keyword_names_are_rejected() {
    // `enum` is a keyword to PHP only where a declaration can start with it.
    assert_eq!(errors_of_raw("package Main; class Enum {}"), []);
    // Found building DEC-295 (RegexMatch): `match`/`fn` are PHP-8 reserved keywords
    // (case-insensitive) — illegal as a class OR function name. phorj previously ACCEPTED
    // `class Match` and would emit `class Match {}`, a PHP parse error. Reject with E-RESERVED-NAME.
    for src in [
        "package Main; class Match {}",
        "package Main; interface Fn {}",
        // case-insensitive, like PHP's own keyword matching
        "package Main; class MATCH {}",
        // keywords are illegal as free FUNCTION names too (unlike builtin CLASS names above)
        "package Main; function fn() -> int { return 1; }",
    ] {
        let e = errors_of_raw(src);
        assert!(
            e.iter().any(|d| d.code == Some("E-RESERVED-NAME")),
            "{src} → got {e:?}"
        );
    }
}

/// TRANSPILE-PHP-KEYWORD-CLASS-NAME: every PHP keyword that is a parse error as a class name
/// (probed on PHP 8.6 and 8.5 with `php -l`) is refused, not only the ones phorj met first.
#[test]
fn every_php_keyword_is_refused_as_a_type_name() {
    for w in [
        "Abstract",
        "Break",
        "Catch",
        "Class",
        "Const",
        "Continue",
        "Do",
        "Else",
        "Extends",
        "Final",
        "Finally",
        "For",
        "Function",
        "If",
        "Implements",
        "Instanceof",
        "Interface",
        "New",
        "Private",
        "Protected",
        "Public",
        "Return",
        "Static",
        "Throw",
        "Trait",
        "Try",
        "While",
        "True",
        "False",
        "Null",
    ] {
        let src = format!("package Main; class {w} {{}}");
        let e = errors_of_raw(&src);
        assert!(
            e.iter().any(|d| d.code == Some("E-RESERVED-NAME")),
            "{src} → got {e:?}"
        );
    }
    let e = errors_of_raw("package Main; function final(): int { return 1; }");
    assert!(
        e.iter().any(|d| d.code == Some("E-RESERVED-NAME")),
        "final → got {e:?}"
    );
}
