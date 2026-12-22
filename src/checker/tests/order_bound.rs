//! DEC-826: which element and key types are ordered, and the bound `Ordered` that says so of a type
//! parameter. Checked through the whole front end, since the bound is imported from a prelude.

use crate::cli::{front_end_diagnostics, parse_program};
use crate::diagnostic::Diagnostic;

fn errors(imports: &str, body: &str) -> Vec<Diagnostic> {
    let src = format!("package Main; import Core.List; {imports} {body}");
    front_end_diagnostics(&parse_program(&src).expect("the probe parses"))
}

fn codes(imports: &str, body: &str) -> Vec<&'static str> {
    errors(imports, body)
        .iter()
        .filter_map(|d| d.code)
        .collect()
}

const TYPES: &str = "class Pt { constructor(public int x) {} } enum Suit { Hearts, Spades } ";

/// Every native that orders its elements, or a key taken from them, applied to `xs`.
const BY_ELEMENT: [&str; 4] = ["sort", "sortDescending", "min", "max"];
const BY_KEY: [&str; 3] = ["sortBy", "minBy", "maxBy"];

#[test]
fn an_unordered_element_is_refused_by_every_ordering_native() {
    for ty in [
        "List<int>",
        "Pt",
        "Suit",
        "int | string",
        "int?",
        "(int, Pt)",
        "Map<string, int>",
    ] {
        for f in BY_ELEMENT {
            let got = codes(
                "",
                &format!("{TYPES} function f(List<{ty}> xs): void {{ var r = List.{f}(xs); }}"),
            );
            assert_eq!(got, ["E-NOT-ORDERED"], "List.{f} over {ty}");
        }
    }
}

#[test]
fn an_unordered_key_is_refused_by_every_key_native() {
    for ty in ["List<int>", "Pt", "int?"] {
        for f in BY_KEY {
            let got = codes("", &format!(
                "{TYPES} function f(List<int> xs, (int) => {ty} k): void {{ var r = List.{f}(xs, k); }}"
            ));
            assert_eq!(got, ["E-NOT-ORDERED"], "List.{f} by {ty}");
        }
    }
}

#[test]
fn the_method_and_pipe_forms_are_refused_alike() {
    for call in ["xs.sort()", "xs |> List.sort(%)"] {
        let got = codes(
            "",
            &format!("{TYPES} function f(List<Pt> xs): void {{ var r = {call}; }}"),
        );
        assert_eq!(got, ["E-NOT-ORDERED"], "{call}");
    }
    let got = codes(
        "import Core.List.sort;",
        &format!("{TYPES} function f(List<Pt> xs): void {{ var r = sort(xs); }}"),
    );
    assert_eq!(got, ["E-NOT-ORDERED"], "the imported function");
}

#[test]
fn every_ordered_type_and_a_tuple_of_them_is_accepted() {
    for ty in [
        "int",
        "float",
        "string",
        "bool",
        "decimal",
        "bytes",
        "(int, string)",
        "(decimal, (bool, bytes))",
    ] {
        for f in BY_ELEMENT {
            let got = errors(
                "",
                &format!("function f(List<{ty}> xs): void {{ var r = List.{f}(xs); }}"),
            );
            assert!(got.is_empty(), "List.{f} over {ty}: {got:?}");
        }
        for f in BY_KEY {
            let got = errors(
                "",
                &format!(
                "function f(List<int> xs, (int) => {ty} k): void {{ var r = List.{f}(xs, k); }}"
            ),
            );
            assert!(got.is_empty(), "List.{f} by {ty}: {got:?}");
        }
    }
}

#[test]
fn the_hint_names_the_way_out() {
    let hint = |body: &str| {
        errors("", &format!("{TYPES} {body}"))[0]
            .hint
            .clone()
            .unwrap_or_default()
    };
    let class = hint("function f(List<Pt> xs): void { var r = List.sort(xs); }");
    assert!(
        class.contains("List.sortBy") && class.contains("List.sortWith"),
        "{class}"
    );
    let param = hint("function f<T>(List<T> xs): void { var r = List.sort(xs); }");
    assert!(
        param.contains("<T: Ordered>") && param.contains("import Core.Bound.Ordered;"),
        "{param}"
    );
    let optional = hint("function f(List<int?> xs): void { var r = List.sort(xs); }");
    assert!(optional.contains("null"), "{optional}");
}

const ORDERED: &str = "import Core.Bound.Ordered;";

#[test]
fn a_type_parameter_is_ordered_only_when_its_bound_says_so() {
    for body in [
        "var r = List.sort(xs);",
        "var r = List.max(xs);",
        "bool r = xs[0] < xs[1];",
        "int r = xs[0] <=> xs[1];",
        "bool r = (1, xs[0]) >= (2, xs[1]);",
    ] {
        let free = codes("", &format!("function f<T>(List<T> xs): void {{ {body} }}"));
        assert_eq!(free, ["E-NOT-ORDERED"], "unbounded: {body}");
        let bound = errors(
            ORDERED,
            &format!("function f<T: Ordered>(List<T> xs): void {{ {body} }}"),
        );
        assert!(bound.is_empty(), "bounded: {body}: {bound:?}");
    }
}

