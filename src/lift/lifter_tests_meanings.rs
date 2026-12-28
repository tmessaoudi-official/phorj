//! A name of the PHP keeps its meaning in the draft, which has no paths, or the lift is refused.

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
fn a_word_never_means_two_things_in_a_draft() {
    let money = "class Money { public function __construct(public int $v) {}\n\
                 public static function of(int $v): int { return $v; } }\n";
    for php in [
        // A `use` gave the name away.
        "use Lib\\Money;\nfunction f(Money $m): int { return \\App\\Money::of(1); }",
        "use Lib\\Money;\nfunction f(Money $m): int { return \\Money::of(1); }",
        "use Lib\\Money;\nfunction f(): int { return \\Money::of(1); }",
        // The file declares the name.
        "MONEY echo \\Money::of(1);",
        "MONEY $m = new \\Money(5);\necho $m->v;",
        "MONEY function f(\\Lib\\Money $m): int { return 1; }",
        "class E extends \\RuntimeException {}\ntry { throw new E(\"x\"); } catch (\\E $e) { echo \"root\"; }",
        "function strlen(string $s): int { return 99; }\necho \\strlen(\"abc\");",
        // The rest of the file means another by it.
        "echo Money::of(1) + \\Lib\\Money::of(1);",
        "function f(Money $a, \\Lib\\Money $b): int { return 1; }",
        "function f(Money $a): ?\\Lib\\Money { return null; }",
        "echo money(1) . \\Lib\\money(1);",
        // In a docblock, with and without a path.
        "class Box {\n  /** @param list<\\Lib\\Money> $ms */\n\
         public function n(array $ms, Money $m): int { return count($ms); } }",
        "class Box {\n  /** @param list<Money> $ms */\n\
         public function n(array $ms, \\Lib\\Money $m): int { return count($ms); } }",
        // Inside a string.
        "class O { public function id(int $n): int { return $n; } }\nfunction total(string $s): int { return 99; }\n\
         $o = new O();\necho \"{$o->id(\\total('abc'))}\";",
        "MONEY class O { public function id(int $n): int { return $n; } }\n$o = new O();\n\
         echo \"a {$o->id(\\Lib\\Money::of(1))}\";",
        // An argument named like a keyword hides nothing after it.
        "function strlen(string $s): int { return 99; }\nfunction g(int $use): int { return $use; }\n\
         echo g(use: \\strlen(\"abc\"));",
        // The draft makes a function of an enum's method.
        "enum Suit { case A; public static function label(string $s): string { return \"enum\"; } }\necho \\label(\"x\");",
        "enum Suit { case A; public function total(): int { return 1; } }\necho total(Suit::A);",
        // PHP finds an import without regard to case.
        "use Lib\\Money;\nfunction f(\\App\\Money\\Kind $k): void { $m = new money\\Kind(1); }",
    ] {
        let e = refused(&format!("<?php\nnamespace App;\n{}\n", php.replace("MONEY ", money)));
        assert!(e.contains("one meaning for a name"), "{php}: {e}");
    }
}

#[test]
fn a_word_a_draft_takes_for_phps_own_is_phps_own() {
    for php in [
        "echo \\Lib\\strtolower(\"ABC\");",
        "function strtolower(string $s): string { return \"own\"; }\necho strtolower(\"ABC\");",
        "function strtolower(string $s): string { return \"own\"; }\necho \\App\\strtolower(\"ABC\");",
        "function strtolower(string $s): string { return \"own\"; }\necho StrToLower(\"ABC\");",
        "function strtolower(string $s): string { return \"own\"; }\nfunction id(string $namespace): string \
         { return $namespace; }\necho id(namespace: strtolower(\"ABC\"));",
        "function strtolower(string $s): string { return \"own\"; }\nclass O { public function id(string $namespace): string \
         { return $namespace; } }\n$o = new O();\necho \"{$o->id(namespace: strtolower('ABC'))}\";",
        "function implode(string $g, array $xs): string { return $g; }\necho implode(\",\", [\"a\"]);",
        "class E extends \\Lib\\RuntimeException {}",
        "class E extends RuntimeException {}",
        "try { throw new \\RuntimeException(\"x\"); } catch (RuntimeException $e) { echo \"caught\"; }",
        "use Lib\\InvalidArgumentException;\nfunction f(): void { throw new InvalidArgumentException(\"x\"); }",
        "function f(): void { throw new \\Lib\\LogicException(\"x\"); }",
    ] {
        let e = refused(&format!("<?php\nnamespace App;\n{php}\n"));
        assert!(e.contains("for PHP's own"), "{php}: {e}");
    }
    let e = refused("<?php\nnamespace App;\necho \\Lib\\PHP_EOL;\n");
    assert!(e.contains("constant of a namespace"), "{e}");
}

