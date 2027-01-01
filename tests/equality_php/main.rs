//! `==` answers the same on every leg where PHP's value alone does not say what is compared
//! (STRING-EQ-DECIMAL-ERASED): a `decimal` and `bytes` are PHP strings, and only the checker, or a caller of
//! a generic function, or whoever made an instance, knows which of them a value is.

mod heirs;
mod loose;
mod narrowed;
mod refused;

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        eprintln!("SKIP php leg: php not found — set PHORJ_REQUIRE_PHP=1 to require it");
    }
    ok.then_some(cand)
}

fn program(imports: &str, decls: &str, checks: &[(&str, bool)]) -> String {
    let lines: String = checks
        .iter()
        .map(|(e, _)| format!("    Output.printLine(\"{{{e}}}\");\n"))
        .collect();
    format!(
        "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Output;
{imports}
{decls}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
{lines}}}
"
    )
}

/// Each expression is what is said of it, on the three legs. Every line names its expression, so a leg
/// that disagrees says where.
fn answers(imports: &str, decls: &str, checks: &[(&str, bool)]) {
    let src = program(imports, decls, checks);
    let told = |out: &str| -> String {
        let lines = out.lines().zip(checks);
        lines.map(|(l, (e, _))| format!("{e}: {l}\n")).collect()
    };
    let want: String = checks.iter().map(|(e, w)| format!("{e}: {w}\n")).collect();
    assert_eq!(told(&cmd_treewalk(&src).expect("tree-walker runs")), want);
    assert_eq!(told(&cmd_run(&src).expect("vm runs")), want, "vm");
    let text = cmd_transpile(&src).expect("program transpiles");
    let Some(out) = run_php(&text) else { return };
    assert_eq!(told(&out), want, "php\n{out}\n{text}");
}

/// What PHP prints for the generated `text`.
fn run_php(text: &str) -> Option<String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let php = php_bin()?;
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("phorj-equal-{}-{n}.php", std::process::id()));
    std::fs::write(&file, text).unwrap();
    let out = Command::new(php)
        .args(["-d", "display_errors=1", "-d", "error_reporting=-1"])
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_file(&file);
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

const BOXES: &str = "
class Box<T> { constructor(public T v) {} }
function wrap<T>(T x): List<T> { return [x]; }
function wrapO<T>(T x): T? { return x; }
function mkBox<T>(T x): Box<T> { return new Box(x); }
";

/// The checker knows these types and the written ones do not say them.
#[test]
fn a_decimal_only_the_checker_sees_is_compared_as_a_number() {
    answers(
        "import Core.List;",
        BOXES,
        &[
            ("wrap(1.50d) == wrap(1.5d)", true),
            ("wrap(1.50d) != wrap(1.5d)", false),
            ("wrapO(1.50d) == wrapO(1.5d)", true),
            ("wrapO(1.50d) == wrapO(1.6d)", false),
            ("mkBox(1.50d) == mkBox(1.5d)", true),
            ("new Box(1.50d) == new Box(1.5d)", true),
            ("wrap(new Box(1.50d)) == wrap(new Box(1.5d))", true),
            ("List.contains(wrap(1.50d), 1.5d)", true),
            ("List.contains(wrap(wrap(1.50d)), wrap(1.5d))", true),
            ("wrap(\"1.50\") == wrap(\"1.5\")", false),
            ("mkBox(\"10\") == mkBox(\"10.0\")", false),
            ("List.contains(wrap(\"10\"), \"10.0\")", false),
        ],
    );
}

