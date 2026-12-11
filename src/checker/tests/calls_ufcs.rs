//! Checker tests — UFCS calls (Slice 6): `x.f(a)` ≡ `f(x, a)`, method-first, and the import hint
//! for a Core native the receiver could reach (split from `calls.rs`, Invariant 13).

use super::support::*;

#[test]
fn ufcs_free_function_fallback() {
    // `n.triple()` with no `int` method resolves to the free function `triple(int)`.
    assert!(errors_of(
        "function triple(int x) -> int { return x * 3; } \
         function main() -> void { var n = 7; int t = n.triple(); }"
    )
    .is_empty());
}

#[test]
fn ufcs_native_fallback_requires_import() {
    // `xs.length()` ≡ `List.length(xs)` once `Core.List` is imported.
    assert!(errors_of(
        "import Core.List; function main() -> void { var xs = [1, 2, 3]; int n = xs.length(); }"
    )
    .is_empty());
    // Without the import there is no candidate, so it stays the original "no method" error, and
    // (DEC-617 (1)) its hint names the import that would supply the method.
    let errs = errors_of("function main() -> void { var xs = [1, 2, 3]; int n = xs.length(); }");
    let e = errs
        .iter()
        .find(|e| e.message.contains("no method `length`"))
        .unwrap_or_else(|| panic!("{errs:?}"));
    assert_eq!(
        e.hint.as_deref(),
        Some("`length` comes from `Core.List`: add `import Core.List;`"),
        "{errs:?}"
    );
    // A name no Core native provides for the receiver keeps the bare error: no invented import.
    let errs = errors_of("function main() -> void { var xs = [1, 2, 3]; int n = xs.nosuch(); }");
    let e = errs
        .iter()
        .find(|e| e.message.contains("no method `nosuch`"))
        .unwrap_or_else(|| panic!("{errs:?}"));
    assert_eq!(e.hint, None, "{errs:?}");
    // `Reflection.typeName` is never UFCS-eligible (erased by static type), so the hint must not
    // name an import that would still leave `x.typeName()` unresolved.
    let errs = errors_of("function main() -> void { var x = 5; string t = x.typeName(); }");
    let e = errs
        .iter()
        .find(|e| e.message.contains("no method `typeName`"))
        .unwrap_or_else(|| panic!("{errs:?}"));
    assert_eq!(e.hint, None, "{errs:?}");
    // A class receiver missing the method takes the same hint (the named-dispatch site).
    let errs = errors_of(
        "class Box { constructor(public int v) {} } \
         function main() -> void { var b = new Box(1); var c = b.className(); }",
    );
    let e = errs
        .iter()
        .find(|e| e.message.contains("no method `className`"))
        .unwrap_or_else(|| panic!("{errs:?}"));
    assert_eq!(
        e.hint.as_deref(),
        Some("`className` comes from `Core.Reflection`: add `import Core.Reflection;`"),
        "{errs:?}"
    );
}

#[test]
fn ufcs_method_first_beats_free_function() {
    // A real method wins over a same-named free function. The method returns `int`, the free
    // function `string`; assigning the call to an `int` succeeds ONLY if the method was chosen.
    assert!(errors_of(
        "class Box { constructor(public int v) {} function tag() -> int { return 1; } } \
         function tag(Box b) -> string { return \"x\"; } \
         function main() -> void { var b = new Box(5); int t = b.tag(); }"
    )
    .is_empty());
}

#[test]
fn ufcs_chaining_native_pipeline() {
    // `xs.filter(p).map(g)` chains: each step is a native UFCS over the previous result.
    assert!(errors_of(
        "import Core.List; \
         function main() -> void { \
            var xs = [1, 2, 3, 4]; \
            var ys = xs.filter(function(int x) => x > 1).map(function(int x) => x * x); \
            int n = ys.length(); }"
    )
    .is_empty());
}

#[test]
fn ufcs_unresolved_still_errors() {
    // No method, no free function, no imported native named `frobnicate` → original error stands.
    let errs = errors_of("function main() -> void { var n = 7; n.frobnicate(); }");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("no method `frobnicate`")),
        "{errs:?}"
    );
}

#[test]
fn ufcs_string_native() {
    // `s.upperCase()` ≡ `String.upperCase(s)`; `s.repeat(n)` ≡ `String.repeat(s, n)`.
    assert!(errors_of(
        "import Core.String; \
         function main() -> void { var s = \"hi\"; string u = s.upperCase(); string r = s.repeat(2); }"
    )
    .is_empty());
}

#[test]
fn ufcs_arg_type_still_checked() {
    // A resolved UFCS still type-checks the remaining arguments: `repeat` wants an `int` count.
    let errs = errors_of(
        "import Core.String; \
         function main() -> void { var s = \"hi\"; string r = s.repeat(\"no\"); }",
    );
    assert!(
        errs.iter().any(|e| e.message.contains("String.repeat")),
        "{errs:?}"
    );
}

#[test]
fn ufcs_safe_nav_on_optional() {
    // `x?.f()` UFCS: a null-safe member call on an optional receiver resolves the native and
    // yields an optional result (lowered to a `match` over the optional, F-002).
    assert!(errors_of(
        "import Core.String; \
         function main() -> void { string? s = \"hi\"; string u = s?.upperCase() ?? \"x\"; }"
    )
    .is_empty());
}

#[test]
fn ufcs_safe_nav_result_is_optional() {
    // The `?.` UFCS result is optional, so binding it to a non-optional type without `??` is an error.
    let errs = errors_of(
        "import Core.String; \
         function main() -> void { string? s = \"hi\"; string u = s?.upperCase(); }",
    );
    assert!(
        !errs.is_empty(),
        "expected an optional-to-non-optional error"
    );
}
