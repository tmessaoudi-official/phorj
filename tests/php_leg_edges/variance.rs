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

#[test]
fn a_return_that_fits_two_overridden_ones_at_once() {
    // `C::m` has to say `Shape & A`: `A` alone does not fit `A::m`.
    let types = "open class A { open function m(): Shape { return new D(); } }
open class P { open function m(): A { return new A(); } }
open class C extends A, P { open function m(): D { return new D(); } }
open class D extends C implements Shape { }
interface Shape {}";
    runs(
        types,
        "A a = new C(); Shape s = a.m(); Output.printLine(\"{s is D}\");",
        "true\n",
    );
}

#[test]
fn a_diamond_that_picks_the_lower_override() {
    // `D` runs `C.n`, so `B.n` is compared with `A.n` alone.
    let types = "open class A { open function n(): A { return new C(); } }
open class B extends A { open function n(): B { return new C(); } }
open class C extends B { open function n(): C { return new C(); } }";
    let runs_picked = |types: &str| {
        for pick in ["exclude B.n;", "use C.n;"] {
            runs(
                &format!("{types}\nopen class D extends C, B {{ {pick} }}"),
                "A a = new D(); Output.printLine(\"{a.n() is C}\");",
                "true\n",
            );
        }
    };
    runs_picked(types);
    runs_picked(&types.replace("n(): B", "n(): C"));
}

#[test]
fn a_diamond_that_picks_the_higher_override() {
    // `D` runs `B.n`, which PHP compares with `C.n` as well: all three say what `A.n` says.
    let types = "open class A { open function n(): A { return this; } }
open class B extends A { open function n(): C { return new C(); } }
open class C extends B { open function n(): C { return new C(); } }
open class D extends B, C { use B.n; }";
    runs(
        types,
        "A a = new D(); C c = new D().n(); Output.printLine(\"{a.n() is C} {c.n() is C}\");",
        "true true\n",
    );
}

#[test]
fn a_deep_diamond_of_interfaces_is_written_at_once() {
    // Each layer doubles the ways up: walked one by one, they never end.
    let mut types = String::from("interface T0 { function m(): int; }\n");
    for i in 1..=40 {
        let up = i - 1;
        types += &format!(
            "interface X{i} extends T{up} {{}}\ninterface Y{i} extends T{up} {{}}\ninterface T{i} extends X{i}, Y{i} {{}}\n"
        );
    }
    types += "class C implements T40 { function m(): int { return 7; } }";
    runs(
        &types,
        "T0 t = new C(); Output.printLine(\"{t.m()}\");",
        "7\n",
    );
}
