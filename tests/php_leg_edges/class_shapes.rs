//! Classes built from several parents, traits, renames and narrower returns: what the interpreter runs,
//! the VM and the generated PHP run too.

use super::{agrees, program};

fn each(cases: &[(&str, &str, &str)]) {
    for (types, main, want) in cases {
        agrees(&program(&[], types, main), want);
    }
}

/// `with` copies the object: a field with an initialiser keeps the value the object has, and a class of
/// the standard library copies like any other.
#[test]
fn with_keeps_every_field() {
    each(&[(
        "class B { public mutable int n = 1; public mutable int k = 2; constructor(public int q) {} }",
        "B o = new B(7); o.n = 5; B p = o with { }; B r = o with { k = 3 }; B s = o with { q = 4 }; o.n = 6;
Output.printLine(\"{p.n} {p.k} {p.q} {r.n} {r.k} {r.q} {s.n} {s.k} {s.q} {o.n}\");",
        "5 2 7 5 3 7 5 2 4 6\n",
    )]);
    let queues = program(
        &["Core.Deque", "Core.PriorityQueue"],
        "class Job { constructor(public Deque<int> q) {} }",
        "Deque<int> d = new Deque([1, 2, 3]); Deque<int> e = d with { }; e.pushBack(4); discard e.popFront(); discard e.popFront();
Job h = new Job(d); Job k = h with { }; discard k.q.popFront();
PriorityQueue<string> p = new PriorityQueue(new List<string>()); p.insert(\"a\", 1); PriorityQueue<string> r = p with { };
discard p.extractMax(); Output.printLine(\"{d.size()} {e.size()} {h == k} {p.size()} {r.size()}\");",
    );
    agrees(&queues, "2 2 true 0 1\n");
}

/// `rename A.m as n` beside an `n` of the class: the class's own is the one that runs.
#[test]
fn a_rename_onto_a_name_the_class_declares() {
    let a = "open class A { constructor() {} open function m(): int { return 1; } }";
    let b = "open class B { constructor() {} open function n(): int { return 2; } }";
    let main = "K k = new K(); A a = k; Output.printLine(\"{k.n()} {k.m()} {a.m()}\");";
    let class = |head: &str, clauses: &str, own: &str| {
        format!("{a}\n{b}\n{head} {{ {clauses} constructor() {{}} function n(): int {{ {own} }} }}")
    };
    each(&[
        (
            &class("class K extends A", "rename A.m as n;", "return 9;"),
            main,
            "9 1 1\n",
        ),
        (
            &class(
                "class K extends A, B",
                "rename A.m as n; exclude B.n;",
                "return 9 + parent(A).m();",
            ),
            main,
            "10 1 1\n",
        ),
    ]);
}

/// A name that several clauses give the class is decided by all of them, in whatever order they stand.
#[test]
fn clauses_do_not_see_each_other_s_renames() {
    each(&[
        (
            "open class A { constructor() {} open function m(): string { return \"Am\"; } open function n(): string { return \"An\"; } }
open class B extends A { constructor() {} open function n(): string { return \"Bn\"; } }
open class K extends A, B { rename A.m as n; exclude B.n; exclude A.n; constructor() {} }",
            "K k = new K(); Output.printLine(\"{k.n()} {k.m()}\");",
            "Am Am\n",
        ),
        (
            "trait T { open function n(): int { return 1; } }
open class C0 { use T; rename T.n as k; constructor() {} }
open class C1 extends C0 { use T; rename T.n as k; exclude C0.n; constructor() {} }
open class C2 extends C1, C0 { use C1.k; use C0.n; constructor() {} }",
            "C2 c = new C2(); Output.printLine(\"{c.k()} {c.n()}\");",
            "1 1\n",
        ),
    ]);
}

/// `X?` over `(X | Y)?`, and a parameter the other way round: PHP takes `?X` for something else than `X | null` there.
#[test]
fn a_return_that_loses_a_member_of_a_nullable_union() {
    each(&[
        (
            "class X { constructor() {} } class Y { constructor() {} }
open class A { constructor() {} open function n(): (X | Y)? { return null; } open function k(): (int | string)? { return null; } }
class B extends A { constructor() {} function n(): X? { return new X(); } function k(): int? { return 3; } }",
            "A a = new B(); if (var q = a.n()) { Output.print(\"some \"); } if (var q = a.k()) { Output.print(\"some \"); }
A z = new A(); if (var q = z.n()) { Output.printLine(\"some\"); } else { Output.printLine(\"none\"); }",
            "some some none\n",
        ),
        (
            "open class A { constructor() {} open function m(int? a): string { return \"A\"; } }
class B extends A { constructor() {} function m((int | string)? a): string { return \"B\"; } }",
            "A a = new B(); Output.printLine(a.m(null) + a.m(3));",
            "BB\n",
        ),
    ]);
}

/// A method two ancestors declare with different returns, the narrower one kept.
#[test]
fn a_diamond_keeps_the_narrower_return() {
    let types = "open class A { constructor() {} open function m(): A { return this; } }
open class B extends A { constructor() {} open function m(): B { return this; } }
open class C extends A { constructor() {} }";
    let main = "E e = new E(); A a = e; discard e.m(); discard a.m(); Output.printLine(\"ok\");";
    for rest in [
        "open class E extends A, B { exclude A.m; constructor() {} }",
        "open class E extends B, C { use B.m; constructor() {} }",
        "open class E extends C, B { use B.m; constructor() {} }",
        "open class D extends C, B { exclude C.m; constructor() {} } open class E extends D, C { use D.m; constructor() {} }",
    ] {
        agrees(&program(&[], &format!("{types}\n{rest}"), main), "ok\n");
    }
    agrees(
        &program(
            &[],
            "trait T0 { open function m(): C3 { return new C3(); } }
trait T1 { open function m(): C0 { return new C3(); } }
open class C0 { use T1; constructor() {} }
open class C1 extends C0 { use T0; use T1; use T0.m; constructor() {} }
open class C3 extends C1 { constructor() {} }",
            "C1 c = new C1(); discard c.m(); Output.printLine(\"ok\");",
        ),
        "ok\n",
    );
}
