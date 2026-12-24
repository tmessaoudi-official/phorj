//! Checker tests — what a class may declare again: visibility, type and kind of a member that a
//! parent or a used trait also declares (DEC-583, DEC-779, DEC-816, DEC-819, DEC-852).

use super::support::*;

/// The codes of a program's errors, in order.
fn codes(src: &str) -> Vec<&'static str> {
    errors_of(src).iter().filter_map(|d| d.code).collect()
}

fn refused(code: &str, src: &str) {
    assert_eq!(codes(src), [code], "{src}\n{:?}", errors_of(src));
}

fn accepted(src: &str) {
    let errs = errors_of(src);
    assert!(errs.is_empty(), "{src}\n{errs:?}");
}

#[test]
fn a_private_method_is_neither_open_nor_abstract() {
    refused(
        "E-PRIVATE-OPEN",
        "open class P { open private function h(): int { return 1; } }",
    );
    refused(
        "E-PRIVATE-OPEN",
        "abstract class P { abstract private function h(): int; }",
    );
    refused(
        "E-PRIVATE-OPEN",
        "trait V { open private function h(): int { return 1; } }",
    );
    accepted("abstract class P { abstract protected function h(): int; }");
    accepted(
        "trait V { abstract private function h(): int; public function g(): int { return this.h(); } } \
         class K { use V; private function h(): int { return 1; } }",
    );
}

#[test]
fn an_override_is_not_narrower() {
    for (was, now, code) in [
        ("public", "private", Some("E-OVERRIDE-VISIBILITY")),
        ("public", "protected", Some("E-OVERRIDE-VISIBILITY")),
        ("public", "internal", Some("E-OVERRIDE-VISIBILITY")),
        ("protected", "private", Some("E-OVERRIDE-VISIBILITY")),
        ("protected", "internal", Some("E-OVERRIDE-VISIBILITY")),
        ("internal", "protected", Some("E-OVERRIDE-VISIBILITY")),
        ("", "private", Some("E-OVERRIDE-VISIBILITY")),
        ("public", "", None),
        ("", "public", None),
        ("protected", "public", None),
        ("protected", "protected", None),
        ("internal", "internal", None),
        ("internal", "public", None),
    ] {
        let src = format!(
            "open class P {{ open {was} function w(): int {{ return 9; }} }} \
             class Q extends P {{ {now} function w(): int {{ return 90; }} }}"
        );
        match code {
            Some(code) => refused(code, &src),
            None => accepted(&src),
        }
    }
}

#[test]
fn an_override_from_a_trait_or_a_grandparent_is_not_narrower() {
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class P { open public function w(): int { return 9; } } \
         trait V { protected function w(): int { return 90; } } \
         class Q extends P { use V; use V.w; }",
    );
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class G { open public function w(): int { return 9; } } \
         open class P extends G { } \
         class Q extends P { protected function w(): int { return 90; } }",
    );
}

#[test]
fn the_overload_that_answers_decides_the_visibility() {
    accepted(
        "open class P { open public function w(int a): int { return 9; } } \
         class Q extends P { private function w(string a): int { return 90; } \
             public function w(int a): int { return 91; } }",
    );
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class P { open public function w(int a): int { return 9; } } \
         class Q extends P { public function w(string a): int { return 90; } \
             private function w(int a): int { return 91; } }",
    );
}

#[test]
fn a_field_declared_again_keeps_type_and_reach() {
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class P { public int x = 1; } class Q extends P { private int x = 2; }",
    );
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class P { constructor(public int x) {} } \
         class Q extends P { constructor(protected int x) { parent.constructor(x); } }",
    );
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class P { public mutable int x = 1; } \
         class Q extends P { public private(set) mutable int x = 2; }",
    );
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class P { public static int x = 1; } class Q extends P { private static int x = 2; }",
    );
    refused(
        "E-FIELD-OVERRIDE",
        "open class P { public int x = 1; } class Q extends P { public string x = \"a\"; }",
    );
    refused(
        "E-FIELD-OVERRIDE",
        "open class P { static int x = 1; } class Q extends P { static string x = \"a\"; }",
    );
    refused(
        "E-FIELD-OVERRIDE",
        "open class P { public int x = 1; } trait V { public string x = \"a\"; } \
         class Q extends P { use V; }",
    );
    accepted("open class P { public int x = 1; } class Q extends P { public int x = 2; }");
    accepted("open class P { protected int x = 1; } class Q extends P { public int x = 2; }");
    accepted("open class P { static int x = 1; } class Q extends P { static int x = 2; }");
    accepted(
        "open class P { public protected(set) mutable int x = 1; } \
         class Q extends P { public mutable int x = 2; }",
    );
}