#[test]
fn a_class_named_like_a_module_the_draft_imports_is_refused() {
    let math = "class Math { public static function abs(int $a): int { return 7; } }";
    for php in [
        format!("{math}\necho Math::abs(-1) + abs(-3);"),
        "class Output { public static function print(string $s): void { echo \"own\" . $s; } }\nOutput::print(\"x\");".into(),
        "class RuntimeError extends \\Exception {}\nfunction f(): void { throw new \\RuntimeException(\"x\"); }".into(),
        "use Lib\\Math;\nfunction f(): int { return Math::abs(-1) + abs(-3); }".into(),
    ] {
        for head in ["", "namespace App;\n"] {
            let e = refused(&format!("<?php\n{head}{php}\n"));
            assert!(e.contains("phorj's own"), "{head}{php}: {e}");
        }
    }
    // phorj reads `Entry` only in an attribute, so a class may have the name.
    let entry = "class Entry { public function __construct(public string $t) {} }\n\
                 function show(Entry $e): string { return $e->t; }\necho show(new Entry(\"hi\"));";
    for head in ["", "namespace App;\n"] {
        checks_clean(&format!("<?php\n{head}{entry}\n"));
    }
    // The draft imports no `Core.Math` here.
    checks_clean(&format!(
        "<?php\nnamespace App;\n{math}\necho Math::abs(-1);\n"
    ));
}

#[test]
fn a_path_with_one_meaning_lifts() {
    let out = |php: &str| checks_clean(&format!("<?php\nnamespace App;\n{php}\n"));
    // The same class with and without a path, a function beside a class, PHP's own.
    out("class Money { public static function of(int $v): int { return $v; } }\necho \\App\\Money::of(1) + Money::of(2);");
    out(
        "class StrToLower { public static function of(int $v): int { return $v; } }\n\
         echo \\strtolower(\"ABC\") . StrToLower::of(1);",
    );
    out("echo \\strtolower(\"ABC\") . strtolower(\"AB\");");
    // PHP has a `clamp`, but a draft does not take the word for it.
    out("function clamp(int $v, int $lo, int $hi): int { return max($lo, min($hi, $v)); }\necho clamp(5, 1, 3) + \\App\\clamp(5, 1, 3);");
    // The alias of a class of PHP's own does not take the name away.
    out("use RuntimeException as Boom;\ntry { throw new \\RuntimeException(\"x\"); } catch (\\RuntimeException $e) { echo \"caught\"; }");
    // An enum's method is no function in PHP, though it is one in the draft.
    out(
        "enum Suit { case A; case B; public function strtolower(): string { return \"e\"; } }\n\
         echo \\strtolower(\"ABC\") . Suit::A->strtolower();",
    );
    out("class BoomError extends \\RuntimeException {}\n\
         try { throw new BoomError(\"x\"); } catch (BoomError | \\LogicException $e) { echo \"caught\"; }");
    out("use RuntimeException;\ntry { throw new RuntimeException(\"x\"); } catch (\\RuntimeException $e) { echo \"caught\"; }");
    // A path that a `use` names has the name the `use` gives, also inside a string and after `new`.
    let lifted = drafted("<?php\nnamespace App;\nuse Lib\\Money as Cash;\n\
         function f(O $o): string { return \"{$o->id(\\Lib\\Money::of(1))} {$o->id(new \\Lib\\Money(1))}\"; }\n");
    assert!(
        lifted.contains("Cash::of(1)") && lifted.contains("new Cash(1)"),
        "{lifted}"
    );
    let lifted = drafted("<?php\nnamespace App;\nfunction f(O $o): string { return \"{$o->id(\\Lib\\Money::of(1))}\"; }\n");
    assert!(lifted.contains("import Lib.Money;"), "{lifted}");
    let lifted = drafted(
        "<?php\nnamespace App;\nuse Lib\\Money;\nfunction f(): void { $m = new money\\Kind(1); }\n",
    );
    assert!(lifted.contains("import Lib.Money.Kind;"), "{lifted}");
}

#[test]
fn a_method_named_like_a_keyword_opens_no_function() {
    let out = checks_clean(
        "<?php\nclass Money { public function __construct(public int $v) {} }\n\
         function money(int $v): Money { return new Money($v); }\n\
         class Q { public function fn(int $n): Money { return new Money($n); }\n\
         public static function mk(int $n): Money { return new Money($n); } }\n\
         $q = new Q();\n$c = false;\n$m = $c ? $q->fn(1) : money(5);\necho $m->v;\n",
    );
    assert!(out.contains("money(5)"), "{out}");
}

/// Every function of PHP's that a file which rewrites calls names must be known to be taken by a draft.
#[test]
fn every_function_the_lifter_rewrites_is_known_as_taken() {
    let internal = crate::php_names::php_internal_function_names();
    for (file, text) in [
        ("array_fns", include_str!("lifter/array_fns.rs")),
        ("arity_fns", include_str!("lifter/arity_fns.rs")),
        ("reordered", include_str!("lifter/reordered.rs")),
        ("spread", include_str!("lifter/spread.rs")),
        ("sprintf", include_str!("lifter/sprintf.rs")),
        ("rewrite", include_str!("lifter/scalar_text/rewrite.rs")),
        ("preg", include_str!("lifter/preg/mod.rs")),
        ("captures", include_str!("lifter/preg/captures.rs")),
        ("match_all", include_str!("lifter/preg/match_all.rs")),
    ] {
        let words = text.split('"').skip(1).step_by(2);
        for w in words.filter(|w| internal.contains(w)) {
            assert!(
                super::lifter::project_names::draft_takes(w),
                "{file}.rs rewrites a call of `{w}`: add it to `SHAPED`"
            );
        }
    }
}
