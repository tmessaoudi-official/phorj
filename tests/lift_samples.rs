//! PHP spellings the lifter once refused, or lifted to a draft that did not check or said something else: each
//! program is lifted and run on the tree-walker, the VM and as PHP again, against what the PHP itself prints.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use phorj::lift::lifter::lift_source;
use std::path::Path;
use std::process::Command;

/// The oracle, or `None` when there is none or the run asks for no PHP.
fn php() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let runs = Command::new(&php).arg("-v").output().is_ok();
    assert!(
        runs || std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
        "PHORJ_REQUIRE_PHP=1 but `{php}` does not run"
    );
    runs.then_some(php)
}

fn run_php(php: &str, source: &str, tag: &str) -> String {
    let name = format!("phorj_samples_{}_{tag}.php", std::process::id());
    let file = std::env::temp_dir().join(name);
    std::fs::write(&file, source).unwrap();
    let out = Command::new(php)
        .args(["-n", "-d", "display_errors=1"])
        .arg(&file)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&file);
    assert!(out.status.success(), "{tag}: {out:?}\n{source}");
    String::from_utf8(out.stdout).unwrap()
}

/// `source` prints `want` in PHP, and so does its lift on every leg. The draft.
fn agrees(tag: &str, source: &str, want: &str) -> String {
    let draft = lift_source(source).unwrap_or_else(|e| panic!("{tag}: {e}"));
    let said = cmd_treewalk(&draft).unwrap_or_else(|e| panic!("{tag}: {e}\n{draft}"));
    assert_eq!(said, want, "{tag}: tree-walker\n{draft}");
    assert_eq!(cmd_run(&draft).unwrap(), want, "{tag}: VM\n{draft}");
    if let Some(php) = php() {
        assert_eq!(run_php(&php, source, tag), want, "{tag}: the PHP itself");
        let back = cmd_transpile(&draft).unwrap();
        let said = run_php(&php, &back, &format!("{tag}_back"));
        assert_eq!(said, want, "{tag}: PHP again\n{back}");
    }
    draft
}

/// Every block that first writes a variable declares it: two branches, two loops and a branch inside a loop.
#[test]
fn a_variable_two_blocks_write_is_one_of_each() {
    agrees(
        "branches",
        "<?php\nfunction f(int $n): void {\n\
         if ($n > 1) { $x = $n; $x += 1; echo $x; } elseif ($n > 0) { $x = 7; echo $x; } else { $x = 9; echo $x; }\n\
         $x = 0; echo $x; }\nf(2); f(1); f(0);\n",
        "307090",
    );
    agrees(
        "loops",
        "<?php\nfunction f(): void {\nfor ($i = 0; $i < 2; $i++) { $t = $i * 2; echo $t; }\n\
         for ($i = 0; $i < 3; $i++) { $t = $i; echo $t; }\n\
         $i = 5; while ($i > 3) { $t = $i; echo $t; $i--; } }\nf();\n\
         for ($k = 0; $k < 2; $k++) { echo $k; }\nfor ($k = 0; $k < 2; $k++) { echo $k; }\n",
        "020125401 01".replace(' ', "").as_str(),
    );
}

/// PHP keeps the counter of a `for` after it: the lift declares it before the loop.
#[test]
fn a_counter_read_after_its_loop_is_declared_before_it() {
    let draft = agrees(
        "counter",
        "<?php\nclass A { public function f(): int { for ($i = 0; $i < 4; $i++) { if ($i == 2) { break; } } return $i; } }\n\
         echo (new A())->f();\nfor ($n = 0; $n < 3; $n++) { }\necho $n;\n\
         $g = function (): int { for ($j = 0; $j < 5; $j++) { } return $j; };\necho $g();\n",
        "235",
    );
    agrees(
        "counter_inside",
        "<?php\n/** @param list<list<int>> $words */\nfunction f(array $words): void { foreach ($words as $w) {\n\
         for ($i = 0; $i < 9; $i++) { if ($i == count($w)) { break; } }\necho $i; } }\nf([[1], [1, 2, 3]]);\n",
        "13",
    );
    assert!(!draft.contains("CANNOT LIFT"), "{draft}");
}

/// A block that is nobody's body has no scope of its own, in a function, a closure and a file.
#[test]
fn a_bare_block_is_the_code_around_it() {
    agrees(
        "bare",
        "<?php\nfunction f(int $q): int { { $b = $q; } foreach ([1, 2] as $w) { $b += $w; } return $b; }\necho f(1);\n\
         $h = function (int $q): int { { $b = $q; { $c = 2; } } $b = $b + $c; return $b; };\necho $h(1);\n\
         { $z = f(2); }\necho $z;\n",
        "435",
    );
}

