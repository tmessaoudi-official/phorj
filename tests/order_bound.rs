//! One order for the ordered types on every leg (DEC-826): `List.sort`, `sortDescending`, `min`, `max`,
//! `sortBy`, `minBy`, `maxBy`, and the ordering operators, over each ordered type, tuples of them and a
//! type parameter bounded `Ordered`. PHP carries a decimal as a string, so the PHP leg is where a
//! missing answer shows.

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

fn php_out(php: &str, src: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("phorj-order-{}-{n}.php", std::process::id()));
    std::fs::write(&file, cmd_transpile(src).expect("program transpiles")).unwrap();
    let out = Command::new(php)
        .args(["-d", "display_errors=1", "-d", "error_reporting=-1"])
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_file(&file);
    assert!(
        out.status.success(),
        "php leg failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn agree(decls: &str, body: &str, expected: &[&str]) {
    let src = format!(
        "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Output;
import Core.List;
import Core.Bytes;
import Core.Map;
import Core.Set;
import Core.String;
import Core.Bound.Key;
import Core.Bound.Ordered;
{decls}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
{body}
}}
"
    );
    let want: String = expected.iter().map(|l| format!("{l}\n")).collect();
    assert_eq!(
        cmd_treewalk(&src).expect("tree-walker runs"),
        want,
        "tree-walker"
    );
    assert_eq!(cmd_run(&src).expect("vm runs"), want, "vm");
    if let Some(php) = php_bin() {
        assert_eq!(php_out(&php, &src), want, "php");
    }
}

