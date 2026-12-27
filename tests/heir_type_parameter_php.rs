//! `class Prices extends Bag` does not say what the `T` of `Bag<T>` is, and each call of an inherited method
//! binds it anew. Where a call says nothing of it (`prices.show()`) but another put in a value that PHP holds
//! as something else, transpiling refuses the program instead of printing or ordering by the wrong kind
//! (DEC-882, DEC-908); what PHP has right is never refused.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const BAG: &str = "import Core.List;
import Core.Bound.Ordered;
open class Bag<T: Ordered> {
  public mutable List<T> all = new List<T>();
  constructor() {}
  open function add(T t): void { this.all = List.append(this.all, t); }
  function first(): T { return this.all[0]; }
  function rising(): bool { return this.all[0] < this.all[1]; }
  function show(): void { discard Debug.dump(this.all); }
}
open class Prices extends Bag { constructor() { parent.constructor(); } }
class Sale extends Prices { constructor() { parent.constructor(); } }
class Words extends Bag { constructor() { parent.constructor(); } }
class Ints extends Bag { constructor() { parent.constructor(); } }";

const TAB: &str = "import Core.List;
import Core.Map;
import Core.Bound.Key;
open class Tab<K: Key> {
  public mutable Map<K, int> by = new Map<K, int>();
  public mutable List<K> first = new List<K>();
  constructor() {}
  function put(K k): void { this.by = [k => 1]; this.first = [k]; }
  function same(): bool { for (K k, int v in this.by) { return this.first[0] == k; } return false; }
  function keys(): List<K> { return Map.keys(this.by); }
  function show(): void { discard Debug.dump(this.by); }
}
class Names extends Tab { constructor() { parent.constructor(); } }
class Nums extends Tab { constructor() { parent.constructor(); } }";

fn source(decls: &str, body: &str) -> String {
    let uses = |module: &str| {
        if body.contains(&format!("{module}.")) {
            format!("import Core.{module};\n")
        } else {
            String::new()
        }
    };
    format!(
        "package Main;
{}import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.DebugModule.Debug;
{decls}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
{body}
}}
",
        uses("Output")
    )
}

/// The native legs print `expected`, and PHP too.
fn agree(decls: &str, body: &str, expected: &str) {
    let src = source(decls, body);
    let want = format!("{expected}\n");
    assert_eq!(cmd_treewalk(&src).expect("tree-walker runs"), want);
    assert_eq!(cmd_run(&src).expect("vm runs"), want, "vm");
    php_prints(&cmd_transpile(&src).expect("program transpiles"), &want);
}

/// The native legs print `expected`; there is no PHP for it, and transpiling names the type parameter.
fn refused(decls: &str, body: &str, expected: &str, param: &str) {
    let src = source(decls, body);
    let want = format!("{expected}\n");
    assert_eq!(cmd_treewalk(&src).expect("tree-walker runs"), want);
    assert_eq!(cmd_run(&src).expect("vm runs"), want, "vm");
    let lost = cmd_transpile(&src).expect_err(body);
    let says = format!("a class that extends a generic one does not say what its `{param}` is");
    assert!(lost.contains(&says), "{body}\n{lost}");
}

fn php_prints(text: &str, want: &str) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("phorj-heir-{}-{n}.php", std::process::id()));
    std::fs::write(&file, text).unwrap();
    let out = Command::new(php)
        .args(["-d", "display_errors=1", "-d", "error_reporting=-1"])
        .arg(&file)
        .output();
    let _ = std::fs::remove_file(&file);
    match out {
        Ok(out) => assert_eq!(String::from_utf8_lossy(&out.stdout), want, "php:\n{text}"),
        Err(e) => {
            let required = std::env::var("PHORJ_REQUIRE_PHP").as_deref() == Ok("1");
            assert!(!required, "php required but not found: {e}");
            eprintln!("SKIP php leg: php not found, set PHORJ_REQUIRE_PHP=1 to require it");
        }
    }
}

const PRICES: &str = "Prices p = new Prices(); p.add(10.5d); p.add(9.5d);";
const INTS: &str = "Ints i = new Ints(); i.add(10); i.add(9);";
const WORDS: &str = "Words w = new Words(); w.add(\"10\"); w.add(\"9\");";

#[test]
fn a_method_that_is_told_nothing_is_refused_where_another_call_was() {
    refused(BAG, &format!("{PRICES} p.show();"), "[10.5, 9.5]", "T");
    refused(
        BAG,
        &format!("{PRICES} if (p.rising()) {{ return; }} discard Debug.dump(1);"),
        "1",
        "T",
    );
    refused(
        TAB,
        "Names n = new Names(); n.put(\"7\"); n.show();",
        "{ \"7\" => 1 }",
        "K",
    );
    refused(
        TAB,
        "Names n = new Names(); n.put(\"7\"); discard Debug.dump(n.same());",
        "true",
        "K",
    );
    refused(
        TAB,
        "Names n = new Names(); n.put(true); discard Debug.dump(n.same());",
        "true",
        "K",
    );
}