/// One mistake is one message: below the refused private field nothing is inherited.
#[test]
fn a_refused_private_field_is_not_passed_on() {
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class P { public int x = 1; } open class Q extends P { private int x = 2; } \
         class R extends Q { public string x = \"a\"; }",
    );
}

#[test]
fn one_name_is_static_or_per_object() {
    refused(
        "E-MEMBER-KIND",
        "class Box { static mutable int x = 1; constructor(public int x) {} }",
    );
    refused(
        "E-MEMBER-KIND",
        "open class P { static int x = 1; } class Q extends P { public int x = 2; }",
    );
    refused(
        "E-MEMBER-KIND",
        "open class P { public int x = 1; } class Q extends P { static int x = 2; }",
    );
    refused(
        "E-MEMBER-KIND",
        "trait V { static int x = 1; } class Q { use V; public int x = 2; }",
    );
    refused(
        "E-MEMBER-KIND",
        "open class P { static function w(): int { return 1; } } \
         class Q extends P { function w(): int { return 2; } }",
    );
    refused(
        "E-MEMBER-KIND",
        "open class P { open function w(): int { return 1; } } \
         class Q extends P { static function w(): int { return 2; } }",
    );
    // A parent's private member is not the subclass's.
    accepted("open class P { private static int x = 1; } class Q extends P { public int x = 2; }");
}

#[test]
fn a_field_and_a_hook_do_not_share_a_name() {
    refused(
        "E-HOOK-DUP",
        "trait V { string name { get => \"h\"; } } class Dog { mutable string name = \"d\"; use V; }",
    );
    refused(
        "E-HOOK-DUP",
        "trait V { string name { get => \"h\"; } } trait W { string name { get => \"w\"; } } \
         class Dog { use V; use W; }",
    );
    refused(
        "E-HOOK-DUP",
        "trait V { string name { get => \"h\"; } } trait W { mutable string name = \"w\"; } \
         class Dog { use W; use V; }",
    );
    refused(
        "E-HOOK-DUP",
        "open class Dog { int label { get => 4; } } \
         class Pup extends Dog { constructor(public int label) {} }",
    );
    accepted(
        "trait V { string name { get => \"h\"; } } class Dog { string name { get => \"d\"; } use V; }",
    );
    accepted(
        "open class Dog { constructor(public int label) {} } \
         class Pup extends Dog { constructor() { parent.constructor(1); } int label { get => 4; } }",
    );
}

#[test]
fn a_hook_declared_again_keeps_its_type() {
    refused(
        "E-FIELD-OVERRIDE",
        "open class P { int a { get => 1; } } class Q extends P { string a { get => \"x\"; } }",
    );
    accepted(
        "open class A {} class B extends A {} open class P { A a { get => new A(); } } \
         class Q extends P { B a { get => new B(); } }",
    );
}

#[test]
fn a_property_from_two_parents_is_settled_by_the_class() {
    let parents =
        "open class A { int label { get => 1; } } open class B { int label { get => 2; } } ";
    refused(
        "E-MI-FIELD-CONFLICT",
        &format!("{parents} class C extends A, B {{}}"),
    );
    refused(
        "E-MI-FIELD-CONFLICT",
        "open class A { int label { get => 1; } } open class B { constructor(public int label) {} } \
         class C extends A, B {}",
    );
    refused(
        "E-MI-FIELD-CONFLICT",
        "open class A { static int n = 1; } open class B { static int n = 2; } class C extends A, B {}",
    );
    refused(
        "E-MI-FIELD-CONFLICT",
        "trait V { public int x = 1; } trait W { public int x = 1; } \
         open class A { use V; } open class B { use W; } class C extends A, B {}",
    );
    accepted(&format!(
        "{parents} class C extends A, B {{ int label {{ get => 3; }} }}"
    ));
    accepted(
        "trait V { int label { get => 1; } } open class A { use V; } open class B { use V; } \
         class C extends A, B {}",
    );
}

