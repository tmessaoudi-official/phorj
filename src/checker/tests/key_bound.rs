//! DEC-691: what builds a set element or a map key from a type parameter needs the bound `Key`, and only
//! `int`, `bool` and `string` meet it. Checked through the whole front end, since the bound is imported.

use crate::cli::{front_end_diagnostics, parse_program};
use crate::diagnostic::Diagnostic;

const KEY: &str = "import Core.Bound.Key;";

fn errors(imports: &str, body: &str) -> Vec<Diagnostic> {
    let src = format!("package Main; {imports} {body}");
    front_end_diagnostics(&parse_program(&src).expect("the probe parses"))
}

fn codes(imports: &str, body: &str) -> Vec<&'static str> {
    errors(imports, body)
        .iter()
        .filter_map(|d| d.code)
        .collect()
}

/// Every way to build a set element or a map key: the imports, the statement over `T a`, the code.
const BUILDS: [(&str, &str, &str); 9] = [
    ("import Core.Set;", "var r = Set.of([a]);", "E-SET-ELEMENT"),
    (
        "import Core.Set;",
        "var r = [a] |> Set.of(%);",
        "E-SET-ELEMENT",
    ),
    (
        "import Core.Set;",
        "var r = Set.add(s, a);",
        "E-SET-ELEMENT",
    ),
    ("import Core.Set;", "var r = s.add(a);", "E-SET-ELEMENT"),
    ("import Core.Map;", "var r = Map.set(m, a, 1);", "E-MAP-KEY"),
    (
        "import Core.List;",
        "var r = List.groupBy([1], function(int n) => a);",
        "E-MAP-KEY",
    ),
    ("", "var r = [a => 1];", "E-MAP-KEY"),
    ("", "Map<T, int> r = [a => 1];", "E-MAP-KEY"),
    ("", "mutable Map<T, int> r = m; r[a] = 1;", "E-MAP-KEY"),
];

#[test]
fn a_key_built_from_a_type_parameter_needs_the_bound() {
    for (imports, body, code) in BUILDS {
        let f =
            |b: &str| format!("function f<T{b}>(T a, Set<T> s, Map<T, int> m): void {{ {body} }}");
        let free = errors(imports, &f(""));
        assert_eq!(
            free.iter().filter_map(|d| d.code).collect::<Vec<_>>(),
            [code],
            "{body}"
        );
        let hint = free[0].hint.clone().unwrap_or_default();
        assert!(
            hint.contains("<T: Key>") && hint.contains("import Core.Bound.Key;"),
            "{body}: {hint}"
        );
        let bound = errors(&format!("{imports} {KEY}"), &f(": Key"));
        assert!(bound.is_empty(), "{body}: {bound:?}");
    }
}

/// A set or a map handed in holds valid keys already.
#[test]
fn a_set_or_map_that_is_only_passed_on_needs_no_bound() {
    let got = errors(
        "import Core.Set; import Core.Map; import Core.List;",
        "function f<K, V>(Map<K, V> m, Set<K> s, K k): V { \
           bool b = Set.contains(Set.union(s, s), k) && Map.has(m, k); \
           Map<K, V> less = Map.remove(m, k); List<K> ks = Map.keys(less); return m[k]; }",
    );
    assert!(got.is_empty(), "{got:?}");
}

const DECLS: &str = "class Pt { constructor(public int x) {} } \
    function n<T: Key>(List<T> xs): int { return Set.size(Set.of(xs)); } \
    class Index<K: Key, V> { constructor(public Map<K, V> m) {} \
      public function with2(K k, V v): Index<K, V> { return new Index(Map.set(this.m, k, v)); } \
      public static function one(K k, V v): Index<K, V> { return new Index([k => v]); } } ";

