//! A map's keys come back as what they are on the PHP leg, inside generic code too
//! (GENERIC-STRING-KEY-INT-PHP, MAP-KEY-INT-COERCION-RESIDUAL). PHP stores `"10"` as `10` and `true` as
//! `1`; `checker::key_witness` tells the emitted program which it was. With the keys right, an `int` and
//! a `string` are never equal there either (DEC-672).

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

fn program(decls: &str, body: &str) -> String {
    format!(
        "package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Output;
import Core.List;
import Core.Map;
import Core.Set;
import Core.Bound.Key;
function show(string s): void {{ Output.printLine(\"[{{s}}]\"); }}
function flag(bool b): void {{ Output.printLine(\"<{{b}}>\"); }}
{decls}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
{body}
}}
"
    )
}

/// The three legs print `expected`; gives the PHP text back.
fn agree(decls: &str, body: &str, expected: &[&str]) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let src = program(decls, body);
    let want: String = expected.iter().map(|l| format!("{l}\n")).collect();
    let text = cmd_transpile(&src).expect("program transpiles");
    assert_eq!(cmd_treewalk(&src).expect("tree-walker runs"), want);
    assert_eq!(cmd_run(&src).expect("vm runs"), want, "vm");
    let Some(php) = php_bin() else { return text };
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("phorj-keys-{}-{n}.php", std::process::id()));
    std::fs::write(&file, &text).unwrap();
    let out = Command::new(php)
        .args(["-d", "display_errors=1", "-d", "error_reporting=-1"])
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_file(&file);
    assert_eq!(String::from_utf8_lossy(&out.stdout), want, "php:\n{text}");
    text
}

const FREE: &str = "function firstKey<K, V>(Map<K, V> m): K { return Map.keys(m)[0]; }
function through<K, V>(Map<K, V> m): K { return firstKey(m); }
function pairs<K, V>(Map<K, V> m): List<K> {
  mutable List<K> out = new List<K>();
  for (K k, V v in m) { var f = function(int i) => k; out = List.append(out, f(1)); }
  return out;
}
function ents<K, V>(Map<K, V> m): List<(K, V)> { return Map.entries(m); }
function id<T>(T x): T { return x; }";

#[test]
fn a_generic_function_reads_string_and_bool_keys() {
    let php = agree(
        FREE,
        "Map<string, int> m = [\"7\" => 1, \"-5\" => 2];
show(firstKey(m)); show(through(m));
for (string k in pairs(m)) { show(k); }
for ((string k, int v) in ents(m)) { show(k); }
var c = id(m);
for (string k in c.keys()) { show(k); }
Map<bool, int> n = [true => 1];
flag(firstKey(n)); flag(through(n));
for (bool b in pairs(n)) { flag(b); }
Output.printLine(\"{through([4 => 1]) + 1}\");",
        &[
            "[7]", "[7]", "[7]", "[-5]", "[7]", "[-5]", "[7]", "[-5]", "<true>", "<true>",
            "<true>", "5",
        ],
    );
    assert!(!php.contains("function id($x, "), "id reads no key:\n{php}");
}

/// A program whose generic code only ever sees int keys is emitted without any of it.
#[test]
fn int_keys_need_no_witness() {
    let php = agree(
        FREE,
        "Output.printLine(\"{through([4 => 1]) + 1} {pairs([5 => 1])[0] + 1} {ents([6 => 1]).length()}\");",
        &["5 6 1"],
    );
    assert!(!php.contains("__phorj_key"), "{php}");
}

#[test]
fn a_member_says_what_its_class_or_its_caller_knows() {
    agree(
        "class Cache<K, V> {
  constructor(private Map<K, V> m) {}
  function ks(): List<K> { return this.m.keys(); }
  function loop(): List<K> {
    mutable List<K> out = new List<K>();
    for (K k, V v in this.m) { out = List.append(out, k); }
    return out;
  }
  static function first(Map<K, V> m): K { return m.keys()[0]; }
  function other<J>(Map<J, V> m): J { return m.keys()[0]; }
}
class Reader<K> { function ks(Map<K, int> m): List<K> { return m.keys(); } }
open class Base { open function pick<K>(Map<K, int> m): K { return m.keys()[0]; } }
class Kid extends Base {
  function pick<Q>(Map<Q, int> m): Q { for (Q q, int i in m) { return q; } return m.keys()[0]; }
}
trait Picks { function top<K>(Map<K, int> m): K { return m.keys()[0]; } }
class User { use Picks; }",
        "var c = new Cache([\"7\" => 1]);
for (string k in c.ks()) { show(k); }
for (string k in c.loop()) { show(k); }
show(Cache.first([\"9\" => 1]));
show(c.other([\"10\" => 1]));
Reader<string> r = new Reader();
for (string k in r.ks([\"11\" => 1])) { show(k); }
Base b = new Kid();
show(b.pick([\"12\" => 1]));
show(new Base().pick([\"13\" => 1]));
show(new User().top([\"14\" => 1]));
Output.printLine(\"{new Cache([3 => 1]).ks()[0] + 1}\");
Output.printLine(\"{new Cache([\"1\" => 1]) == new Cache([\"1\" => 1])}\");",
        &[
            "[7]", "[7]", "[9]", "[10]", "[11]", "[12]", "[13]", "[14]", "4", "true",
        ],
    );
}

/// The key's type may come from a payload, an inferred lambda or the bound `Key`.
#[test]
fn a_key_type_only_the_checker_knows() {
    agree(
        "enum Box<K> { Full(Map<K, int> m), None() }
function opened<K>(Box<K> b): List<K> { return match (b) { Box.Full(m) => Map.keys(m), default => new List<K>() }; }
function grouped<T, U: Key>(List<T> xs, (T) => U by): List<U> { return List.groupBy(xs, by).keys(); }
function sorted<K: Key>(Map<K, int> m): List<K> { return List.sort(Map.keys(m)); }",
        "for (string k in opened(new Box.Full([\"7\" => 1]))) { show(k); }
for (string k in grouped([\"8\"], function(string s) => s)) { show(k); }
for (string k in List.groupBy([\"9\"], function(string s) => s).keys()) { show(k); }
for (string k, List<string> v in List.groupBy([\"6\"], function(string s) => s)) { show(k); }
for (string k in sorted([\"9\" => 1, \"10\" => 2])) { show(k); }",
        &["[7]", "[8]", "[9]", "[6]", "[10]", "[9]"],
    );
}

/// DEC-672: `10` is not `"10"`, whatever the operands' static types; a key still equals its string.
#[test]
fn an_int_and_a_string_are_never_equal() {
    agree(
        "function same(int | string a, int | string b): bool { return a == b; }
function lit(int | string a): bool { return same(a, \"10\"); }
function eq<T>(T a, T b): bool { return a == b; }
class P { constructor(public int | string v, public string s) {} }",
        "Output.printLine(\"{same(10, \"10\")} {same(10, 10)} {same(\"10\", \"10\")} {lit(10)} {lit(\"10\")}\");
Output.printLine(\"{new P(10, \"x\") == new P(\"10\", \"x\")}\");
Map<string, int> m = [\"10\" => 1];
for (string k in m.keys()) { Output.printLine(\"{k == \"10\"} {eq(k, \"10\")} {[\"10\"].contains(k)} {Set.of([\"10\"]).contains(k)}\"); }
for (string k, int v in m) { Output.printLine(\"{k == \"10\"} {eq(k, \"10\")} {m.keys() == [\"10\"]}\"); }",
        &["false true true false true", "false", "true true true true", "true true true"],
    );
}

/// `class Sub extends Cache` never says what `K` is. The instance works without an answer, and where one
/// is needed the PHP leg refuses instead of printing `8` for `"8"`.
#[test]
fn an_heir_of_a_generic_class_is_told_apart_or_refused() {
    let heirs = "open class Cache<K> {
  mutable Map<K, int>? held = null;
  constructor() {}
  function ks(Map<K, int> m): List<K> { return m.keys(); }
  function size(Map<K, int> m): int { return this.ks(m).length(); }
  static function first(Map<K, int> m): K { return m.keys()[0]; }
}
class Sub extends Cache { constructor() { parent.constructor(); } }
open class Mid extends Cache { }
class Low extends Mid { constructor() {} function own(): int { return this.ks([4 => 1])[0] + 1; } }
class Same<K> extends Cache { constructor(public K z) { parent.constructor(); } }";
    agree(
        heirs,
        "Cache<string> c = new Cache();
for (string k in c.ks([\"7\" => 1])) { show(k); }
Output.printLine(\"{new Sub().ks([5 => 1])[0] + 1} {new Mid().ks([6 => 1])[0] + 1} {new Low().own()}\");
show(Sub.first([\"8\" => 1])); show(Cache.first([\"9\" => 1])); show(Low.first([\"10\" => 1]));
Output.printLine(\"{new Same(3).ks([1 => 1])[0] + 1}\");",
        &["[7]", "6 7 5", "[8]", "[9]", "[10]", "2"],
    );
    for call in [
        "for (string k in new Sub().ks([\"8\" => 1])) { show(k); }",
        "for (string k in new Low().ks([\"8\" => 1])) { show(k); }",
        "for (string k in new Same(\"a\").ks([\"8\" => 1])) { show(k); }",
        "for (bool k in new Mid().ks([true => 1])) { flag(k); }",
    ] {
        let src = program(heirs, call);
        cmd_run(&src).expect("the native legs keep a key's kind");
        let refused = cmd_transpile(&src).expect_err(call);
        assert!(
            refused.contains("does not say what its `K` is"),
            "{refused}"
        );
    }
}

/// A key read under a parameter with a default, and one that changes places at each step down.
#[test]
fn a_default_and_a_recursion_keep_the_keys() {
    agree(
        "function later<K>(Map<K, int> m, int n = 3): K { return Map.keys(m)[0]; }
function deep<K>(Map<K, int> m, int n): K {
  if (n == 0) { for (K k, int v in m) { return k; } }
  return deep(m, n - 1);
}
function swap<A, B>(Map<A, int> a, Map<B, int> b, int n): (A, B) {
  if (n == 0) { return (Map.keys(a)[0], Map.keys(b)[0]); }
  (B y, A x) = swap(b, a, n - 1);
  return (x, y);
}",
        "show(later([\"8\" => 1], 2)); show([\"10\" => 1] |> later(%, 1));
show(deep([\"7\" => 1], 3));
(int i, bool b) = swap([1 => 1], [true => 1], 3);
Output.printLine(\"{i} {b}\");",
        &["[8]", "[10]", "[7]", "1 true"],
    );
}

/// What the emitted class keeps beside the program's fields is seen by no reflection.
#[test]
fn a_witness_is_no_field() {
    agree(
        "import Core.Bound.Ordered;
import Core.Reflection;
class Cache<K> {
  constructor(public Map<K, int> m) {}
  function first(): K { return Map.keys(this.m)[0]; }
}
class Best<T: Ordered> {
  constructor(public T a) {}
  function above(T b): bool { return this.a > b; }
}",
        "  Cache<string> c = new Cache([\"7\" => 1]);
  Best<decimal> b = new Best(1.5d);
  show(c.first()); flag(b.above(1.25d));
  for (string f in Reflection.fields(c)) { show(f); }
  for (string f in Reflection.fields(b)) { show(f); }",
        &["[7]", "<true>", "[m]", "[a]"],
    );
}

/// `parent.m()` inside a class whose own type parameter reaches the parent's: the emitted method has no way
/// to be told what the key is, so the program is refused, not run with the wrong keys.
#[test]
fn a_parent_call_that_reads_keys_of_a_type_parameter_is_refused_on_php() {
    let decls = "open class P<K> { constructor(protected Map<K, int> m) {} open function ks(): List<K> { return Map.keys(this.m); } }
class C<K> extends P { constructor(Map<K, int> m) { parent.constructor(m); } function two(): List<K> { return parent.ks(); } }";
    let src = program(
        decls,
        "    C<string> c = new C([\"1\" => 1]); show(c.two()[0]);",
    );
    assert_eq!(cmd_run(&src).unwrap(), "[1]\n");
    let why = cmd_transpile(&src).unwrap_err();
    assert!(why.contains("does not say what its `K` is"), "{why}");
    agree(
        "open class P<K> { constructor(protected Map<K, int> m) {} open function ks(): List<K> { return Map.keys(this.m); } }
class C<K> extends P { constructor(Map<K, int> m) { parent.constructor(m); } function ks(): List<K> { return parent.ks(); } }",
        "    C<int> c = new C([1 => 1]); flag(c.ks()[0] == 1);",
        &["<true>"],
    );
}

/// The same class read through what it inherits: a constructor, a hook, a method called as `obj.m()`. It is
/// refused only when a key is read there and may be a string or a bool.
#[test]
fn what_an_heir_inherits_reads_the_keys_too() {
    let parent = "open class P<K> { public mutable int c = 0; protected mutable Map<K, int> m;
  constructor(Map<K, int> a) { this.m = a; for (K k in Map.keys(a)) { this.c = this.c + 1; flag(Map.has(a, k)); } }
  open function n(): int { return Map.size(this.m); }
  int h { get => List.length(Map.keys(this.m)); } }
";
    let refused = |heir: &str, body: &str| {
        let types = match heir.contains("extends P") {
            true => format!("{parent}{heir}"),
            false => heir.to_string(),
        };
        let src = program(&types, body);
        cmd_run(&src).expect("the native legs run it");
        let why = cmd_transpile(&src).expect_err(body);
        assert!(why.contains("does not say what its `K` is"), "{why}");
    };
    let own = "class C<K> extends P { constructor(Map<K, int> a) { parent.constructor(a); } }";
    let none = "class C<K> extends P { }";
    refused(own, "var c = new C([\"1\" => 1]); show(\"{c.c}\");");
    refused(none, "var c = new C([\"1\" => 1]); show(\"{c.c}\");");
    refused(none, "var c = new C([true => 1]); show(\"{c.c}\");");
    agree(
        &format!("{parent}{own}"),
        "var c = new C([1 => 1]); show(\"{c.c} {c.n()} {c.h}\");",
        &["<true>", "[1 1 1]"],
    );
    // A hook alone: read, and written to.
    let read = "open class G<K> { constructor(protected Map<K, int> m) {} List<K> ks { get => Map.keys(this.m); } }\nclass H<K> extends G { }";
    let written = "open class G<K> { public mutable int n = 0; constructor() {}
  Map<K, int> all { set(Map<K, int> v) { for (K k in Map.keys(v)) { if (k is int) { this.n = this.n + 1; } } } } }
class H<K> extends G { constructor(public K z) { parent.constructor(); } }";
    refused(
        read,
        "for (string k in new H([\"1\" => 1]).ks) { show(k); }",
    );
    refused(
        written,
        "var h = new H(\"a\"); h.all = [\"1\" => 1]; show(\"{h.n}\");",
    );
    agree(
        read,
        "for (int k in new H([1 => 1]).ks) { show(\"{k}\"); }",
        &["[1]"],
    );
    agree(
        written,
        "var h = new H(5); h.all = [1 => 1]; show(\"{h.n}\");",
        &["[1]"],
    );
    // The keys the parent itself is made with are its own business.
    agree(
        &format!("{parent}{own}"),
        "var p = new P([\"1\" => 1]); show(\"{p.c} {p.h}\"); show(\"{new C([1 => 1]).c}\");",
        &["<true>", "[1 1]", "<true>", "[1]"],
    );
}