/// `class Sub extends Sorter` never says what `T` is: plain values order the same without it, and a
/// decimal, which PHP would order as text, is refused (DEC-882).
#[test]
fn an_heir_orders_plain_values_and_refuses_decimals() {
    let heirs = "open class Sorter<T: Ordered> {
  constructor() {}
  function top(List<T> xs): T { return List.sort(xs)[0]; }
  static function low(List<T> xs): T { return List.sort(xs)[0]; }
}
class Sub extends Sorter { constructor() { parent.constructor(); } }
open class Mid extends Sorter { }
class Low extends Mid { constructor() {} }";
    agree(
        heirs,
        "Sorter<decimal> s = new Sorter();
Output.printLine(\"{s.top([10.0d, 9.5d])} {Sub.low([10.0d, 9.5d])} {Low.low([10.0d, 9.5d])}\");
Output.printLine(\"{new Sub().top([10, 9])} {new Mid().top([10.0, 9.5])} {new Low().top([\"b\", \"a\"])}\");",
        &["9.5 9.5 9.5", "9 9.5 a"],
    );
    for call in [
        "new Sub().top([10.0d, 9.5d])",
        "new Low().top([10.0d, 9.5d])",
    ] {
        let src = format!(
            "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Output;
import Core.List;
import Core.Bound.Ordered;
{heirs}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{ Output.printLine(\"{{{call}}}\"); }}
"
        );
        let refused = phorj::cli::cmd_transpile(&src).expect_err(call);
        assert!(
            refused.contains("does not say what its `T` is"),
            "{refused}"
        );
    }
}

/// `show(xs)` prints a list of `ty` on one line; `open` takes an element `x` apart for `one`.
fn show(ty: &str, open: &str, one: &str) -> String {
    format!(
        "function show(List<{ty}> xs): void {{ mutable string s = \"\"; \
         foreach (xs as x) {{ {open} s = s + \"{one} \"; }} Output.printLine(s); }}"
    )
}

#[test]
fn bytes_are_ordered_byte_by_byte() {
    agree(
        &show("bytes", "string t = Bytes.toString(x) ?? \"?\";", "[{t}]"),
        "List<bytes> xs = [b\"b\", b\"\\xff\", b\"10\", b\"9\", b\"\", b\"ba\"];
         show(List.sort(xs)); show(List.sortDescending(xs));
         show([List.min(xs)!, List.max(xs)!]);",
        &[
            "[] [10] [9] [b] [ba] [?] ",
            "[?] [ba] [b] [9] [10] [] ",
            "[] [?] ",
        ],
    );
}

#[test]
fn a_tuple_is_ordered_position_by_position() {
    agree(
        &show("(int, string)", "var (a, b) = x;", "{a}{b}"),
        "List<(int, string)> xs = [(2, \"b\"), (1, \"9\"), (2, \"a\"), (1, \"10\")];
         show(List.sort(xs)); show(List.sortDescending(xs));
         show([List.min(xs)!, List.max(xs)!]);",
        &["110 19 2a 2b ", "2b 2a 19 110 ", "110 2b "],
    );
    // A decimal inside a tuple is one PHP carries as a string.
    agree(
        &show(
            "(bool, (decimal, bytes))",
            "var (a, rest) = x; var (b, c) = rest;",
            "{a}/{b}",
        ),
        "List<(bool, (decimal, bytes))> xs =
           [(true, (3.5d, b\"a\")), (true, (10d, b\"a\")), (false, (2d, b\"b\")), (true, (10.0d, b\"\"))];
         show(List.sort(xs)); show([List.min(xs)!, List.max(xs)!]);",
        &[
            "false/2 true/3.5 true/10.0 true/10 ",
            "false/2 true/10 ",
        ],
    );
}

#[test]
fn each_scalar_keeps_its_order() {
    agree(
        &show("string", "", "{x}"),
        "show(List.sort([\"10\", \"9\", \"a\", \"\", \"Z\"]));",
        &[" 10 9 Z a "],
    );
    agree(
        &show("bool", "", "{x}"),
        "show(List.sort([true, false, true])); show([List.max([false, true])!]);",
        &["false true true ", "true "],
    );
    agree(
        &show("decimal", "", "{x}"),
        "show(List.sort([10d, 3.5d, 1.50d, 1.5d, -2d])); show(List.sortDescending([1.5d, 1.50d, 10d]));",
        &["-2 1.50 1.5 3.5 10 ", "10 1.50 1.5 "],
    );
}

/// A sort is total: every NaN last, whatever its sign bit, and `-0.0` equal to `0.0`.
#[test]
fn a_nan_sorts_last_and_a_negative_zero_stays_put() {
    agree(
        &show("float", "", "{x}"),
        "float inf = 1.0e308 * 10.0; float nan = inf - inf; float minus = -nan;
         show(List.sort([minus, 1.0, nan, -inf, inf]));
         show(List.sort([0.0, -0.0, -1.0]));
         show(List.sortBy([1.0, 2.0, 3.0], function(float x) => if (x == 2.0) { nan } else { -x }));",
        &["-inf 1 inf NaN NaN ", "-1 0 -0 ", "3 1 2 "],
    );
}

#[test]
fn sort_by_orders_by_a_key_called_once_per_element() {
    agree(
        &format!(
            "class P {{ constructor(public string name, public int age, public decimal pay) {{}} }}
             function key(P p): int {{ Output.printLine(\"key {{p.name}}\"); return p.age; }}
             {}",
            show("P", "", "{x.name}")
        ),
        "List<P> ps = [new P(\"ann\", 30, 10d), new P(\"bob\", 25, 9.5d), new P(\"cy\", 30, 100d)];
         show(List.sortBy(ps, key));
         show(ps.sortBy(function(P p) => p.pay));
         show(List.sortBy(ps, function(P p) => (0 - p.age, p.name)));
         show(ps |> List.sortBy(%, function(P p) => p.name));
         show([List.minBy(ps, function(P p) => (p.age, p.pay))!, List.maxBy(ps, function(P p) => (p.age, p.pay))!]);
         show(List.sortBy(new List<P>(), key));",
        &[
            "key ann", "key bob", "key cy", "bob ann cy ", "bob ann cy ", "ann cy bob ",
            "ann bob cy ", "bob cy ", "",
        ],
    );
}

#[test]
fn sort_by_stops_at_a_key_that_faults() {
    let src = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.List;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  List<int> r = List.sortBy([2, 0, 1], function(int x) => 10 / x);
  Output.printLine(\"{List.length(r)}\");
}";
    for (leg, got) in [("vm", cmd_run(src)), ("tree-walker", cmd_treewalk(src))] {
        let e = got.expect_err(leg);
        assert!(e.contains("division by zero"), "{leg}: {e}");
    }
}

/// The body orders what only its caller can name.
const GENERIC: &str = "
function big<T: Ordered>(T a, T b): T { if (a > b) { return a; } return b; }
function signs<T: Ordered>(T a, T b): string { return \"{a < b} {a <= b} {a > b} {a >= b} {a <=> b}\"; }
function top<T: Ordered>(List<T> xs): T { return List.sortDescending(xs)[0]; }
function through<U: Ordered>(List<U> xs): U { return big(top(xs), List.max(xs)!); }
function pair<A: Ordered, B: Ordered>(A a, B b, A c, B d): bool { return (a, b) < (c, d); }
function late<T: Ordered>(T a, T b): bool {
  (T) => bool f = function(T x) => x > a;
  (T) => bool g = function(T x): bool { bool r = x > a; return r; };
  return f(b) && g(b);
}
class Best<T: Ordered> {
  constructor(public T held) {}
  public function offer(T x): Best<T> { if (x > this.held) { return new Best(x); } return this; }
  public function least(List<T> xs): T { return List.min(List.concat(xs, [this.held]))!; }
  public function versus<V: Ordered>(T x, V a, V b): string { return \"{x < this.held} {a < b}\"; }
  public static function of(T a, T b): Best<T> { return new Best(big(a, b)); }
}
class Bag<T: Ordered> { public function top(List<T> xs): T { return List.max(xs)!; } }
function first<A, B>((A, B) x): A { var (a, b) = x; return a; }
function second<A, B>((A, B) x): B { var (a, b) = x; return b; }
";

#[test]
fn a_generic_body_orders_by_what_its_caller_passes() {
    for (ty, a, b, big) in [
        ("int", "3", "10", "10"),
        ("float", "3.5", "10.25", "10.25"),
        ("string", "\"10\"", "\"9\"", "9"),
        ("bool", "false", "true", "true"),
        ("decimal", "3.5d", "10d", "10"),
        (
            "decimal",
            "9007199254740992.00d",
            "9007199254740993.00d",
            "9007199254740993.00",
        ),
    ] {
        agree(
            GENERIC,
            &format!(
                "Output.printLine(\"{{big({a}, {b})}} {{{a}.big({b})}} {{top([{a}, {b}])}} {{through([{b}, {a}])}}\");
                 Output.printLine(signs({a}, {b}));
                 Output.printLine(\"{{late({a}, {b})}} {{pair(1, {a}, 1, {b})}} {{pair({b}, 1, {a}, 2)}}\");
                 var best = new Best({a}).offer({b});
                 Output.printLine(\"{{best.held}} {{best.least([{a}])}} {{Best.of({b}, {a}).held}}\");
                 Output.printLine(best.versus({a}, {a}, {b}));
                 Bag<{ty}> bag = new Bag();
                 Output.printLine(\"{{bag.top([{a}, {b}])}}\");"
            ),
            &[
                &format!("{big} {big} {big} {big}"),
                "true true false false -1",
                "true true false",
                &format!("{big} {} {big}", a.trim_end_matches('d').trim_matches('"')),
                "true true",
                big,
            ],
        );
    }
}

#[test]
fn a_generic_body_orders_tuples_and_nested_decimals() {
    agree(
        GENERIC,
        "(int, decimal) r = big((1, 3.5d), (1, 10d));
         Output.printLine(\"{second(r)} {signs((1, 10d), (1, 3.5d))}\");
         Output.printLine(\"{(1, 10d) < (1, 3.5d)} {(10d, 1) >= (3.5d, 9)} {10d <=> 3.5d} {1.5d <=> 1.50d}\");
         Output.printLine(\"{(10d <=> 3.5d) + 1}\");
         Output.printLine(\"{second(top([(\"a\", 3.5d), (\"a\", 10d)]))} {pair(\"x\", 3.5d, \"x\", 10d)}\");",
        &[
            "10 false false true true 1",
            "false true 1 0",
            "2",
            "10 true",
        ],
    );
}

/// `<`, `>`, `<=` and `>=` are false on a NaN and `<=>` is 1, as for two plain floats.
#[test]
fn a_generic_operator_treats_nan_as_the_plain_one_does() {
    agree(
        GENERIC,
        "float inf = 1.0e308 * 10.0; float nan = inf - inf;
         Output.printLine(\"{nan < 1.0} {nan <= 1.0} {nan > 1.0} {nan >= 1.0} {nan <=> 1.0}\");
         Output.printLine(signs(nan, 1.0)); Output.printLine(signs(1.0, nan));
         Output.printLine(signs((1, nan), (1, nan))); Output.printLine(signs((1, nan), (2, nan)));",
        &[
            "false false false false 1",
            "false false false false 1",
            "false false false false 1",
            "false false false false 1",
            "true true false false -1",
        ],
    );
}

/// The PHP leg keeps the answer in the instance: it is no field of the program's.
#[test]
fn an_ordering_instance_compares_equal_by_its_own_fields() {
    agree(
        GENERIC,
        "Output.printLine(\"{new Best(3.5d) == Best.of(3.5d, 1d)} {new Best(1) == new Best(1)}\");
         var b = new Best(3.5d) with {};
         Output.printLine(\"{b.offer(10d).held}\");",
        &["true true", "10"],
    );
}

#[test]
fn an_overriding_method_orders_too() {
    agree(
        "open class A { open function top<T: Ordered>(T a, T b): T { if (a > b) { return a; } return b; } }
         class B extends A { function top<T: Ordered>(T a, T b): T { if (a < b) { return a; } return b; } }
         class D extends A { function top<U: Ordered>(U a, U b): U { return parent.top(b, a); } }
         trait Tops { public function most<T: Ordered>(List<T> xs): T { return List.max(xs)!; } }
         class C { use Tops; }",
        "List<A> xs = [new A(), new B(), new D()];
         for (A x in xs) { Output.printLine(\"{x.top(3.5d, 10d)} {x.top(\"10\", \"9\")}\"); }
         Output.printLine(\"{new C().most([3.5d, 10d])}\");",
        &["10 9", "3.5 10", "10 9", "10"],
    );
}

/// Hot enough to be compiled: every engine must order a type the compiler cannot see.
#[test]
fn a_hot_generic_comparison_agrees_for_every_type() {
    for (vals, want) in [
        ("[3, 10, 7]", "10"),
        ("[3.5, 10.0, 7.25]", "10"),
        ("[\"3\", \"10\", \"7\"]", "7"),
        ("[3.5d, 10d, 7d]", "10"),
    ] {
        agree(
            GENERIC,
            &format!(
                "var xs = {vals}; mutable var m = xs[0]; mutable int n = 0;
                 for (int i in 0..20000) {{
                   var x = xs[i % 3];
                   if (big(m, x) != m) {{ n = n + 1; }}
                   m = big(m, x);
                 }}
                 Output.printLine(\"{{m}} {{n}}\");"
            ),
            &[&format!("{want} 1")],
        );
    }
}

/// Generic code that builds a set element or a map key from its type parameter: `T: Key`.
#[test]
fn a_generic_body_builds_sets_and_maps_from_a_key() {
    const DECLS: &str = "
function n<T: Key>(List<T> xs): int { return Set.size(Set.of(xs)); }
function more<T: Key>(Set<T> s, T x): int { return Set.size(Set.add(s, x)); }
function groups<T, K: Key>(List<T> xs, (T) => K f): Map<K, List<T>> { return List.groupBy(xs, f); }
function count<K: Key>(List<K> xs): Map<K, int> {
  mutable Map<K, int> m = new Map<K, int>();
  foreach (xs as x) { m[x] = (Map.get(m, x) ?? 0) + 1; }
  return m;
}
function least<K: Key>(List<K> xs): K? { return List.min(xs); }
function before<K: Key>(K a, K b): bool { return a < b && (1, a) < (1, b); }
class Index<K: Key, V> {
  constructor(public Map<K, V> m) {}
  public function put(K k, V v): Index<K, V> { return new Index(Map.set(this.m, k, v)); }
  public static function one(K k, V v): Index<K, V> { return new Index([k => v]); }
}";
    for (a, b) in [
        ("1", "2"),
        ("\"x\"", "\"y\""),
        ("false", "true"),
        ("\"10\"", "\"9\""),
    ] {
        let (sa, sb) = (a.trim_matches('"'), b.trim_matches('"'));
        agree(
            DECLS,
            &format!(
                "Output.printLine(\"{{n([{a}, {b}, {a}])}} {{more(Set.of([{a}]), {b})}} {{more(Set.of([{a}]), {a})}}\");
                 foreach (groups([1, 2, 3], function(int i) => if (i == 2) {{ {b} }} else {{ {a} }}) as k => v) {{
                   Output.printLine(\"{{k}}:{{List.length(v)}}\");
                 }}
                 foreach (count([{b}, {a}, {b}]) as k => v) {{ Output.printLine(\"{{k}}={{v}}\"); }}
                 foreach (Index.one({a}, 1.5d).put({b}, 10d).put({a}, 2d).m as k => v) {{
                   Output.printLine(\"{{k}}>{{v}}\");
                 }}
                 Output.printLine(\"{{before({a}, {b})}} {{before({b}, {a})}} {{least([{b}, {a}])!}}\");"
            ),
            &[
                "2 2 1",
                &format!("{sa}:2"),
                &format!("{sb}:1"),
                &format!("{sb}=2"),
                &format!("{sa}=1"),
                &format!("{sa}>2"),
                &format!("{sb}>10"),
                &format!("true false {sa}"),
            ],
        );
    }
}

/// Decimals the PHP leg cannot recognise as such: a key function held in a variable, a parameter or a
/// field, a list another call built, a key a generic function takes. PHP compared them as strings.
#[test]
fn a_decimal_key_is_a_decimal_wherever_it_comes_from() {
    agree(
        "function key(string w): decimal { return 12.0d - String.length(w) * 1.5d; }
         function by<T>(List<T> xs, (T) => decimal k): T { return List.minBy(xs, k)!; }
         function gen<T, K: Ordered>(List<T> xs, (T) => K k): T { return List.minBy(xs, k)!; }
         function lo<T: Ordered>(List<T> xs): T { return List.min(xs)!; }
         class Keys {
           constructor(private (string) => decimal k) {}
           public function low(List<string> ws): string { return List.minBy(ws, this.k)!; }
           public function key(string w): decimal { return key(w); }
           public static function of(string w): decimal { return key(w); }
         }
         class Prices<T> { constructor(public List<T> xs) {} public function all(): List<T> { return this.xs; } }",
        "List<string> ws = [\"aa\", \"b\", \"cccc\"];
         var k = function(string w): decimal { return key(w); };
         (string) => decimal f = key;
         Output.printLine(\"{List.minBy(ws, k)!} {List.maxBy(ws, f)!} {ws.minBy(k)!} {(ws |> List.minBy(%, k))!}\");
         Output.printLine(\"{by(ws, k)} {by(ws, key)} {gen(ws, k)} {gen(ws, key)} {new Keys(k).low(ws)}\");
         Keys o = new Keys(k);
         Output.printLine(\"{List.minBy(ws, function(string w) => o.key(w))!} {List.minBy(ws, function(string w) => Keys.of(w))!}\");
         Output.printLine(\"{List.min(List.map(ws, key))!} {List.map(ws, k).max()!} {lo(List.map(ws, k))} {lo([10.5d, 9.25d])}\");
         Output.printLine(\"{List.min(new Prices([10.5d, 9.25d]).all())!} {List.max(new Prices([10.5d, 9.25d]).xs)!}\");
         Output.printLine(\"{List.sort(List.map(ws, k))[0]} {List.sortDescending(Map.values([1 => 9.25d, 2 => 10.5d]))[0]}\");
         Output.printLine(\"{List.sortBy(ws, k)[0]} {gen([1, 2], function(int i) => (1, 10.5d - i))}\");",
        &[
            "cccc b cccc cccc",
            "cccc cccc cccc cccc cccc",
            "cccc cccc",
            "6.0 10.5 6.0 9.25",
            "9.25 10.5",
            "6.0 10.5",
            "cccc 2",
        ],
    );
}
