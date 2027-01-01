//! What no PHP can answer is refused by name (DEC-913), and nothing more.

use super::{answers, program};
use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

const UNCLEAR: &str = "
open class Cell<T> {
    mutable T? v = null;
    constructor() {}
    function put(T x): void { this.v = x; }
}
class Sub extends Cell { constructor() { parent.constructor(); } }
class Sub2<A> extends Cell { constructor() { parent.constructor(); } }
interface Any {}
class Held implements Any { constructor(public string | decimal v) {} }
class Box<T> { constructor(public T v) {} }
enum Cost { Of(string | bytes v), None() }
function u(bool b): string | decimal { if (b) { return \"1.50\"; } return 1.50d; }
function y(bool b): string | bytes { if (b) { return \"1.50\"; } return b\"1.50\"; }
function same<T>(T a, T b): bool { return a == b; }
function through<T>(T a, T b): bool { return same([a], [b]); }
function first<T>(T a, T b): T { return a; }
function put<T>(Sub s, T x): Sub { s.put(x); return s; }
function sub(decimal d): Sub { Sub s = new Sub(); s.put(d); return s; }
function subText(string d): Sub { Sub s = new Sub(); s.put(d); return s; }
function sub2(decimal d): Sub2<int> { Sub2<int> s = new Sub2(); s.put(d); return s; }
function any(bool b): Any { return new Held(u(b)); }
";

/// DEC-913: a value that may be text or a decimal (or bytes) is one PHP string for each, so no PHP says what
/// `==` answers. The program is refused, and runs natively.
#[test]
fn a_comparison_php_cannot_answer_is_refused() {
    for (e, want) in [
        ("u(true) == u(false)", false),
        ("u(true) != u(false)", true),
        ("y(true) == y(false)", false),
        ("[u(true)] == [u(false)]", false),
        ("(1, u(true)) == (1, u(false))", false),
        ("List.contains([u(true)], u(false))", false),
        ("same(u(true), u(false))", false),
        ("through(u(true), u(false))", false),
        ("new Held(u(true)) == new Held(u(false))", false),
        ("any(true) == any(false)", false),
        ("same(new Held(u(true)), new Held(u(false)))", false),
        ("new Box(u(true)) == new Box(u(false))", false),
        ("new Cost.Of(y(true)) == new Cost.Of(y(false))", false),
        ("sub(1.50d) == sub(1.5d)", true),
        ("sub2(1.50d) == sub2(1.5d)", true),
        ("put(new Sub(), 1.50d) == put(new Sub(), 1.5d)", true),
    ] {
        let src = program("import Core.List;", UNCLEAR, &[(e, want)]);
        let src = src.replace(
            "import Core.List;",
            if e.contains("List.") {
                "import Core.List;"
            } else {
                ""
            },
        );
        assert_eq!(
            cmd_treewalk(&src).expect("runs"),
            format!("{want}\n"),
            "{e}"
        );
        assert_eq!(cmd_run(&src).expect("runs"), format!("{want}\n"), "{e}");
        let err = cmd_transpile(&src).expect_err(e);
        assert!(err.contains("[E-TRANSPILE-EQUAL-UNCLEAR]"), "{e}: {err}");
    }
}

/// An instance that has to say what its `T` is and has no constructor of its own to be told in, and a parent's
/// method that compares what an heir never named: refused under the same code.
#[test]
fn an_instance_that_cannot_be_told_what_it_holds_is_refused() {
    let heir = "
interface Any {}
open class Base { public int n = 1; constructor() {} }
class Heir<T> extends Base implements Any { public mutable T? v = null; }
function heir(decimal d): Heir<decimal> { Heir<decimal> h = new Heir(); h.v = d; return h; }
function text(string d): Heir<string> { Heir<string> h = new Heir(); h.v = d; return h; }
";
    let any = "function seen(Any a, Any b): bool { return a == b; }";
    let base = "function seen(Base a, Base b): bool { return a == b; }";
    let cell = "
open class Cell<T> {
    mutable T? v = null;
    constructor() {}
    function put(T x): void { this.v = x; }
    function has(T x): bool { T? y = x; return this.v == y; }
}
class Sub extends Cell { constructor() { parent.constructor(); } }
function has(decimal d): bool { Sub s = new Sub(); s.put(1.50d); return s.has(d); }
";
    // The instance a parent makes of its own `T`, which the heir does not hand on.
    let made = "
interface Any {}
class Box<T> implements Any { constructor(public T v) {} }
open class Up<T> { constructor(private T v) {} function box(): Any { return new Box(this.v); } }
class Down<T> extends Up { constructor(T x) { parent.constructor(x); } }
function seen(Any a, Any b): bool { return a == b; }
";
    for (decls, e) in [
        (format!("{heir}{any}"), "seen(heir(1.50d), heir(1.5d))"),
        (format!("{heir}{base}"), "seen(heir(1.50d), heir(1.5d))"),
        (cell.to_string(), "has(1.5d)"),
        (
            made.to_string(),
            "seen(new Down(1.50d).box(), new Down(1.5d).box())",
        ),
    ] {
        let src = program("", &decls, &[(e, true)]);
        assert_eq!(cmd_treewalk(&src).expect("runs"), "true\n", "{e}");
        assert_eq!(cmd_run(&src).expect("runs"), "true\n", "{e}");
        let err = cmd_transpile(&src).expect_err(&decls);
        assert!(err.contains("[E-TRANSPILE-EQUAL-UNCLEAR]"), "{e}: {err}");
    }
    // Where the static type says it, or nothing is a decimal, no instance is asked.
    answers("", heir, &[("heir(1.50d) == heir(1.5d)", true)]);
    let text_only = heir
        .replace("function heir", "function text0")
        .replace("decimal", "string");
    let checks = [("seen(text(\"1.50\"), text(\"1.5\"))", false)];
    answers("", &format!("{text_only}{any}"), &checks);
}

/// The same program where it compares nothing of the kind.
#[test]
fn a_program_that_only_holds_such_values_still_transpiles() {
    answers(
        "",
        UNCLEAR,
        &[
            ("same(1.50d, 1.5d)", true),
            ("same(\"1.50\", \"1.5\")", false),
            ("(first(u(true), u(false)) is int)", false),
            ("new Box(1.50d) == new Box(1.5d)", true),
        ],
    );
}

/// A class that extends a generic one is asked only what some instance of it was given.
#[test]
fn an_heir_that_holds_text_or_says_what_it_holds_still_transpiles() {
    answers(
        "",
        "
open class Cell<T> {
    mutable T? v = null;
    constructor() {}
    function put(T x): void { this.v = x; }
}
class Sub extends Cell { constructor() { parent.constructor(); } }
open class Kept<T> {
    constructor(public mutable T v) {}
    function put(T x): void { this.v = x; }
}
class Says<T> extends Kept { constructor(T w) { parent.constructor(w); } }
class Same<T> extends Kept { }
class Last<U, T> extends Kept { public mutable U? u = null; function with(U x): void { this.u = x; } }
function text(string d): Sub { Sub s = new Sub(); s.put(d); return s; }
function same(decimal d): Same<decimal> { Same<decimal> s = new Same(d); return s; }
function sameText(string d): Same<string> { Same<string> s = new Same(d); return s; }
function last(string u, decimal d): Last<string, decimal> { Last<string, decimal> s = new Last(d); s.with(u); return s; }
function says(decimal d): Says<decimal> { Says<decimal> s = new Says(0d); s.put(d); return s; }
",
        &[
            ("text(\"1.50\") == text(\"1.5\")", false),
            ("text(\"1.50\") == text(\"1.50\")", true),
            ("says(1.50d) == says(1.5d)", true),
            ("says(1.50d) == says(1.6d)", false),
            ("same(1.50d) == same(1.5d)", true),
            ("same(1.50d) == same(1.6d)", false),
            ("sameText(\"1.50\") == sameText(\"1.5\")", false),
            ("last(\"1.5\", 1.5d) == last(\"1.5\", 1.50d)", true),
            ("last(\"1.5\", 1.5d) == last(\"1.50\", 1.5d)", false),
        ],
    );
}

/// The parent's own code is told nothing by an heir, one that says what the parent's `T` is included: the
/// refusal does not put it on the class.
#[test]
fn a_comparison_in_the_parents_code_is_refused_for_an_heir_that_says_its_type() {
    let decls = "
open class P<T> { constructor(public T v) {} function same(T x): bool { return this.v == x; } }
class Q<T> extends P { constructor(T t) { parent.constructor(t); } }
";
    let asks = |v: &str| program("", decls, &[(&format!("new Q({v}).same({v})"), true)]);
    let src = asks("1.5d");
    assert_eq!(cmd_treewalk(&src).expect("runs"), "true\n");
    assert_eq!(cmd_run(&src).expect("runs"), "true\n");
    let err = cmd_transpile(&src).expect_err("refused");
    let says = "a generic class is not told what its `T` is by a class that extends it";
    assert!(err.contains(says), "{err}");
    assert!(err.contains("[E-TRANSPILE-EQUAL-UNCLEAR]"), "{err}");
    assert!(cmd_transpile(&asks("\"1.5\"")).is_ok());
}

/// `Html` is text on every leg, so a union of the two needs no answer PHP has not.
#[test]
fn html_beside_text_is_text() {
    let decls = "
function h(bool b): Html | string { if (b) { return html\"<b>x</b>\"; } return \"<b>x</b>\"; }
function same<T>(T a, T b): bool { return a == b; }";
    answers(
        "import Core.Html;",
        decls,
        &[
            ("h(true) == h(false)", true),
            ("same(h(true), h(false))", true),
        ],
    );
}
