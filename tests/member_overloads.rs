//! Overload sets on every leg: a set that returns nothing, and one method over a parent's set.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
";

fn program(types: &str, main: &str) -> String {
    format!("{HEAD}{types}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {main} }}\n")
}

/// `want` on both engines and under PHP.
fn prints(types: &str, main: &str, want: &str) {
    let src = program(types, main);
    assert_eq!(cmd_treewalk(&src).expect("tree-walker"), want, "{types}");
    assert_eq!(cmd_run(&src).expect("VM"), want, "{types}");
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let code = cmd_transpile(&src).expect("transpiles");
    let args = ["-n", "-d", "display_errors=1", "-r"];
    let code = code.trim_start_matches("<?php").to_string();
    match Command::new(&php).args(args).arg(&code).output() {
        Ok(o) => assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            want,
            "PHP: {o:?}\n{code}"
        ),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found: {e}"
        ),
    }
}

#[test]
fn a_set_that_returns_nothing_runs_on_every_leg() {
    let types = "
function log(int a): void { Output.printLine(\"i{a}\"); }
function log(string a): void { Output.printLine(\"s{a}\"); }
open class P {
  open function m(int a): void { Output.printLine(\"mi{a}\"); }
  open function m(string a): void { Output.printLine(\"ms{a}\"); }
  static function k(int a): void { Output.printLine(\"ki{a}\"); }
  static function k(string a): void { Output.printLine(\"ks{a}\"); } }";
    prints(
        types,
        "log(1); log(\"x\"); P p = new P(); p.m(2); p.m(\"y\"); P.k(3); P.k(\"z\");",
        "i1\nsx\nmi2\nmsy\nki3\nksz\n",
    );
}

#[test]
fn one_method_answers_a_parent_s_set_on_every_leg() {
    let types = "
open class P { open function m(int a): string { return \"i\"; } open function m(string a): string { return \"s\"; } }
open class W extends P { open function m(int | string a): string { return \"W\"; } }
class X extends W { function m(int | string a): string { return \"X\"; } }
trait T { function m(int | string a): string { return \"T\"; } }
class U extends P { use T; use T.m; }";
    prints(
        types,
        "P p = new W(); P x = new X(); P u = new U();
         Output.printLine(\"{p.m(1)}{p.m(\"a\")} {x.m(1)}{x.m(\"a\")} {u.m(1)}{u.m(\"a\")} {new W().m(2)}\");",
        "WW XX TT W\n",
    );
}

fn refused(types: &str, main: &str, code: &str) {
    let e = phorj::cli::cmd_check(&program(types, main)).expect_err(main);
    assert!(e.contains(code), "{main}\n{e}");
}

const ZOO: &str = "
open class Animal {} open class Dog extends Animal {} class Pug extends Dog {} class Cat extends Animal {}
function f(Animal a): string { return \"fA\"; }
function f(Dog d): string { return \"fD\"; }
interface Vet { function see(Animal a): string; }
open class Clinic implements Vet {
  open function see(Animal a): string { return \"A\"; }
  open function see(Dog d): string { return \"D\"; }
  static function file(Animal a): string { return \"sA\"; }
  static function file(Dog d): string { return \"sD\"; }
  function own(Dog d): string { Animal a = d; return this.see(d) + this.see(a); }
}
class Night extends Clinic {
  function see(Animal a): string { return \"nA\"; }
  function see(Dog d): string { return \"nD\" + parent.see(d); }
  function see(Cat c): string { return \"nC\"; }
}
class Box<T> { constructor(private T v) {}
  function put(T x, int n): string { return \"T\"; }
  function put(T x, string s): string { return \"S\"; } }
";

/// DEC-824: the declared types of the arguments choose, never the object behind them. The class of
/// the receiver then decides whose body answers the overload chosen.
#[test]
fn the_declared_types_choose_the_overload() {
    prints(
        ZOO,
        "Animal hid = new Dog(); Dog d = new Dog(); Pug p = new Pug(); Cat c = new Cat();
         Output.printLine(\"{f(hid)} {f(d)} {f(p)} {f(c)}\");
         Clinic k = new Clinic(); Clinic n = new Night(); Vet v = new Night(); Night own = new Night();
         Output.printLine(\"{k.see(hid)} {k.see(d)} {k.see(p)} {k.see(c)}\");
         Output.printLine(\"{n.see(hid)} {n.see(d)} {n.see(c)} {v.see(d)} {own.see(c)}\");
         Output.printLine(\"{Clinic.file(hid)} {Clinic.file(p)} {Night.file(d)} {n.own(d)}\");
         Box<Animal> b = new Box(hid); Output.printLine(\"{b.put(d, 1)} {b.put(d, \"x\")}\");",
        "fA fD fD fA\nA D D A\nnA nDD nA nA nC\nsA sD sD nDDnA\nT S\n",
    );
}

/// DEC-853: a type narrowed by `is` counts.
#[test]
fn a_narrowed_type_chooses_the_overload() {
    prints(
        ZOO,
        "Animal hid = new Dog(); if (hid is Dog) { Output.printLine(f(hid)); }
         Output.printLine(match (hid) { Dog d => f(d), default => \"no\" });",
        "fD\nfD\n",
    );
}

/// The same call inside a loop, a lambda, a pipe, a default and a spread of forms runs one body.
#[test]
fn every_call_form_names_the_overload() {
    let types = format!(
        "{ZOO}
trait Seen {{ function look(Animal a): string {{ return f(a); }}
  function look(Dog d): string {{ Animal a = d; return f(d) + this.look(a); }} }}
class Eye {{ use Seen; }}
function deep(Animal a, int n): string {{ return if (n == 0) {{ f(a) }} else {{ deep(a, n - 1) }}; }}
function rest(Dog d, string s = \"r\"): string {{ return s + f(d); }}"
    );
    prints(
        &types,
        "Dog d = new Dog(); Animal hid = d; Eye e = new Eye(); Clinic? k = new Night();
         var g = function(Dog x) => f(x) + k!.see(x);
         mutable string all = \"\"; for (int i in 0..3) { all = all + f(d) + f(hid); }
         Output.printLine(\"{g(d)} {all} {e.look(d)} {deep(d, 2)} {rest(d)} {k?.see(hid) ?? \"\"}\");",
        "fDnDD fDfAfDfAfDfA fDfA fA rfD nA\n",
    );
}

/// `parent.` and a generic interface choose by the declared types too, and one class may answer two
/// interfaces whose parameters are both written `T`. A subclass method that takes every argument of a parent's set
/// answers the whole set.
#[test]
fn a_parent_call_and_a_generic_interface_name_the_overload() {
    let types = format!(
        "{ZOO}
class Dusk extends Clinic {{ function see(Animal a): string {{ return \"lA\"; }}
  function both(Dog d): string {{ Animal a = d; return parent.see(a) + parent.see(d); }} }}
interface Sink<T> {{ function put(T x): string; }}
interface Tray<T> {{ function put(T x): string; }}
class Bin implements Sink<int>, Tray<string> {{
  function put(int x): string {{ return \"int\"; }} function put(string x): string {{ return \"string\"; }} }}
function sink(Sink<int> s): string {{ return s.put(1); }}
function tray(Tray<string> t): string {{ return t.put(\"a\"); }}
open class Old {{ open function m(Animal a): string {{ return \"oA\"; }} open function m(Dog d): string {{ return \"oD\"; }} }}
open class Mid extends Old {{ open function m(Animal a): string {{ return \"mA\"; }} }}
class Late extends Mid {{ function m(Animal a): string {{ return \"wA\"; }} }}"
    );
    prints(
        &types,
        "Dog d = new Dog(); Animal hid = d; Old o = new Old(); Old m = new Mid(); Old w = new Late();
         Output.printLine(\"{new Dusk().both(d)} {sink(new Bin())} {tray(new Bin())}\");
         Output.printLine(\"{o.m(hid)}{o.m(d)} {m.m(hid)}{m.m(d)} {w.m(hid)}{w.m(d)}\");",
        "AD int string\noAoD mAmA wAwA\n",
    );
}

/// PHP: a call one method answers names that method; a class written in PHP that implements the
/// interface knows no selector, and its plain method is called.
#[test]
fn php_calls_a_member_by_name_and_a_foreign_class_by_the_plain_one() {
    let alone = "class One { function m(int a): string { return \"i\"; } function m(string a): string { return \"s\"; } }";
    let php =
        cmd_transpile(&program(alone, "Output.printLine(new One().m(1));")).expect("transpiles");
    assert!(!php.contains("__sel_"), "{php}");
    let through = format!("{ZOO}function ask(Vet v): string {{ return v.see(new Dog()); }}");
    let php = cmd_transpile(&program(&through, "Output.printLine(ask(new Night()));"))
        .expect("transpiles");
    assert!(php.contains("\\method_exists("), "{php}");
}

#[test]
fn a_call_no_overload_or_two_fit_is_refused() {
    let types = format!(
        "{ZOO}
function two(Animal a, Dog d): string {{ return \"ad\"; }} function two(Dog d, Animal a): string {{ return \"da\"; }}
function pets(Dog d): string {{ return \"d\"; }} function pets(Cat c): string {{ return \"c\"; }}"
    );
    for (main, code) in [
        ("discard two(new Dog(), new Dog());", "E-OVERLOAD-AMBIGUOUS"),
        (
            "Animal a = new Dog(); discard pets(a);",
            "E-OVERLOAD-NO-MATCH",
        ),
        ("discard f(1);", "E-OVERLOAD-NO-MATCH"),
        ("discard new Clinic().see(3);", "E-OVERLOAD-NO-MATCH"),
        ("Vet v = new Night(); discard v.see(1);", "E-ARG"),
    ] {
        if code == "E-ARG" {
            let e = phorj::cli::cmd_check(&program(&types, main)).expect_err(main);
            assert!(e.contains("Animal"), "{e}");
        } else {
            refused(&types, main, code);
        }
    }
    // The `throws` that count are those of the overload chosen (DEC-820).
    let types = "class BadError implements Error { constructor(public string message) {} }
open class Animal {} class Dog extends Animal {}
function g(Animal a): string { return \"A\"; }
function g(Dog d): string throws BadError { throw new BadError(\"b\"); }";
    refused(types, "discard g(new Dog());", "E-CALL-UNHANDLED");
    prints(
        types,
        "Animal a = new Dog(); Output.printLine(g(a)); try { discard g(new Dog()); } catch (BadError e) { Output.printLine(e.message); }",
        "A\nb\n",
    );
}

#[test]
fn calling_an_object_runs_the_most_specific_invoke_method() {
    prints(
        "open class A {} class B extends A {}
class F { #[Invoke] function a(A x): string { return \"A\"; } #[Invoke] function b(B x): string { return \"B\"; } }",
        "F f = new F(); Output.printLine(f(new B()) + f(new A()));",
        "BA\n",
    );
}
