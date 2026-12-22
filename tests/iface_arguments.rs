//! A class implements a generic interface with one set of type arguments, and keeps them wherever its
//! value flows: behind `?`, in a union, in an intersection, through a parent class. A name in an
//! `implements` or `extends` list stands there once, and the name a `rename` gives follows the rule of
//! every method name.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
class BadError implements Error { constructor(public string message) {} }
class OtherError implements Error { constructor(public string message) {} }
interface Source<T> { function get(): T; }
interface Named { function label(): string; }
class Five implements Source<int>, Named {
  public function get(): int { return 5; }
  public function label(): string { return \"five\"; }
}
class Word implements Source<string>, Named {
  public function get(): string { return \"w\"; }
  public function label(): string { return \"word\"; }
}
";

fn refused(name: &str, body: &str, needle: &str) {
    let src = format!("{HEAD}{body}");
    let err = cmd_check(&src).expect_err(name);
    assert!(err.contains(needle), "{name}: expected `{needle}`: {err}");
}

/// Both engines print `want`, and so does PHP when it is there.
fn agrees(name: &str, body: &str, want: &str) {
    let src = format!("{HEAD}{body}");
    assert_eq!(cmd_run(&src).expect(name), want, "{name}: vm");
    assert_eq!(cmd_treewalk(&src).expect(name), want, "{name}: tree-walker");
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = cmd_transpile(&src).expect(name);
    let dir = std::env::temp_dir().join(format!("phorj_iface_args_{}", std::process::id()));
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

const MAIN: &str = "#[Entry(kind: EntryKind.Cli)] function main(): void {";

#[test]
fn a_class_keeps_its_interface_arguments_at_every_depth() {
    for (name, decl, call) in [
        (
            "optional",
            "function f(Source<string>? s): string { return \"x\"; }",
            "f(new Five())",
        ),
        (
            "both",
            "function f(Source<string>? s): string { return \"x\"; }",
            "f(maybe())",
        ),
        (
            "into_union",
            "function f(Source<string> | int s): string { return \"x\"; }",
            "f(new Five())",
        ),
        (
            "from_union",
            "function f(Source<string> s): string { return \"x\"; }",
            "f(either())",
        ),
        (
            "into_and",
            "function f(Source<string> & Named s): string { return \"x\"; }",
            "f(new Five())",
        ),
        (
            "from_and",
            "function f(Source<string> s): string { return \"x\"; }",
            "f(both())",
        ),
    ] {
        let body = format!(
            "function maybe(): Five? {{ return new Five(); }}
function either(): Five | Word {{ return new Five(); }}
function both(): Five & Named {{ return new Five(); }}
{decl}
{MAIN} Output.printLine({call}); }}
"
        );
        refused(name, &body, "expects");
    }
    refused(
        "field",
        &format!(
            "class Holder {{ public mutable Source<string>? s = null; }}
{MAIN} Holder h = new Holder(); h.s = new Five(); }}
"
        ),
        "Source<string>?",
    );
    refused(
        "override",
        &format!(
            "open class A {{ open function m(): Source<string>? {{ return null; }} }}
class B extends A {{ function m(): Five? {{ return new Five(); }} }}
{MAIN} Output.printLine(\"x\"); }}
"
        ),
        "E-OVERRIDE-SIG",
    );
    refused(
        "checked_error",
        &format!(
            "interface Reader<T, E> {{ function read(): T throws E; }}
class R implements Reader<int, BadError> {{ function read(): int throws BadError {{ throw new BadError(\"z\"); }} }}
function f(Reader<int, OtherError>? r): int {{ return 0; }}
{MAIN} Output.printLine(\"{{f(new R())}}\"); }}
"
        ),
        "expects",
    );
    // An interface that extends a generic one says no arguments (DEC-856).
    refused(
        "middle",
        &format!(
            "interface Mid<T> extends Source {{ function get(): T; }}
class M implements Mid<int> {{ public function get(): int {{ return 5; }} }}
function f(Source<string>? s): string {{ return \"x\"; }}
{MAIN} Output.printLine(f(new M())); }}
"
        ),
        "expects",
    );
    // `extends` names a generic parent without its arguments: a call cannot learn them (DEC-856).
    refused(
        "unsaid",
        &format!(
            "open class Base<T> implements Source<T> {{ constructor(protected T v) {{}} open public function get(): T {{ return this.v; }} }}
class Sub extends Base {{ }}
function first<T>(Source<T> s): T {{ return s.get(); }}
{MAIN} discard first(new Sub(3)); }}
"
        ),
        "expects `Source<T>`",
    );
}

#[test]
fn the_right_arguments_pass_at_every_depth() {
    agrees(
        "deep",
        &format!(
            "open class Base<T> implements Source<T> {{ constructor(protected T v) {{}} open public function get(): T {{ return this.v; }} }}
function opt(Source<int>? s): int {{ if (var q = s) {{ return q.get() + 1; }} return 0; }}
function one(Source<int> | string s): int {{ return match (s) {{ string t => 0, Source q => 9 }}; }}
function two(Source<int> & Named s): string {{ return \"{{s.get() + 1}} {{s.label()}}\"; }}
function first<T>(Source<T> s): T {{ return s.get(); }}
function firstOf<T>(Source<T>? s, T other): T {{ if (var q = s) {{ return q.get(); }} return other; }}
function asked<T: Named>(T? n): string {{ return shown(n); }}
function shown(Named? n): string {{ if (var q = n) {{ return q.label(); }} return \"none\"; }}
{MAIN}
  Output.printLine(\"{{opt(new Five())}} {{opt(null)}} {{opt(new Base(7))}} {{one(new Five())}} {{two(new Five())}}\");
  int n = first(new Five()) + firstOf(new Five(), 1);
  Output.printLine(\"{{n}} {{first(new Word())}} {{asked(new Word())}} {{asked(new Five())}}\");
}}
"
        ),
        "6 0 8 9 6 five\n10 w word five\n",
    );
}

#[test]
fn a_loop_reads_the_iterator_a_parent_implements() {
    let up = "import Core.IteratorModule.Iterator;
open class Up implements Iterator<int> {
  private mutable int i = 0;
  open public function hasNext(): bool { return this.i < 2; }
  open public function next(): int { this.i += 1; return this.i; }
}
class Two extends Up { }
";
    agrees(
        "inherited_loop",
        &format!("{up}{MAIN} for (int x in new Two()) {{ Output.printLine(\"{{x + 1}}\"); }} }}\n"),
        "2\n3\n",
    );
    refused(
        "inherited_loop_type",
        &format!("{up}{MAIN} for (string x in new Two()) {{ Output.printLine(x); }} }}\n"),
        "string",
    );
}

#[test]
fn a_supertype_is_named_once() {
    for (name, decl) in [
        ("two_arguments", "class C implements Source<int>, Source<string> { public function get(): string { return \"s\"; } }"),
        ("same", "class C implements Named, Named { public function label(): string { return \"s\"; } }"),
        ("interface", "interface C extends Named, Named { }"),
        ("parent", "open class A { open function m(): int { return 1; } } class C extends A, A { }"),
        ("thrice", "class C implements Named, Source<int>, Named, Named { public function get(): int { return 1; } public function label(): string { return \"s\"; } }"),
    ] {
        let src = format!("{HEAD}{decl}\n{MAIN} Output.printLine(\"x\"); }}\n");
        let err = cmd_check(&src).expect_err(name);
        assert_eq!(err.matches("[E-DUP-SUPERTYPE]").count(), 1, "{name}: {err}");
    }
    // Reached twice, named once: legal.
    agrees(
        "reached_twice",
        &format!(
            "interface Loud extends Named {{ }}
class C implements Loud, Named {{ public function label(): string {{ return \"c\"; }} }}
{MAIN} Output.printLine(new C().label()); }}
"
        ),
        "c\n",
    );
}

#[test]
fn a_renamed_method_follows_the_method_name_rule() {
    for to in ["__destruct", "__construct", "__get", "Loud", "say_it"] {
        for source in [
            "trait A { function m(): void { Output.printLine(\"m\"); } } class B { use A;",
            "open class A { open function m(): void { Output.printLine(\"m\"); } } class B extends A {",
        ] {
            refused(
                to,
                &format!("{source} rename A.m as {to}; }}\n{MAIN} new B().m(); }}\n"),
                "E-NAME-CASE",
            );
        }
    }
}
