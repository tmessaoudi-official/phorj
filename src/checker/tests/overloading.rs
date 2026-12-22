//! Checker tests — overloading (M-Decomp W2b, by language feature).

use super::support::*;

#[test]
fn overloaded_functions_by_arity_are_legal() {
    // M-RT overloading: same name, distinct parameter signatures, same return type — a valid
    // overload set (was rejected pre-overloading).
    let errs = errors_of("function f() -> void {} function f(int n) -> void {}");
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn overloaded_functions_by_type_are_legal() {
    let errs = errors_of(
        "function show(int x) -> int { return x; } \
             function show(string s) -> int { return 1; }",
    );
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn overload_set_must_share_return_type() {
    let errs = errors_of(
        "function f(int x) -> int { return x; } \
             function f(string s) -> string { return s; }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERLOAD-RETURN")),
        "{errs:?}"
    );
}

#[test]
fn overload_set_rejects_identical_signatures() {
    let errs = errors_of("function f(int x) -> void {} function f(int y) -> void {}");
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERLOAD-DUPLICATE")),
        "{errs:?}"
    );
}

#[test]
fn overloaded_call_with_no_matching_argument_type_errors() {
    let errs = errors_of(
        "function show(int x) -> int { return x; } \
             function show(string s) -> int { return 1; } \
             function main() -> void { var r = show(true); }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERLOAD-NO-MATCH")),
        "{errs:?}"
    );
}

#[test]
fn overload_set_rejects_php_erasure_collisions() {
    // `string`/`bytes` both erase to PHP `string` → indistinguishable in transpiled PHP.
    let e1 = errors_of(
        "function f(string s) -> int { return 1; } function f(bytes b) -> int { return 2; }",
    );
    assert!(
        e1.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
        "string vs bytes must be E-OVERLOAD-ERASE: {e1:?}"
    );
    // `List`/`Map` both erase to PHP `array`; a `Set` is an object there.
    let e2 = errors_of("function g(List<int> xs) -> int { return 1; } function g(Map<int, int> ys) -> int { return 2; }");
    assert!(
        e2.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
        "List vs Map must be E-OVERLOAD-ERASE: {e2:?}"
    );
    let set = errors_of("function g(List<int> xs) -> int { return 1; } function g(Set<int> ys) -> int { return 2; }");
    assert!(set.is_empty(), "List vs Set: {set:?}");
    // `int` vs `string` ARE distinguishable in PHP (is_int / is_string) — no error.
    let e3 = errors_of(
        "function h(int x) -> int { return 1; } function h(string s) -> int { return 2; }",
    );
    assert!(
        !e3.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
        "int vs string must NOT collide: {e3:?}"
    );
    // `decimal`, `Html` and `Attr` are PHP strings too (DECIMAL-OVERLOAD-NEVER-SELECTED): beside
    // `string` or `bytes` the PHP dispatch would take whichever branch it tests first. An optional or
    // union parameter is tested on its members, so one holding a different PHP string collides the
    // same way (OPTIONAL-OVERLOAD-PHP-ORDER, UNION-OVERLOAD-NULL-DISPATCH).
    for (a, b) in [
        ("decimal", "string"),
        ("decimal", "bytes"),
        ("Html", "string"),
        ("Attr", "Html"),
        ("decimal?", "string?"),
        ("decimal", "string?"),
        ("bytes", "string?"),
        ("decimal", "string | int"),
        ("Html", "string?"),
        ("List<int>", "Map<int, int>?"),
    ] {
        let errs = errors_of(&format!(
            "import Core.Html; function k({a} x) -> int {{ return 1; }} function k({b} y) -> int {{ return 2; }}"
        ));
        assert!(
            errs.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
            "{a} vs {b} must be E-OVERLOAD-ERASE: {errs:?}"
        );
    }
    // A method set collides the same way.
    let em = errors_of(
        "class C { function m(decimal d) -> int { return 1; } function m(string? s) -> int { return 2; } }",
    );
    assert!(
        em.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
        "method decimal vs string? must be E-OVERLOAD-ERASE: {em:?}"
    );
    // A generic class's type parameter can hold any type, so `m(T)` beside `m(decimal)` collides;
    // beside `m(int)` it does not (`is_int` is exactly the int kind).
    let eg = errors_of(
        "class Box<T> { function m(T x) -> int { return 1; } function m(decimal d) -> int { return 2; } }",
    );
    assert!(
        eg.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
        "generic T vs decimal must be E-OVERLOAD-ERASE: {eg:?}"
    );
    let gs = errors_of(
        "class Box<T> { function m(T x) -> int { return 1; } function m(string s) -> int { return 2; } }",
    );
    assert!(
        gs.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
        "generic T vs string must be E-OVERLOAD-ERASE (a decimal T passes is_string): {gs:?}"
    );
    let gi = errors_of(
        "class Box<T> { function m(T x) -> int { return 1; } function m(int i) -> int { return 2; } }",
    );
    assert!(
        !gi.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
        "generic T vs int must NOT collide: {gi:?}"
    );
    // An optional of the SAME type, or one whose types PHP tells apart, does not collide.
    for (a, b) in [
        ("int", "int?"),
        ("decimal", "int?"),
        ("string", "string?"),
        ("int?", "string?"),
    ] {
        let errs = errors_of(&format!(
            "function q({a} x) -> int {{ return 1; }} function q({b} y) -> int {{ return 2; }}"
        ));
        assert!(
            !errs.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
            "{a} vs {b} must NOT collide: {errs:?}"
        );
    }
    // `decimal` vs `int` / `float` are told apart (is_string / is_int / is_float).
    let e4 = errors_of(
        "function n(decimal d) -> int { return 1; } function n(int i) -> int { return 2; } \
         function n(float f) -> int { return 3; }",
    );
    assert!(
        !e4.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
        "decimal vs int vs float must NOT collide: {e4:?}"
    );
}