/// Inside a generic function only the caller knows what is compared.
#[test]
fn a_generic_body_compares_what_its_caller_gave_it() {
    answers(
        "import Core.List;\nimport Core.Map;",
        "
class Box<T> { constructor(public T v) {} }
function same<T>(T a, T b): bool { return a == b; }
function differ<T>(T a, T b): bool { return a != b; }
function through<T>(T a, T b): bool { return same(a, b); }
function listed<T>(T a, T b): bool { return same([a], [b]); }
function boxed<T>(T a, T b): bool { return new Box(a) == new Box(b); }
function has<T>(List<T> xs, T v): bool { return List.contains(xs, v); }
function at<T>(List<T> xs, T v): bool { return (List.indexOf(xs, v) ?? 9) == 0; }
function once<T>(List<T> xs): bool { return List.length(List.unique(xs)) == 1; }
function held<T>(Map<string, T> m, T v): bool { return Map.containsValue(m, v); }
class Bag<T> {
    constructor(private T one) {}
    function is(T v): bool { return this.one == v; }
}
",
        &[
            ("same(1.50d, 1.5d)", true),
            ("same(1.50d, 1.6d)", false),
            ("same(\"1.50\", \"1.5\")", false),
            ("same(\"10\", \"10.0\")", false),
            ("same(7, 7)", true),
            ("differ(1.50d, 1.5d)", false),
            ("differ(\"1.50\", \"1.5\")", true),
            ("through(1.50d, 1.5d)", true),
            ("through(\"1.50\", \"1.5\")", false),
            ("listed(1.50d, 1.5d)", true),
            ("listed(\"1.50\", \"1.5\")", false),
            ("boxed(1.50d, 1.5d)", true),
            ("boxed(\"1.50\", \"1.5\")", false),
            ("same([1.50d], [1.5d])", true),
            ("same([\"1.50\"], [\"1.5\"])", false),
            ("same(new Box(1.50d), new Box(1.5d))", true),
            ("same(new Box(\"1.50\"), new Box(\"1.5\"))", false),
            ("same((1.50d, \"1.50\"), (1.5d, \"1.50\"))", true),
            ("same((1.50d, \"1.50\"), (1.5d, \"1.5\"))", false),
            ("has([1.50d], 1.5d)", true),
            ("has([\"1.50\"], \"1.5\")", false),
            ("at([1.50d], 1.5d)", true),
            ("at([\"1.50\"], \"1.5\")", false),
            ("once([1.50d, 1.5d])", true),
            ("once([\"1.50\", \"1.5\"])", false),
            ("held([\"k\" => 1.50d], 1.5d)", true),
            ("held([\"k\" => \"1.50\"], \"1.5\")", false),
            ("new Bag(1.50d).is(1.5d)", true),
            ("new Bag(\"1.50\").is(\"1.5\")", false),
        ],
    );
}

/// Through an interface or a parent only the instance knows what it holds, and two may hold different
/// things that PHP writes as one string.
#[test]
fn instances_seen_through_an_interface_say_what_they_hold() {
    answers(
        "",
        "
interface Any {}
class G<T> implements Any { constructor(public T v) {} }
class Two<A, B> implements Any { constructor(public A a, public B b) {} }
class Holder { constructor(public Any x) {} }
function sameAny(Any a, Any b): bool { return a == b; }
function sameHolder(Holder a, Holder b): bool { return a == b; }
function same<T>(T a, T b): bool { return a == b; }
",
        &[
            ("sameAny(new G(1.50d), new G(1.5d))", true),
            ("sameAny(new G(\"1.50\"), new G(\"1.5\"))", false),
            ("sameAny(new G(\"1.50\"), new G(\"1.50\"))", true),
            ("sameAny(new G(\"1.50\"), new G(1.50d))", false),
            ("sameAny(new G(1.50d), new G(\"1.50\"))", false),
            ("sameAny(new G(b\"1.50\"), new G(\"1.50\"))", false),
            ("sameAny(new G(b\"1.50\"), new G(b\"1.50\"))", true),
            ("sameAny(new G([1.50d]), new G([1.5d]))", true),
            ("sameAny(new G(new G(1.50d)), new G(new G(1.5d)))", true),
            (
                "sameAny(new G(new G(\"1.50\")), new G(new G(\"1.5\")))",
                false,
            ),
            (
                "sameAny(new Two(\"1.50\", 1.50d), new Two(\"1.50\", 1.5d))",
                true,
            ),
            (
                "sameAny(new Two(\"1.50\", 1.50d), new Two(\"1.5\", 1.5d))",
                false,
            ),
            (
                "sameHolder(new Holder(new G(1.50d)), new Holder(new G(1.5d)))",
                true,
            ),
            (
                "sameHolder(new Holder(new G(\"1.50\")), new Holder(new G(\"1.5\")))",
                false,
            ),
        ],
    );
}

