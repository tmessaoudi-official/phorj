//! DEC-634 (a), defect CTOR-OVERLOAD-ACCEPTED: a class may declare one constructor. A second one is
//! refused at check time (`E-DUP-CTOR`). Before, it checked clean and the legs disagreed at `new`:
//! the VM ran the wrong body, the tree-walker faulted on the arity, PHP refused the redeclared
//! `__construct`.

use phorj::cli::cmd_check;

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
";

fn check(body: &str) -> Result<String, String> {
    cmd_check(&format!("{HEAD}{body}"))
}

#[test]
fn a_second_constructor_is_refused() {
    let err = check(
        "class P { int q = 3; constructor() {} constructor(int y) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void { P p = new P(4); Output.printLine(\"ok\"); }
",
    )
    .expect_err("two constructors must be refused");
    assert!(err.contains("E-DUP-CTOR"), "{err}");
    assert!(
        err.contains("static"),
        "the hint names a static factory: {err}"
    );
    // The error sits at the SECOND constructor (line 4, column of its `constructor`).
    assert!(err.contains("at 4:"), "{err}");
}

#[test]
fn two_constructors_with_the_same_parameters_are_refused_too() {
    let err = check(
        "class P {
  constructor(int a) {}
  constructor(int b) {}
}
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"ok\"); }
",
    )
    .expect_err("two constructors must be refused");
    assert!(err.contains("E-DUP-CTOR"), "{err}");
}

#[test]
fn one_constructor_still_checks() {
    check(
        "class P { constructor(public int y) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void { P p = new P(4); Output.printLine(\"{p.y}\"); }
",
    )
    .expect("one constructor is fine");
}

#[test]
fn a_second_constructor_in_a_trait_is_refused() {
    let err = check(
        "trait T { mutable int q = 3; constructor() { this.q = 1; } constructor(int y) { this.q = y; } }
class C { use T; }
#[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(4); Output.printLine(\"{c.q}\"); }
",
    )
    .expect_err("two constructors in a trait must be refused");
    assert!(err.contains("E-DUP-CTOR"), "{err}");
    assert!(err.contains("trait `T`"), "{err}");
}