// ── Return-type overloading (M-RT Slice C1) ──

#[test]
fn return_overload_set_is_legal_and_resolves_via_selector() {
    // Identical params, differing returns — a return-overload set — resolved by `<Type>` selectors.
    let errs = errors_of(
        "function read(string s) -> int { return 1; } \
         function read(string s) -> bool { return true; } \
         function main() -> void { int a = <int>read(\"x\"); bool b = <bool>read(\"y\"); \
             discard a; discard b; }",
    );
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn bare_return_overloaded_call_without_context_errors() {
    let errs = errors_of(
        "function read(string s) -> int { return 1; } \
         function read(string s) -> bool { return true; } \
         function main() -> void { discard read(\"x\"); }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERLOAD-NO-CONTEXT")),
        "{errs:?}"
    );
}

#[test]
fn selector_naming_no_overloads_return_type_errors() {
    let errs = errors_of(
        "function read(string s) -> int { return 1; } \
         function read(string s) -> bool { return true; } \
         function main() -> void { discard <string>read(\"x\"); }",
    );
    assert!(
        errs.iter()
            .any(|e| e.code == Some("E-OVERLOAD-SELECT-UNKNOWN")),
        "{errs:?}"
    );
}

#[test]
fn selector_matching_two_subtypes_is_ambiguous() {
    // Both overloads return a subtype of `Animal`, so `<Animal>` is ambiguous (no exact match, two
    // assignable) — the fix is an exact selector (`<Dog>`/`<Cat>`).
    let errs = errors_of(
        "interface Animal {} \
         class Dog implements Animal { constructor() {} } \
         class Cat implements Animal { constructor() {} } \
         function make(int n) -> Dog { return new Dog(); } \
         function make(int n) -> Cat { return new Cat(); } \
         function main() -> void { discard <Animal>make(1); }",
    );
    assert!(
        errs.iter()
            .any(|e| e.code == Some("E-OVERLOAD-AMBIGUOUS-RETURN")),
        "{errs:?}"
    );
}

#[test]
fn mixing_parameter_and_return_overloading_errors() {
    // `f(string)` has two return overloads AND `f(int)` is a parameter overload — mixed, rejected.
    let errs = errors_of(
        "function f(string s) -> int { return 1; } \
         function f(string s) -> bool { return true; } \
         function f(int n) -> int { return n; } \
         function main() -> void {}",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERLOAD-RETURN")),
        "{errs:?}"
    );
}

#[test]
fn selector_on_non_return_overloaded_function_errors() {
    let errs = errors_of(
        "function g(int n) -> int { return n; } \
         function main() -> void { discard <int>g(1); }",
    );
    assert!(
        errs.iter()
            .any(|e| e.code == Some("E-OVERLOAD-SELECT-UNKNOWN")),
        "{errs:?}"
    );
}

