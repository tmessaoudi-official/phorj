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
