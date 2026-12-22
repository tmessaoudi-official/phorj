//! Checker tests — collections (M-Decomp W2b, by language feature).

use super::support::*;

#[test]
fn map_literal_and_indexing_typecheck() {
    // A well-typed map literal + index of the right key type checks clean.
    let ok = errors_of(
        "function main() -> void { Map<string, int> m = [\"a\" => 1]; int x = m[\"a\"]; }",
    );
    assert!(ok.is_empty(), "expected clean, got {ok:?}");
    // Indexing with the wrong key type is an error.
    let bad =
        errors_of("function main() -> void { Map<string, int> m = [\"a\" => 1]; int x = m[0]; }");
    assert!(
        bad.iter().any(|d| d.message.contains("map index must be")),
        "got {bad:?}"
    );
}

#[test]
fn map_key_must_be_hashable() {
    // A `float` key is not hashable → E-MAP-KEY.
    let e = errors_of("function main() -> void { Map<float, int> m = [1.0 => 1]; }");
    assert!(e.iter().any(|d| d.code == Some("E-MAP-KEY")), "got {e:?}");
}

/// GROUPBY-FLOAT-KEY-PHP's class: the hashable-key rule held only for a map literal, so a written
/// `new Map<float, int>()` and a `List.groupBy` whose selector returns a float, a decimal or an
/// optional checked clean, then faulted on the native legs while PHP turned the key into an int or a
/// string and ran on.
#[test]
fn map_key_must_be_hashable_where_no_literal_is_written() {
    for src in [
        "function main() -> void { var m = new Map<float, int>(); }",
        "function main() -> void { var m = new Map<int?, int>(); }",
        "function f(Map<decimal, int> m) -> void {} function main() -> void {}",
        "import Core.List; function main() -> void { var g = List.groupBy([1.5], function(float x): float => x); }",
        "import Core.List; function main() -> void { var g = List.groupBy([1], function(int x): int? { return null; }); }",
    ] {
        let e = errors_of(src);
        assert!(e.iter().any(|d| d.code == Some("E-MAP-KEY")), "{src} → got {e:?}");
    }
    let ok = errors_of(
        "import Core.List; function main() -> void { var g = List.groupBy([1], function(int x): bool => x > 0); }",
    );
    assert!(
        !ok.iter().any(|d| d.code == Some("E-MAP-KEY")),
        "got {ok:?}"
    );
}

#[test]
fn list_literal_unifies_elements() {
    let src = format!(
        "{SHAPE} function main() -> void {{ List<Shape> xs = [new Circle(1.0), new Rect(2.0, 3.0)]; }}"
    );
    assert!(errors_of(&src).is_empty());
}

#[test]
fn list_literal_mixed_elements_error() {
    // Un-annotated (`var`): the element-unification path reports "list elements must share one type".
    let errs = errors_of("function main() -> void { var xs = [1, true]; }");
    assert!(
        errs.iter().any(|e| e.message.contains("list elements")),
        "{errs:?}"
    );
    // Annotated (`List<int>`): the expected-type path reports the offending element's mismatch.
    let errs2 = errors_of("function main() -> void { List<int> xs = [1, true]; }");
    assert!(!errs2.is_empty(), "annotated mixed list must still error");
}

