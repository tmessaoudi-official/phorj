//! A type parameter in a parameter of an interface or a parent class has no PHP hint but `mixed`, and PHP
//! refuses a method that takes less than the one above it: the file must load, and print the same.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
interface Comp<T> { function cmp(T o): int; }
";

fn agrees(name: &str, decl: &str, body: &str, want: &str) {
    let src =
        format!("{HEAD}{decl}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n");
    assert_eq!(cmd_run(&src).expect(name), want, "{name}: vm");
    assert_eq!(cmd_treewalk(&src).expect(name), want, "{name}: tree-walker");
    let php = cmd_transpile(&src).expect(name);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let dir = std::env::temp_dir().join(format!("phorj_wide_params_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.php"));
    std::fs::write(&file, php).unwrap();
    let bin = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    match std::process::Command::new(bin).arg(&file).output() {
        Ok(out) => assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{name}: php"),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").is_err(),
            "{name}: no php: {e}"
        ),
    }
}

#[test]
fn a_method_takes_what_its_interface_takes() {
    for (name, decl, body, want) in [
        (
            "class",
            "class V implements Comp<int> { public function cmp(int o): int { return o + 1; } }",
            "Output.printLine(\"{new V().cmp(3)}\");",
            "4\n",
        ),
        (
            "child",
            "open class V implements Comp<int> { open public function cmp(int o): int { return o + 1; } }
class W extends V { public function cmp(int o): int { return o * 2; } }",
            "V v = new W(); Output.printLine(\"{v.cmp(3)} {new V().cmp(3)}\");",
            "6 4\n",
        ),
        (
            "inherited",
            "open class V { open public function cmp(int o): int { return o + 1; } }
class W extends V implements Comp<int> { }
class X extends V { public function cmp(int o): int { return o * 2; } }",
            "Output.printLine(\"{new W().cmp(3)} {new X().cmp(3)}\");",
            "4 6\n",
        ),
        (
            "trait",
            "trait T { public function cmp(string o): int { Output.printLine(o); return 1; } }
class V implements Comp<string> { use T; }",
            "Output.printLine(\"{new V().cmp(\"a\")}\");",
            "a\n1\n",
        ),
        (
            "two_interfaces",
            "interface Loud { function cmp(int o): int; }
class V implements Comp<int>, Loud { public function cmp(int o): int { return o + 1; } }",
            "Loud v = new V(); Comp<int> w = new V(); Output.printLine(\"{v.cmp(3)} {w.cmp(1)}\");",
            "4 2\n",
        ),
        (
            "two_parents",
            "open class V implements Comp<int> { open public function cmp(int o): int { return o + 1; } }
open class N { open public function n(): int { return 7; } }
class W extends V, N { public function cmp(int o): int { return o * 2; } }",
            "V v = new W(); Output.printLine(\"{v.cmp(3)} {new W().n()}\");",
            "6 7\n",
        ),
        (
            "second_position",
            "interface Store<K, V> { function put(string at, K k, V v): int; }
class M implements Store<int, bool> {
  public function put(string at, int k, bool v): int { return if (v) { k + 1 } else { 0 }; }
}",
            "Store<int, bool> m = new M(); Output.printLine(\"{m.put(\"x\", 2, true)}\");",
            "3\n",
        ),
    ] {
        agrees(name, decl, body, want);
    }
}

/// The hint stays where nothing above asks for more.
#[test]
fn an_unrelated_method_keeps_its_hint() {
    let src = format!(
        "{HEAD}class V {{ public function cmp(int o): int {{ return o; }} }}
class W implements Comp<int> {{ public function cmp(int o): int {{ return o; }} }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{new V().cmp(1)}}{{new W().cmp(1)}}\"); }}\n"
    );
    let php = cmd_transpile(&src).expect("transpiles");
    assert_eq!(php.matches("function cmp(int $o)").count(), 1, "{php}");
    assert_eq!(php.matches("function cmp(mixed $o)").count(), 2, "{php}");
}
