//! PHP transpiler tests — statics and composition across a multi-parent decomposition (plan row 4c,
//! KNOWN_ISSUES STATIC-COMPOSITION-PARITY).

use super::emit;
use crate::parser::Parser;
use crate::tokenizer::lex;

fn php(src: &str) -> String {
    let tokens = lex(src).expect("lex");
    let prog = Parser::new(tokens).parse_program().expect("parse");
    emit(&prog, &crate::checker::Reified::default()).expect("emit")
}

#[test]
fn a_decomposed_parents_static_method_is_static_in_its_interface() {
    // Item 3: `A` is decomposed (an ancestor of a multi-parent class) into `interface IA` + `trait TA`.
    // The interface declared `fa` non-static while the trait body defines it `static`, and PHP
    // rejects the class: `Cannot make non static method IA::fa() static in class A`.
    let out = php(
        "open class A { static function fa(): int { return 1; } function g(): int { return 2; } } \
         open class B { int j = 2; } class M extends A, B {}",
    );
    assert!(
        out.contains("public static function fa(): int;"),
        "the interface must declare `fa` static:\n{out}"
    );
    // An instance method keeps its non-static signature.
    assert!(out.contains("public function g(): int;"), "{out}");
}

#[test]
fn an_inherited_static_names_its_owners_slot() {
    // Item 2: `M.sa` is A's ONE slot on the native legs, so the PHP must name `A::$sa`. With `A`
    // decomposed (a parent of a multi-parent class) `M::$sa` would be M's own trait copy, a second slot.
    let out = php(
        "open class A { static mutable int sa = 2; } open class B { function g(): int { return 1; } } \
         class M extends A, B {} \
         function main(): void { M.sa = 7; int v = M.sa; }",
    );
    assert!(
        out.contains("A::$sa = 7;"),
        "the write must name A's slot:\n{out}"
    );
    assert!(!out.contains("M::$sa"), "no second slot through M:\n{out}");
    // A redeclaring subclass keeps its own.
    let own = php(
        "open class A { static mutable int sa = 2; } class M extends A { static mutable int sa = 5; } \
         function main(): void { M.sa = 7; }",
    );
    assert!(own.contains("M::$sa = 7;"), "{own}");
}

#[test]
fn trait_initializers_run_in_the_using_classs_constructor() {
    // Item 4: a trait never synthesizes an init-only `__construct` (two such traits collide fatally,
    // and a user's own constructor overrode it); the using class runs the set, now through its own
    // `__phorj_init_<C>` reached by the prelude's `__phorj_inits()` (DEC-575, row 4h).
    let out = php(
        "function n(int v): int { return v; } trait T { int k = n(9); } trait R { int r = n(4); } class U { use T; use R; } \
         class W { use T; int j; constructor(int j0) { this.j = j0; } }",
    );
    let trait_t = out
        .split("trait T {")
        .nth(1)
        .unwrap()
        .split('}')
        .next()
        .unwrap();
    assert!(
        !trait_t.contains("__construct"),
        "trait T must not construct:\n{out}"
    );
    assert!(
        out.contains(
            "function __phorj_init_U(): void {\n        $this->k = n(9);\n        $this->r = n(4);"
        ) && out.contains("function __construct() {\n        $this->__phorj_inits();"),
        "U's constructor runs both trait sets:\n{out}"
    );
    let w = out.split("class W {").nth(1).unwrap();
    assert!(
        w.contains(
            "function __construct(int $j0) {\n        $this->__phorj_inits();\n        $this->j = $j0;"
        ) && w.contains("function __phorj_init_W(): void {\n        $this->k = n(9);"),
        "W's own constructor runs the trait set first:\n{out}"
    );
}

