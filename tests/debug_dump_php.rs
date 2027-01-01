//! `Debug.dump` prints one text on every leg (DUMP-TYPES-LOST-PHP): a decimal, bytes, a map's keys and an
//! empty map, which PHP holds as strings, ints and an empty list, through every type that can hold them.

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

/// The three legs print `expected`.
fn agree(decls: &str, body: &str, expected: &[&str]) {
    let src = format!(
        "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.DebugModule.Debug;
{decls}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
{body}
}}
"
    );
    let want: String = expected.iter().map(|l| format!("{l}\n")).collect();
    assert_eq!(cmd_treewalk(&src).expect("tree-walker runs"), want);
    assert_eq!(cmd_run(&src).expect("vm runs"), want, "vm");
    php_prints(&cmd_transpile(&src).expect("program transpiles"), &want);
}

/// PHP prints `want` for the generated `text`.
fn php_prints(text: &str, want: &str) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let Some(php) = php_bin() else { return };
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("phorj-dump-{}-{n}.php", std::process::id()));
    std::fs::write(&file, text).unwrap();
    let out = Command::new(php)
        .args(["-d", "display_errors=1", "-d", "error_reporting=-1"])
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_file(&file);
    assert_eq!(String::from_utf8_lossy(&out.stdout), want, "php:\n{text}");
}

