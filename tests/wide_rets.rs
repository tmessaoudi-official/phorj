//! PHP checks the return type of an override when it declares the class, and knows only the classes
//! declared so far: an override that names a later one is written with the type it overrides (DEC-605).

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
";

/// The PHP of a program that prints `want` on every leg.
fn agrees(name: &str, decl: &str, body: &str, want: &str) -> String {
    let src =
        format!("{HEAD}{decl}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n");
    assert_eq!(cmd_run(&src).expect(name), want, "{name}: vm");
    assert_eq!(cmd_treewalk(&src).expect(name), want, "{name}: tree-walker");
    let php = cmd_transpile(&src).expect(name);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return php;
    }
    let dir = std::env::temp_dir().join(format!("phorj_wide_rets_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.php"));
    std::fs::write(&file, &php).unwrap();
    let bin = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    match std::process::Command::new(bin).arg(&file).output() {
        Ok(out) => assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{name}: php"),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").is_err(),
            "{name}: no php: {e}"
        ),
    }
    php
}

#[test]
fn an_override_that_returns_a_later_class_loads() {
    for (name, decl, body, want, written) in [
        (
            "cycle",
            "open class A { open function make(): A { return new A(); } open function n(): string { return \"a\"; } }
open class B extends A { open function make(): C { return new C(); } }
class C extends B { function n(): string { return \"c\"; } }",
            "A a = new B(); Output.printLine(\"{a.make().n()} {new B().make().n()} {new C().make().n()}\");",
            "c c c\n",
            "function make(): A",
        ),
        (
            "child_of_the_override",
            "open class A { open function make(): A { return this; } function n(): string { return \"a\"; } }
open class B extends A { open function make(): C { return new C(); } }
open class C extends B { function make(): D { return new D(); } }
class D extends C { }",
            "A a = new C(); Output.printLine(\"{a.make() instanceof D} {new B().make() instanceof D}\");",
            "true false\n",
            "function make(): A",
        ),
        (
            "trait",
            "open class A { open function make(): A { return this; } }
trait T { open function make(): C { return new C(); } }
open class B extends A { use T; use T.make; }
class C extends B { }",
            "A a = new B(); Output.printLine(\"{a.make() instanceof C}\");",
            "true\n",
            "function make(): A",
        ),
        (
            "renamed",
            "open class A { constructor() {} open function make(): A { return new A(); } }
open class Q { constructor() {} }
open class P extends A, Q { constructor() {} rename A.make as build; }
open class R extends P { constructor() {} open function build(): Z { return new Z(); } }
class Z extends R { constructor() {} }",
            "P p = new R(); Output.printLine(\"{p.build() is Z} {p.make() is Z}\");",
            "true false\n",
            "function build(): IA",
        ),
        (
            "renamed_from_a_trait",
            "open class A { open function make(): A { return this; } }
trait T { open function go(): A { return new A(); } }
open class P { use T; rename T.go as build; }
open class R extends P { open function build(): Z { return new Z(); } }
class Z extends A { }
class Y extends R { }",
            "P p = new R(); Output.printLine(\"{p.build() is Z}\");",
            "true\n",
            "function build(): ",
        ),
        (
            "renamed_over_another",
            "open class O { constructor() {} open function build(): O { return this; } }
open class A { constructor() {} open function make(): C { return new C(); } }
open class P extends O, A { constructor() {} exclude O.build; rename A.make as build; }
class C extends P { constructor() {} }",
            "O o = new P(); Output.printLine(\"{o.build() is C}\");",
            "true\n",
            "function make(): IO",
        ),
        (
            "two_unions_with_one_in_common",
            "open class X { constructor() {} }
open class Y { constructor() {} }
open class A { constructor() {} open function m(): X | K { return new X(); } }
open class B { constructor() {} open function m(): Y | K { return new Y(); } }
open class K extends A, B { constructor() {} open function m(): L { return new L(); } }
class L extends K { constructor() {} }",
            "A a = new K(); Output.printLine(\"{a.m() is L}\");",
            "true\n",
            "function m(): K",
        ),
        (
            "two_unions_met",
            "interface X { }
interface Y { }
interface W { }
open class A { constructor() {} open function m(): (X | W)? { return null; } }
open class B { constructor() {} open function m(): (Y | W)? { return null; } }
open class K extends A, B { constructor() {} open function m(): (L | M)? { return new L(); } }
class L extends K implements X, Y { constructor() {} }
class M extends K implements W { constructor() {} }",
            "A a = new K(); if (var x = a.m()) { Output.printLine(\"{x is X}\"); }",
            "true\n",
            "function m(): (X&Y)|W|null",
        ),
    ] {
        let php = agrees(name, decl, body, want);
        assert!(php.contains(written), "{name}: {php}");
    }
}

/// An override whose class is known by then keeps its own type.
#[test]
fn an_override_that_returns_an_earlier_class_keeps_its_type() {
    let php = agrees(
        "earlier",
        "open class A { open function make(): A { return this; } }
class E extends A { }
class B extends A { function make(): E { return new E(); } }",
        "Output.printLine(\"{new B().make() instanceof E}\");",
        "true\n",
    );
    assert!(php.contains("function make(): E"), "{php}");
}
