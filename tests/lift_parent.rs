//! `parent::m()`, `A::m()` and `self::m()`: PHP writes a call of an ancestor's method, of a static method and of a
//! method of this object alike, and phorj has a form for each. Each program is lifted and run on every leg.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use phorj::lift::lifter::lift_source;
use std::process::Command;

fn run_php(source: &str, tag: &str) -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let name = format!("phorj_parent_{}_{tag}.php", std::process::id());
    let file = std::env::temp_dir().join(name);
    std::fs::write(&file, source).unwrap();
    let out = Command::new(&php).arg("-n").arg(&file).output();
    let _ = std::fs::remove_file(&file); // left over at worst
    let Ok(out) = out else {
        let required = std::env::var("PHORJ_REQUIRE_PHP").as_deref() == Ok("1");
        assert!(!required, "PHORJ_REQUIRE_PHP=1 but `{php}` does not run");
        return None;
    };
    assert!(out.status.success(), "{tag}: {out:?}\n{source}");
    Some(String::from_utf8(out.stdout).unwrap())
}

fn agrees(tag: &str, source: &str, want: &str) -> String {
    let draft = lift_source(source).unwrap_or_else(|e| panic!("{tag}: {e}"));
    let said = cmd_treewalk(&draft).unwrap_or_else(|e| panic!("{tag}: {e}\n{draft}"));
    assert_eq!(said, want, "{tag}: tree-walker\n{draft}");
    assert_eq!(cmd_run(&draft).unwrap(), want, "{tag}: VM\n{draft}");
    let back = cmd_transpile(&draft).unwrap();
    for (leg, php) in [("the PHP itself", source), ("PHP again", &back)] {
        if let Some(said) = run_php(php, tag) {
            assert_eq!(said, want, "{tag}: {leg}\n{php}");
        }
    }
    draft
}

const FAMILY: &str = r#"<?php
class Base { const K = 5; public static int $c = 2; public function __construct(protected int $x = 9) {} public static function s(int $k): int { return $k * 2; } public function n(int $k): int { return self::s($k) + self::h($k) + self::K + self::$c + self::own(); } private function h(int $k): int { return $k; } public function own(): int { return 100; } }
class Mid extends Base { public function z(): int { return parent::s(2) + PARENT::n(1) + $this->x + parent::K + parent::$c + Base::n(3); } public function n(int $k): int { return Base::n($k) * 2; } }
class Low extends Mid { public function __construct(int $y) { $y = $y + 1; parent::__construct($y); } public function n(int $k): int { return 1 + self::q() + parent::n($k) + Base::n($k) + Mid::n(1); } public function q(): int { return 7; } }
class BadError extends InvalidArgumentException { public function __construct(private string $k) { parent::__construct("bad " . $k); } public function k(): string { return $this->k; } }
class NoError extends RuntimeException { public function __construct() { parent::__construct(); } }
class Under extends Low { public function k(): int { return parent::K + parent::$c + parent::s(1); } }
echo (new Under(1))->k(), "\n";
echo (new Mid(4))->z(), "\n", (new Low(4))->n(2), "\n", (new Low(1))->z(), "\n";
try { throw new BadError("x"); } catch (BadError $e) { echo $e->getMessage(), $e->k(), "\n"; }
try { throw new NoError(); } catch (NoError $e) { echo "[", $e->getMessage(), "]\n"; }
"#;

#[test]
fn a_call_names_whose_method_it_runs() {
    let draft = agrees("family", FAMILY, "9\n241\n567\n239\nbad xx\n[]\n");
    for form in [
        "parent.constructor(yLocal)",
        "parent(Base).n(k)",
        "Base::s(k) + this.h(k) + Base::K",
        "parent.constructor(\"bad {k}\")",
    ] {
        assert!(draft.contains(form), "{form}\n{draft}");
    }
}

/// `self::m()` runs this class's `m` for an object of a class below too, which phorj has no call for.
#[test]
fn a_method_a_class_below_writes_again_is_not_called_through_self() {
    let source = |how: &str| {
        format!(
            "<?php\nclass A {{ {how} function m(): int {{ return 1; }} public function n(): int {{ return self::m(); }} }}\n\
             class B extends A {{ }}\nclass C extends B {{ public function m(): int {{ return 2; }} }}\n\
             class Z {{ public function m(): int {{ return 3; }} }}\necho (new C())->n();\n"
        )
    };
    let said = lift_source(&source("public")).unwrap_err();
    assert!(said.contains("`A::m()` runs the method of `A`"), "{said}");
    let coded = "<?php\nclass BadError extends RuntimeException { public function __construct() { parent::__construct('m', 5); } }\n";
    let refused = lift_source(coded).unwrap_err();
    assert!(
        refused.contains("a phorj error holds its message alone"),
        "{refused}"
    );
    let draft = agrees("private", &source("private"), "1");
    assert!(draft.contains("return this.m();"), "{draft}");
}

/// The files of a project know one another's classes, and one lookup does not read them all again.
#[test]
fn a_long_family_lifts_in_time() {
    let mut source = String::from("<?php\nclass C0 { public function m(): int { return 1; } }\n");
    for i in 1..1_000 {
        source += &format!(
            "class C{i} extends C{} {{ public function k{i}(): int {{ return self::m() + parent::m(); }} }}\n",
            i - 1
        );
    }
    let started = std::time::Instant::now();
    assert!(lift_source(&source).is_ok());
    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
    let far = "<?php\nclass A extends Far { public function m(): int { return Far::make() + parent::other(); } }\n";
    let draft = lift_source(far).unwrap();
    assert!(
        draft.contains("return Far::make() + parent.other();"),
        "{draft}"
    );
    let ring = "<?php\nclass A extends B { public function m(): int { return self::m(); } }\nclass B extends A {}\n";
    assert!(lift_source(ring).is_ok());
}