/// A loop over a name the function declares at its top stores nothing in it: the binder is another name.
#[test]
fn a_loop_variable_used_again_later_has_a_name_of_its_own() {
    let source = "<?php\nfunction f(int $n): void {\n\
        foreach ([1, 2] as $a) { echo $a; }\n\
        if ($n > 1) {\n\
            for ($a = 0; $a < 2; $a++) { echo $a; }\n\
            if ($n > 2) { echo $n; } else { $a = 5; echo $a; }\n\
        }\n}\nf(1); f(2); f(3);\n";
    let draft = agrees("binder", source, "121201512013");
    assert!(draft.contains("foreach ([1, 2] as aItem)"), "{draft}");
}

/// PHP's own idiom: each branch gives the variable its value, or leaves. It is declared before the branches.
#[test]
fn a_variable_every_branch_writes_is_declared_before_them() {
    let draft = agrees(
        "definite",
        "<?php\nfunction g(int $n): int { if ($n > 2) { throw new \\RuntimeException('big'); } return $n; }\n\
         function f(int $n): string {\n\
             if ($n > 1) { $a = 'many'; } elseif ($n > 0) { $a = 'one'; } else { $a = 'none'; }\n\
             if ($n > 5) { return 'far'; } else { $b = 7; }\n\
             try { $c = g($n); $c = 1; } catch (\\RuntimeException $e) { return $a . $b; }\n\
             foreach ([1, 2] as $k) { if ($k == $n) { $d = 'x'; } else { $d = 'y'; } echo $d; }\n\
             if ($n > 0) { if ($n > 1) { $h = $n + 1; } else { $h = 0; } } else { $h = 4; }\n\
             return \"$a$b$c$h\";\n}\n\
         echo f(0), ' ', f(1), ' ', f(2), ' ', f(3), ' ', f(9);\n\
         $w = function (int $q): int { if ($q > 1) { $a = 1; } else { $a = 2; } return $a; };\n$a = 5;\n\
         echo ' ', $w(1), $w(2), $a;\n",
        "yynone714 xyone710 yxmany713 many7 far 215",
    );
    assert!(!draft.contains("CANNOT LIFT"), "{draft}");
    // A branch that goes on without a value, or a `try` that stops before it, leaves the read to PHP's null.
    for body in [
        "if ($n > 1) { $x = 1; } elseif ($n > 0) { echo 1; } else { $x = 2; } echo $x;",
        "try { $x = 1; } catch (\\Exception $e) { echo 1; } echo $x;",
        "while ($n > 1) { if ($n > 2) { $x = 1; } else { $x = 2; } $n--; } echo $x;",
        // No literal says what the variable starts as; a call reads what it calls.
        "if ($n > 1) { $x = strlen('a'); } else { $x = strlen('b'); } echo $x;",
        "if ($n > 1) { $x = fn (int $i): int => $i; } else { $x = fn (int $i): int => 2; } echo $x(1);",
        "echo (function (int $n): int { if ($n > 1) { $x = 1; } return $x; })(3);",
    ] {
        let draft =
            lift_source(&format!("<?php\nfunction f(int $n): void {{ {body} }}\n")).unwrap();
        assert!(draft.contains("CANNOT LIFT: `$x` in `f()`"), "{draft}");
    }
}

/// A variable a branch may leave unwritten is still named, in a method and at the top of a file too.
#[test]
fn a_read_no_block_covers_is_named() {
    let draft = lift_source(
        "<?php\nclass A { public function f(bool $c): int { if ($c) { $b = 5; } return $b; } }\n\
         if (rand(0, 1) == 1) { $t = 1; }\necho $t;\n",
    )
    .unwrap();
    for name in ["`$b` in `", "`$t` in `main()`"] {
        assert!(draft.contains(name), "no {name}\n{draft}");
    }
}

#[test]
fn numbers_are_read_in_every_form() {
    agrees(
        "numbers",
        "<?php\n$ints = [0x1F, 0b101, 0o17, 017, 1_000, 0xFF_FF];\nforeach ($ints as $n) { echo $n, ' '; }\n\
         $floats = [1.5E-3, .5, 6., 1e3, 2.5e+2, 1_0.2_5];\nforeach ($floats as $x) { echo $x, ' '; }\n",
        "31 5 15 15 1000 65535 0.0015 0.5 6 1000 250 10.25 ",
    );
    for (text, why) in [
        ("0x", "with no digits after it"),
        ("089", "bad int"),
        ("1e999", "INF"),
    ] {
        let said = lift_source(&format!("<?php\necho {text};\n")).unwrap_err();
        assert!(said.contains(why), "{text}: {said}");
    }
}

