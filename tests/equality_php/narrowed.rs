//! A value taken out of one narrowed to a generic class (`a is Box`, then `a.v`): the test says nothing of the type
//! arguments, so the checker does not know its type, and PHP's own value may not say it.

use super::{answers, program, run_php};
use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

const NARROWED: &str = "
interface Tag {}
class In<T> { constructor(public T v) {} }
enum Opt<T> { Som(T v), Non() }
class Money { constructor(public decimal d) {} }
open class Box<T> implements Tag {
    constructor(public T v, public List<T> xs, public In<T> in, public Opt<T> opt) {}
    function get(): T { return this.v; }
}
function box<T>(T v): Box<T> { return new Box(v, [v], new In(v), new Opt.Som(v)); }
function same<T>(T a, T b): bool { return a == b; }
function u(bool b): string | decimal { if (b) { return \"1.50\"; } return 1.50d; }
function go(Tag a, Tag b): bool {
    if (a is Box) { if (b is Box) { return BODY; } }
    return false;
}
";

const BY_MATCH: &str = "
function by(Tag a, Tag b): bool {
    return match (a) {
        Box p => match (b) { Box q => p.v == q.v, default => false },
        default => false
    };
}
";

const OUT_OF_ONE: [&str; 8] = [
    "a.v == b.v",
    "!(a.v != b.v)",
    "a.get() == b.get()",
    "a.xs == b.xs",
    "[a.v] == [b.v]",
    "(a.v, 1) == (b.v, 1)",
    "same(a.v, b.v)",
    "a.opt == b.opt",
];

/// A `Box` of the program holds a decimal or bytes, so such a value may be one: refused, and right natively.
#[test]
fn what_may_be_a_decimal_is_refused() {
    let given = [
        ("go(box(1.50d), box(1.5d))", true),
        ("go(box(\"1.5\"), box(1.5d))", false),
        ("go(box(\"x\"), box(b\"x\"))", false),
        ("go(box(u(true)), box(u(false)))", false),
    ];
    for body in OUT_OF_ONE {
        for one in given {
            refused(&NARROWED.replace("BODY", body), one);
        }
    }
    refused(
        &format!("{}{BY_MATCH}", NARROWED.replace("BODY", "true")),
        ("by(box(1.50d), box(1.5d))", true),
    );
    let by_field = BY_MATCH
        .replace("Box p =>", "Box { v } =>")
        .replace("Box q =>", "Box { v: w } =>")
        .replace("p.v == q.v", "v == w");
    refused(
        &format!("{}{by_field}", NARROWED.replace("BODY", "true")),
        ("by(box(1.50d), box(1.5d))", true),
    );
    let found = NARROWED.replace("BODY", "a.xs.contains(b.v)");
    refused(
        &format!("import Core.List;{found}"),
        ("go(box(1.50d), box(1.5d))", true),
    );
}

fn refused(decls: &str, (e, want): (&str, bool)) {
    let src = program("", decls, &[(e, want)]);
    let want = format!("{want}\n");
    assert_eq!(cmd_treewalk(&src).expect("runs"), want, "{e}");
    assert_eq!(cmd_run(&src).expect("runs"), want, "{e}");
    let err = cmd_transpile(&src).expect_err(e);
    assert!(err.contains("[E-TRANSPILE-EQUAL-UNCLEAR]"), "{e}: {err}");
}

/// Where no class of the program holds one, PHP's own value says enough.
#[test]
fn what_php_says_itself_still_transpiles() {
    for body in OUT_OF_ONE {
        answers(
            "",
            &NARROWED.replace("BODY", body),
            &[
                ("go(box(\"1.50\"), box(\"1.5\"))", false),
                ("go(box(\"1.5\"), box(\"1.5\"))", true),
                ("go(box(1), box(1))", true),
                ("go(box(1), box(\"1\"))", false),
                ("go(box(new Money(1.50d)), box(new Money(1.5d)))", true),
                ("same(1.50d, 1.5d)", true),
            ],
        );
    }
}

/// An instance says itself what it holds, whole or taken out of another.
#[test]
fn an_instance_is_asked() {
    for body in [
        "a == b",
        "same(a, b)",
        "a.in == b.in",
        "[a.in] == [b.in]",
        "same(a.in, b.in)",
    ] {
        answers(
            "",
            &NARROWED.replace("BODY", body),
            &[
                ("go(box(1.50d), box(1.5d))", true),
                ("go(box(1.50d), box(1.6d))", false),
                ("go(box(\"1.5\"), box(1.5d))", false),
                ("go(box(\"1.50\"), box(\"1.5\"))", false),
                ("go(box(\"x\"), box(b\"x\"))", false),
                ("go(box(b\"x\"), box(b\"x\"))", true),
            ],
        );
    }
}

/// A dump of such a value: PHP prints it as it holds it, so what it would print otherwise is refused. An instance
/// says what it holds.
#[test]
fn a_dump_prints_the_value_or_is_refused() {
    let dumps = |printed: &str, held: &str| {
        let decls = NARROWED.replace("return BODY;", printed);
        let decls = format!("{decls}\nfunction show<T>(T x): void {{ discard Debug.dump(x); }}");
        let call = format!("go(box({held}), box({held}))");
        program("import Core.DebugModule.Debug;", &decls, &[(&call, false)])
    };
    for (printed, held) in [
        ("discard Debug.dump(a.v);", "1.5d"),
        ("discard Debug.dump([a.v]);", "b\"x\""),
        ("discard Debug.dump(a.opt);", "1.5d"),
        ("show(a.v);", "1.5d"),
        ("discard Debug.dump(a.v);", "[\"8\" => 1]"),
        ("discard Debug.dump(a.v);", "u(true)"),
    ] {
        let err = cmd_transpile(&dumps(printed, held)).expect_err(printed);
        let coded = err.contains("[E-TRANSPILE-DUMP-UNCLEAR]");
        assert!(coded, "{printed} {held}: {err}");
    }
    for (printed, held) in [
        ("discard Debug.dump(a.v);", "\"8\""),
        ("show([a.v]);", "true"),
        ("discard Debug.dump(a.opt);", "7"),
        ("discard Debug.dump(a.in);", "1.5d"),
        ("discard Debug.dump(a.in);", "[\"8\" => 1]"),
        ("discard Debug.dump(a);", "b\"x\""),
    ] {
        let src = dumps(printed, held);
        let want = cmd_treewalk(&src).expect("runs");
        assert!(want.lines().count() > 1, "{printed} {held}: {want}");
        assert_eq!(cmd_run(&src).expect("runs"), want, "{printed} {held}");
        let text = cmd_transpile(&src).expect(printed);
        let Some(php) = run_php(&text) else { return };
        assert_eq!(php, want, "{printed} {held}");
    }
}

const SEEN_THROUGH: &str = "
interface Tag {}
interface Getter<T> { function get(): T; }
class D implements Tag, Getter<decimal> {
    constructor(private decimal v) {}
    function get(): decimal { return this.v; }
}
class B implements Tag, Getter<bytes> {
    constructor(private bytes v) {}
    function get(): bytes { return this.v; }
}
class S implements Tag, Getter<string> {
    constructor(private string v) {}
    function get(): string { return this.v; }
}
open class G<T> implements Tag, Getter<T> {
    constructor(private T v) {}
    function get(): T { return this.v; }
}
class H<T> extends G { constructor(T v) { parent.constructor(v); } }
class Other<T> { constructor(public T w) {} }
function go(Tag a, Tag b): bool {
    if (a is Getter) { if (b is Getter) { return a.get() == b.get(); } }
    return false;
}
function other(): string { return \"{new Other(1.50d).w}\"; }
";

/// A generic interface is narrowed to as a class is. What a class says it implements it with is looked at, and
/// only a class that does implement it.
#[test]
fn what_comes_out_of_an_interface_may_be_a_decimal() {
    let only = |classes: &[&str]| {
        let all = ["class D ", "class B ", "class H<"];
        let gone = all.iter().filter(|c| !classes.contains(*c));
        gone.fold(SEEN_THROUGH.to_string(), |text, class| {
            let from = text.find(class).expect("a class");
            let to = from + text[from..].find("\n}\n").map_or(0, |at| at + 3);
            let to = match *class {
                "class H<" => from + text[from..].find('\n').expect("a line"),
                _ => to,
            };
            format!("{}{}", &text[..from], &text[to..])
        })
    };
    refused(
        &only(&["class D "]),
        ("go(new D(1.50d), new D(1.5d))", true),
    );
    refused(
        &only(&["class D "]),
        ("go(new D(1.5d), new S(\"1.5\"))", false),
    );
    // No type parameter of this one is bound to a decimal.
    let alone = only(&["class D "])
        .replace("class Other<T> { constructor(public T w) {} }", "")
        .replace(
            "function other(): string { return \"{new Other(1.50d).w}\"; }",
            "",
        );
    assert!(!alone.contains("Other"));
    refused(&alone, ("go(new D(1.50d), new D(1.5d))", true));
    refused(
        &only(&["class B "]),
        ("go(new B(b\"x\"), new S(\"x\"))", false),
    );
    refused(&only(&[]), ("go(new G(1.50d), new G(1.5d))", true));
    refused(
        &only(&["class H<"]),
        ("go(new H(1.50d), new H(1.5d))", true),
    );
    answers(
        "",
        &only(&["class H<"]),
        &[
            ("go(new S(\"1.50\"), new S(\"1.5\"))", false),
            ("go(new G(\"1.5\"), new H(\"1.5\"))", true),
            ("other() == \"1.50\"", true),
        ],
    );
}

/// What an interface is made with says nothing of the class's own type parameters: a text stays one.
#[test]
fn an_interface_of_a_decimal_makes_no_decimal_of_the_rest() {
    let decls = "
interface Getter<T> { function get(): T; }
class Price<Tag> implements Getter<decimal> {
    constructor(public Tag tag, private decimal p) {}
    function get(): decimal { return this.p; }
}
class Bare<A> implements Getter<decimal> {
    public mutable A? a = null;
    function get(): decimal { return 1.5d; }
}
function bare(string s): Bare<string> { Bare<string> b = new Bare(); b.a = s; return b; }
function eq(Getter<decimal> x, Getter<decimal> y): bool { return x == y; }
function all(List<Getter<decimal>> x, List<Getter<decimal>> y): bool { return x == y; }
";
    let texts = [
        ("eq(new Price(\"1.0\", 5d), new Price(\"1.00\", 5d))", false),
        ("eq(new Price(\"1.0\", 5d), new Price(\"1.0\", 5.0d))", true),
        (
            "all([new Price(\"1.0\", 5d)], [new Price(\"1.00\", 5d)])",
            false,
        ),
        ("eq(bare(\"1.0\"), bare(\"1.00\"))", false),
        ("eq(bare(\"1.0\"), bare(\"1.0\"))", true),
    ];
    answers("", decls, &texts);
    let more = [
        ("eq(new Price(1.0d, 5d), new Price(1.00d, 5d))", true),
        ("eq(new Price(1.0d, 5d), new Price(\"1.0\", 5d))", false),
    ];
    answers("", decls, &[&texts[..], &more[..]].concat());
}

/// A dump of what comes out of an interface, and one that prints no such value.
#[test]
fn a_dump_out_of_an_interface() {
    let src = |body: &str, call: &str| {
        let decls = SEEN_THROUGH.replace("return a.get() == b.get();", body);
        program("import Core.DebugModule.Debug;", &decls, &[(call, false)])
    };
    let bad = src(
        "discard Debug.dump(a.get());",
        "go(new D(1.5d), new D(1.5d))",
    );
    let err = cmd_transpile(&bad).expect_err("refused");
    assert!(err.contains("[E-TRANSPILE-DUMP-UNCLEAR]"), "{err}");
    let good = src(
        "discard Debug.dump(1.5d); discard new Other(a.get());",
        "go(new D(1.5d), new D(1.5d))",
    );
    let want = cmd_treewalk(&good).expect("runs");
    let text = cmd_transpile(&good).expect("no such value is dumped");
    let Some(php) = run_php(&text) else { return };
    assert_eq!(php, want);
}

/// A field a pattern names is typed by the instance it is read from, as `p.v` is.
#[test]
fn a_field_of_a_pattern_has_the_type_of_the_instance() {
    let decls = "
class Box<T> { constructor(public T v) {} }
function add(Box<int> a): int { return match (a) { Box { v } => v + 1, default => 0 }; }
function sum(Box<decimal> a): decimal { return match (a) { Box { v } => v + 1.0d, default => 0d }; }
function deep(Box<Box<int>> a): int {
    return match (a) { Box { v: Box { v } } when v > 3 => v * 3 - 1, default => 0 };
}
function one(Box<string> a): bool { return match (a) { Box { v: \"1\" } => true, default => false }; }
function has<T>(Box<T> a, T x): bool { return match (a) { Box { v } => v == x, default => false }; }
";
    answers(
        "",
        decls,
        &[
            ("add(new Box(1)) == 2", true),
            ("sum(new Box(1.50d)) == 2.5d", true),
            ("deep(new Box(new Box(4))) == 11", true),
            ("one(new Box(\"1\"))", true),
            ("one(new Box(\"1.0\"))", false),
            ("has(new Box(1.50d), 1.5d)", true),
            ("has(new Box(\"1.50\"), \"1.5\")", false),
        ],
    );
}