#[test]
fn fixed_length_list_typing() {
    // a literal of matching length, indexing (operand), and assignability to List<T>.
    assert!(errors_of(
        "function f(List<int> xs) -> int { return 0; } \
         function main() -> void { [int; 3] p = [1, 2, 3]; var a = p[0] + 1; List<int> xs = p; var s = f(p); }"
    )
    .is_empty());
    // length mismatch on the literal initializer
    assert!(
        errors_of("function main() -> void { [int; 2] p = [1, 2, 3]; }")
            .iter()
            .any(|e| e.code == Some("E-FIXEDLIST-LEN"))
    );
    // static out-of-bounds on a literal index
    assert!(
        errors_of("function main() -> void { [int; 2] p = [1, 2]; var x = p[5]; }")
            .iter()
            .any(|e| e.code == Some("E-FIXEDLIST-BOUNDS"))
    );
    // an in-bounds literal index and a dynamic index are both fine (no static bound error)
    assert!(errors_of(
        "function main() -> void { [int; 2] p = [1, 2]; var a = p[1]; int i = 0; var b = p[i]; }"
    )
    .iter()
    .all(|e| e.code != Some("E-FIXEDLIST-BOUNDS")));
    // List<T> is NOT assignable to [T; N] (unknown length)
    assert!(!errors_of("function f(List<int> xs) -> void { [int; 2] p = xs; }").is_empty());
    // element-set is length-preserving → allowed on a mutable fixed list; rejected when immutable
    assert!(
        errors_of("function main() -> void { mutable [int; 2] p = [1, 2]; p[0] = 9; }").is_empty()
    );
    assert!(
        errors_of("function main() -> void { [int; 2] p = [1, 2]; p[0] = 9; }")
            .iter()
            .any(|e| e.code == Some("E-ASSIGN-IMMUTABLE"))
    );
}

#[test]
fn for_in_binds_element_type() {
    let src = format!(
            "{SHAPE} function area(Shape s) -> float {{ return 0.0; }} \
             function main() -> void {{ List<Shape> xs = [new Circle(1.0)]; for (Shape s in xs) {{ float a = area(s); }} }}"
        );
    assert!(errors_of(&src).is_empty(), "{:?}", errors_of(&src));
}

#[test]
fn for_in_requires_list() {
    let errs = errors_of("function main() -> void { for (int i in 5) { } }");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("`for`-`in` requires a List")),
        "{errs:?}"
    );
}

#[test]
fn for_in_string_binds_char_as_string() {
    // B1: a `string` iterates its characters, each a 1-char `string`.
    assert!(errors_of(
        "import Core.Output; function main() -> void { for (string c in \"hi\") { Output.printLine(c); } }"
    )
    .is_empty());
    // The element is a string, not (say) an int — a mismatched binding type is rejected.
    let errs = errors_of("function main() -> void { for (int c in \"hi\") { } }");
    assert!(
        errs.iter().any(|e| e.message.contains("declared `int`")),
        "{errs:?}"
    );
}

#[test]
fn for_in_map_two_binding_binds_key_and_value() {
    // B1: `for (K k, V v in map)` binds the key and value types from the Map.
    assert!(errors_of(
        "import Core.Output; function main() -> void { Map<string, int> m = [\"a\" => 1]; \
         for (string k, int v in m) { int x = v + 1; Output.printLine(k); } }"
    )
    .is_empty());
    // A single binding over a Map is an error (needs the two-binding form).
    let errs = errors_of(
        "function main() -> void { Map<string, int> m = [\"a\" => 1]; for (string k in m) { } }",
    );
    assert!(
        errs.iter()
            .any(|e| e.message.contains("needs two bindings")),
        "{errs:?}"
    );
    // The two-binding form requires a Map (not a List).
    let bad = errors_of("function main() -> void { for (int a, int b in [1, 2]) { } }");
    assert!(
        bad.iter().any(|e| e.message.contains("requires a Map")),
        "{bad:?}"
    );
}

#[test]
fn range_in_for_checks_clean_and_binds_int() {
    assert!(
        errors_of("function main() -> void { for (int i in 0..5) { int x = i + 1; } }").is_empty()
    );
    assert!(errors_of("function main() -> void { for (int i in 0..=5) { } }").is_empty());
    // a range bound to a local is `List<int>`
    assert!(errors_of("function main() -> void { List<int> xs = 0..3; }").is_empty());
}

#[test]
fn range_non_int_bound_is_error() {
    let errs = errors_of("function main() -> void { for (int i in 0..3.0) { } }");
    assert!(
        errs.iter()
            .any(|e| e.message.contains("range bounds must be `int`")
                && e.code == Some("E-RANGE-TYPE")),
        "{errs:?}"
    );
}

#[test]
fn list_indexing_yields_element() {
    assert!(
        errors_of("function main() -> void { List<int> xs = [1, 2]; int y = xs[0]; }").is_empty()
    );
}