#[test]
fn reserved_words_are_read_in_any_case() {
    agrees(
        "words",
        "<?php\nCLASS Box { VAR int $n = 3; Public STATIC FUNCTION make(): Self { Return NEW Self(); }\n\
         public function none(): ?int { return NULL; } const YES = TRUE; }\n\
         FUNCTION f(INT $x): String { IF ($x > 1 && TRUE) { RETURN \"a\" . (STRING) 1; } ELSE { RETURN \"b\"; } }\n\
         ECHO f(2), f(1), Box::make()->n, Box::make()->none() === Null ? 'n' : 'y', Box::YES ? 't' : 'f';\n",
        "a1b3nt",
    );
}

/// What a name follows decides whether it is the word: a case, a constant or a method may be called one.
#[test]
fn a_name_spelled_as_a_word_stays_a_name() {
    agrees(
        "names",
        "<?php\nenum Kind { case Null; case Other; }\nfunction f(Kind $k): string { return $k === Kind::Null ? 'n' : 'o'; }\n\
         echo f(Kind::Null), f(Kind::Other);\n",
        "no",
    );
}

#[test]
fn strings_with_holes_keep_their_keys_and_their_own_strings() {
    agrees(
        "holes",
        "<?php\n/** @param array<string, string> $a */\nfunction f(array $a): string {\n\
         return \"$a[01] $a[-0] $a[k] {$a[\"k\"]}|{$a['k']}\"; }\n\
         echo f(['01' => 'x', '-0' => 'y', 'k' => 'z']);\n",
        "x y z z|z",
    );
}

#[test]
fn text_is_added_to_text() {
    agrees(
        "append",
        "<?php\nfunction f(string $s): string { $n = 5; $s .= $n; $s .= 1.0; $s .= true; $s .= \"$n!\"; return $s; }\n\
         echo f('q');\n",
        "q5115!",
    );
}

/// `main();` alone is how PHP spells an entry.
#[test]
fn a_file_that_only_calls_its_main_keeps_it() {
    let draft = agrees(
        "main",
        "<?php\nfunction main(): void { echo \"hi\"; }\nmain();\n",
        "hi",
    );
    assert_eq!(draft.matches("main(").count(), 1, "{draft}");
    let twice = "<?php\nfunction main(): void { echo \"hi\"; }\nmain();\nmain();\n";
    let said = lift_source(twice).unwrap_err();
    assert!(said.contains("ambiguous entry"), "{said}");
}

#[test]
fn a_private_constructor_stays_private() {
    let draft = agrees(
        "ctor",
        "<?php\nclass Id { private function __construct(public readonly int $v) {} public static function of(int $v): self { return new self($v); } }\n\
         echo Id::of(4)->v;\n",
        "4",
    );
    assert!(draft.contains("private constructor("), "{draft}");
}

/// An alias names the same class written in full, and the same enum's cases.
#[test]
fn an_alias_is_the_class_it_stands_for() {
    let draft = lift_source(
        "<?php\nnamespace App\\Domain;\nuse Lib\\Thing as T;\n\
         class A { public function f(\\Lib\\Thing $a, T $b): \\Lib\\Thing { return $a; } }\n",
    )
    .unwrap();
    assert!(draft.contains("f(T a, T b): T"), "{draft}");
    let draft = lift_source(
        "<?php\nnamespace App;\nuse App\\Tenure as T;\nenum Tenure { case Plai; case Other; }\n\
         class A { public function f(): Tenure { return T::Plai; } }\n",
    )
    .unwrap();
    assert!(draft.contains("new T.Plai()"), "{draft}");
}

/// The draft may not name a variable like a function, one an enum's method becomes included, nor like the enum
/// such a method is given.
#[test]
fn a_variable_named_like_a_function_is_renamed() {
    agrees(
        "names_taken",
        "<?php\n/** @param list<int> $a */\nfunction total(array $a): int { $n = 0; foreach ($a as $x) { $n += $x; } return $n; }\n\
         function show(int $total, string $end): string { $show = 's'; return \"$show$total$end\"; }\n\
         class P { public function f(int $show): int { return $show; } }\n\
         enum Kind: string { case A = 'a';\n\
         /** @param list<string> $xs */\n\
         public function label(array $xs, string $kind): string { $label = ''; foreach ($xs as $total) { $label .= $total . $kind; } return $this->value . $label; } }\n\
         $total = total([2, 3]);\n\
         echo show(end: '.', total: $total), (new P())->f(4), Kind::A->label(['p', 'q'], '-');\n",
        "s5.4ap-q-",
    );
}