/// Through the class above the one that was told, and the one below.
#[test]
fn a_class_between_is_the_same_instance() {
    refused(
        BAG,
        "Sale s = new Sale(); s.add(1.5d); Prices p = s; p.show();",
        "[1.5]",
        "T",
    );
    refused(
        BAG,
        "Sale s = new Sale(); Prices p = s; p.add(1.5d); s.show();",
        "[1.5]",
        "T",
    );
}

/// What the class says nothing of, read outside its methods.
#[test]
fn a_value_read_from_outside_is_refused_too() {
    refused(
        BAG,
        &format!("{PRICES} discard Debug.dump(p.all);"),
        "[10.5, 9.5]",
        "T",
    );
    refused(
        BAG,
        &format!("{PRICES} discard Debug.dump(p.first());"),
        "10.5",
        "T",
    );
    refused(
        TAB,
        "Names n = new Names(); n.put(\"7\"); discard Debug.dump(n.by);",
        "{ \"7\" => 1 }",
        "K",
    );
    refused(
        TAB,
        "Names n = new Names(); n.put(\"7\"); discard Debug.dump(n.keys());",
        "[\"7\"]",
        "K",
    );
    refused(
        TAB,
        "Names n = new Names(); n.put(\"7\"); discard Debug.dump(Map.keys(n.by));",
        "[\"7\"]",
        "K",
    );
    let heir = "class Own extends Bag { constructor() { parent.constructor(); } function mine(): void { discard Debug.dump(this.all); } }";
    refused(
        &format!("{BAG}\n{heir}"),
        "Own o = new Own(); o.add(1.5d); o.mine();",
        "[1.5]",
        "T",
    );
}

#[test]
fn what_php_holds_as_it_is_needs_no_word() {
    agree(
        BAG,
        &format!("{INTS} i.show(); discard Debug.dump(i.rising());"),
        "[10, 9]\nfalse",
    );
    agree(
        BAG,
        &format!("{WORDS} w.show(); discard Debug.dump(w.rising());"),
        "[\"10\", \"9\"]\ntrue",
    );
    agree(TAB, "Nums n = new Nums(); n.put(7); n.show(); discard Debug.dump(n.same()); discard Debug.dump(n.keys());", "{ 7 => 1 }\ntrue\n[7]");
    // Prices are there too, but no instance is both.
    agree(
        BAG,
        &format!("{PRICES} {INTS} i.show(); discard Debug.dump(i.rising());"),
        "[10, 9]\nfalse",
    );
    // The generic class itself is told where it is made.
    let whole = "Bag<decimal> b = new Bag(); b.add(1.5d); b.show();";
    agree(
        BAG,
        &format!("{whole} {INTS} i.show(); discard Debug.dump(i.all);"),
        "[1.5]\n[10, 9]\n[10, 9]",
    );
}