/// The same where the interface is what a caller bound a type parameter to. In a program of its own: the
/// call above would be answered by what this one asks.
#[test]
fn a_type_parameter_bound_to_an_interface_asks_the_instance() {
    answers(
        "",
        "
interface Any {}
class G<T> implements Any { constructor(public T v) {} }
function same<T>(T a, T b): bool { return a == b; }
",
        &[
            ("same<Any>(new G(1.50d), new G(1.5d))", true),
            ("same<Any>(new G(\"1.50\"), new G(\"1.5\"))", false),
        ],
    );
}

/// What was right before stays right: a decimal beside other fields never loosens them.
#[test]
fn fields_beside_a_decimal_are_compared_exactly() {
    answers(
        "",
        "
class M { constructor(public decimal d, public int? n) {} }
class Q { constructor(public decimal d, public string s) {} }
class Pair<A, B> { constructor(public A a, public B b) {} }
enum Price { Exact(decimal amount), Label(string text) }
function same<T>(T a, T b): bool { return a == b; }
",
        &[
            ("new M(1.50d, null) == new M(1.5d, 0)", false),
            ("new Q(1.50d, \"10\") == new Q(1.5d, \"10.0\")", false),
            ("new Q(1.50d, \"10\") == new Q(1.5d, \"10\")", true),
            ("new Pair(\"10\", 1.50d) == new Pair(\"10.0\", 1.5d)", false),
            ("new Pair(\"10\", 1.50d) == new Pair(\"10\", 1.5d)", true),
            (
                "same(new Pair(\"10\", 1.50d), new Pair(\"10\", 1.5d))",
                true,
            ),
            (
                "same(new Pair(\"10\", 1.50d), new Pair(\"10.0\", 1.5d))",
                false,
            ),
            ("same(new Q(1.50d, \"10\"), new Q(1.5d, \"10\"))", true),
            ("same(new Price.Exact(1.50d), new Price.Exact(1.5d))", true),
            (
                "same(new Price.Label(\"1.50\"), new Price.Label(\"1.5\"))",
                false,
            ),
        ],
    );
}

/// A program that compares no decimal and no bytes through a type parameter is written as before.
#[test]
fn nothing_is_handed_on_where_nothing_would_be_lost() {
    let decls = "function same<T>(T a, T b): bool { return a == b; }";
    let src = program(
        "",
        decls,
        &[("same(\"10\", \"10.0\")", false), ("same(1, 1)", true)],
    );
    let php = cmd_transpile(&src).expect("program transpiles");
    assert!(php.contains("function same(mixed $a, mixed $b)"), "{php}");
    assert!(!php.contains("$__phorj_same_"), "{php}");
}

/// A field of the parent is of the type parameter of that name here, wherever the class lists it.
#[test]
fn an_heir_may_list_its_type_parameters_in_another_order() {
    answers(
        "",
        "
open class A<T> { constructor(private T v) {} }
open class Two<K, V> { constructor(public K k, public V v) {} }
interface Any {}
class B<X, T> extends A implements Any {
    constructor(private X x, T w) { parent.constructor(w); }
}
class Turned<V, K> extends Two { constructor(K a, V b) { parent.constructor(a, b); } }
function any(Any a, Any b): bool { return a == b; }
function same<T>(T a, T b): bool { return a == b; }
",
        &[
            ("new B(1.50d, \"1.50\") == new B(1.50d, \"1.5\")", false),
            ("new B(\"a\", 1.50d) == new B(\"a\", 1.5d)", true),
            ("any(new B(1.50d, \"1.50\"), new B(1.50d, \"1.5\"))", false),
            ("any(new B(\"1\", 1.50d), new B(\"1\", 1.5d))", true),
            ("same(new B(\"1\", 1.50d), new B(\"1\", 1.5d))", true),
            ("same(new B(1.50d, \"1.50\"), new B(1.50d, \"1.5\"))", false),
            ("new Turned(1.50d, \"1\") == new Turned(1.5d, \"1\")", true),
            (
                "new Turned(1.50d, \"1.50\") == new Turned(1.50d, \"1.5\")",
                false,
            ),
        ],
    );
}

