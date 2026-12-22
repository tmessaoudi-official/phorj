//! Calls through a function value whose type only the checker knows, `parent.m(…)?`, and element
//! writes: every leg prints the same, and an element that is not there is never added.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.List;
class BadError implements Error { constructor(public string message) {} }
";

fn program(types: &str, main: &str) -> String {
    format!("{HEAD}{types}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {main} }}\n")
}

/// What PHP prints for `src`, and whether it ended well. `None` when there is no PHP to ask.
fn php(src: &str) -> Option<(String, bool)> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let code = cmd_transpile(src).expect("transpiles");
    let code = code.trim_start_matches("<?php").to_string();
    let args = ["-n", "-d", "display_errors=stderr", "-r"];
    match Command::new(&php).args(args).arg(&code).output() {
        Ok(o) => Some((
            String::from_utf8_lossy(&o.stdout).into_owned(),
            o.status.success(),
        )),
        Err(e) => {
            assert!(
                std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
                "php required but not found: {e}"
            );
            None
        }
    }
}

fn agrees(types: &str, main: &str, want: &str) {
    let src = program(types, main);
    assert_eq!(cmd_treewalk(&src).expect("tree-walker"), want, "{main}");
    assert_eq!(cmd_run(&src).expect("VM"), want, "{main}");
    if let Some((out, ok)) = php(&src) {
        assert_eq!((out.as_str(), ok), (want, true), "PHP: {main}");
    }
}

/// `main` faults on every leg after printing `before`.
fn faults(types: &str, main: &str, before: &str, fault: &str) {
    let src = program(types, main);
    for (leg, r) in [("tree-walker", cmd_treewalk(&src)), ("VM", cmd_run(&src))] {
        let e = r.expect_err(leg);
        assert!(e.contains(fault), "{leg}: {e}");
    }
    if let Some((out, ok)) = php(&src) {
        assert_eq!((out.as_str(), ok), (before, false), "PHP: {main}");
    }
}

const SOURCES: &str = "
interface Source { function get(): (int) => int; function all(): List<(int) => int>; }
class Plus implements Source {
  constructor(private int by) {}
  function get(): (int) => int { return function(int a) => a + this.by; }
  function all(): List<(int) => int> { return [this.get(), this.get()]; }
}
class Box<T> { constructor(private T v) {} function take(): T { return this.v; } function maybe(): T? { return this.v; } }
";

#[test]
fn a_function_value_from_an_interface_or_a_generic_method_is_called() {
    let cases = [
        ("Source s = new Plus(1); var g = s.get(); Output.printLine(\"{g(9) + 1}\");", "11\n"),
        ("Source s = new Plus(2); var gs = s.all(); var g = gs[1]; Output.printLine(\"{g(9) + 1}\");", "12\n"),
        ("Box<(int) => int> b = new Box(function(int a) => a * 2); var g = b.take(); Output.printLine(\"{g(4) + 1}\");", "9\n"),
        ("Box<(int) => int> b = new Box(function(int a) => a * 3); if (var g = b.maybe()) { Output.printLine(\"{g(4) + 1}\"); }", "13\n"),
        ("Source s = new Plus(5); Output.printLine(\"{s.get()(1) + 1}\");", "7\n"),
    ];
    for (main, want) in cases {
        agrees(SOURCES, main, want);
    }
}

