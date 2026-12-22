//! A private member belongs to the class that holds it (DEC-818, DEC-827): a subclass or another
//! parent may declare the name again, each body reads its own, and every output shows the name the
//! source has.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};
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

/// `types` and a `main` printing `text`.
fn agrees(types: &str, text: &str, want: &str) {
    prints(
        types,
        &format!("Output.printLine(\"{text}\");"),
        &format!("{want}\n"),
    );
}

fn refused(types: &str, main: &str, code: &str, text: &str) {
    let e = cmd_check(&program(types, main)).expect_err("refused");
    assert!(e.contains(code) && e.contains(text), "{types}\n{e}");
    assert!(!e.contains("__phorj"), "{e}");
}

#[test]
fn a_trait_runs_the_private_method_of_the_class_that_uses_it() {
    let types = "
trait V { private function h(): string { return \"V.h\"; } public function call(): string { return this.h(); } }
open class K { use V; }
class R extends K { public function h(): string { return \"R.h\"; } }
class M { use V; public function h(): string { return \"M.h\"; } }";
    agrees(
        types,
        "{new K().call()} {new R().call()} {new M().call()} {new R().h()}",
        "V.h V.h M.h R.h",
    );
}

#[test]
fn each_parent_keeps_its_own_private_field() {
    let types = "
trait P { private mutable int x = 1; function p(): int { this.x += 1; return this.x; } }
trait O { private mutable int x = 1; function o(): int { this.x += 1; return this.x; } }
open class A { use P; } open class B { use O; }
class C extends A, B {}
open class E { private mutable int n = 5; function e(): int { this.n = this.n + 1; return this.n; } }
open class F { private mutable int n = 9; function f(): int { this.n = this.n + 1; return this.n; } }
class G extends E, F {}";
    prints(
        types,
        "C c = new C(); int p = c.p(); int o = c.o(); G g = new G(); int e = g.e(); int f = g.f();
         Output.printLine(\"{p}{o} {e} {f}\");",
        "22 6 10\n",
    );
    // One trait through both parents is one declaration: the object holds it once.
    let shared = "
trait T { private mutable int n = 0; function add(): int { this.n = this.n + 1; return this.n; } }
open class A { use T; } open class B { use T; } class C extends A, B {}";
    prints(
        shared,
        "C c = new C(); int a = c.add(); int b = c.add(); Output.printLine(\"{a}{b}\");",
        "12\n",
    );
}

#[test]
fn a_class_and_its_parent_using_one_trait_hold_it_twice() {
    let types = "
trait T { private mutable int n = 0; function add(): int { this.n = this.n + 1; return this.n; } }
open class P { use T; function both(): int { this.n = this.n + 10; return this.n; } }
class K extends P { use T; }";
    prints(
        types,
        "K k = new K(); int a = k.both(); int b = k.add(); Output.printLine(\"{a} {b}\");",
        "10 1\n",
    );
    // Whatever the names of the two classes, and with a second parent beside the first.
    let two = "
import Core.DebugModule.Debug;
trait T { private mutable int n = 0; function add(): int { this.n = this.n + 1; return this.n; }
  function copy(): int { var c = this with { n = 40 }; return c.add(); } }
open class A { use T; function both(): int { this.n = this.n + 10; return this.n; } } open class B {}
class Z extends A { use T; } class Y extends A, B { use T; }";
    prints(
        two,
        "Z z = new Z(); Y y = new Y(); int a = z.both(); int b = z.add(); int c = y.both(); int d = y.add();
         Output.printLine(\"{a} {b} {c} {d} {z.copy()} {y.copy()}\"); discard Debug.dump(z);",
        "10 1 10 1 41 41\nZ { A.n: 10, Z.n: 1 }\n",
    );
}

/// Only the private member of a set is the class's own: the visible one is still overridden.
#[test]
fn a_set_with_a_private_member_is_overridden_by_the_visible_one() {
    let types = "
open class Q { private function h(int n): string { return \"i\"; } open function h(string s): string { return \"Q\"; }
  function go(): string { return this.h(1) + this.h(\"a\"); } }
class R extends Q { function h(string s): string { return \"R\"; } }";
    agrees(types, "{new Q().go()} {new R().go()}", "iQ iR");
    // The subclass may have a method of the private one's types, which is another method.
    let same = "
open class Q { private function h(int n): string { return \"i\"; } open function h(string s): string { return \"Q\"; }
  function go(): string { return this.h(1) + this.h(\"a\"); } }
class R extends Q { function h(string s): string { return \"R\"; } function h(int n): string { return \"r\"; } }";
    agrees(
        same,
        "{new R().go()} {new R().h(1)}{new R().h(\"a\")}",
        "iR rR",
    );
}

/// PHP reads a method's name without case.
#[test]
fn a_private_method_and_a_name_that_differs_by_case_are_two() {
    let types = "
open class Q { private function goHome(): string { return \"Q\"; } function q(): string { return this.goHome(); } }
class R extends Q { function gohome(): string { return \"R\"; } }";
    agrees(types, "{new R().q()} {new R().gohome()}", "Q R");
}

/// A trait's private set, in a copy of the trait: the call inside names its member.
#[test]
fn a_copied_trait_calls_its_own_private_set() {
    let types = "
trait V { private function h(int n): string { return \"i\"; } private function h(string s): string { return \"s\"; }
  function call(): string { return this.h(1) + this.h(\"a\"); } }
open class K { use V; } class R extends K { function h(int n): string { return \"R\"; } }";
    agrees(
        types,
        "{new K().call()} {new R().call()} {new R().h(1)}",
        "is is R",
    );
}

/// A private static of the class, written and read through a subclass that has none.
#[test]
fn a_private_static_is_written_through_a_subclass() {
    let types = "
open class Q { private static mutable int n = 1; function up(): int { S.n = S.n + 4; return Q.n; } }
class S extends Q {} class R extends Q { static int n = 7; }";
    agrees(types, "{new Q().up()} {R.n}", "5 7");
}

#[test]
fn a_subclass_declares_a_private_field_again() {
    for r in ["public int x = 2;", "public mutable int x = 2;"] {
        let types = format!(
            "open class Q {{ private int x = 1; public function qx(): int {{ return this.x; }} \
             public function other(Q q): int {{ return q.x; }} }} class R extends Q {{ {r} }}"
        );
        prints(
            &types,
            "R r = new R(); Q q = r; Output.printLine(\"{r.qx()} {r.x} {q.qx()} {q.other(r)}\");",
            "1 2 1 1\n",
        );
    }
    // Another type, a third level, and a private one below: each body has its own.
    let types = "
open class Q { private int x = 1; public function qx(): int { return this.x; } }
open class R extends Q { private string x = \"r\"; public function rx(): string { return this.x; } }
class S extends R { public bool x = true; }";
    agrees(
        types,
        "{new S().qx()} {new S().rx()} {new S().x} {new R().qx()}",
        "1 r true 1",
    );
}

#[test]
fn a_name_is_the_nearest_declaration_the_reader_sees() {
    let types = |vis: &str| {
        format!(
            "open class Q {{ private mutable int x = 1;
               public function read(R r): int {{ return r.x; }}
               public function write(R r): void {{ r.x = 7; r.x += 1; }}
               public function copy(R r): R {{ return r with {{ x = 5 }}; }}
               public function qx(): int {{ return this.x; }} }}
             class R extends Q {{ {vis} mutable int x = 2; public function rx(): int {{ return this.x; }} }}"
        )
    };
    let main = "R r = new R(); Q q = new Q(); int before = q.read(r); q.write(r); R c = q.copy(r);
        Output.printLine(\"{before} {r.qx()} {r.rx()} {c.qx()} {c.rx()}\");";
    prints(&types("public"), main, "2 1 8 1 5\n");
    prints(&types("private"), main, "1 8 2 5 2\n");
}

#[test]
fn a_private_method_is_not_overridden() {
    let types = "
open class Q { private function h(): string { return \"Q.h\"; } public function call(): string { return this.h(); }
  public function late(): () => string { return function() => this.h(); } }
class R extends Q { public function h(string s): string { return \"R.h {s}\"; } }
class W extends Q { public function hH(): string { return \"W.H\"; } }";
    agrees(
        types,
        "{new R().call()} {new R().h(\"a\")} {new R().late()()} {new W().call()} {new W().hH()}",
        "Q.h R.h a Q.h Q.h W.H",
    );
    let two = "
open class A { private function h(): string { return \"A\"; } function a(): string { return this.h(); } }
open class B { private function h(): int { return 2; } function b(): int { return this.h(); } }
class C extends A, B {} class D extends A, B { public function h(): string { return \"D\"; } }";
    agrees(
        two,
        "{new C().a()}{new C().b()} {new D().a()}{new D().b()}{new D().h()}",
        "A2 A2D",
    );
}

#[test]
fn a_private_static_member_is_the_class_s_own() {
    let types = "
open class Q { private static mutable int n = 1; private static function k(): string { return \"Q\"; }
  public function q(): string { Q.n = Q.n + 1; return \"{Q.n}{Q.k()}\"; } }
class R extends Q { public int n = 7; public static function k(): string { return \"R\"; } }";
    agrees(types, "{new R().q()} {new R().n}{R.k()}", "2Q 7R");
}

#[test]
fn a_promoted_private_parameter_is_the_class_s_own() {
    let types = "
open class Q { constructor(private int x) { Output.printLine(\"{x}\"); } public function qx(): int { return this.x; } }
class R extends Q { public int x = 2; constructor() { parent.constructor(1); } }";
    prints(
        types,
        "R r = new R(); Output.printLine(\"{r.qx()} {r.x} {new Q(x: 3).qx()}\");",
        "1\n3\n1 2 3\n",
    );
    let both = "
open class A { constructor(private int x) {} function a(): int { return this.x; } }
open class B { constructor(private int x) {} function b(): int { return this.x; } }
class C extends A, B {}";
    agrees(both, "{new C(1, 2).a()}{new C(1, 2).b()}", "12");
    refused(both, "new C(x: 1, x: 2);", "error", "x");
}

#[test]
fn patterns_take_the_field_the_reader_sees() {
    let types = "
open class Q { private int x = 1;
  public function mine(Q q): int { var Q { x } = q; return x; }
  public function theirs(R r): int { var R { x: a } = r; return a; }
  public function arm(Q q): string { return match (q) { R { x: 2 } => \"R2\", Q { x: 1 } => \"Q1\", default => \"other\" }; } }
class R extends Q { public int x = 2; }";
    agrees(
        types,
        "{new Q().mine(new R())} {new Q().theirs(new R())} {new Q().arm(new R())} {new Q().arm(new Q())}",
        "1 2 R2 Q1",
    );
}

#[test]
fn a_subclass_hooks_the_name_of_a_private_field() {
    let types = "
open class Q { private int x = 1; public function qx(): int { return this.x; } }
class R extends Q { int x { get => 9; } }";
    agrees(types, "{new R().qx()} {new R().x}", "1 9");
}

#[test]
fn every_output_shows_the_name_of_the_source() {
    let types = "
import Core.DebugModule.Debug; import Core.Reflection; import Core.String;
open class Q1 { private int x = 1; private function h(): int { return this.x; } public function q(): int { return this.h(); } }
class R extends Q1 { public int x = 2; public int a = 3; public function h(): int { return 4; } }";
    prints(
        types,
        "discard Debug.dump(new R()); R r = new R(); R s = new R();
         Output.printLine(String.join(Reflection.fields(r), \",\") + \" \" + String.join(Reflection.methods(r), \",\"));
         Output.printLine(\"{r == s} {r.q()} {r.h()}\");",
        "R { a: 3, x: 2, Q1.x: 1 }\na,x h,q\ntrue 1 4\n",
    );
    let differs = "
open class Q { constructor(private int x) {} public function qx(): int { return this.x; } }
class R extends Q { public int x = 2; constructor(int n) { parent.constructor(n); } }";
    agrees(
        differs,
        "{new R(1) == new R(1)} {new R(1) == new R(3)}",
        "true false",
    );
}

#[test]
fn a_private_member_is_refused_by_its_own_name() {
    let types = "
open class Q { private int x = 1; private function h(): int { return 1; } }
open class S extends Q { private string x = \"s\"; private string h = \"\"; }
class R extends S { function f(): int { return parent.h(); } }";
    refused(types, "discard new S().x;", "E-FIELD-VISIBILITY", "`S`");
    refused(types, "new R();", "error", "`h`");
    let e = cmd_check(&program("class A { int x__phorj_of_B = 1; }", "")).expect_err("reserved");
    assert!(e.contains("E-RESERVED-NAME"), "{e}");
}

/// Under PHP a class with a child of several parents also becomes an interface and a trait. Their
/// names must not be a PHP keyword (`IF`, `Try`), a built-in (`Throwable`) or a type of the program.
#[test]
fn the_php_companions_of_a_parent_take_no_name_already_used() {
    let types = "
open class F { public function f(): string { return \"f\"; } }
open class Ry { public function g(): string { return \"g\"; } }
open class Hrowable { public function h(): string { return \"h\"; } }
open class Shape { public function s(): string { return \"s\"; } }
interface IShape { function k(): int; }
class TShape implements IShape { public function k(): int { return 1; } }
class C extends F, Ry, Hrowable, Shape {}
function name(Shape s): string { return s.s(); }";
    agrees(
        types,
        "{new C().f()}{new C().g()}{new C().h()}{name(new C())}{name(new Shape())}{new TShape().k()}",
        "fghss1",
    );
}

#[test]
fn a_trait_reaches_its_private_members_through_a_local() {
    // The object is the class using the trait, whose copy of the member has its own name here.
    let types = "
trait T {
  private mutable int x = 1;
  private function p(): int { return 7; }
  function w(): int { var me = this; me.x = 4; return me.x * 10 + me.p(); }
  function c(): int { var c = this with { x = 3 }; return c.x; }
}
open class P { use T; }
class Q extends P {
  private int x = 8;
  private function p(): int { return 9; }
  function y(): int { return this.x + this.p(); }
}";
    let main = "Output.printLine(\"{new Q().w()} {new Q().c()} {new Q().y()} {new P().w()}\");";
    prints(types, main, "47 3 17 47\n");
}

#[test]
fn a_public_overload_beside_a_private_one_stays_overridable() {
    let types = "
open class P {
  private function m(int a): int { return 1; }
  open function m(string s): int { return 2; }
  function a(): int { return this.m(1) * 10 + this.m(\"x\"); }
}
class Q extends P { function m(string s): int { return 5; } }";
    let main = "Output.printLine(\"{new Q().a()} {new P().a()} {new Q().m(\"s\")}\");";
    prints(types, main, "15 12 5\n");
}