/// An `int` equals a `decimal` of its value, and no text.
#[test]
fn an_int_equals_a_decimal_of_its_value() {
    answers(
        "import Core.List;
import Core.Map;",
        "
interface Any {}
class G<T> implements Any { constructor(public T v) {} }
class H { constructor(public int | decimal v) {} }
function n(bool b): int | decimal { if (b) { return 2; } return 2.00d; }
function t(bool b): int | string { if (b) { return 2; } return \"2\"; }
function same<T>(T a, T b): bool { return a == b; }
function any(Any a, Any b): bool { return a == b; }
",
        &[
            ("n(true) == n(false)", true),
            ("n(false) == n(true)", true),
            ("n(true) != n(false)", false),
            ("same(n(true), n(false))", true),
            ("[n(true)] == [n(false)]", true),
            ("List.contains([n(true)], n(false))", true),
            ("List.unique([n(true), n(false)]) == [n(true)]", true),
            ("Map.containsValue([\"k\" => n(true)], n(false))", true),
            ("any(new G(2), new G(2.00d))", true),
            ("any(new G(2), new G(3.00d))", false),
            ("any(new G(2), new G(\"2\"))", false),
            ("new H(2) == new H(2.0d)", true),
            ("new H(3) == new H(2.0d)", false),
            ("t(true) == t(false)", false),
            ("same(t(true), t(false))", false),
        ],
    );
}

/// A literal arm of a `match`: an int is for an int alone, a decimal for every number of its value.
#[test]
fn a_number_arm_matches_what_it_names() {
    answers(
        "",
        "
function n(bool b): int | decimal { if (b) { return 2; } return 2.00d; }
function int2(int | decimal x): bool { return match (x) { 2 => true, default => false }; }
function dec2(int | decimal x): bool { return match (x) { 2.0d => true, default => false }; }
function long(decimal x): bool { return match (x) { 0.1234567890123456789013d => true, default => false }; }
function flag(bool | decimal x): bool { return match (x) { 2.0d => true, default => false }; }
function real(float | decimal x): bool { return match (x) { 2.0d => true, default => false }; }
enum O { S(int | decimal v), N() }
function held(O o): bool { return match (o) { O.S(2) => true, O.S(_) => false, O.N() => false }; }
function heldDec(O o): bool { return match (o) { O.S(2.0d) => true, O.S(_) => false, O.N() => false }; }
class P { constructor(public int | decimal v) {} }
function field(P p): bool { return match (p) { P { v: 2 } => true, default => false }; }
function fieldDec(P p): bool { return match (p) { P { v: 2.0d } => true, default => false }; }
function loop(): int { mutable int hits = 0; for (int i in 0..2000) { if (int2(n(i % 2 == 0))) { hits = hits + 1; } } return hits; }
",
        &[
            ("int2(n(true))", true),
            ("int2(n(false))", false),
            ("dec2(n(true))", true),
            ("dec2(n(false))", true),
            ("long(0.1234567890123456789012d)", false),
            ("long(0.12345678901234567890130d)", true),
            ("flag(true)", false),
            ("flag(2.00d)", true),
            ("real(2.0)", false),
            ("real(2.00d)", true),
            ("held(new O.S(n(true)))", true),
            ("held(new O.S(n(false)))", false),
            ("heldDec(new O.S(n(true)))", true),
            ("heldDec(new O.S(n(false)))", true),
            ("field(new P(n(true)))", true),
            ("field(new P(n(false)))", false),
            ("fieldDec(new P(n(true)))", true),
            ("fieldDec(new P(n(false)))", true),
            ("loop() == 1000", true),
        ],
    );
}

/// Each class of a chain hands its type parameters on to the next.
#[test]
fn an_heir_of_an_heir_is_told_apart_as_well() {
    answers(
        "",
        "
open class A<T> { constructor(private T v) {} }
open class B<X, T> extends A { constructor(private X x, T w) { parent.constructor(w); } }
interface Any {}
class C<T, Y, X> extends B implements Any { constructor(X a, T b, public Y y) { parent.constructor(a, b); } }
function isAny(Any a, Any b): bool { return a == b; }
",
        &[
            ("isAny(new C(1.50d, \"1.50\", 1), new C(1.50d, \"1.5\", 1))", false),
            ("isAny(new C(\"1\", 1.50d, 1), new C(\"1\", 1.5d, 1))", true),
            (
                "new C(1.50d, \"1.50\", 1) == new C(1.50d, \"1.5\", 1)",
                false,
            ),
            ("new C(\"1\", 1.50d, 1) == new C(\"1\", 1.5d, 1)", true),
            (
                "new C(1.50d, \"1\", \"1.5\") == new C(1.5d, \"1\", \"1.50\")",
                false,
            ),
            (
                "new C(1.50d, \"1\", \"1.5\") == new C(1.5d, \"1\", \"1.5\")",
                true,
            ),
        ],
    );
}

/// A value of a union of two classes says itself what it was made with: `Box<string> | Box<decimal>` is no more a
/// box of decimals than of text.
#[test]
fn a_union_of_generic_classes_asks_the_instance() {
    answers(
        "import Core.List;",
        "
class Box<T> { constructor(public T v) {} }
class Held { constructor(public Box<string> | Box<decimal> b) {} }
enum E { Of(Box<string> | Box<decimal> b), N() }
open class P { constructor(public int n) {} }
class A<T> { constructor(public T v) {} }
class S<T> extends P { constructor(public T w) { parent.constructor(1); } }
class R<T> { constructor(public T v) {} }
function box(string s): Box<string> | Box<decimal> { return new Box(s); }
function dec(decimal d): Box<string> | Box<decimal> { return new Box(d); }
function raw(bool b): Box<string> | Box<bytes> { if (b) { return new Box(\"1.5\"); } return new Box(b\"1.5\"); }
function under(string s): P | A<decimal> { return new S(s); }
function underDec(decimal d): P | A<decimal> { return new S(d); }
function beside(string s): A<decimal> | R<string> { return new R(s); }
function besideDec(decimal d): A<decimal> | R<string> { return new A(d); }
function same<T>(T a, T b): bool { return a == b; }
",
        &[
            ("box(\"1.5\") == box(\"1.50\")", false),
            ("box(\"1.5\") == dec(1.5d)", false),
            ("dec(1.5d) == dec(1.50d)", true),
            ("new Held(box(\"1.5\")) == new Held(box(\"1.50\"))", false),
            ("new Held(dec(1.5d)) == new Held(dec(1.50d))", true),
            ("new E.Of(box(\"1.5\")) == new E.Of(box(\"1.50\"))", false),
            ("List.contains([raw(true)], raw(false))", false),
            ("List.contains([raw(true)], raw(true))", true),
            ("same(box(\"1.5\"), box(\"1.50\"))", false),
            ("same([dec(1.5d)], [dec(1.50d)])", true),
            ("under(\"1.5\") == under(\"1.50\")", false),
            ("underDec(1.5d) == underDec(1.50d)", true),
            ("beside(\"1.5\") == beside(\"1.50\")", false),
            ("besideDec(1.5d) == besideDec(1.50d)", true),
        ],
    );
}