#[test]
fn a_hook_inherits_the_accessor_it_does_not_declare() {
    let dog = "open class Dog { constructor(public mutable int raw) {} \
         int label { get => this.raw; set(int v) { this.raw = v * 10; } } } ";
    accepted(&format!(
        "{dog} class Pup extends Dog {{ int label {{ get => this.raw + 1; }} }} \
         function f(): void {{ Pup p = new Pup(2); p.label = 3; }}"
    ));
    accepted(&format!(
        "{dog} class Pup extends Dog {{ int label {{ set(int v) {{ this.raw = v; }} }} }} \
         function f(): int {{ return new Pup(2).label; }}"
    ));
    refused(
        "E-HOOK-NO-SET",
        "open class Dog { int label { get => 1; } } class Pup extends Dog { int label { get => 2; } } \
         function f(): void { Pup p = new Pup(); p.label = 3; }",
    );
}

#[test]
fn a_field_a_class_gets_twice_is_one_declaration() {
    let k = |own: &str| format!("trait V {{ public int x = 1; }} class K {{ use V; {own} }}");
    accepted(&k("public int x = 2;"));
    refused("E-FIELD-OVERRIDE", &k("public string x = \"a\";"));
    refused("E-FIELD-OVERRIDE", &k("private int x = 1;"));
    refused(
        "E-FIELD-OVERRIDE",
        "trait V { static int x = 1; } class K { use V; static int x = 2; }",
    );
    refused(
        "E-FIELD-OVERRIDE",
        "trait V { static int x = 1; } trait W { static int x = 1; } class K { use V; use W; }",
    );
    accepted(
        "trait V { public int x = 1; } trait W { public int x = 2; } class K { use V; use W; }",
    );
}

/// PHP refuses to load a class that breaks one of these.
#[test]
fn a_constant_keeps_its_type_and_visibility() {
    refused(
        "E-OVERRIDE-VISIBILITY",
        "open class P { public const int X = 4; } class C extends P { private const int X = 5; }",
    );
    refused(
        "E-FIELD-OVERRIDE",
        "open class P { public const int X = 4; } class C extends P { public const string X = \"s\"; }",
    );
    refused(
        "E-FIELD-OVERRIDE",
        "trait T { const int X = 4; } class C { use T; const int X = 5; }",
    );
    refused(
        "E-FIELD-OVERRIDE",
        "trait T { const int X = 4; } trait U { const int X = 5; } class C { use T; use U; }",
    );
    accepted("trait T { const int X = 4; } class C { use T; const int X = 4; }");
    // What a trait keeps to itself is the class's own once it is used, as for its fields.
    accepted(
        "trait T { private const int X = 4; } class C { use T; function x(): int { return C.X; } }",
    );
    refused(
        "E-CONST-VISIBILITY",
        "trait T { private const int X = 4; } open class C { use T; } class D extends C { function x(): int { return C.X; } }",
    );
    accepted(
        "open class P { public const int X = 4; } class C extends P { public const int X = 5; }",
    );
    accepted(
        "open class P { private const int X = 4; } class C extends P { public const string X = \"s\"; }",
    );
    accepted(
        "open class P { protected const int X = 4; } class C extends P { public const int X = 5; }",
    );
}

/// Only the class that declares a `private(set)` field writes it, so no subclass declares it again.
#[test]
fn a_private_set_field_is_not_declared_again() {
    let parent = "open class P { public private(set) mutable int x = 4; }";
    for c in [
        "class C extends P { public private(set) mutable int x = 7; }",
        "class C extends P { public mutable int x = 7; }",
        "class C extends P { int x { get => 9; } }",
        "class C extends P { constructor(public mutable int x) {} }",
        "trait T { public mutable int x = 7; } class C extends P { use T; }",
    ] {
        refused("E-FIELD-OVERRIDE", &format!("{parent} {c}"));
    }
    accepted(
        "open class P { public protected(set) mutable int x = 4; } class C extends P { public \
         protected(set) mutable int x = 7; }",
    );
}