#[test]
fn empty_list_literal_rejected_at_declaration() {
    // DEC-214 part-2: a bare `[]` no longer takes its element type from the annotation — it is a hard
    // `E-EMPTY-LITERAL`. The empty collection must be CONSTRUCTED with `new List<T>()`.
    let e = errors_of("function main() -> void { List<string> xs = []; }");
    assert!(
        e.iter().any(|d| d.code == Some("E-EMPTY-LITERAL")),
        "got {e:?}"
    );
    // The `new List<T>()` form is clean; a non-empty literal `[1, 2, 3]` is unchanged.
    assert!(errors_of(
        "function main() -> void { List<int> xs = new List<int>(); int n = xs[0]; }"
    )
    .is_empty());
    assert!(
        errors_of("function main() -> void { List<int> xs = [1, 2, 3]; int n = xs[0]; }")
            .is_empty()
    );
}

#[test]
fn empty_list_literal_rejected_at_return() {
    // DEC-214 part-2: `return []` against a `-> List<T>` return type is `E-EMPTY-LITERAL`.
    let e = errors_of("function f() -> List<int> { return []; }");
    assert!(
        e.iter().any(|d| d.code == Some("E-EMPTY-LITERAL")),
        "got {e:?}"
    );
    // `return new List<int>()` is clean.
    assert!(errors_of("function f() -> List<int> { return new List<int>(); }").is_empty());
}

#[test]
fn empty_list_literal_rejected_at_call_argument() {
    // DEC-214 part-2: the former bidirectional empty-`[]`→`List<T>` call-arg position now rejects too.
    let e = errors_of("import Core.List; function main() -> void { bool b = List.isEmpty([]); }");
    assert!(
        e.iter().any(|d| d.code == Some("E-EMPTY-LITERAL")),
        "got {e:?}"
    );
    // `new List<int>()` as the argument is clean.
    assert!(errors_of(
        "import Core.List; function main() -> void { bool b = List.isEmpty(new List<int>()); }"
    )
    .is_empty());
}

#[test]
fn empty_list_literal_rejected_with_var() {
    // No expected type (`var`) → `E-EMPTY-LITERAL`, same as every other position (DEC-214 part-2).
    let e = errors_of("function main() -> void { var xs = []; }");
    assert!(
        e.iter().any(|d| d.code == Some("E-EMPTY-LITERAL")),
        "got {e:?}"
    );
}

#[test]
fn list_literal_upcasts_elements_to_annotation_supertype() {
    // A heterogeneous list of interface implementers upcasts to the annotation's element type
    // (M-DOGFOOD W3) — post-hoc element unification could not, and List is invariant.
    let src = "interface Shape { function area() -> int; } \
               class Sq implements Shape { constructor(private int s) {} function area() -> int { return this.s * this.s; } } \
               class Tri implements Shape { constructor(private int b) {} function area() -> int { return this.b; } } \
               function main() -> void { List<Shape> xs = [new Sq(2), new Tri(3)]; Shape first = xs[0]; }";
    assert!(errors_of(src).is_empty(), "{:?}", errors_of(src));
}

#[test]
fn list_literal_element_not_assignable_to_annotation_errors() {
    // With a List<int> annotation, a string element is rejected (per-element assignability).
    assert!(
        !errors_of("import Core.List; function main() -> void { List<int> xs = [1, \"a\"]; }")
            .is_empty()
    );
}

#[test]
fn nested_value_index_assign_typechecks() {
    // grid[i][j] = e on a mutable List<List<int>> (M-DOGFOOD follow-on, Spec 1 slice 1a).
    assert!(
        errors_of("import Core.List; function main() -> void { mutable List<List<int>> g = [[1, 2], [3, 4]]; g[0][1] = 9; int x = g[0][1]; }").is_empty(),
        "{:?}",
        errors_of("import Core.List; function main() -> void { mutable List<List<int>> g = [[1, 2], [3, 4]]; g[0][1] = 9; }")
    );
    // immutable root still rejected
    assert!(
        !errors_of("function main() -> void { List<List<int>> g = [[1]]; g[0][0] = 9; }")
            .is_empty()
    );
}