#[test]
fn the_bound_is_enforced_where_the_parameter_is_bound() {
    let decls = "function big<T: Ordered>(T a, T b): T { if (a > b) { return a; } return b; } \
        class Top<T: Ordered> { constructor(public List<T> xs) {} \
          public function best(): T? { return List.max(this.xs); } \
          public static function of(T a, T b): T { return big(a, b); } } ";
    for (call, ok) in [
        ("big(1, 2)", true),
        ("big((1, \"a\"), (1, \"b\"))", true),
        ("big(new Pt(1), new Pt(2))", false),
        ("1.big(2)", true),
        ("new Pt(1).big(new Pt(2))", false),
        ("new Top([1.5d])", true),
        ("new Top([new Pt(1)])", false),
        ("Top.of(\"a\", \"b\")", true),
        ("Top.of(new Pt(1), new Pt(2))", false),
        ("big<int>(1, 2)", true),
    ] {
        let got = codes(
            ORDERED,
            &format!("{TYPES} {decls} function f(): void {{ var r = {call}; }}"),
        );
        let want: &[&str] = if ok { &[] } else { &["E-BOUND-NOT-SATISFIED"] };
        assert_eq!(got, want, "{call}");
    }
    // A caller's own parameter must carry the bound too.
    let pass = |b: &str| {
        codes(
            ORDERED,
            &format!("{decls} function f<U{b}>(U a, U b): U {{ return big(a, b); }}"),
        )
    };
    assert_eq!(pass(""), ["E-BOUND-NOT-SATISFIED"]);
    assert!(pass(": Ordered").is_empty());
}

#[test]
fn the_bound_is_a_bound_and_nothing_else() {
    for body in [
        "class A implements Ordered {}",
        "interface A extends Ordered {}",
        "function f(Ordered x): void {}",
        "class A { constructor(private List<Ordered> x) {} }",
    ] {
        let mut got = codes(ORDERED, body);
        got.dedup(); // a parameter's type is resolved twice, as for an unknown type
        assert_eq!(got, ["E-BOUND-AS-TYPE"], "{body}");
    }
    let got = codes("", "function f<T: Ordered>(T a): T { return a; }");
    assert_eq!(got, ["E-INJECTED-TYPE-BARE"], "the bound needs its import");
}

/// Nothing in a function type says `T: Ordered`, so the value would order what the call never checked.
#[test]
fn a_function_with_an_ordered_parameter_is_not_a_value() {
    let decl = "function big<T: Ordered>(T a, T b): T { if (a > b) { return a; } return b; } \
        function run<T>((T, T) => T g, T a, T b): T { return g(a, b); } ";
    let got = codes(
        ORDERED,
        &format!("{decl} function f<T>(T a, T b): T {{ return run(big, a, b); }}"),
    );
    assert_eq!(got, ["E-BOUND-FN-VALUE"]);
}

/// A program's own interface of that name, with no import of the bound, stays an ordinary interface.
#[test]
fn a_program_may_name_its_own_interface_ordered() {
    let own = "interface Ordered { function rank(): int; } \
        class R implements Ordered { public function rank(): int { return 1; } } \
        function r<T: Ordered>(T x): int { return x.rank(); } \
        function f(): int { return r(new R()); }";
    assert!(errors("", own).is_empty(), "{:?}", errors("", own));
    let got = codes("", "interface Ordered {} function f<T: Ordered>(List<T> xs): List<T> { return List.sort(xs); }");
    assert_eq!(got, ["E-NOT-ORDERED"]);
}

/// A class that extends a generic one binds `T` at each call, and the parent's bound holds there.
#[test]
fn a_call_through_an_heir_keeps_the_bounds_of_the_parent() {
    let decls = "open class Sorter<T: Ordered> { constructor() {} \
          function top(List<T> xs): List<T> { return List.sort(xs); } \
          static function low(List<T> xs): List<T> { return List.sort(xs); } } \
        open class Mid extends Sorter { } class Low extends Mid { } \
        class Same<T> extends Sorter { constructor(public T v) {} } class Foo {} ";
    for call in [
        "new Mid().top([new Foo()])",
        "new Low().top([new Foo()])",
        "Low.low([new Foo()])",
        "new Same(new Foo()).top([new Foo()])",
    ] {
        let body = format!("{decls} function f(): void {{ discard {call}; }}");
        let msgs = errors(ORDERED, &body);
        let [msg] = &msgs[..] else {
            panic!("{call}: {msgs:?}");
        };
        assert!(
            msg.message
                .contains("does not satisfy the bound `: Ordered`"),
            "{msg:?}"
        );
    }
    let fine = format!(
        "{decls} function f(): void {{ discard new Low().top([2, 1]); discard Low.low([\"a\"]); }}"
    );
    assert!(
        errors(ORDERED, &fine).is_empty(),
        "{:?}",
        errors(ORDERED, &fine)
    );
}