#[test]
fn a_trait_constructor_user_keeps_it_and_its_prelude_runs_the_users_set() {
    // The trait's `__construct` is the class's (a synthesized zero-arg `__construct` would override
    // it); its prelude calls the virtual `__phorj_inits()`, so the user's whole set runs there, more
    // initializers than the trait's own included (row 4h replaced the plan-built route of row 4c).
    let plain = php(
        "function n(int v): int { return v; } trait T { int k = n(9); int m; constructor(int m0) { this.m = m0; } } class U { use T; }",
    );
    let u = plain
        .split("class U {")
        .nth(1)
        .unwrap()
        .split('}')
        .next()
        .unwrap();
    assert!(
        !u.contains("__construct"),
        "U keeps T's constructor:\n{plain}"
    );
    let more = php(
        "function n(int v): int { return v; } trait T { int k = n(9); int m; constructor(int m0) { this.m = m0; } } trait R { int r = n(4); } \
         class U { use T; use R; int j = n(3); }",
    );
    let u = more.split("final class U {").nth(1).unwrap();
    assert!(
        !u.contains("__construct"),
        "U keeps T's constructor:\n{more}"
    );
    assert!(
        more.contains("function __construct(int $m0) {\n        $this->__phorj_inits();\n        $this->m = $m0;")
            && u.contains(
                "function __phorj_init_U(): void {\n        $this->k = n(9);\n        $this->r = n(4);\n        $this->j = n(3);"
            ),
        "{more}"
    );
}

#[test]
fn a_synthesized_constructor_promotes_initializes_then_runs_bodies() {
    // The native order across a multi-parent plan: every promoted param, the initializer set, then the
    // bodies (it interleaved promotion and bodies per parent before). A decomposed parent with no
    // constructor still runs its own initializer. CTOR-PLAN-SHARED-SCOPE: each body with a statement
    // runs as its own private method, after the initializers; an empty body gets no call.
    let out = php(
        "function n(int v): int { return v; } open class A { mutable int x = n(1); constructor(public int a) { this.x = this.a + 10; } } \
         open class B { int y = n(2); constructor(public int b) {} } class M extends A, B {}",
    );
    let m = out.split("final class M").nth(1).unwrap();
    assert!(
        m.contains(
            "$this->a = $a;\n        $this->b = $b;\n        $this->__phorj_inits();\n        $this->__phorj_ctor_M_0($a);\n    }"
        ) && m.contains(
            "private function __phorj_ctor_M_0(int $a): void {\n        $this->x = $this->a + 10;\n    }"
        ) && !m.contains("__phorj_ctor_M_1") && m.contains(
            "function __phorj_inits(): void {\n        $this->__phorj_init_A();\n        $this->__phorj_init_B();"
        ),
        "{out}"
    );
    let only_init =
        php("function n(int v): int { return v; } open class A { int x = n(1); } open class B { int y = n(2); } class M extends A, B {}");
    let a = only_init.split("class A implements IA {").nth(1).unwrap();
    assert!(
        a.contains("public function __construct() {\n        $this->__phorj_inits();")
            && only_init.contains("function __phorj_init_A(): void {\n        $this->x = n(1);"),
        "{only_init}"
    );
}

#[test]
fn a_decomposed_parents_protected_static_is_public_and_restricted_inits_run_in_scope() {
    // DEC-574: `M.sa` is A's one slot, named `A::$sa` from M, which PHP does not count as a subclass —
    // so the decomposed parent's static is `public` (the checker enforces `protected`).
    let out = php(
        "open class A { protected static mutable int sa = 2; } open class B {} class M extends A, B {}",
    );
    assert!(out.contains("public static int $sa = 2;"), "{out}");
    assert!(!out.contains("protected static int $sa"), "{out}");
    // Safety F6: a non-public computed static is assigned inside the class's scope.
    let init = php(
        "function k(): int { return 1; } class C { protected static int c = k(); } function main(): void {}",
    );
    assert!(
        init.contains("(\\Closure::bind(static function () { C::$c = k(); }, null, C::class))();"),
        "{init}"
    );
}

/// MI-HOOK-OVER-FIELD: a multi-parent class that reaches a field hooked through one parent and plain
/// through another is refused (the native legs read the plain arm's storage; one PHP property cannot).
#[test]
fn a_field_hooked_on_one_arm_and_plain_on_another_is_refused() {
    let src = "package Main; open class Animal { constructor(public mutable string name) {} } \
        open class Dog extends Animal { string name { get => \"h\"; set(string v) { } } } \
        open class Cat extends Animal {} class M extends Dog, Cat {}";
    let tokens = lex(src).expect("lex");
    let prog = Parser::new(tokens).parse_program().expect("parse");
    let err = emit(&prog, &crate::checker::Reified::default()).expect_err("refused");
    assert!(
        err.contains("reaches field `name` hooked through one parent and plain through another"),
        "{err}"
    );
    // One arm only: it transpiles.
    let ok = src
        .replace("class M extends Dog, Cat", "class M extends Dog, Other")
        .replace("open class Cat extends Animal {}", "open class Other {}");
    let out = php(&ok);
    assert!(out.contains("public string $name {"), "{out}");
    // The plain field leaves `TAnimal` and the non-hooking composer declares it (else a dynamic property).
    assert!(
        !out.contains("trait TAnimal {\n    public string $name;"),
        "{out}"
    );
    assert!(
        out.contains(
            "class Animal implements IAnimal {\n    use TAnimal;\n    public string $name;"
        ),
        "{out}"
    );
}

