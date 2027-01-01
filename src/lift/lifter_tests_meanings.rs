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
        // Another class of PHP's own has the name here.
        "use Exception as RuntimeException;\nfunction f(): void { throw new RuntimeException(\"x\"); }",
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
    // A class of a file that was not read.
    for class in ["\\Math", "\\Lib\\Math", "Math"] {
        let e = refused(&format!(
            "<?php\nnamespace App;\necho {class}::abs(-1) + abs(-3);\n"
        ));
        assert!(e.contains("phorj's own"), "{class}: {e}");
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
fn a_function_of_the_project_does_not_answer_a_call_of_phorjs_own() {
    let shout = |head: &str, call: &str| {
        checks_clean(&format!(
            "<?php\n{head}function contains(string $h, string $n): bool {{ return {call}; }}\necho contains(\"abc\", \"b\");\n"
        ))
    };
    for head in ["", "namespace App;\n"] {
        let out = shout(head, "str_contains($h, $n)");
        assert!(out.contains("String.contains(h, n)"), "{out}");
    }
    // An enum's method, which becomes a function.
    let out = checks_clean(
        "<?php\nenum Suit { case A; public static function length(string $s): int { return 9; } }\n\
         echo mb_strlen(\"abc\") . Suit::length(\"abc\");\n",
    );
    assert!(out.contains("String.length("), "{out}");
    // Nothing of that name: the call reads as phorj's own.
    let out = checks_clean("<?php\nfunction f(string $h): bool { return str_contains($h, \"b\"); }\necho f(\"abc\");\n");
    assert!(out.contains("h.contains(\"b\")"), "{out}");
}

/// A method of the subject's class goes before phorj's own function of that name: `count($bag)` as `bag.length()` would
/// call it. Phorj's own takes no object, which `phg check` says.
#[test]
fn a_method_of_the_project_does_not_answer_a_call_of_phorjs_own() {
    let bag = "final class Bag implements Countable { public function count(): int { return 2; }\n\
               public function length(): int { return 9; } }\n";
    let out = drafted(&format!("<?php\n{bag}echo count(new Bag());\n"));
    assert!(out.contains("List.length(new Bag())"), "{out}");
    let name = "final class Name { public function __toString(): string { return \"abc\"; }\n\
                public function contains(string $s): bool { return false; }\n\
                public function startsWith(string $s): bool { return str_starts_with($this, $s); } }\n";
    let out = drafted(&format!(
        "<?php\n{name}echo str_contains(new Name(), \"b\") ? 1 : 2;\n"
    ));
    assert!(out.contains("String.contains(new Name(), "), "{out}");
    assert!(out.contains("String.startsWith(this, s)"), "{out}");
}

/// An own function answers a call only with as many arguments as it takes.
#[test]
fn an_own_function_with_other_arguments_leaves_the_call_as_it_reads() {
    for own in [
        "filter(string $s): string { return $s; }",
        "filter(): int { return 1; }",
    ] {
        let out = checks_clean(&format!(
            "<?php\nfunction {own}\n/** @param list<int> $xs\n * @return list<int> */\n\
             function big(array $xs): array {{ return array_filter($xs, fn (int $x): bool => $x > 1); }}\n\
             echo count(big([1, 2, 3]));\n"
        ));
        assert!(out.contains("xs.filter("), "{out}");
    }
    // One argument may be left out.
    let out = drafted(
        "<?php\nfunction repeat(string $s, int $n = 2, bool $b = true): string { return \"own\"; }\n\
         echo str_repeat(\"ab\", 2);\n",
    );
    assert!(out.contains("String.repeat("), "{out}");
}

/// The method of an enum becomes a function, and phorj picks among functions of one name by their types.
#[test]
fn an_enums_method_beside_a_function_that_could_take_its_call_is_refused() {
    let both = |own: &str| {
        format!(
            "<?php\nenum S {{ case A; public static function area(float $x): string {{ return \"enum\"; }} }}\n\
             function area({own}): string {{ return \"own\"; }}\necho S::area(1);\n"
        )
    };
    for own in [
        "int $x",
        "float $x",
        "?float $x",
        "int $x, int $y = 1",
        "$x",
    ] {
        let e = refused(&both(own));
        assert!(e.contains("`area`"), "{own}: {e}");
    }
    checks_clean(&both("string $x").replace("S::area(1)", "S::area(1.0)"));
    checks_clean(&both("float $x, int $y").replace("S::area(1)", "S::area(1.0)"));
    checks_clean(&both("?string $x").replace("S::area(1)", "S::area(1.0)"));
    let list = both("array $x").replace(
        "function area(a",
        "/** @param list<int> $x */\nfunction area(a",
    );
    checks_clean(&list.replace("S::area(1)", "S::area(1.0)"));
}

/// What a method is called on is a value of its enum: no class of the project and no other enum is one, an interface
/// may be.
#[test]
fn a_class_is_no_value_of_an_enum() {
    let beside = |first: &str| {
        format!(
            "<?php\ninterface Named {{}}\nfinal class U {{}}\nenum T {{ case B; }}\n\
             enum S implements Named {{ case A;\npublic function label(): string {{ return \"enum\"; }}\n\
             public function twice(): string {{ return self::label() . $this->label(); }} }}\n\
             function label({first} $u): string {{ return \"own\"; }}\necho S::A->twice();\n"
        )
    };
    for apart in ["U", "T", "?U", "?string", "bool"] {
        let out = lift_source(&beside(apart));
        assert!(out.is_ok(), "{apart}: {out:?}");
    }
    for fits in ["S", "?S", "Named", "mixed"] {
        let e = refused(&beside(fits));
        assert!(e.contains("`label`"), "{fits}: {e}");
    }
}

#[test]
fn a_call_of_phps_own_never_finds_an_enums_method() {
    for php in [
        "enum Suit { case A; public static function similar_text(string $s): string { return \"own\"; } }\n\
         echo similar_text(\"ABC\");",
        "enum Suit { case A; public static function implode(string $a, string $b, string $c): string { return \"own\"; } }\n\
         echo implode(\"a\", \"b\", \"c\");",
        "enum Suit { case A; public static function nl2br(string $s): string { return \"own\"; } }\n$f = nl2br(...);\necho $f(\"a\");",
    ] {
        for head in ["", "namespace App;\n"] {
            let e = refused(&format!("<?php\n{head}{php}\n"));
            assert!(e.contains("method of an enum") || e.contains("one meaning for a name"), "{head}{php}: {e}");
        }
    }
}

/// A `use` of a class gives no function away: `trim(…)` is still PHP's own, and the draft has the enum's.
#[test]
fn an_imported_class_is_no_function_of_that_name() {
    for used in [
        "use Lib\\Trim;",
        "use Exception as Trim;",
        "use Lib\\Trim as TRIM;",
    ] {
        let e = refused(&format!(
            "<?php\nnamespace App;\n{used}\nenum S {{ case A; public static function trim(string $s, string $c): string {{ return \"own\"; }} }}\n\
             echo trim(\"xax\", \"x\");\n"
        ));
        assert!(
            e.contains("method of an enum") || e.contains("one meaning for a name"),
            "{used}: {e}"
        );
    }
}

/// A loop's variable is what the loop gives it, whatever a variable of that name was declared before.
#[test]
fn a_loop_variable_is_not_the_map_of_that_name() {
    let out = checks_clean(
        "<?php\n/** @param list<list<int>> $rows */\nfunction f(array $rows, bool $b): int {\n\
         $n = 0;\nif ($b) { /** @var array<string, int> $row */ $row = [\"a\" => 1]; $n = $row[\"a\"]; }\n\
         foreach ($rows as $row) { foreach (array_map(fn(int $x): int => $x + 1, $row) as $y) { $n += $y; } }\n\
         return $n;\n}\necho f([[1, 2]], true);\n",
    );
    assert!(out.contains("import Core.List;"), "{out}");
    assert!(!out.contains("import Core.Map;"), "{out}");
}

/// Nor is a variable that is declared anew after the block that declared the map, or taken out of a list.
#[test]
fn a_variable_declared_anew_is_not_the_map_of_that_name() {
    let map =
        "if ($b) { /** @var array<string, int> $row */ $row = [\"a\" => 1]; $n = $row[\"a\"]; }\n";
    let each = "foreach (array_map(fn(int $x): int => $x + 1, $row) as $y) { $n += $y; }";
    for (param, rest) in [
        ("list<list<int>> $rows", format!("$row = [1, 2];\n{each}")),
        (
            "list<array{list<int>, int}> $rows",
            format!("foreach ($rows as [$row, $k]) {{ {each} }}"),
        ),
        (
            "array{list<int>, int} $rows",
            format!("[$row, $k] = $rows;\n{each}"),
        ),
    ] {
        let out = checks_clean(&format!(
            "<?php\n/** @param {param} */\nfunction f(array $rows, bool $b): int {{\n$n = 0;\n{map}{rest}\nreturn $n;\n}}\necho 1;\n"
        ));
        assert!(!out.contains("import Core.Map;"), "{out}");
    }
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