#[test]
fn a_value_is_printed_by_its_type() {
    agree(
        "import Core.Set;",
        "discard Debug.dump(1.50d);
discard Debug.dump(\"1.50\");
discard Debug.dump(b\"a\\n\");
discard Debug.dump([1.5d, 2d]);
Map<string, int> s = [\"7\" => 1, \"x\" => 2];
discard Debug.dump(s);
Map<bool, decimal> b = [true => 1.0d, false => 2d];
discard Debug.dump(b);
Map<int, string> i = [0 => \"a\", 1 => \"b\"];
discard Debug.dump(i);
Map<string, int> none = new Map<string, int>();
discard Debug.dump(none);
discard Debug.dump(new List<int>());
discard Debug.dump((1, 2.5d, \"2.5\", [\"1\" => b\"\\x00\"]));
decimal? o = 3.0d;
discard Debug.dump(o);
int | decimal u = 4.0d;
discard Debug.dump(u);
discard Debug.dump([[\"1\" => [2.0d]]]);",
        &[
            "1.50",
            "\"1.50\"",
            "b\"610a\"",
            "[1.5, 2]",
            "{ \"7\" => 1, \"x\" => 2 }",
            "{ true => 1.0, false => 2 }",
            "{ 0 => \"a\", 1 => \"b\" }",
            "{}",
            "[]",
            "[1, 2.5, \"2.5\", { \"1\" => b\"00\" }]",
            "3.0",
            "4.0",
            "[{ \"1\" => [2.0] }]",
        ],
    );
}

/// Bytes past the 32nd are counted, not printed.
#[test]
fn long_bytes_are_cut() {
    let long = "a".repeat(35);
    agree(
        "",
        &format!(
            "discard Debug.dump(b\"{long}\"); discard Debug.dump(b\"{}\");",
            &long[..32]
        ),
        &[
            &format!("b\"{}\" (+3 more)", "61".repeat(32)),
            &format!("b\"{}\"", "61".repeat(32)),
        ],
    );
}

#[test]
fn a_field_is_printed_by_its_declared_type() {
    agree(
        "class Money { constructor(public decimal amount, private string code, public Map<bool, bytes> raw) {} }
class Box<T> { constructor(private T held, private List<T> more) {} }
class Pair<A, B> { constructor(public B second, public Box<A> first) {} }
enum Cost<T> { Free(), Of(T amount, Map<string, T> by), At(decimal d) }
open class Base { constructor(private decimal rate) {} }
class Kid extends Base { constructor(private bytes rate) { parent.constructor(1.0d); } }
class Tag { mutable Map<string, decimal> all = new Map<string, decimal>(); constructor() {} }",
        "discard Debug.dump(new Money(9.90d, \"9.90\", [true => b\"x\"]));
discard Debug.dump(new Box(1.0d, [2d]));
discard Debug.dump(new Box(\"1.0\", [\"2\"]));
discard Debug.dump(new Pair(3.0d, new Box(\"4\", [\"5\"])));
discard Debug.dump(new Pair(\"3.0\", new Box(4d, [5d])));
Cost<decimal> c = new Cost.Of(1.0d, [\"7\" => 2.0d]);
discard Debug.dump(c);
Cost<string> t = new Cost.Of(\"1.0\", [\"7\" => \"2.0\"]);
discard Debug.dump(t);
Cost<int> f = new Cost.Free();
discard Debug.dump(f);
Cost<int> d = new Cost.At(5.5d);
discard Debug.dump(d);
discard Debug.dump(new Kid(b\"z\"));
discard Debug.dump(new Tag());",
        &[
            "Money { amount: 9.90, code: \"9.90\", raw: { true => b\"78\" } }",
            "Box { held: 1.0, more: [2] }",
            "Box { held: \"1.0\", more: [\"2\"] }",
            "Pair { first: Box { held: \"4\", more: [\"5\"] }, second: 3.0 }",
            "Pair { first: Box { held: 4, more: [5] }, second: \"3.0\" }",
            "Cost.Of(1.0, { \"7\" => 2.0 })",
            "Cost.Of(\"1.0\", { \"7\" => \"2.0\" })",
            "Cost.Free",
            "Cost.At(5.5)",
            "Kid { Base.rate: 1.0, Kid.rate: b\"7a\" }",
            "Tag { all: {} }",
        ],
    );
}

/// `dd` and a set, whose elements keep their own type in PHP.
#[test]
fn a_set_is_printed_by_its_element_type() {
    agree(
        "import Core.Set;",
        "discard Debug.dump(Set.of([\"7\", \"8\"]));
discard Debug.dump(Set.of([true]));
discard Debug.dump([Set.of([7])]);
discard Debug.dump(Debug.dump(1.0d));",
        &[
            "Set { \"7\", \"8\" }",
            "Set { true }",
            "[Set { 7 }]",
            "1.0",
            "Dumped { s: \"1.0\", v: 1.0 }",
        ],
    );
}

/// A value of a type parameter is printed by what the caller gave: through functions, methods, statics,
/// lambdas, a loop and an enum.
#[test]
fn a_value_of_a_type_parameter_is_printed_by_what_it_is() {
    agree(
        "import Core.List;
class Box<T> { constructor(public T held) {} function show(): void { discard Debug.dump(this.held); discard Debug.dump(this); } }
class St<T> { constructor() {} static function mk(T t): void { discard Debug.dump([t]); } }
open class Mid { constructor() {} open function tell<T>(T mine): void { discard Debug.dump(mine); } }
class Up extends Mid { constructor() { parent.constructor(); } function tell<T>(T mine): void { parent.tell([mine]); } }
enum Opt<T> { No(), Yes(T v) }
trait Say { function say<T>(T t): void { discard Debug.dump(t); } }
class S { use Say; constructor() {} }
function one<T>(T x): void { discard Debug.dump(x); }
function wrap<T>(T x): void { one([x]); one([\"7\" => x]); one((x, \"1\")); one(new Box(x)); }
function each<T>(List<T> xs): void { for (T x in xs) { one(x); } discard List.map(xs, function(T x): T { discard Debug.dump(x); return x; }); }
function rec<T>(T x, int n): void { if (n > 0) { rec(x, n - 1); } else { discard Debug.dump(x); } }
function opt<T>(T? x, Opt<T> o): void { discard Debug.dump(x); discard Debug.dump(o); }",
        "one(1.5d); one(\"1.5\"); one(b\"x\"); one(true); one([\"7\" => 1]); one([true => 2d]);
wrap(2.5d); wrap(\"2.5\");
each([3.5d]); rec(4.5d, 2); rec(\"4.5\", 1);
new Box(5.5d).show(); new Box([\"7\" => b\"y\"]).show();
St.mk(6.5d); Mid m = new Up(); m.tell(7.5d); new Mid().tell(7.5d);
new S().say(8.5d); opt(9.5d, new Opt.Yes(9.5d));
int | decimal u = 10.5d; one(u);",
        &[
            "1.5",
            "\"1.5\"",
            "b\"78\"",
            "true",
            "{ \"7\" => 1 }",
            "{ true => 2 }",
            "[2.5]",
            "{ \"7\" => 2.5 }",
            "[2.5, \"1\"]",
            "Box { held: 2.5 }",
            "[\"2.5\"]",
            "{ \"7\" => \"2.5\" }",
            "[\"2.5\", \"1\"]",
            "Box { held: \"2.5\" }",
            "3.5",
            "3.5",
            "4.5",
            "\"4.5\"",
            "5.5",
            "Box { held: 5.5 }",
            "{ \"7\" => b\"79\" }",
            "Box { held: { \"7\" => b\"79\" } }",
            "[6.5]",
            "[7.5]",
            "7.5",
            "8.5",
            "9.5",
            "Opt.Yes(9.5)",
            "10.5",
        ],
    );
}

/// An instance knows its own type parameters where its static type says nothing of them: an interface, a
/// parent, a union, a field of either; a map a type parameter keys; and a class with no constructor.
#[test]
fn an_instance_is_printed_by_its_own_type_parameters() {
    agree(
        "import Core.Bound.Key;
interface Plain { function n(): int; }
interface Show<T> { function show(T t): void; }
class Pl<A, B> implements Plain { constructor(private Map<B, A> m) {} function n(): int { return 1; } }
class Sh<T> implements Show<T> { constructor(private T own) {} function show(T t): void { discard Debug.dump(this); discard Debug.dump(t); } }
open class Base { constructor() {} }
class Kid<T> extends Base { constructor(public List<T> xs) { parent.constructor(); } }
class Hold { constructor(public Plain p, public Base b) {} }
open class Mid<T> { constructor(public T mine, public Map<T, int> by) {} }
class Up<T: Key> extends Mid { public List<T> own; constructor(T t) { parent.constructor(t, [t => 1]); this.own = [t]; } }
class Oh<A, B> { constructor(public A a, public B b) {} }
class No<T> { mutable List<T> xs = new List<T>(); function put(T t): void { this.xs = [t]; } }
class Node<T> { mutable Node<T>? next = null; constructor(public T v) {} }",
        "Show<decimal> s = new Sh(1.5d); discard Debug.dump(s); s.show(2.5d);
Plain p = new Pl([\"7\" => 2.5d]); discard Debug.dump(p);
Base b = new Kid([3.5d]); discard Debug.dump([b]);
discard Debug.dump(new Hold(new Pl([true => 1]), new Kid([b\"z\"])));
discard Debug.dump(new Up(\"7\")); discard Debug.dump(new Up(true));
Sh<decimal> | Oh<string, decimal> u = new Oh(\"1.5\", 2.5d); discard Debug.dump(u);
No<decimal> n = new No(); n.put(1.5d); discard Debug.dump(n);
Node<decimal> l = new Node(1.5d); l.next = new Node(2.5d); discard Debug.dump(l);",
        &[
            "Sh { own: 1.5 }",
            "Sh { own: 1.5 }",
            "2.5",
            "Pl { m: { \"7\" => 2.5 } }",
            "[Kid { xs: [3.5] }]",
            "Hold { b: Kid { xs: [b\"7a\"] }, p: Pl { m: { true => 1 } } }",
            "Up { by: { \"7\" => 1 }, mine: \"7\", own: [\"7\"] }",
            "Up { by: { true => 1 }, mine: true, own: [true] }",
            "Oh { a: \"1.5\", b: 2.5 }",
            "No { xs: [1.5] }",
            "Node { next: Node { next: null, v: 2.5 }, v: 1.5 }",
        ],
    );
}

/// Seen as its generic parent, whose `T` it has in another place.
#[test]
fn an_instance_seen_as_its_parent_is_printed_by_its_own_type_parameters() {
    agree(
        "open class Box<T> { constructor(public T v) {} function self(): Box<T> { return this; } }
class Named<K, T> extends Box { constructor(public K k, T v) { parent.constructor(v); } }
class Fix { constructor(public Box<decimal> b) {} }",
        "discard Debug.dump([new Named(\"1.0\", 5d).self()]);
discard Debug.dump(new Fix(new Named(\"1.0\", 5d).self()));",
        &[
            "[Named { k: \"1.0\", v: 5 }]",
            "Fix { b: Named { k: \"1.0\", v: 5 } }",
        ],
    );
}

/// A union says what its classes are only where they agree, and its value may be of a class it does not
/// name: the instance knows better.
#[test]
fn a_union_of_generic_classes_is_printed_by_the_one_it_is() {
    agree(
        "class A<T> { constructor(public T v) {} }
class B<T> { constructor(public T v) {} }
open class P { constructor(public int n) {} }
class Q<T> extends P { mutable List<T> xs = new List<T>(); function put(T t): void { this.xs = [t]; } }
class R<T> extends P { mutable List<T> xs = new List<T>(); function put(T t): void { this.xs = [t]; } }
class S<T> extends P { constructor(public T w) { parent.constructor(1); } }
open class Par<T> { public T v; constructor(T t) { this.v = t; } }
class Kid<U, T> extends Par { mutable List<U> us = new List<U>(); function put(U u): void { this.us = [u]; } }",
        "A<decimal> | A<string> a = new A(\"1.5\"); discard Debug.dump(a);
A<decimal> | A<string> d = new A(1.5d); discard Debug.dump(d);
A<decimal> | B<string> b = new B(\"1.5\"); discard Debug.dump(b);
R<string> r = new R(1); r.put(\"1.5\");
Q<decimal> | R<string> u = r; discard Debug.dump(u);
Q<decimal> | R<string> | A<decimal> w = r; discard Debug.dump(w);
R<decimal> q = new R(1); q.put(1.5d);
Q<decimal> | R<decimal> v = q; discard Debug.dump(v);
A<int> | bool | decimal m = 2.5d; discard Debug.dump(m);
P | A<decimal> s = new S(\"1.5\"); discard Debug.dump(s);
Kid<string, decimal> k = new Kid(1.5d); k.put(\"2.5\"); discard Debug.dump(k);
A<decimal> x = new A(1.5d) with { v = 2.5d }; discard Debug.dump(x);",
        &[
            "A { v: \"1.5\" }",
            "A { v: 1.5 }",
            "B { v: \"1.5\" }",
            "R { n: 1, xs: [\"1.5\"] }",
            "R { n: 1, xs: [\"1.5\"] }",
            "R { n: 1, xs: [1.5] }",
            "2.5",
            "S { n: 1, w: \"1.5\" }",
            "Kid { us: [\"2.5\"], v: 1.5 }",
            "A { v: 2.5 }",
        ],
    );
}

/// A generic function whose only map is the one it makes; an override told through its parent's method;
/// and a map of a parent whose class says nothing of the key.
#[test]
fn a_key_or_an_override_is_told_where_no_field_or_call_names_it() {
    agree(
        "import Core.Bound.Key;
function one<T>(T x): void { discard Debug.dump(x); }
function by<K: Key>(K k): void { one([k => 1]); }",
        "by(\"7\"); by(true); by(7);",
        &["{ \"7\" => 1 }", "{ true => 1 }", "{ 7 => 1 }"],
    );
    agree(
        "open class P { constructor() {} open function tell<T>(T t): void {} }
class Q extends P { constructor() { parent.constructor(); } function tell<T>(T t): void { discard Debug.dump(t); } }",
        "P p = new Q(); p.tell(1.5d);",
        &["1.5"],
    );
    agree(
        "import Core.Bound.Key;
open class Mid<A: Key> { public mutable Map<A, int> by = new Map<A, int>(); constructor() {} function put(A a): void { this.by = [a => 1]; } }
class K extends Mid { constructor() { parent.constructor(); } }",
        "K k = new K(); k.put(3); discard Debug.dump(k);",
        &["K { by: { 3 => 1 } }"],
    );
}

/// Nothing is handed on where no value that PHP would misprint reaches a dump.
#[test]
fn a_program_that_dumps_nothing_php_loses_is_emitted_as_before() {
    let src = |v: &str| {
        format!(
            "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.DebugModule.Debug;
function one<T>(T x): void {{ discard Debug.dump(x); }}
function id<T>(T x): T {{ return x; }}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{ decimal d = id(1.5d); one({v}); discard d; }}
"
        )
    };
    let holds = |v: &str| cmd_transpile(&src(v)).unwrap().contains("$__phorj_dump_");
    assert!(holds("d"));
    assert!(!holds("\"a\""));
}

/// A class of another file and package, and a function of one.
#[test]
fn a_project_prints_what_it_is_given() {
    let dir = std::env::temp_dir().join(format!("phorj-dump-project-{}", std::process::id()));
    let lib = dir.join("src/App/Lib");
    std::fs::create_dir_all(&lib).unwrap();
    let write = |at: std::path::PathBuf, text: &str| std::fs::write(at, text).unwrap();
    write(
        lib.join("Cell.phg"),
        "package App.Lib;
import Core.DebugModule.Debug;
public class Cell<T> { constructor(public T held) {} public function show(T x): void { discard Debug.dump((x, this.held)); } }
",
    );
    write(
        lib.join("say.phg"),
        "package App.Lib;
import Core.DebugModule.Debug;
public function say<T>(T x): void { discard Debug.dump([x]); }
",
    );
    let main = dir.join("src/main.phg");
    write(
        main.clone(),
        "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.DebugModule.Debug;
import App.Lib.Cell;
import App.Lib.say;
interface I {}
class Im<T> implements I { constructor(public T v) {} }
#[Entry(kind: EntryKind.Cli)]
function main(): void { new Cell(1.5d).show(2.5d); say(3.5d); I i = new Im(8.5d); discard Debug.dump([i]); }
",
    );
    let phg = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_phg"))
            .args(args)
            .arg(&main)
            .output()
            .expect("phg runs");
        String::from_utf8(out.stdout).unwrap()
    };
    let want = "[2.5, 1.5]\n[3.5]\n[Im { v: 8.5 }]\n";
    assert_eq!(phg(&["run"]), want);
    let text = phg(&["transpile"]);
    let _ = std::fs::remove_dir_all(&dir);
    php_prints(&text, want);
}

/// PHP is told in a call of the constructor what a type parameter is. Where no such call can say it, and a
/// dump needs it, the program is refused; a string or an int needs no word.
#[test]
fn a_type_parameter_php_cannot_be_told_is_refused() {
    let heir = |v: &str| {
        format!(
            "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.DebugModule.Debug;
open class Cell<T> {{ constructor() {{}} function add(T t): void {{ discard Debug.dump(t); }} }}
class Sub extends Cell {{ constructor() {{ parent.constructor(); }} }}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{ new Sub().add({v}); }}
"
        )
    };
    let lost = cmd_transpile(&heir("1.5d")).unwrap_err();
    let says = "a generic class is not told what its `T` is by a class that extends it, and PHP does not keep the \
                type of the value `Debug.dump` prints";
    assert!(lost.contains(says), "{lost}");
    let inherits = |v: &str| {
        heir(v)
            .replace("constructor() {} function", "constructor(public T held) {}")
            .replace(" add(T t): void { discard Debug.dump(t); }", "")
            .replace(
                "class Sub extends Cell { constructor() { parent.constructor(); } }",
                "class Sub<T> extends Cell { function add(T t): void { discard Debug.dump(t); } }",
            )
            .replace("new Sub()", &format!("new Sub({v})"))
    };
    let lost = cmd_transpile(&inherits("1.5d")).unwrap_err();
    assert!(
        lost.contains("declare the constructor in the class"),
        "{lost}"
    );
    for (v, want) in [("\"a\"", "\"a\"\n"), ("7", "7\n"), ("true", "true\n")] {
        php_prints(&cmd_transpile(&heir(v)).unwrap(), want);
        php_prints(&cmd_transpile(&inherits(v)).unwrap(), want);
    }
}

/// PHP reads the shape of a type back from a text, by default no more than 512 levels deep.
#[test]
fn a_type_nested_very_deep_is_printed_by_what_it_holds() {
    let lists: String = (0..600)
        .map(|n| format!("var a{} = [a{n}];\n", n + 1))
        .collect();
    let src = format!(
        "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.DebugModule.Debug;
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
var a0 = 1.50d;
{lists}discard Debug.dump(a600);
}}
"
    );
    let want = cmd_run(&src).expect("vm runs");
    assert!(want.contains("[1.50]"), "{want}");
    php_prints(&cmd_transpile(&src).expect("program transpiles"), &want);
}
