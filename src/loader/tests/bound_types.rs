//! BOUND-NAME-NOT-MANGLED — a type-parameter bound (`<T: Named>`) names an interface, and the loader
//! resolves every other type name a declaration carries (`extends`, `implements`, parameter, return and
//! `throws` types) to its mangled FQN, but until this row not that one. A bound written in a library
//! package, or naming an imported interface, then named a type that no longer existed, so a conforming
//! type argument was refused with `E-BOUND-NOT-SATISFIED` and a call through the bound inside the body
//! failed with "type `Named` has no method". Every kind of declaration that carries bounds is covered:
//! a free function, a generic class, a generic method and a generic enum.

use super::*;

const NAMED: &str =
    "package Acme.Lib;\n\npublic interface Named {\n    function name(): string;\n}\n";

const LIB: &str = "package Acme.Lib;\n\n\
    public class Box<T: Named> {\n    constructor(public T v) {}\n    \
    public function show(): string { return this.v.name(); }\n}\n";

const UTIL: &str = "package Acme.Lib;\n\n\
    public class Util {\n    \
    public static function hello<T: Named>(T x): string { return x.name(); }\n}\n";

const SLOT: &str = "package Acme.Lib;\n\n\
    public enum Slot<T: Named> {\n    Empty,\n    Full(T item),\n}\n";

fn checks(u: &Unit) -> Result<String, String> {
    crate::cli::check_program(&u.program, &u.diag_src)
}

/// `Main` imports only the library types `body` names (an unused import is `E-UNUSED-IMPORT`).
fn main_with(body: &str) -> String {
    let imports: String = [("Box", "Box"), ("Util", "Util"), ("Full", "Slot")]
        .iter()
        .filter(|(used, _)| body.contains(used))
        .map(|(_, ty)| format!("import Acme.Lib.{ty};\n"))
        .collect();
    format!(
        "package Main;\n\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n\
         import Acme.Lib.Named;\n{imports}\n\
         class Cat implements Named {{\n    public function name(): string {{ return \"tom\"; }}\n}}\n\
         class Dog {{\n    public function bark(): string {{ return \"woof\"; }}\n}}\n\
         function greet<T: Named>(T x): string {{ return x.name(); }}\n\n\
         #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n    {body}\n}}\n"
    )
}

fn project(body: &str) -> (TempDir, PathBuf) {
    let tmp = TempDir::new();
    tmp.write("src/Acme/Lib/Named.phg", NAMED);
    tmp.write("src/Acme/Lib/Box.phg", LIB);
    tmp.write("src/Acme/Lib/Util.phg", UTIL);
    tmp.write("src/Acme/Lib/Slot.phg", SLOT);
    let main = tmp.write("src/main.phg", &main_with(body));
    (tmp, main)
}

/// Each conforming route checks clean: the library class's own bound (construction and the body's
/// call through `T`), the library method's bound, the library enum's bound, and `Main`'s free
/// function bounded by the imported interface.
#[test]
fn a_bound_naming_a_library_interface_accepts_a_conforming_type() {
    for body in [
        "Output.printLine(new Box(new Cat()).show());",
        "Output.printLine(Util.hello(new Cat()));",
        "Slot<Cat> s = new Full(new Cat());\n    Output.printLine(\"made\");",
        "Output.printLine(greet(new Cat()));",
    ] {
        let (_tmp, main) = project(body);
        let u = load(&main).expect("loads");
        if let Err(e) = checks(&u) {
            panic!("`{body}` should check clean, got:\n{e}");
        }
    }
}

/// The bound still binds once it resolves: a non-conforming type is refused on every route.
#[test]
fn a_bound_naming_a_library_interface_still_refuses_a_non_conforming_type() {
    for body in [
        "Output.printLine(new Box(new Dog()).show());",
        "Output.printLine(Util.hello(new Dog()));",
        "Slot<Dog> s = new Full(new Dog());\n    Output.printLine(\"made\");",
        "Output.printLine(greet(new Dog()));",
    ] {
        let (_tmp, main) = project(body);
        let u = load(&main).expect("loads");
        let e = checks(&u).expect_err(body);
        assert!(
            e.contains("does not satisfy the bound") && e.contains("Dog"),
            "`{body}`: {e}"
        );
    }
}
