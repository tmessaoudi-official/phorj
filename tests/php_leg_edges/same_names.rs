//! A package that declares and uses types named like the injected ones, and variants named alike.

use phorj::{cli, loader};
use std::path::{Path, PathBuf};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("phorj_same_names_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().expect("a parent")).expect("mkdir");
    std::fs::write(p, text).expect("write");
}

#[test]
fn injected_types_work_inside_a_named_package() {
    let d = dir("injected");
    write(&d, "src/main.phg", MAIN);
    write(&d, "src/Acme/Vault.phg", VAULT);
    write(
        &d,
        "src/Acme/Shade.phg",
        "package Acme;\n\nenum Shade { Dark, Light }\n",
    );
    write(
        &d,
        "src/Other/ShadeDark.phg",
        "package Other;\n\nclass ShadeDark { constructor(public int n) {} }\n",
    );
    let unit = loader::load(&d.join("src/main.phg")).expect("loads");
    assert_eq!(cli::treewalk_program(&unit).expect("tree-walker"), WANT);
    assert_eq!(cli::run_program(&unit).expect("VM"), WANT);
    let php = cli::transpile_program(&unit.program, &unit.diag_src).expect("transpiles");
    if let Some(got) = crate::php_run(&php) {
        assert_eq!(got, (WANT.to_string(), String::new(), true));
    }
    let _ = std::fs::remove_dir_all(&d);
}

const MAIN: &str = r#"package Main;

import Core.Output;
import Core.Reflection;
import Core.Secret;
import Core.Json;
import Core.Option;
import Core.Result;
import Core.Regex;
import Acme.Shade;
import Acme.Vault;
import Other.ShadeDark;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Vault v = new Vault(new Secret("x"), new Json.Int(3));
    Output.printLine("{v.k(v.key).expose()} {v.shape()} {v.un()}");
    Option<int> o = v.o(new Option.Some(1));
    Result<int, string> r = v.r(new Result.Success(2));
    Regex re = v.re(Regex.compile("b+"));
    Output.printLine(v.m(Regex.first(re, "abbc")));
    Output.printLine("{Reflection.className(o) ?? "?"} {Reflection.className(r) ?? "?"} {Reflection.className(re) ?? "?"} {Reflection.className(v) ?? "?"}");
    Output.printLine("{Regex.find(Vault.pat, "baa") ?? "-"}");
    Shade s = new Shade.Dark();
    Output.printLine("{Reflection.className(s) ?? "?"}");
    Output.printLine("{Reflection.className(new ShadeDark(1)) ?? "?"}");
}
"#;

const VAULT: &str = r#"package Acme;

import Core.Secret;
import Core.Json;
import Core.Option;
import Core.Result;
import Core.Regex;

class Vault {
    constructor(public Secret<string> key, public Json j) {}
    function k(Secret<string> s): Secret<string> { return s; }
    function o(Option<int> x): Option<int> { return x; }
    function some(int x): Option<int> { return new Option.Some(x); }
    function r(Result<int, string> x): Result<int, string> { return x; }
    function re(Regex x): Regex { return x; }
    function m(RegexMatch? x): string { if (var y = x) { return y.full(); } return "-"; }
    function shape(): string { return match (this.j) { Json.Int(n) => "int {n}", default => "other" }; }
    function un(): int { return match (this.some(4)) { Option.Some(n) => n, Option.None() => 0 }; }
    static Regex pat = Regex.compile("a+");
}
"#;

const WANT: &str = r#"x int 3 4
bb
Some Success Regex Acme\Vault
aa
Dark
Other\ShadeDark
"#;
