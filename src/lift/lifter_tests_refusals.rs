//! What the lift says when it refuses or drops something: the reason is the right one, and it names the place.

use super::lifter::lift_source;

fn refused(src: &str) -> String {
    match lift_source(src) {
        Err(e) => e,
        Ok(out) => panic!("expected a refusal, got:\n{out}"),
    }
}

fn drafted(src: &str) -> String {
    lift_source(src).unwrap_or_else(|e| panic!("refused: {e}\n{src}"))
}

fn checks_clean(src: &str) -> String {
    let out = drafted(src);
    let prog = crate::cli::parse_program(&out).unwrap_or_else(|e| panic!("parse: {e}\n{out}"));
    crate::cli::check_and_expand(&prog, &out).unwrap_or_else(|e| panic!("check: {e}\n{out}"));
    out
}

#[test]
fn a_namespace_that_becomes_core_is_refused_in_any_case() {
    for ns in ["Core", "core", "core\\mail", "Core\\Mail"] {
        let e = refused(&format!(
            "<?php\nnamespace {ns};\nfunction f(): int {{ return 1; }}\n"
        ));
        assert!(e.contains("reserved `Core.` package root"), "{ns}: {e}");
    }
}

#[test]
fn an_enum_that_loses_its_interfaces_says_so() {
    let out = lift_source(
        "<?php\ninterface HasLabel { public function label(): string; }\n\
         enum Suit implements HasLabel { case A; public function label(): string { return \"a\"; } }\n",
    )
    .expect("lifts");
    assert!(
        out.contains("// CANNOT LIFT: the enum `Suit` implements `HasLabel`"),
        "{out}"
    );
}

#[test]
fn a_class_is_found_whatever_the_case_of_its_name() {
    let out = checks_clean(
        "<?php\ninterface Shape { public function v(): int; }\n\
         class Foo implements shape { public int $n = 1; public function v(): int { return $this->n; } }\n\
         function g(foo $x): int { return $x instanceof FOO ? $x->n : 0; }\n\
         function k(?foo $x): int { return 2; }\n\
         function h(): foo { return new FOO(); }\necho g(h()) + k(null);\n",
    );
    assert!(!out.contains("FOO") && !out.contains("foo"), "{out}");
    // Every place of a return type, and no other word that differs from a class by case only.
    checks_clean(
        "<?php\nclass Foo { public int $n = 4; }\ninterface Maker { public function mk(): foo; }\n\
         $f = fn(int $q): foo => new foo();\necho $f(1)->n;\n",
    );
    let out = checks_clean(
        "<?php\nclass Money { public function __construct(public int $v) {} }\n\
         class Kinds { const int MONEY = 7; }\n\
         class Opt { public int $extends = 1; public int $use = 2; }\n\
         function money(int $v): Money { return new Money($v); }\n\
         function g(int $a, Money $m): int { return $a + $m->v; }\n\
         $o = new Opt();\necho g($o->extends, money(5)) + g($o->use, money(6)) + Kinds::MONEY;\n",
    );
    assert!(
        out.contains("g(o.extends, money(5))") && out.contains("g(o.use, money(6))"),
        "{out}"
    );
    assert!(out.contains("Kinds::MONEY"), "{out}");
}

#[test]
fn a_refusal_gives_the_reason_that_applies() {
    let e = refused("<?php\nclass A { public private(get) int $x = 1; }\n");
    assert!(
        e.starts_with("lift parse error: ") && e.contains("(line 2)"),
        "{e}"
    );
    let e = refused("<?php\n$x = new 5;\n");
    assert!(e.contains("a class name") && !e.contains("catch"), "{e}");
    let e = refused("<?php\nfunction f(A&B $x): int { return 1; }\n");
    assert!(
        e.contains("intersection type") && !e.contains("reference"),
        "{e}"
    );
    let e = refused("<?php\nfunction f(int &$x): int { return 1; }\n");
    assert!(e.contains("by reference"), "{e}");
    for src in [
        "<?php\nfunction f(): int { $a = 1; $g = function() use (&$a): int { return 1; }; return $g(); }\n",
        "<?php\nfunction f(): int { $g = function() { return 1; }; return $g(); }\n",
    ] {
        let e = refused(src);
        assert!(!e.contains("  "), "a run of spaces: {e}");
    }
}

