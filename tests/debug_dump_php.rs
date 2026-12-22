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
    static NEXT: AtomicUsize = AtomicUsize::new(0);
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
    let text = cmd_transpile(&src).expect("program transpiles");
    let Some(php) = php_bin() else { return };
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("phorj-dump-{}-{n}.php", std::process::id()));
    std::fs::write(&file, &text).unwrap();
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