/// A named argument is called what its parameter is called where that is declared, not where it is passed.
#[test]
fn a_named_argument_follows_the_parameter_it_names() {
    agrees(
        "named_follow",
        "<?php\nfunction total(): int { return 1; }\n\
         enum Kind { case A; public function label(): string { return describe(kind: $this); } }\n\
         function describe(Kind $kind): string { return $kind === Kind::A ? 'A' : '?'; }\n\
         class Cart { private int $sum; public function __construct(int $total) { $this->sum = $total; }\n\
         public function add(int $total): int { return $this->sum + $total; } }\n\
         class Till { public function __construct(private int $total, public readonly string $describe = 'd') { $this->total += 1; }\n\
         public function open(): int { return $this->total; } }\n\
         class Slot extends Till { public function __construct(int $n) { parent::__construct($n, 's'); } }\n\
         enum Tone { case B; public function show(): string { return paint(tone: 3); } }\n\
         function paint(int $tone): string { return \"k$tone\"; }\n\
         function typed(int $type): int { return $type; }\n\
         class Tag { public function __construct(public string $type) {} }\n\
         class Plain { public int $n; public function __construct(int $type) { $this->n = $type; } }\n\
         echo Kind::A->label(), (new Cart(total: 4))->add(total: 5), total();\n\
         $t = new Till(total: 6); echo $t->open(), $t->describe, (new Slot(7))->open();\n\
         echo typed(type: 8), (new Tag(type: 'g'))->type, (new Plain(type: 9))->n;\n\
         $main = Tone::B->show(); echo $main;\n",
        "A917d88g9k3",
    );
    let refused = lift_source(
        "<?php\nclass A { public function f(int $type): int { return $type; } }\n\
         class B { public function __construct(public int $type) {} }\n\
         enum E { case X; public function f(E $e): int { return 1; } }\n\
         class C { public function f(int $e): int { return $e; } }\n\
         function g(C $c): int { return $c->f(e: 1); }\n",
    );
    assert!(refused.unwrap_err().contains("names the argument `e:`"));
}

/// PHP reads the names of its functions, `enum` and a constant's type in any case.
#[test]
fn names_php_reads_in_any_case_are_settled() {
    agrees(
        "any_case",
        "<?php\nENUM K { case A; }\nclass T { const INT N = 2; const string DEFAULT = 'd'; const string LIST = 'l'; public int $v; public function __Construct(int $v) { $this->v = $v; }\n\
         public function __TOSTRING(): string { return 't' . $this->v; } }\n\
         function twice(int $n): int { return $n * 2; }\n\
         $k = K::A;\necho COUNT([1, 2]), StrToUpper('abc'), TWICE(T::N), $k === K::A ? 'y' : 'n', new T(5), T::DEFAULT, T::LIST;\n",
        "2ABC4yt5dl",
    );
    for (name, php) in [
        (
            "été",
            "<?php\nfunction été(): int { return 1; }\necho été();\n",
        ),
        ("Été", "<?php\nclass Été {}\n"),
        ("É", "<?php\nclass E { const É = 1; }\n"),
        ("$é", "<?php\nclass E { public int $é = 1; }\n"),
    ] {
        let said = lift_source(php).unwrap_err();
        assert!(
            said.contains(&format!("`{name}`: a phorj name holds ASCII")),
            "{said}"
        );
    }
}

/// What each way through a branch writes seeds the declaration, whatever its form; a value of the turn before is named.
#[test]
fn a_branch_value_seeds_its_declaration_in_every_form() {
    agrees(
        "seeds",
        "<?php\nfunction n(int $n): int { if ($n > 1) { $x = -1; } else { $x = -2; } return $x; }\n\
         function s(int $n): string { if ($n > 1) { $x = \"n$n\"; } else { $x = 'k' . $n; } return $x; }\n\
         function f(int $n): float { if ($n > 1) { $x = -1.5; } else { $x = 2.5; } return $x; }\n\
         echo n(1), n(2), s(1), s(2), f(1), f(2);\n",
        "-2-1k1n22.5-1.5",
    );
    let draft = lift_source(
        "<?php\nfunction g(): void { foreach ([1, 2] as $i) { if ($i > 1) { echo $x; } $x = $i; } }\n",
    )
    .unwrap();
    assert!(
        draft.contains("CANNOT LIFT") && draft.contains("`$x` in `g()`"),
        "{draft}"
    );
    for arms in [
        "$x = 1; } else { $x = 2.5;",
        "$x = 'x'; } else { $x = null;",
        "$x = 0; } else { $x = $n / 2;",
        "$x = 'a'; } else { $x = 'b'; } echo $x; if ($n) { $x = 5;",
        "$x += 1; echo $x; } else { $x = 10;",
    ] {
        let draft = lift_source(&format!(
            "<?php\nfunction g(int $n): void {{ foreach ([1, 2] as $i) {{ if ($i > $n) {{ {arms} }} echo $x; }} }}\n"
        ))
        .unwrap();
        assert!(
            draft.contains("CANNOT LIFT") && draft.contains("`$x` in `g()`"),
            "{arms}: {draft}"
        );
    }
}