#[test]
fn the_bound_admits_int_bool_and_string_only() {
    let imports = format!("import Core.Set; import Core.Map; {KEY}");
    for (call, ok) in [
        ("n([1, 2, 2])", true),
        ("n([\"a\"])", true),
        ("n([true])", true),
        ("n<int>([1])", true),
        ("[1].n()", true),
        ("n([1.5d, 1.50d])", false),
        ("n([1.5])", false),
        ("n([b\"a\"])", false),
        ("n([(1, 2)])", false),
        ("n([new Pt(1)])", false),
        ("[1.5d].n()", false),
        ("Index.one(1, 1.5)", true),
        ("Index.one(1.5, 1)", false),
        ("new Index([1 => 2]).with2(3, 4)", true),
    ] {
        let got = codes(
            &imports,
            &format!("{DECLS} function f(): void {{ var r = {call}; }}"),
        );
        let want: &[&str] = if ok { &[] } else { &["E-BOUND-NOT-SATISFIED"] };
        // A refused `Index<float, …>` is a bad map type as well.
        let got: Vec<_> = got.into_iter().filter(|c| *c != "E-MAP-KEY").collect();
        assert_eq!(got, want, "{call}");
    }
    let union = "List<int|string> ys = [1, \"1\"]; int r = n(ys);";
    let got = codes(
        &imports,
        &format!("{DECLS} function f(): void {{ {union} }}"),
    );
    assert_eq!(got, ["E-BOUND-NOT-SATISFIED"]);
}

/// Each key type is ordered, so `Key` is enough where `Ordered` is asked, and not the other way round.
#[test]
fn a_key_is_ordered_and_an_ordered_value_is_not_always_a_key() {
    let imports =
        "import Core.List; import Core.Set; import Core.Bound.Key; import Core.Bound.Ordered;";
    let got = errors(
        imports,
        "function top<T: Ordered>(List<T> xs): T? { return List.max(xs); } \
         function f<K: Key>(List<K> ks): bool { var t = top(ks); return ks[0] < ks[1]; }",
    );
    assert!(got.is_empty(), "{got:?}");
    let got = codes(
        imports,
        "function f<T: Ordered>(List<T> xs): Set<T> { return Set.of(xs); } \
        function g<K: Key>(K a): K { return a; }",
    );
    assert_eq!(got, ["E-SET-ELEMENT"]);
}

#[test]
fn key_is_a_bound_and_nothing_else() {
    for (body, code) in [
        ("class A implements Key {}", "E-BOUND-AS-TYPE"),
        ("function f(Key x): void {}", "E-BOUND-AS-TYPE"),
        (
            "class Key {} function f<T: Key>(T a): T { return a; }",
            "E-DUP-TYPE",
        ),
    ] {
        let mut got = codes(KEY, body);
        got.dedup(); // a parameter's type is resolved twice, as for an unknown type
        assert_eq!(got, [code], "{body}");
    }
    assert_eq!(
        codes("", "function f<T: Key>(T a): T { return a; }"),
        ["E-INJECTED-TYPE-BARE"]
    );
    let own = "class Key { constructor(public int id) {} } function f(Key k): int { return k.id; }";
    assert!(
        errors("", own).is_empty(),
        "a program's own `Key` stays its own"
    );
}

/// A call through the ancestor is checked against the ancestor's bounds and runs the override.
#[test]
fn an_override_keeps_the_bounds_of_the_method_it_replaces() {
    let imports = "import Core.Bound.Key; import Core.Bound.Ordered;";
    let types = "interface Named { function name(): string; } interface Tall extends Named {} \
                 function k<T: Key>(T a): T { return a; } function o<T: Ordered>(T a): T { return a; } ";
    for (parent, child, ok) in [
        ("T: Ordered", "U: Ordered", true),
        ("T: Key", "U", true),
        ("T: Tall", "U: Named", true),
        ("T: Named", "U", true),
        ("T", "U: Named", false),
        ("T: Named", "U: Tall", false),
        ("T", "U: Key", false),
        ("T", "U: Ordered", false),
        ("T: Ordered", "U", false),
        ("T: Key", "U: Ordered", false),
    ] {
        let got = codes(
            imports,
            &format!(
                "{types} open class A {{ open function f<{parent}>(T a): int {{ return 1; }} }} \
             class B extends A {{ function f<{child}>(U a): int {{ return 2; }} }}"
            ),
        );
        let want: &[&str] = if ok { &[] } else { &["E-OVERRIDE-SIG"] };
        assert_eq!(got, want, "<{parent}> overridden by <{child}>");
    }
    let got = codes(
        imports,
        &format!(
            "{types} open class A {{ open function f(int a): int {{ return 1; }} }} \
         class B extends A {{ function f<U: Ordered>(U a): int {{ return 2; }} }}"
        ),
    );
    assert_eq!(got, ["E-OVERRIDE-SIG"]);
}
