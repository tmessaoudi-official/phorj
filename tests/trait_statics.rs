//! What `T.s` means when `T` is a trait (DEC-612): inside the trait's own body, the using class's own
//! copy; anywhere else, nothing, so it is refused.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
";

/// `body` runs in `main`; both engines and PHP print `want`.
fn prints(decls: &str, body: &str, want: &str) {
    let src = format!(
        "{HEAD}{decls}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n"
    );
    assert_eq!(cmd_treewalk(&src).expect("tree-walker"), want, "{decls}");
    assert_eq!(cmd_run(&src).expect("VM"), want, "{decls}");
    let code = cmd_transpile(&src).expect("transpiles");
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let args = ["-n", "-d", "display_errors=1", "-r"];
    let body = code.trim_start_matches("<?php").to_string();
    match Command::new(&php).args(args).arg(&body).output() {
        Ok(o) => assert_eq!(String::from_utf8_lossy(&o.stdout), want, "{o:?}\n{body}"),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found: {e}"
        ),
    }
}

const TWO: &str = "open class U { use T; } class W { use T; } class V extends U { }";

#[test]
fn a_traits_own_body_reads_and_writes_the_using_classs_copy() {
    prints(
        &format!(
            "trait T {{ static mutable int s = 0; function bump(): int {{ T.s = T.s + 1; T.s += 1; return T.s; }} }} {TWO}"
        ),
        "U u = new U(); discard u.bump(); discard u.bump(); discard new W().bump(); Output.printLine(\"{U.s} {W.s} {V.s} {new V().bump()} {U.s}\");",
        "4 2 4 6 6\n",
    );
}

#[test]
fn a_lambda_a_static_method_an_initializer_and_a_hook_read_it_too() {
    prints(
        &format!(
            "trait T {{
  static mutable int s = 5;
  static int next = T.s + 1;
  public int start = T.s;
  static function read(): int {{ return T.s; }}
  function later(): int {{ var f = function(): int => T.s + 1; return f(); }}
  int twice {{ get => T.s * 2; }}
}} {TWO}"
        ),
        "U.s = 7; Output.printLine(\"{U.read()} {W.read()} {new U().later()} {new W().later()} {U.next} {new U().start} {new W().start} {new U().twice}\");",
        "7 5 8 6 6 7 5 14\n",
    );
}

#[test]
fn a_constant_and_a_static_method_follow_the_same_rule() {
    prints(
        &format!(
            "trait T {{
  const int MAX = 4;
  static function one(): int {{ return 1; }}
  static function pick(int a): string {{ return \"int {{a}}\"; }}
  static function pick(string a): string {{ return \"string {{a}}\"; }}
  function all(): string {{ return \"{{T.MAX}} {{T.one()}} {{T.pick(2)}} {{T.pick(\\\"x\\\")}}\"; }}
}} {TWO}"
        ),
        "Output.printLine(new U().all()); Output.printLine(new W().all()); Output.printLine(new V().all());",
        "4 1 int 2 string x\n4 1 int 2 string x\n4 1 int 2 string x\n",
    );
}

#[test]
fn a_private_static_and_a_class_with_its_own_private_names_agree() {
    prints(
        "trait T { private static mutable int s = 1; private int n = 2; function sum(): int { T.s += this.n; return T.s; } }
open class U { use T; } class V extends U { private int n = 40; function mine(): int { return this.n; } }",
        "V v = new V(); discard v.sum(); Output.printLine(\"{v.sum()} {v.mine()}\");",
        "5 40\n",
    );
}

#[test]
fn outside_the_traits_body_the_class_is_named() {
    let t = "trait T { public static mutable int s = 1; const int MAX = 4; static function one(): int { return 1; } }";
    for (decls, body) in [
        ("class U { use T; }", "Output.printLine(\"{T.s}\");"),
        ("class U { use T; }", "T.s = 3;"),
        ("class U { use T; }", "T.s += 3;"),
        ("class U { use T; }", "Output.printLine(\"{T.MAX}\");"),
        ("class U { use T; }", "Output.printLine(\"{T.one()}\");"),
        ("class U { use T; function g(): int { return T.s; } }", ""),
    ] {
        let src = format!(
            "{HEAD}{t} {decls}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n"
        );
        let e = cmd_check(&src).expect_err(&src);
        assert!(
            e.contains("E-TRAIT-STATIC") && e.contains("`U."),
            "{src}\n{e}"
        );
    }
    let none = format!(
        "{HEAD}{t}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{T.s}}\"); }}\n"
    );
    let e = cmd_check(&none).expect_err("no user");
    assert!(e.contains("use `T` in a class"), "{e}");
}