#[test]
fn a_parent_call_propagates_its_throws() {
    let types = "
open class A { open function m(int n): int throws BadError { if (n > 1) { throw new BadError(\"big\"); } return n; } }
class B extends A {
  function m(int n): int throws BadError { return parent.m(n)? + 10; }
  function twice(): int throws BadError { int a = parent.m(parent.m(1)?)?; return a; }
}";
    let main = "B b = new B(); try { Output.printLine(\"{b.m(1)} {b.twice()}\"); discard b.m(2); } catch (BadError e) { Output.printLine(e.message); }";
    agrees(types, main, "11 1\nbig\n");
    let bare = "
open class A { open function m(): int throws BadError { return 1; } }
class B extends A { function m(): int { return parent.m()?; } }";
    let e = cmd_check(&program(bare, "")).expect_err("the caller declares no throws");
    assert!(
        e.contains("E-CALL-UNHANDLED") && e.contains("`?` propagates `BadError`"),
        "{e}"
    );
}

const GRID: &str = "
function say(string s, int n): int { Output.print(\"{s} \"); return n; }
";

#[test]
fn an_element_write_in_range_lands_on_every_leg() {
    let cases = [
        ("mutable List<int> xs = [1, 2, 3]; xs[0] = 7; xs[2] = 9; Output.printLine(\"{xs[0]} {xs[1]} {xs[2]} {List.length(xs)}\");", "7 2 9 3\n"),
        ("mutable List<List<int>> g = [[1], [2, 3]]; List<int> kept = g[1]; g[1][1] = 8; Output.printLine(\"{g[1][1]} {kept[1]}\");", "8 3\n"),
        ("mutable Map<string, List<int>> m = [\"a\" => [1, 2]]; m[\"a\"][0] = 5; m[\"b\"] = [4]; Output.printLine(\"{m[\"a\"][0]} {m[\"b\"][0]}\");", "5 4\n"),
        ("mutable List<Map<string, int>> l = [[\"a\" => 1]]; l[0][\"b\"] = 2; Output.printLine(\"{l[0][\"b\"]}\");", "2\n"),
        ("mutable List<int> xs = [0, 0, 0]; for (mutable int i = 0; i < 3; xs[i - 1] = i) { i += 1; } Output.printLine(\"{xs[0]} {xs[2]}\");", "1 3\n"),
        ("mutable List<int> xs = [1]; List<int> ys = xs; xs[0] = 2; Output.printLine(\"{xs[0]} {ys[0]}\");", "2 1\n"),
    ];
    for (main, want) in cases {
        agrees(GRID, main, want);
    }
}

#[test]
fn an_element_write_out_of_range_faults_on_every_leg() {
    let oob = "list index out of range";
    let cases = [
        ("mutable List<int> xs = [1, 2, 3]; xs[7] = 1; Output.printLine(\"added\");", "", oob),
        ("mutable List<int> xs = [1, 2, 3]; xs[3] = 1; Output.printLine(\"added\");", "", oob),
        ("mutable List<int> xs = [1, 2, 3]; xs[-1] = 1; Output.printLine(\"added\");", "", oob),
        ("mutable List<int> xs = [1]; xs[say(\"i\", 4)] = say(\"v\", 1); Output.printLine(\"added\");", "i v ", oob),
        ("mutable List<List<int>> g = [[1]]; g[3][0] = 1; Output.printLine(\"added\");", "", oob),
        ("mutable List<List<int>> g = [[1]]; g[0][1] = 1; Output.printLine(\"added\");", "", oob),
        ("mutable Map<string, List<int>> m = [\"a\" => [1]]; m[\"b\"][0] = 1; Output.printLine(\"added\");", "", "map key not found"),
        ("mutable List<List<int>> g = [[1]]; try { g[3][0] = 1; } finally { Output.printLine(\"{List.length(g)}\"); }", "1\n", oob),
    ];
    for (main, before, fault) in cases {
        faults(GRID, main, before, fault);
    }
}

/// Every alias is replaced by its type however long the chain; past 64 the last name stayed in the
/// program, so the VM refused `x + 1` and PHP looked for a class of that name.
#[test]
fn an_alias_chain_of_any_length_is_replaced() {
    let chain: String = (1..90)
        .map(|i| format!("type A{i} = A{};\n", i - 1))
        .collect();
    agrees(
        &format!("type A0 = int;\n{chain}function f(A89 x): A89 {{ return x + 1; }}"),
        "A89 y = 3; Output.printLine(\"{f(y) + 1}\");",
        "5\n",
    );
}