/// A string or a bool needs a word where it may be a map's key, which another class's map does not make it.
#[test]
fn a_string_is_not_refused_for_the_map_of_another_class() {
    let decls = |by: &str| {
        format!("import Core.Bound.Key;
open class Cell<T> {{ constructor() {{}} function add(T t): void {{ discard Debug.dump(t); }} }}
class Sub extends Cell {{ constructor() {{ parent.constructor(); }} }}
class Kept<T> extends Bare {{ function add(T t): void {{ discard Debug.dump(t); }} }}
open class Bare {{ constructor(public int n) {{}} }}
open class Keyed<T: Key> {{ constructor() {{}} function add(T t): void {{ discard Debug.dump([t => 1]); }} function via(T t): void {{ one([t]); two(t); }} }}
class Low extends Keyed {{ constructor() {{ parent.constructor(); }} }}
function one<T>(T t): void {{ discard Debug.dump(t); }}
function two<U: Key>(U u): void {{ one([u => 2]); }}
class Idx<K: Key, V> {{ constructor(public Map<K, V> m) {{}} }}
{by}")
    };
    let main = "discard Debug.dump(new Idx([\"7\" => 1]));";
    let shown = "Idx { m: { \"7\" => 1 } }";
    for (v, text, t) in [
        ("\"a\"", "\"a\"", "string"),
        ("true", "true", "bool"),
        ("7", "7", "int"),
        ("[\"a\"]", "[\"a\"]", "List<string>"),
    ] {
        agree(
            &decls(""),
            &format!("{main} new Sub().add({v}); Kept<{t}> k = new Kept(1); k.add({v});"),
            &format!("{shown}\n{text}\n{text}"),
        );
    }
    refused(
        &decls(""),
        &format!("{main} new Sub().add([\"7\" => 1]);"),
        &format!("{shown}\n{{ \"7\" => 1 }}"),
        "T",
    );
    refused(&decls(""), "new Low().add(\"7\");", "{ \"7\" => 1 }", "T");
    refused(
        &decls(""),
        "new Low().via(\"7\");",
        "[\"7\"]\n{ \"7\" => 2 }",
        "T",
    );
    agree(&decls(""), "new Low().add(7);", "{ 7 => 1 }");
}

/// A box a parent makes keeps a decimal nobody prints: a dump of something else asks for no word.
#[test]
fn what_no_dump_prints_needs_no_word() {
    let decls = "class Box<T> { constructor(public T v) {} }
open class Holds<T> { public Box<T> b; constructor(T v) { this.b = new Box(v); } }
class Heir<T> extends Holds { constructor(T v) { parent.constructor(v); } }
open class Wraps<T> { constructor(public T v) {} function wrap(T t): Box<T> { return new Box(t); } }
class Wrapper<T> extends Wraps { constructor(T v) { parent.constructor(v); } }";
    let holds = "Heir<decimal> k = new Heir(1.5d);";
    agree(
        decls,
        &format!("{holds} discard k; discard Debug.dump(\"n\");"),
        "\"n\"",
    );
    refused(
        decls,
        &format!("{holds} discard Debug.dump(k.b);"),
        "Box { v: 1.5 }",
        "T",
    );
    let wraps = "Wrapper<decimal> k = new Wrapper(1.5d); Box<decimal> b = k.wrap(2.5d);";
    agree(decls, &format!("{wraps} discard Debug.dump(b.v);"), "2.5");
    refused(
        decls,
        &format!("{wraps} discard Debug.dump(b);"),
        "Box { v: 2.5 }",
        "T",
    );
}

/// `this` in a trait is an instance of any class that uses it, or of one below.
#[test]
fn an_instance_a_trait_prints_keeps_its_types() {
    let decls = "trait Says { function say(): void { discard Debug.dump(this); one([this]); } }
function one<T>(T x): void { discard Debug.dump(x); }
open class A<T> { use Says; constructor(public T q) {} }
class B<T> { use Says; constructor(public T q) {} }
class Low<T> extends A { constructor(public T own) { parent.constructor(own); } }";
    agree(
        decls,
        "new A(1.5d).say(); new B(\"1.5\").say(); new Low(2.5d).say();",
        "A { q: 1.5 }\n[A { q: 1.5 }]\nB { q: \"1.5\" }\n[B { q: \"1.5\" }]\nLow { own: 2.5, q: 2.5 }\n[Low { own: 2.5, q: 2.5 }]",
    );
}

/// The method that prints is found through an interface, and the value through a hook.
#[test]
fn an_interface_and_a_hook_are_followed() {
    let decls = "interface Shown { function show(): void; }
open class Cell<T> implements Shown { mutable T? v = null; constructor() {} function put(T x): void { this.v = x; }
  T? cur { get => this.v; } function show(): void { discard Debug.dump(this.cur); } }
class Sub extends Cell { constructor() { parent.constructor(); } }";
    refused(
        decls,
        "Sub s = new Sub(); s.put(1.50d); Shown h = s; h.show();",
        "1.50",
        "T",
    );
    refused(
        decls,
        "Sub s = new Sub(); s.put(1.50d); s.show();",
        "1.50",
        "T",
    );
    agree(
        decls,
        "Sub s = new Sub(); s.put(7); Shown h = s; h.show();",
        "7",
    );
}

/// What a call says is true of its arguments, not of what another call has put in the instance.
#[test]
fn calls_that_disagree_say_nothing_of_the_instance() {
    let decls = "open class Cell<T> { mutable T? v = null; constructor() {} function put(T t): void { this.v = t; }
  function both(T o): void { discard Debug.dump([o]); discard Debug.dump(this.v); } function echo(T o): void { discard Debug.dump(o); }
  function swap(T o): void { this.v = o; discard Debug.dump(o); } }
class Sub extends Cell { constructor() { parent.constructor(); } }";
    let put = "Sub s = new Sub(); s.put(1.5d);";
    refused(decls, &format!("{put} s.both(7);"), "[7]\n1.5", "T");
    refused(
        decls,
        &format!("{put} s.both(b\"x\");"),
        "[b\"78\"]\n1.5",
        "T",
    );
    agree(
        decls,
        &format!("{put} s.echo(7); s.echo(\"x\");"),
        "7\n\"x\"",
    );
    // What only sets a field reads nothing of the instance.
    agree(decls, &format!("{put} s.swap(7);"), "7");
}
