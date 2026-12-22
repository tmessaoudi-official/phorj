//! When a field's constant initializer applies (DEC-834): before any constructor of the chain, as a
//! PHP property default does. A computed one keeps its place, and so does a hooked field's.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
";

/// `want` on both engines and under PHP. Returns the generated PHP.
fn prints(program: &str, want: &str) -> String {
    let src = format!("{HEAD}{program}\n");
    assert_eq!(cmd_treewalk(&src).expect("tree-walker"), want, "{program}");
    assert_eq!(cmd_run(&src).expect("VM"), want, "{program}");
    let code = cmd_transpile(&src).expect("transpiles");
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return code;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    // The toolchain image's `php -n` has bcmath already, and says so when it is loaded twice.
    let has = Command::new(&php)
        .args(["-n", "-r", "exit(extension_loaded('bcmath') ? 0 : 1);"])
        .status()
        .is_ok_and(|s| s.success());
    let mut args = vec!["-n", "-d", "display_errors=1"];
    if !has {
        args.extend(["-d", "extension=bcmath"]);
    }
    args.push("-r");
    let body = code.trim_start_matches("<?php").to_string();
    match Command::new(&php).args(args).arg(&body).output() {
        Ok(o) => assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            want,
            "PHP: {o:?}\n{body}"
        ),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found: {e}"
        ),
    }
    code
}

#[test]
fn a_set_hook_s_write_survives_the_constants() {
    prints(
        r#"open class Animal { constructor(public mutable string name) {} }
        class Dog extends Animal { mutable string last = "none"; string name { get => "hooked"; set(string v) { this.last = v; } } }
        #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(new Dog("rex").last); }"#,
        "rex\n",
    );
}

#[test]
fn every_kind_of_constant_is_there_first() {
    prints(
        r#"import Core.List;
        open class Animal { constructor(public mutable string name) {} }
        trait Log { mutable List<string> log = new List<string>(); }
        class Dog extends Animal { use Log; mutable Map<string, int> seen = ["a" => 1]; mutable decimal d = -1.50d; mutable int? n = null; mutable int k = -3; mutable bytes b = b"x";
         string name { get => "hooked"; set(string v) { List<string> l = this.log; this.log = l.append(v); mutable Map<string, int> m = this.seen; m[v] = 2; this.seen = m; this.d = this.d + 1d; this.n = 4; this.k = this.k - 1; } } }
        #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog("rex"); Output.printLine("{d.log.length()} {d.seen["rex"]} {d.d} {d.n ?? 0} {d.k}"); }"#,
        "1 2 -0.50 4 -4\n",
    );
}

#[test]
fn a_forwarding_constructor_finds_them_set() {
    prints(
        r#"open class Animal { mutable string last = "none"; mutable int c = 1; constructor(public mutable string name) { this.c = this.c + 1; } }
        class Dog extends Animal { mutable int own = 5; constructor(string n) { this.own = this.own + this.c; parent.constructor(n); this.own = this.own + this.c; } string name { get => "h"; set(string v) { this.last = v; } } }
        #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog("rex"); Output.printLine("{d.last} {d.c} {d.own}"); }"#,
        "rex 2 8\n",
    );
}

#[test]
fn a_hooked_field_s_constant_still_goes_through_its_hook() {
    prints(
        r#"open class A { mutable string tag = "t"; mutable int n = 1; }
        class B extends A { mutable string seen = "-"; string tag { get => "h"; set(string v) { this.seen = this.seen + v; } } }
        #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine("{b.seen} {b.n} {b.tag}"); }"#,
        "-t 1 h\n",
    );
}

#[test]
fn a_field_declared_again_takes_its_own() {
    prints(
        r#"open class A { mutable int n = 1; mutable int m = 1; }
        class B extends A { mutable int n = 2; constructor(public mutable int m) {} }
        class C extends A { mutable int n = 3; }
        #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(9); C c = new C(); Output.printLine("{b.n} {b.m} {c.n} {c.m}"); }"#,
        "2 9 3 1\n",
    );
}

#[test]
fn a_class_s_constant_wins_over_its_trait_s() {
    prints(
        r#"trait V { mutable int n = 1; function vn(): int { return this.n; } }
        class B { use V; mutable int n = 2; }
        #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine("{b.n} {b.vn()}"); }"#,
        "2 2\n",
    );
}

#[test]
fn two_traits_with_one_field() {
    prints(
        r#"trait V { mutable int n = 1; } trait W { mutable int n = 2; }
        class B { use V; use W; }
        #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine("{b.n}"); }"#,
        "2\n",
    );
}

#[test]
fn several_parents_start_from_all_constants() {
    prints(
        r#"import Core.List;
        open class Base { mutable int b = 7; mutable List<int> xs = [1, 2]; }
        open class L extends Base { mutable int l = 1; } open class R extends Base { mutable int r = 2; int s = this.r + 1; }
        class M extends L, R { mutable int m = 3; }
        #[Entry(kind: EntryKind.Cli)] function main(): void { M m = new M(); m.b = 8; Output.printLine("{m.b} {m.l} {m.r} {m.s} {m.m} {m.xs.length()} {new M().b} {new L().b} {new R().s}"); }"#,
        "8 1 2 3 3 2 7 7 3\n",
    );
}

#[test]
fn a_field_of_a_parent_declared_again_beside_another() {
    prints(
        r#"open class L { mutable int l = 1; } open class R { mutable int r = 2; }
        class M extends L, R { mutable int l = 3; }
        #[Entry(kind: EntryKind.Cli)] function main(): void { M m = new M(); Output.printLine("{m.l} {m.r}"); }"#,
        "3 2\n",
    );
}

#[test]
fn two_private_fields_of_one_name() {
    prints(
        r#"open class A { private mutable int n = 1; function an(): int { this.n = this.n + 1; return this.n; } }
        class B extends A { mutable int n = 5; }
        #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine("{b.an()} {b.n}"); }"#,
        "2 5\n",
    );
}

#[test]
fn an_immutable_field_and_a_changed_copy() {
    prints(
        r#"class B { int n = 5; string s = "a$b"; float f = 1.0; }
        #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); var c = b with { n = 6 }; Output.printLine("{b.n} {c.n} {b.s} {b.f}"); }"#,
        "5 6 a$b 1\n",
    );
}

#[test]
fn an_error_class_with_a_constant() {
    prints(
        r#"class BadError implements Error { mutable int hits = 0; constructor(public string message) {} }
        #[Entry(kind: EntryKind.Cli)] function main(): void { BadError b = new BadError("x"); b.hits = b.hits + 1; Output.printLine("{b.hits} {b.message}"); }"#,
        "1 x\n",
    );
}

#[test]
fn a_generic_class_starts_empty() {
    prints(
        r#"import Core.List;
        class Box<T> { mutable List<T> items = new List<T>(); mutable T? last = null; function add(T x): void { this.items = this.items.append(x); this.last = x; } }
        #[Entry(kind: EntryKind.Cli)] function main(): void { Box<int> b = new Box(); b.add(3); Output.printLine("{b.items.length()} {b.last ?? 0}"); }"#,
        "1 3\n",
    );
}

#[test]
fn a_computed_initializer_keeps_its_place() {
    let php = prints(
        r#"open class A { constructor(public mutable int a) {} }
        class B extends A { mutable int b = this.a + 1; mutable int c = 4; }
        #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(1); Output.printLine("{b.b} {b.c}"); }"#,
        "2 4\n",
    );
    assert!(php.contains("int $c = 4;"), "{php}");
    assert!(php.contains("int $b;"), "{php}");
}
