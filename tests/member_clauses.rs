//! `use`, `rename` and `exclude` clauses (DEC-780, DEC-821, DEC-823): the checker types the method the
//! clause picks, a rename adds a name and removes none, a clause that names nothing is refused, and
//! every leg runs the same body.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
";

fn program(types: &str, main: &str) -> String {
    format!("{HEAD}{types}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {main} }}\n")
}

/// `types` and a `main` printing `text`: `want` on both engines and under PHP.
fn agrees(types: &str, text: &str, want: &str) {
    let src = program(types, &format!("Output.printLine(\"{text}\");"));
    let want = format!("{want}\n");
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

fn refused(types: &str, main: &str, code: &str, text: &str) {
    let e = cmd_check(&program(types, main)).expect_err("refused");
    assert!(e.contains(code) && e.contains(text), "{types}\n{e}");
}

const KINDS: &str = "
open class Animal { function kind(): string { return \"animal\"; } }
class Dog extends Animal { function bark(): string { return \"woof\"; } }
";

#[test]
fn a_picked_method_has_the_signature_of_the_parent_it_comes_from() {
    let types = |clause: &str| {
        format!(
            "{KINDS}
open class A {{ open function make(): Animal {{ return new Animal(); }} }}
open class B {{ open function make(): Dog {{ return new Dog(); }} }}
class C extends A, B {{ {clause} }}"
        )
    };
    agrees(&types("use B.make;"), "{new C().make().bark()}", "woof");
    agrees(&types("exclude A.make;"), "{new C().make().bark()}", "woof");
    // A subclass written above its parent sees the parent's pick too.
    let above = format!("class D extends C {{}}\n{}", types("use B.make;"))
        .replace("class C", "open class C");
    agrees(&above, "{new D().make().bark()}", "woof");
    // The other pick gives a `B` whose `make` is no `Dog`: refused, where it checked clean and the
    // engines ended in a missing method.
    let e = "returns `Animal`";
    refused(&types("use A.make;"), "new C();", "E-OVERRIDE-SIG", e);
}

#[test]
fn a_picked_method_brings_its_throws() {
    let types = "
class BadError implements Error { constructor(public string message) {} }
open class Quiet { open function m(): int { return 1; } }
open class Loud { open function m(): int throws BadError { throw new BadError(\"bad\"); } }
class C extends Quiet, Loud { use Loud.m; }";
    refused(
        types,
        "Quiet q = new C(); q.m();",
        "E-OVERRIDE-SIG",
        "throws",
    );
}

#[test]
fn a_picked_trait_method_is_static_when_its_source_is() {
    let types = "
trait T { static function k(): string { return \"static\"; } }
trait U { function k(): string { return \"instance\"; } }
class C { use T; use U; use U.k; }";
    agrees(types, "{new C().k()}", "instance");
    refused(types, "C.k();", "error", "`k`");
}

#[test]
fn a_rename_keeps_the_method_under_its_own_name() {
    let types = "
interface I { function m(): string; }
open class A implements I { open function m(): string { return \"A\"; } }
class C extends A { rename A.m as x; }
function ask(I i): string { return i.m(); }";
    agrees(types, "{ask(new C())} {new C().x()} {new C().m()}", "A A A");
    let types = "
trait T { function m(): string { return \"T\"; } }
class C { use T; rename T.m as x; }";
    agrees(types, "{new C().m()} {new C().x()}", "T T");
}

#[test]
fn a_rename_alone_does_not_settle_a_collision() {
    let two = "
trait T { function m(): string { return \"T\"; } }
trait U { function m(): string { return \"U\"; } }
class C { use T; use U; rename U.m as um;";
    refused(&format!("{two} }}"), "new C();", "E-MI-CONFLICT", "`m`");
    let both = "{new C().m()} {new C().um()}";
    agrees(&format!("{two} use T.m; }}"), both, "T U");
    agrees(&format!("{two} exclude U.m; }}"), both, "T U");
    let own = "function m(): string { return \"own\"; }";
    agrees(&format!("{two} {own} }}"), both, "own U");
}

#[test]
fn a_renamed_parent_method_survives_an_override_in_the_class() {
    let types = "
open class A { open function m(): string { return \"A\"; } }
open class B { open function m(): string { return \"B\"; } }
class C extends A, B { rename A.m as am; rename B.m as bm; function m(): string { return \"C\"; } }";
    agrees(
        types,
        "{new C().m()} {new C().am()} {new C().bm()}",
        "C A B",
    );
}

#[test]
fn a_subclass_inherits_the_new_name() {
    let types = "
trait T { function m(): string { return \"T\"; } }
open class C { use T; rename T.m as x; }
class D extends C { function z(): string { return this.x(); } }";
    agrees(types, "{new D().x()} {new D().z()} {new D().m()}", "T T T");
}

#[test]
fn a_new_name_keeps_the_visibility_of_its_method() {
    for vis in ["private", "protected"] {
        let types = format!(
            "trait T {{ {vis} function m(): string {{ return \"T\"; }} }}
class C {{ use T; rename T.m as x; function y(): string {{ return this.x(); }} }}"
        );
        agrees(&types, "{new C().y()}", "T");
        refused(&types, "new C().x();", "E-METHOD-VISIBILITY", "`x`");
    }
    // So it cannot answer an interface either.
    let types = "
interface I { function x(): string; }
trait T { private function m(): string { return \"T\"; } }
class C implements I { use T; rename T.m as x; }";
    refused(types, "new C();", "E-IFACE-VIS", "`x`");
}

#[test]
fn one_parent_beside_a_trait_runs_the_method_the_clause_picks() {
    let types = |clauses: &str| {
        format!(
            "
open class P {{
    open function m(int n): string {{ return \"P{{n}}\"; }}
    open function v(): void {{ Output.printLine(\"Pv\"); }}
    static function s(int n): string {{ return \"Ps{{n}}\"; }}
}}
trait T {{
    function m(int n): string {{ return \"T{{n}}\"; }}
    function v(): void {{ Output.printLine(\"Tv\"); }}
    static function s(int n): string {{ return \"Ts{{n}}\"; }}
}}
class C extends P {{ use T; {clauses} function go(): string {{ this.v(); return this.m(2); }} }}"
        )
    };
    let all = "{new C().m(1)} {C.s(3)} {new C().go()}";
    // A static method cannot be `open`, so no trait takes the place of `P.s`.
    let picked = |from: &str| types(&format!("use {from}.m; use {from}.v; use P.s;"));
    agrees(&picked("P"), all, "Pv\nP1 Ps3 P2");
    agrees(&picked("T"), all, "Tv\nT1 Ps3 T2");
    let excluded = "exclude T.m; exclude T.v; exclude T.s;";
    agrees(&types(excluded), all, "Pv\nP1 Ps3 P2");
    let renamed = "use T.m; use T.v; use P.s; rename P.m as pm; rename T.s as ts;";
    agrees(
        &types(renamed),
        "{new C().m(1)} {new C().pm(1)} {C.s(1)} {C.ts(1)}",
        "T1 P1 Ps1 Ts1",
    );
}

#[test]
fn a_parent_wins_over_two_traits() {
    let types = "
open class P { open function m(): string { return \"P\"; } }
trait T { function m(): string { return \"T\"; } }
trait U { function m(): string { return \"U\"; } }
class C extends P { use T; use U; use P.m; rename U.m as um; }";
    agrees(types, "{new C().m()} {new C().um()}", "P U");
}

#[test]
fn a_clause_that_names_nothing_is_refused() {
    let types = |clause: &str| {
        format!(
            "
open class A {{ open function m(): string {{ return \"A\"; }} }}
trait T {{ function t(): string {{ return \"T\"; }} }}
trait X {{ function t(): string {{ return \"X\"; }} }}
class C extends A {{ use T; {clause} }}"
        )
    };
    for clause in [
        "use X.t;",
        "rename X.t as xt;",
        "exclude X.t;",
        "use Nope.t;",
    ] {
        refused(
            &types(clause),
            "new C();",
            "E-MI-CLAUSE",
            "neither a parent nor a used trait",
        );
    }
    for clause in ["use T.m;", "rename A.t as x;", "exclude T.nope;"] {
        refused(&types(clause), "new C();", "E-MI-CLAUSE", "has no method");
    }
}

#[test]
fn clauses_may_not_leave_a_method_with_no_source() {
    let two = "
trait T { function m(): string { return \"T\"; } }
trait U { function m(): string { return \"U\"; } }";
    let text = "leave method `m` with no source";
    for clauses in ["exclude T.m; exclude U.m;", "use T.m; use U.m;"] {
        let types = format!("{two} class C {{ use T; use U; {clauses} }}");
        refused(&types, "new C();", "E-MI-CLAUSE", text);
    }
    let types = format!("{two} class C {{ use T; exclude T.m; }}");
    refused(&types, "new C();", "E-MI-CLAUSE", text);
    // A parent's method, or the class's own, is still a source.
    let parent = "open class P { open function m(): string { return \"P\"; } }";
    let types =
        format!("{two} {parent} class C extends P {{ use T; use U; exclude T.m; exclude U.m; }}");
    agrees(&types, "{new C().m()}", "P");
    let own = "function m(): string { return \"own\"; }";
    let types = format!("{two} class C {{ use T; use U; exclude T.m; exclude U.m; {own} }}");
    agrees(&types, "{new C().m()}", "own");
}

/// The method a clause takes from the one parent keeps its parameters, so a subclass overrides it.
#[test]
fn a_subclass_overrides_a_method_taken_from_the_one_parent() {
    let types = "
open class P {
    open function m(int n): string { return \"P{n}\"; }
    open function o(int n): string { return \"int\"; }
    open function o(string s): string { return \"string\"; }
}
trait T { function m(int n): string { return \"T{n}\"; } function o(int n): string { return \"T\"; } }
open class C extends P { use T; use P.m; use P.o; rename P.m as pm; }
class D extends C {
    function m(int n): string { return \"D{n}\"; }
    function pm(int n): string { return \"DP{n}\"; }
}";
    let text =
        "{new C().m(1)} {new C().o(1)} {new C().o(\\\"a\\\")} {new D().m(2)} {new D().pm(3)}";
    agrees(types, text, "P1 int string D2 DP3");
}

#[test]
fn two_traits_may_both_be_renamed_beside_one_pick() {
    let two = "
trait A { function m(): string { return \"A\"; } }
trait B { function m(): string { return \"B\"; } }
class C { use A; use B;";
    let types = format!("{two} exclude A.m; rename A.m as x; rename B.m as y; }}");
    agrees(&types, "{new C().m()} {new C().x()} {new C().y()}", "B A B");
    let types = format!("{two} rename A.m as m2; rename B.m as m; }}");
    refused(&types, "new C();", "E-MI-CONFLICT", "`m`");
}

#[test]
fn a_renamed_static_method_stays_static() {
    let types = "
trait T { static function s(): string { return \"S\"; } }
class C { use T; rename T.s as ss; }";
    agrees(types, "{C.s()} {C.ss()}", "S S");
}

/// A forward to a method that never returns has nothing to give back: PHP refuses `return` there.
#[test]
fn a_forward_to_a_method_that_never_returns_loads_in_php() {
    agrees(
        "import Core.Abort.panic;
open class A { open function die(): never { panic(\"dead\"); } function ok(): string { return \"ok\"; } }
trait T { function die(): never { panic(\"trait\"); } }
class B extends A { use T; use A.die; rename A.die as stop; }",
        "{new B().ok()}",
        "ok",
    );
}

#[test]
fn a_trait_may_not_call_a_hidden_method_of_a_peer() {
    // The method belongs to each class that uses the trait, and `X` may stand for another one.
    let types = |vis: &str, body: &str| {
        format!(
            "trait T {{ {vis} function tp(): int {{ return 7; }} function same<X: T>(X o): int {{ return {body}; }} }}
class A {{ use T; }}
class B {{ use T; }}"
        )
    };
    let call = "discard new A().same(new B());";
    for vis in ["private", "protected"] {
        let text = format!("`tp` is a {vis} method of the class `X` stands for");
        refused(&types(vis, "o.tp()"), call, "E-METHOD-VISIBILITY", &text);
        agrees(&types(vis, "this.tp()"), "{new A().same(new B())}", "7");
    }
    agrees(&types("public", "o.tp()"), "{new A().same(new B())}", "7");
}

#[test]
fn a_subclass_may_not_hide_a_renamed_method() {
    for (types, vis) in [
        ("open class P { open function m(): int { return 1; } } open class Q extends P { rename P.m as n; }", "private"),
        ("trait T { function m(): int { return 1; } } open class Q { use T; rename T.m as n; }", "private"),
        ("trait T { open function m(): int { return 1; } } open class Q { use T; rename T.m as n; }", "protected"),
    ] {
        let types = format!("{types} class C extends Q {{ {vis} function n(): int {{ return 90; }} }}");
        let text = format!("method `n` is {vis} here, but `Q` declares it public");
        refused(&types, "new C();", "E-OVERRIDE-VISIBILITY", &text);
    }
}

#[test]
fn a_new_name_over_a_private_method_of_a_parent_leaves_it_to_the_parent() {
    let types = "
open class P { private function k(): int { return 1; } function a(): int { return this.k(); } }
trait U { function w(): int { return 9; } }
open class Q extends P { use U; rename U.w as k; }";
    agrees(types, "{new Q().k()} {new Q().a()}", "9 1");
}

#[test]
fn one_method_overriding_a_whole_set_answers_every_call() {
    let types = "
open class P { open function m(int a): string { return \"Pi\"; } open function m(string a): string { return \"Ps\"; } }
open class Q extends P { open function m(int | string a): string { return \"Q\"; } }
class R extends Q { function m(int | string a): string { return \"R{parent.m(a)}\"; } }
function f(P p): string { return p.m(1) + p.m(\"s\"); }
function g(Q p): string { return p.m(1) + p.m(\"s\"); }";
    let text = "{f(new Q())} {f(new P())} {g(new R())} {f(new R())} {new Q().m(2)}";
    agrees(types, text, "QQ PiPs RQRQ RQRQ Q");
}

#[test]
fn the_source_an_exclude_leaves_is_the_one_every_leg_runs() {
    let types = "
open class A { open function m(): int { return 1; } }
open class B extends A { function m(): int { return 2; } }
open class M { open function m(): int { return 3; } }
class C extends B, M { exclude M.m; }
class D extends M, B { exclude M.m; }
trait T { function m(): int { return 4; } }
trait U { function m(): int { return 5; } }
class E extends M { use T; use U; exclude T.m; exclude M.m; }
class F extends M { use T; exclude T.m; }";
    let text = "{new C().m()} {new D().m()} {new E().m()} {new F().m()}";
    agrees(types, text, "2 2 5 3");
}
