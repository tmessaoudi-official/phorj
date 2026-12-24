//! The text of a float and of a bool, in every place PHP makes one.

use crate::lift::lifter::lift_source;

fn lift(body: &str) -> String {
    lift_source(&format!("<?php\n{body}\n")).unwrap_or_else(|e| panic!("{e}\n{body}"))
}

const FLOAT: &str = "String.format(";
const NOTE: &str = "// verify: PHP prints a float";

/// `$x` is a float in each: `body` converts it, and no value is left unseen.
#[test]
fn a_float_the_source_shows_is_written_as_php_does() {
    for body in [
        "function f(float $x): void { echo $x; }",
        "function f(float $x): string { return 'v=' . $x; }",
        "function f(float $x): string { return \"v=$x\"; }",
        "function f(float $x): string { return (string) $x; }",
        "function f(float $x): string { $s = ''; $s .= $x; return $s; }",
        "function f(float $x): string { return sprintf('%s!', $x); }",
        "function f(?float $x): string { return $x === null ? 'no' : \"$x\"; }",
        "function f(int $a, int $b): void { echo $a / $b; }",
        "function f(int $a): void { $x = 0.5; $y = $x; $x = $y * $a; echo $x, $y; }",
        "function f(): void { echo 0.123456789012345678; }",
        "function f(float $x): void { echo -$x; }",
        "function f(float $x, int $n): void { echo $n > 1 ? $x : 0.5; }",
        "function f(float $x): void { $g = fn (int $n) => $x * $n; echo $g(2); }",
        "/** @param list<float> $xs */ function f(array $xs): void { foreach ($xs as $x) { echo $x; } }",
        "/** @param list<float> $xs */ function f(array $xs): void { echo $xs[0]; }",
        "/** @param array{x: float, n: int} $r */ function f(array $r): void { echo $r['x'], $r['n']; }",
        "/** @param array{x: float, n: int} $r */ function f(array $r): void { $r['n'] = 3; echo $r['x']; }",
        "/** @param list<float> $xs */ function f(array $xs): string { return implode(',', $xs); }",
        "function g(): float { return 0.5; } function f(): void { echo g(); }",
        "function f(float $x): void { echo sqrt($x); }",
        "function f(float $x): void { echo max($x, 2.5); }",
        "function f(float $x): void { echo abs($x); }",
        "/** @param list<float> $xs */ function f(array $xs): void { echo max($xs); }",
        "/** @param list<float> $xs */ function f(array $xs): void { echo array_sum($xs); }",
        "final class P { public function __construct(private float $x) {} public function f(): void { echo $this->x; } }",
        "final class P { public float $x = 0.5; } function f(P $p): void { echo $p->x; }",
        "final class P { public const RATE = 0.1; } function f(): void { echo P::RATE * 3; }",
        "class A { public function x(): float { return 0.5; } } final class B extends A {} function f(B $b): void { echo $b->x(); }",
    ] {
        let out = lift(body);
        assert!(out.contains(FLOAT), "{out}");
        assert!(!out.contains(NOTE), "{out}");
    }
}

#[test]
fn a_bool_the_source_shows_is_written_as_php_does() {
    for body in [
        "function f(bool $b): void { echo $b; }",
        "function f(bool $b): string { return \"<$b>\"; }",
        "function f(int $n): string { return '' . ($n > 1); }",
        "function f(int $n): string { return (string) !($n > 1); }",
        "/** @param list<bool> $xs */ function f(array $xs): string { return implode(',', $xs); }",
        "/** @param list<int> $xs */ function f(array $xs): void { echo in_array(1, $xs, true); }",
        "enum E: int { case A = 1; public function on(): bool { return true; } } function f(E $e): void { echo $e->on(); }",
    ] {
        let out = lift(body);
        assert!(
            out.contains("{ \\\"1\\\" ") || out.contains("{ \"1\" }"),
            "{out}"
        );
        assert!(!out.contains(NOTE), "{out}");
    }
    let out = lift("function f(string $s): string { return $s . true . false . null; }");
    assert!(out.contains("return \"{s}1\";"), "{out}");
}

#[test]
fn an_int_and_a_string_stay_as_they_are() {
    let out = lift(
        "/** @param array<string, int> $m */\n\
         function f(int $n, string $s, array $m): string {\n\
           foreach ($m as $k => $v) { echo $k, $v; }\n\
           $t = $s . $n; echo 1.5, count($m), $n * 2, $t; return \"$n $s\";\n\
         }",
    );
    assert!(!out.contains(FLOAT) && !out.contains(NOTE), "{out}");
    let out = lift(
        "function f(string $s): string { if (preg_match('/a(b)/', $s, $m) === 1) { return $m[1] . '!'; } return ''; }",
    );
    assert!(!out.contains(NOTE), "{out}");
}

/// A value whose type nothing says is left alone, and named.
#[test]
fn a_value_of_unknown_type_is_named_in_a_note() {
    let out = lift(
        "function f(): void { echo other(), 'a' . more(), other(); }\n\
         function g(int $n): void { $v = 1.5; if ($n > 1) { $v = 'a'; } echo $v; }",
    );
    assert!(
        out.starts_with(NOTE)
            && out.contains("does not say the type of `other()`, `more()`, `v`.\n"),
        "{out}"
    );
    assert!(!out.contains(FLOAT), "{out}");
}

/// `6 / 3` is an int in PHP, and an int of fifteen digits prints them all.
#[test]
fn a_quotient_of_two_ints_is_converted_and_named() {
    const WHOLE: &str = "// verify: an int divided by an int";
    for (body, names) in [
        ("function f(int $a, int $b): void { echo $a / $b; }", "`a …`"),
        ("function f(int $a): void { $x = $a / 1000; $y = $x + 1; echo -$y; }", "`(…)`"),
        ("function f(int $a, int $b): void { echo $a / $b + $b / $a; }", "`a …`"),
        ("function f(int $a, int $b): void { echo $a > 1 ? $a / $b : 'none'; }", "`a …`"),
        ("/** @param list<int> $xs */ function f(array $xs): string { return implode(',', [$xs[0] / 2, 1.5]); }", "`(…)`"),
    ] {
        let out = lift(body);
        assert!(out.contains(FLOAT) && !out.contains(NOTE), "{out}");
        assert!(out.contains(WHOLE) && out.contains(&format!("`1.0E+14`: {names}.")), "{out}");
    }
    for body in [
        "function f(int $a, float $b): void { echo $a / $b, $b / 2; }",
        "function f(int $a): void { $x = 0.5; $x = $x / 2; echo $x; }",
        "function g(int $a): float { return $a / 2; } function f(): void { echo g(3); }",
        "function f(int $a): bool { return $a / 2 > 1; }",
    ] {
        let out = lift(body);
        assert!(!out.contains("// verify:"), "{out}");
    }
}