#[test]
fn a_destructure_into_more_than_variables_is_refused_by_name() {
    for target in [
        "[$a, [$b, $c]]",
        "[$this->x, $this->y]",
        "[$a[0], $b]",
        "[$a, list($b, $c)]",
    ] {
        let e = refused(&format!(
            "<?php\nclass A {{ function f(array $p): void {{ {target} = $p; }} }}\n"
        ));
        assert!(e.contains("binds plain variables only"), "{target}: {e}");
    }
    let e = refused("<?php\n[1, 2] = $x;\n");
    assert!(e.contains("invalid assignment target"), "{e}");
}

#[test]
fn a_destructure_of_a_written_list_takes_it_as_a_tuple() {
    let out = checks_clean(
        "<?php\nfunction f(): int { [$a, $b] = [1, 2]; return $a + $b; }\necho f();\n",
    );
    assert!(out.contains("var (a, b) = (1, 2);"), "{out}");
    // Fewer or more values than names stay a list, which the check refuses.
    let out = lift_source("<?php\nfunction f(): int { [$a, $b] = [1, 2, 3]; return $a + $b; }\n")
        .expect("lifts");
    assert!(out.contains("= [1, 2, 3];"), "{out}");
}

#[test]
fn an_imported_class_is_found_whatever_the_case_of_its_name() {
    let out = lift_source(
        "<?php\nnamespace App;\nuse Lib\\Money;\nuse Lib\\Coin as Cash;\n\
         class A { public function f(money $m, CASH $c): int { return 1; } }\n",
    )
    .expect("lifts");
    assert!(out.contains("f(Money m, Cash c)"), "{out}");
}

#[test]
fn a_docblock_name_is_read_from_the_files_namespace_and_its_uses() {
    let lifted = |name: &str| {
        lift_source(&format!(
            "<?php\nnamespace App;\nuse Lib\\Money;\nuse Lib\\Coin as Cash;\nclass A {{\n\
             /** @param\tlist<{name}> $x */\n public function f(array $x): int {{ return 1; }} }}\n"
        ))
        .expect("lifts")
    };
    for (name, import, ty) in [
        ("Sub\\Item", "import App.Sub.Item;", "List<Item>"),
        ("\\Sub\\Item", "import Sub.Item;", "List<Item>"),
        ("Money\\Kind", "import Lib.Money.Kind;", "List<Kind>"),
        ("\\Lib\\Coin", "import Lib.Coin as Cash;", "List<Cash>"),
        ("Money", "import Lib.Money;", "List<Money>"),
        ("Coin", "package App;", "List<Coin>"),
    ] {
        let out = lifted(name);
        assert!(out.contains(import) && out.contains(ty), "{name}: {out}");
    }
}

#[test]
fn a_class_of_the_project_never_becomes_one_of_phorjs_library() {
    for name in ["core", "Core"] {
        let e = refused(&format!(
            "<?php\nnamespace App;\nuse {name}\\Math;\nfunction f(): int {{ return Math::max(1, 2); }}\necho f();\n"
        ));
        assert!(e.contains("reserved package root"), "{e}");
        let e = refused(&format!(
            "<?php\nnamespace App;\nfunction f(): int {{ return \\{name}\\Math::max(1, 2); }}\necho f();\n"
        ));
        assert!(e.contains("reserved package root"), "{e}");
        let e = refused(&format!(
            "<?php\nnamespace App;\n#[\\{name}\\Test]\nfunction f(): int {{ return 1; }}\n"
        ));
        assert!(e.contains("reserved package root"), "{e}");
    }
}