#[test]
fn a_hooked_trait_field_leaves_the_trait_and_every_user_declares_it() {
    let src = "package Main; trait U { mutable string name = \"u\"; } \
        class Dog { use U; string name { get => \"h\"; set(string v) { } } } \
        class Other { use U; } open class P { use U; } class Q extends P {}";
    let out = php(src);
    assert!(!out.contains("trait U {\n    public string $name"), "{out}");
    assert!(
        out.contains("final class Other {\n    use U;\n    public string $name;"),
        "{out}"
    );
    assert!(
        out.contains("class P {\n    use U;\n    public string $name;"),
        "{out}"
    );
    assert!(
        !out.contains("final class Q extends P {\n    public string $name;"),
        "{out}"
    );
    assert!(out.contains("public string $name {"), "{out}");
    // A multi-parent class that names the trait itself declares the field (else a dynamic property).
    let multi = "package Main; trait U { mutable string name = \"u\"; } open class A {} open class B {} \
        class M extends A, B { use U; } class Dog { use U; string name { get => \"h\"; set(string v) { } } }";
    let out = php(multi);
    assert!(
        out.contains("use TA, TB, U;\n    public string $name;"),
        "{out}"
    );
    // A decomposed class naming the trait hands the field to its composers: each declares it.
    let decomposed = "package Main; trait U { mutable string name = \"u\"; } open class Animal { use U; } \
        open class Dog extends Animal { string name { get => \"h\"; set(string v) { } } } \
        open class Cat { use U; } open class B {} class M extends Dog, B {} class N extends Cat, B {}";
    let out = php(decomposed);
    assert!(
        out.contains(
            "class Animal implements IAnimal {\n    use TAnimal;\n    public string $name;"
        ),
        "{out}"
    );
    assert!(
        out.contains("class Cat implements ICat {\n    use TCat;\n    public string $name;"),
        "{out}"
    );
    let n = &out[out.find("final class N implements ICat, IB {").expect("N")..];
    assert!(
        n[..n.find("\n}").expect("end")].contains("\n    public string $name;"),
        "{out}"
    );
    // A multi-parent class naming the trait plain while a parent hooks the field: refused.
    let own_plain = "package Main; trait U { mutable string name = \"u\"; } \
        open class Dog { use U; string name { get => \"h\"; set(string v) { } } } open class B {} \
        class M extends Dog, B { use U; }";
    let tokens = lex(own_plain).expect("lex");
    let prog = Parser::new(tokens).parse_program().expect("parse");
    let err = emit(&prog, &crate::checker::Reified::default()).expect_err("refused");
    assert!(
        err.contains("hooked through one parent and plain through another"),
        "{err}"
    );
    // A promoted trait parameter a user hooks is taken plain and assigned in the trait's
    // constructor, so the property is declared only by the classes using the trait.
    let promoted = "package Main; trait U { constructor(public mutable string name) {} } \
        class Dog { use U; string name { get => \"h\"; } }";
    let tokens = lex(promoted).expect("lex");
    let prog = Parser::new(tokens).parse_program().expect("parse");
    let php = emit(&prog, &crate::checker::Reified::default()).expect("transpiles");
    assert!(
        php.contains("function __construct(string $name) {\n        $this->name = $name;\n    }"),
        "{php}"
    );
    // A multi-parent class whose other parent reaches the field plain through the trait: refused.
    let mixed =
        "package Main; trait U { mutable string name = \"u\"; } open class Animal { use U; } \
        open class Dog extends Animal { string name { get => \"h\"; set(string v) { } } } \
        open class Cat { use U; } class M extends Dog, Cat {}";
    let tokens = lex(mixed).expect("lex");
    let prog = Parser::new(tokens).parse_program().expect("parse");
    let err = emit(&prog, &crate::checker::Reified::default()).expect_err("refused");
    assert!(
        err.contains("hooked through one parent and plain through another"),
        "{err}"
    );
}
