//! An override whose types name a class declared later: PHP must be able to check it while it declares
//! the overriding class.

use crate::{agrees, program};

fn runs(types: &str, main: &str, want: &str) {
    agrees(&program(&[], types, main), want);
}

const CHAIN: &str = "open class A { open function make(): A { return this; } open function n(): string { return \"a\"; } }
open class B extends A { open function make(): C { return new C(); } }
class C extends B { function n(): string { return \"c\"; } }";

#[test]
fn a_return_type_that_extends_the_overriding_class() {
    runs(
        CHAIN,
        "A a = new B(); Output.printLine(a.make().n());",
        "c\n",
    );
    runs(
        CHAIN,
        "B b = new B(); Output.printLine(b.make().make().n());",
        "c\n",
    );
}

#[test]
fn an_optional_and_a_union_return() {
    let types = "open class A { open function make(): A? { return null; } open function pick(): A|int { return 1; } }
open class B extends A { open function make(): C? { return new C(); } open function pick(): C|int { return new C(); } }
class C extends B { function n(): string { return \"c\"; } }";
    runs(
        types,
        "A a = new B(); Output.printLine(\"{a.make() is null} {a.pick() is C}\");",
        "false true\n",
    );
}

#[test]
fn two_parents_declare_the_method() {
    // The second parent is an interface in PHP, checked beside the class.
    let types = "open class A { open function make(): A { return this; } }
open class D { open function make(): D { return this; } open function n(): int { return 1; } }
open class B extends A, D { open function make(): C { return new C(); } open function n(): int { return 2; } }
class C extends B { function n(): int { return 3; } }";
    runs(
        types,
        "D d = new B(); Output.printLine(\"{d.make().n()}\");",
        "3\n",
    );
    runs(
        types,
        "A a = new B(); Output.printLine(\"{a.make() is C}\");",
        "true\n",
    );
}

#[test]
fn an_abstract_method() {
    let types = "abstract class A { abstract function make(): A; abstract function n(): int; }
open class B extends A { open function make(): C { return new C(); } open function n(): int { return 2; } }
class C extends B { function n(): int { return 3; } }";
    runs(
        types,
        "A a = new B(); Output.printLine(\"{a.make().n()}\");",
        "3\n",
    );
}

#[test]
fn a_grandparents_method() {
    let types = "open class A { open function make(): A { return this; } }
open class M extends A {}
open class B extends M { open function make(): C { return new C(); } }
open class C extends B { open function make(): E { return new E(); } }
class E extends C { function n(): int { return 4; } }";
    runs(
        types,
        "A a = new C(); Output.printLine(\"{a.make() is E} {new B().make().make().n()}\");",
        "true 4\n",
    );
}

#[test]
fn a_traits_method() {
    let types = "open class A { open function make(): A { return this; } }
trait Makes { function make(): C { return new C(); } }
open class B extends A { use Makes; use Makes.make; }
class C extends B { function n(): int { return 5; } }";
    runs(
        types,
        "A a = new B(); Output.printLine(\"{a.make() is C} {new B().make().n()}\");",
        "true 5\n",
    );
}

#[test]
fn a_parameter_that_names_a_later_class() {
    let types = "open class A { open function eat(C c): string { return \"a\"; } }
open class B extends A { function eat(A c): string { return \"b\"; } }
class C extends B {}";
    runs(
        types,
        "A a = new B(); Output.printLine(a.eat(new C()));",
        "b\n",
    );
}

#[test]
fn an_overload_set() {
    let types = "open class A { open function make(int n): A { return this; } open function make(string s): A { return this; } open function n(): string { return \"a\"; } }
open class B extends A { open function make(int n): C { return new C(); } open function make(string s): C { return new C(); } }
class C extends B { function n(): string { return \"c\"; } }";
    runs(
        types,
        "A a = new B(); Output.printLine(\"{a.make(1).n()} {a.make(\"x\").n()}\");",
        "c c\n",
    );
}

#[test]
fn an_order_that_works_keeps_the_written_type() {
    let types = "open class A { open function make(): A { return this; } }
class C extends A {}
class B extends A { function make(): C { return new C(); } }";
    let php = phorj::cli::cmd_transpile(&program(
        &[],
        types,
        "A a = new B(); Output.printLine(\"{a.make() is C}\");",
    ))
    .expect("transpiles");
    assert!(php.contains("function make(): C"), "{php}");
}

#[test]
fn an_interface_beside_the_parent_names_the_later_class() {
    // PHP has no `D` yet when it checks `B`, so `B`, and `I` with it, say what `A` says.
    let types = "interface K { function n(): D; }
interface I extends K { function n(): D; }
open class A { open function n(): A { return this; } }
open class B extends A implements I { open function n(): D { return new D(); } }
class D extends B {}";
    runs(
        types,
        "A a = new B(); K k = new B(); Output.printLine(\"{a.n() is D} {k.n() is D}\");",
        "true true\n",
    );
    runs(
        &types
            .replace("n(): A {", "n(): B | I {")
            .replace("return this;", "return new D();"),
        "A a = new B(); K k = new B(); Output.printLine(\"{a.n() is D} {k.n() is D}\");",
        "true true\n",
    );
}
