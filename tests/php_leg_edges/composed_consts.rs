//! The constants of a class PHP can only compose: a class with several parents, and every class above it, is an
//! interface and a trait there, where a constant is neither private nor said again (CONST-MULTI-PARENT-PHP).

use crate::agrees;

fn check(types: &str, main: &str, want: &str) {
    agrees(&crate::program(&[], types, main), want);
}

#[test]
fn a_parents_constant_and_the_classs_own() {
    let types = r#"open class P { public const int X = 5; constructor() {} function p(): int { return P.X; } }
open class Q { constructor() {} function q(): int { return 2; } }
class C extends P, Q { public const int X = 6; constructor() {} }"#;
    check(
        types,
        r#"var c = new C(); Output.printLine("{C.X} {P.X} {c.p()} {c.q()}");"#,
        "6 5 5 2\n",
    );
}

#[test]
fn a_private_constant_of_each_class() {
    let types = r#"open class P { private const int X = 5; constructor() {} function p(): int { return P.X; } }
open class Q { constructor() {} function q(): int { return 2; } }
class C extends P, Q { private const int X = 7; constructor() {} function c(): int { return C.X; } }"#;
    check(
        types,
        r#"var c = new C(); Output.printLine("{c.p()} {c.q()} {c.c()} {new P().p()}");"#,
        "5 2 7 5\n",
    );
}

#[test]
fn a_constant_reached_twice() {
    let types = r#"open class G { public const int X = 1; public const string S = "s"; constructor() {} }
open class P extends G { public const int X = 5; constructor() {} }
open class Q extends G { constructor() {} function q(): int { return Q.X; } }
class C extends P, Q { public const int X = 9; constructor() {} }"#;
    check(
        types,
        r#"var c = new C(); Output.printLine("{C.X} {P.X} {G.X} {Q.X} {c.q()} {C.S} {Q.S}");"#,
        "9 5 1 1 1 s s\n",
    );
}

#[test]
fn one_name_from_two_parents() {
    let types = r#"open class P { public const int X = 5; constructor() {} }
open class Q { public const int X = 6; constructor() {} }
class C extends P, Q { public const int X = 7; constructor() {} }"#;
    check(
        types,
        r#"var c = new C(); Output.printLine("{C.X} {P.X} {Q.X}");"#,
        "7 5 6\n",
    );
}

#[test]
fn an_heir_says_it_again() {
    let types = r#"open class P { public const int X = 5; constructor() {} }
open class Q { constructor() {} function q(): int { return 2; } }
open class C extends P, Q { public const int X = 6; constructor() {} }
class D extends C { public const int X = 7; constructor() {} }
class E extends C { constructor() {} }"#;
    check(
        types,
        r#"Output.printLine("{C.X} {P.X} {D.X} {E.X}");"#,
        "6 5 7 6\n",
    );
}

#[test]
fn another_heir_of_the_same_parent() {
    let types = r#"open class P { private const int X = 5; constructor() {} function p(): int { return P.X; } }
open class Q { constructor() {} function q(): int { return 2; } }
class C extends P, Q { constructor() {} }
class S extends P { private const string X = "s"; constructor() {} function s(): string { return S.X; } }
class E extends C2 { private const bool X = true; constructor() {} function e(): bool { return E.X; } }
open class C2 extends P, Q { constructor() {} }"#;
    check(
        types,
        r#"Output.printLine("{new C().p()} {new S().p()} {new S().s()} {new E().e()} {new E().p()}");"#,
        "5 5 s true 5\n",
    );
}

#[test]
fn a_traits_constants() {
    let types = r#"trait Tr { protected const int X = 3; private const int Y = -4; public const int Z = 9; function t(): int { return Tr.X + Tr.Y; } }
open class P { use Tr; constructor() {} function p(): int { return P.X - P.Y; } }
open class Q { constructor() {} }
class C extends P, Q { public const int Z = 4; constructor() {} function c(): int { return C.X * P.X; } }
class Plain { use Tr; constructor() {} function z(): int { return Plain.X + Plain.Y; } }"#;
    check(
        types,
        r#"Output.printLine("{new C().t()} {new P().t()} {new Plain().t()} {C.Z} {P.Z} {Plain.Z} {new C().p()} {new C().c()} {new P().p()} {new Plain().z()}");"#,
        "-1 -1 -1 4 9 9 7 9 7 -1\n",
    );
}

/// The value of a hidden constant is written where it is read; a long one once, in a function of its own.
#[test]
fn a_long_constant_is_written_once() {
    let types = format!(
        r#"open class P {{ protected const string L = "{}"; public string own = P.L; constructor() {{}} open function p(): int {{ return String.length(P.L + P.L); }} }}
open class Q {{ constructor() {{}} open function q(): int {{ return 1; }} }}
class C extends P, Q {{ constructor() {{}} function c(): int {{ return String.length(C.L); }} }}"#,
        "long ".repeat(400)
    );
    let main = r#"var c = new C(); Output.printLine("{c.p()} {c.c()} {String.length(c.own)} {new P().p()}");"#;
    let src = crate::program(&["Core.String"], &types, main);
    crate::agrees(&src, "4000 2000 2000 4000\n");
    let php = phorj::cli::cmd_transpile(&src).expect("transpiles");
    // Its declaration in the class that has it, and the one copy its trait reads.
    assert!(
        php.matches(&"long ".repeat(400)).count() <= 3,
        "{}",
        php.len()
    );
}

/// The VM compiles the methods of a trait no class uses.
#[test]
fn a_trait_nothing_uses_reads_its_constant() {
    let types = r#"trait T { private const string X = "q"; protected const int N = 2; function t(): string { return T.X; } function n(): int { return T.N + 1; } }"#;
    check(types, r#"Output.printLine("ok");"#, "ok\n");
}