/// A name is written as its declaration writes it, and `__toString` as the `toString` it becomes.
#[test]
fn a_method_is_called_as_it_is_declared() {
    let source = r#"<?php
class A { public function getX(): int { return 1; } public function __toString(): string { return "a"; } public function n(): int { return a::getx(); } }
class B extends A { public function n(): int { return parent::GetX() + a::GETX() + self::NN(); } private function nn(): int { return 5; } public function __TOSTRING(): string { return parent::__tostring() . "b"; } }
class C extends B { public function __toString(): string { return A::__toString() . "c" . (new B())->__toString(); } }
echo (new A())->n(), (new B())->n(), new B(), new C(), "\n";
"#;
    agrees("spelled", source, "17abacab\n");
}

/// `ucFirst` the method does not make `ucfirst()` a function of the file.
#[test]
fn a_method_does_not_name_a_function() {
    let source = r#"<?php
interface Words { public function strToUpper(string $s): string; }
class Name implements Words { public function ucFirst(string $s): string { return ucfirst($s); } public function strToUpper(string $s): string { return strtoupper($s); } }
function shout(string $s): string { return $s . "!"; }
echo (new Name())->ucFirst("ab"), (new Name())->strToUpper("cd"), SHOUT("e"), UCFIRST("fg"), "\n";
"#;
    agrees("methods", source, "AbCDe!Fg\n");
}

/// One file does not show the classes of the others.
#[test]
fn a_call_through_self_in_one_file_says_what_it_cannot_see() {
    let said = "// verify: `self::m()` runs the method of `A`.";
    let source = |class: &str, how: &str| {
        let body = "{ return 1; } public function n(): int { return self::m(); }";
        lift_source(&format!(
            "<?php\n{class} A {{ {how} function m(): int {body} }}\n"
        ))
        .unwrap()
    };
    assert!(source("class", "public").contains(said));
    for (class, how) in [
        ("final class", "public"),
        ("class", "private"),
        ("class", "final public"),
        ("class", "public static"),
    ] {
        let draft = source(class, how);
        assert!(!draft.contains(said), "{class} {how}\n{draft}");
    }
}

/// A class below may not write its own of a `final` method, and the method named is the one that runs.
#[test]
fn a_call_through_self_of_an_inherited_method_names_its_class() {
    let draft = |how: &str| {
        lift_source(&format!(
            "<?php\nclass A {{ {how} function m(): int {{ return 1; }} }}\n\
             class B extends A {{ public function n(): int {{ return self::m(); }} }}\n"
        ))
        .unwrap()
    };
    let open = draft("public");
    let said = "// verify: `self::m()` runs the method of `A`.";
    assert!(open.contains(said), "{open}");
    let last = draft("final public");
    assert!(!last.contains("// verify: `self::m()`"), "{last}");
}

/// A method of an enum is a function of the draft: a call of it through `self::` takes the case it runs on, and
/// no function of the file with that name is called in its place.
#[test]
fn self_in_an_enum_calls_the_method_of_the_enum() {
    let source = r#"<?php
function m(): string { return "free"; }
enum S {
    case X; case Y;
    public function m(): string { return $this === self::Y ? "Y" : "X"; }
    public static function made(): string { return "static"; }
    public function n(): string { return self::m() . S::m() . self::made() . m(); }
}
echo S::Y->n(), S::made(), "\n";
"#;
    agrees("enum_self", source, "YYstaticfreestatic\n");
}

/// The statements of a file become its `main`, so a parameter `$main` is renamed, and an argument `main:` with it.
#[test]
fn an_argument_named_main_follows_its_parameter() {
    let source = r#"<?php
function a(int $main): int { return $main; }
class C { public function __construct(private int $main) {} public function m(int $main): int { return $main + $this->main; } }
echo a(main: 1), (new C(main: 2))->m(main: 3), "\n";
"#;
    agrees("main", source, "15\n");
}

/// A class with the name of a phorj module, beside a PHP function that module holds: `Math.abs(x)` would
/// be both.
#[test]
fn a_class_named_like_a_needed_module_is_refused() {
    let class = |name: &str, body: &str| {
        format!("<?php\nclass {name} {{ public static function abs(int $x): int {{ return 42; }} }}\n{body}\n")
    };
    for (name, body, module) in [
        ("Math", "echo Math::abs(-3), abs(-3);", "Core.Math"),
        ("Output", "echo Output::abs(-3);", "Core.Output"),
    ] {
        let e = lift_source(&class(name, body)).unwrap_err();
        assert!(e.contains(&format!("`{module}`")), "{name}: {e}");
    }
    let used = "<?php\nnamespace App;\nuse Lib\\Math;\nfunction f(int $x): int { return Math::abs($x) + abs($x); }\n";
    let e = lift_source(used).unwrap_err();
    assert!(e.contains("`Core.Math`"), "{e}");
    agrees(
        "own",
        &class("Math", "echo Math::abs(-3), \"\\n\";"),
        "42\n",
    );
}