/// A result nobody uses is dropped by name where the project says there is one.
#[test]
fn a_dropped_result_is_dropped_by_name() {
    let draft = agrees(
        "dropped",
        "<?php\nclass T { private int $n = 0; public function add(int $k): self { $this->n += $k; return $this; }\n\
         public function log(): void { echo $this->n; } public static function mk(): T { return new T(); } }\n\
         function bump(int $x): int { echo $x; return $x + 1; }\n\
         $t = new T(); $t->add(3); $t->add(1)->log(); $t->log(); bump(4); T::mk(); new T();\n\
         $n = 2; $n > 1 ? bump(5) : $t->log(); $n > 1 && bump(6) > 1; match ($n) { 2 => bump(7), default => bump(8) };\n\
         $f = function (): int { echo 9; return 1; }; $f();\n",
        "4445679",
    );
    assert_eq!(draft.matches("discard ").count(), 8, "{draft}");
}

/// Two arms that write a variable are two blocks, so what is read after them is named.
#[test]
fn a_choice_that_writes_a_variable_is_two_blocks() {
    let draft = lift_source("<?php\n$n = 2; $n > 1 ? $x = 1 : $x = 2;\necho $x;\n").unwrap();
    assert!(draft.contains("`$x` in `main()`"), "{draft}");
}

/// A choice inside a text lifts to a hole that holds it.
#[test]
fn a_choice_inside_a_text_lifts() {
    agrees(
        "choice",
        "<?php\nfunction f(bool $b): string { return 'a:' . ($b ? 'yes' : \"no\\n\"); }\necho f(true), f(false);\n\
         echo f(true) === 'a:yes' ? \"y\\n\" : \"n\\n\";\n",
        "a:yesa:no\ny\n",
    );
}

/// A docblock says which array an `array` is, never that it is something else.
#[test]
fn a_docblock_refines_an_array_only_to_an_array() {
    let lift = |ty: &str| {
        lift_source(&format!(
            "<?php\n/** @param {ty} $a */\nfunction f(array $a): void {{ }}\n"
        ))
    };
    for ty in [
        "list<int>",
        "array<string, int>",
        "int[]",
        "array{int, string}",
    ] {
        assert!(lift(ty).is_ok(), "{ty}");
    }
    for ty in ["string", "Row", "?int"] {
        let said = lift(ty).unwrap_err();
        assert!(
            said.contains("does not describe the declared `array`"),
            "{ty}: {said}"
        );
    }
}

#[test]
fn a_variable_outside_ascii_is_refused_by_name() {
    for source in ["<?php\n$€ = 1;\n", "<?php\n$x = 1;\necho \"$é\";\n"] {
        let said = lift_source(source).unwrap_err();
        assert!(said.contains("ASCII letters"), "{said}");
    }
}

/// Each PHP file shipped as an example prints what its lifted twin prints.
#[test]
fn the_shipped_examples_say_what_their_php_says() {
    let Some(php) = php() else {
        eprintln!("SKIP: no php");
        return;
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/lift");
    let mut ran = 0;
    for file in std::fs::read_dir(&dir).unwrap() {
        let file = file.unwrap().path();
        if file.extension().is_none_or(|e| e != "php") {
            continue;
        }
        let name = file.file_stem().unwrap().to_string_lossy().to_string();
        let twin = std::fs::read_to_string(file.with_extension("phg")).unwrap();
        let source = std::fs::read_to_string(&file).unwrap();
        let said = run_php(&php, &source, &format!("shipped_{name}"));
        assert_eq!(said, cmd_run(&twin).unwrap(), "{name}");
        ran += 1;
    }
    assert!(ran >= 4, "only {ran} examples ran");
}