#[test]
fn c2_typed_binding_resolves_without_a_selector() {
    // A typed binding supplies the resolving context (C2) — no `<Type>` selector needed.
    let errs = errors_of(
        "function read(string s) -> int { return 1; } \
         function read(string s) -> bool { return true; } \
         function main() -> void { int a = read(\"x\"); bool b = read(\"y\"); \
             discard a; discard b; }",
    );
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn c2_return_position_resolves_without_a_selector() {
    let errs = errors_of(
        "function read(string s) -> int { return 1; } \
         function read(string s) -> bool { return true; } \
         function port() -> int { return read(\"p\"); } \
         function main() -> void { discard <int>read(\"q\"); }",
    );
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn c2_var_inference_has_no_context() {
    // `var x = …` is inferred (no declared type) → no resolving context → still an error.
    let errs = errors_of(
        "function read(string s) -> int { return 1; } \
         function read(string s) -> bool { return true; } \
         function main() -> void { var x = read(\"x\"); discard x; }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERLOAD-NO-CONTEXT")),
        "{errs:?}"
    );
}

#[test]
fn c2_sink_type_matching_no_overload_is_ambiguous() {
    // The declared type is assignable from no overload's return → ambiguous (fix: a selector, or a
    // matching type).
    let errs = errors_of(
        "function read(string s) -> int { return 1; } \
         function read(string s) -> bool { return true; } \
         function main() -> void { float f = read(\"x\"); discard f; }",
    );
    assert!(
        errs.iter()
            .any(|e| e.code == Some("E-OVERLOAD-AMBIGUOUS-RETURN")),
        "{errs:?}"
    );
}

#[test]
fn identical_param_and_return_is_still_a_duplicate() {
    let errs = errors_of(
        "function f(int x) -> int { return x; } \
         function f(int y) -> int { return y; }",
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-OVERLOAD-DUPLICATE")),
        "{errs:?}"
    );
}

/// HTML-OVERLOAD-NEVER-SELECTED: `Html` and `Attr` dispatch as strings on every leg, which is sound
/// only because a raw string can never reach one. These are the guards: every sibling that could hold
/// a raw string at the same position is `E-OVERLOAD-ERASE`, and a raw `string` (or a `string | int`)
/// argument selects no `Html` overload at check.
#[test]
fn a_raw_string_never_reaches_an_html_or_attr_overload() {
    for (a, b) in [
        ("Html", "string"),
        ("Html", "string?"),
        ("Html", "string | int"),
        ("Html", "int | string | null"),
        ("Html", "Html?"),
        ("Html", "Attr"),
        ("Html", "decimal"),
        ("Html", "bytes"),
        ("Attr", "string?"),
        ("Attr", "string | bool"),
        ("Html?", "string"),
        ("Html?", "decimal"),
        ("Html?", "bytes"),
        ("Html | int", "decimal"),
        ("Html | int", "string?"),
        ("Html", "(int, string) | string"),
    ] {
        let errs = errors_of(&format!(
            "import Core.Html; function k({a} x) -> int {{ return 1; }} function k({b} y) -> int {{ return 2; }}"
        ));
        assert!(
            errs.iter().any(|e| e.code == Some("E-OVERLOAD-ERASE")),
            "{a} beside {b} must be E-OVERLOAD-ERASE (a raw string would reach the `{a}` overload): {errs:?}"
        );
    }
    for src in [
        "import Core.Html; class G<T> { function m(Html h) -> int { return 1; } function m(T t) -> int { return 2; } }",
        "import Core.Html; function g(Html h) -> int { return 1; } function g<T>(T t) -> int { return 2; }",
    ] {
        // A generic free function cannot be overloaded at all (`E-OVERLOAD-GENERIC`): refused too.
        let errs = errors_of(src);
        assert!(
            errs.iter()
                .any(|e| matches!(e.code, Some("E-OVERLOAD-ERASE" | "E-OVERLOAD-GENERIC"))),
            "a type parameter beside Html must be refused: {src}: {errs:?}"
        );
    }
    for arg in ["\"<b>x</b>\"", "s", "u"] {
        let errs = errors_of(&format!(
            "import Core.Html; function page(Html h) -> int {{ return 1; }} function page(int n) -> int {{ return 2; }} \
             function main() {{ string s = \"x\"; string | int u = 3; int r = page({arg}); }}"
        ));
        assert!(
            errs.iter().any(|e| e.code == Some("E-OVERLOAD-NO-MATCH")),
            "page({arg}) must select no overload: {errs:?}"
        );
    }
}
