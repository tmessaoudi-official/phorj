//! M-Lift L5 — the round-trip differential gate for the ↑ PHP→Phorj direction.
//!
//! `lift` carries no byte-identity guarantee on its own (it's a best-effort draft), so confidence is
//! *earned* here: for a Tier-1 PHP sample we **lift** it to Phorj, then check that the lifted Phorj
//! behaves exactly like the original PHP — running it three ways (`run` interpreter, the VM VM, and
//! its own transpiled-back PHP) and asserting all three match the **original PHP's** stdout. A full
//! match is evidence the lift preserved behavior; the original program is the source of truth.
//!
//! Gating mirrors the differential oracle: `PHORJ_REQUIRE_PHP=1` makes a missing `php` FAIL (CI),
//! otherwise it skips loudly. `PHORJ_PHP=<path>` overrides the binary. (The tiny php-runner helpers
//! are duplicated from `differential.rs` rather than shared — integration test files here are each
//! self-contained, the same pattern as `process.rs`/`serve.rs`.)

use phorj::cli::{cmd_run, cmd_treewalk};
use phorj::{cli, lift};
use std::process::Command;

/// Resolve the php binary: `PHORJ_PHP` override, else `php` on PATH if `--version` succeeds.
fn php_bin() -> Option<String> {
    // `PHORJ_SKIP_PHP=1` forces the deterministic Rust-only gate (run == vm, no oracle)
    // regardless of what `php` is on PATH — set by the pre-commit hook. The full PHP-oracle spine
    // check moves to pre-push (`PHORJ_REQUIRE_PHP=1` against the 8.6 oracle; CI's `gate-php85` the 8.5 floor).
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    ok.then_some(cand)
}

/// The fails-not-skips gate. `Some(php)` ⇒ run; `None` ⇒ caller returns. Under `PHORJ_REQUIRE_PHP=1`
/// a missing php panics instead of skipping.
fn php_or_gate(test: &str) -> Option<String> {
    if let Some(p) = php_bin() {
        return Some(p);
    }
    assert!(
        std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
        "{test}: php required (PHORJ_REQUIRE_PHP=1) but not found on PATH or $PHORJ_PHP"
    );
    eprintln!("SKIP {test}: php not found — set PHORJ_REQUIRE_PHP=1 to make this a failure");
    None
}

/// The `php` flags for a hermetic run — `-n` (ignore php.ini), plus an explicit `-d extension=bcmath`
/// when bcmath isn't compiled in (it's an ini-loaded shared extension on CI's `setup-php`, which `-n`
/// would otherwise disable). Mirrors `differential.rs::php_n_args`; see its doc for the rationale.
fn php_n_args(php: &str) -> &'static [&'static str] {
    static ARGS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    ARGS.get_or_init(|| {
        let builtin = |ext: &str| {
            Command::new(php)
                .args([
                    "-n",
                    "-r",
                    &format!("exit(extension_loaded('{ext}') ? 0 : 1);"),
                ])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        };
        // Each of bcmath and dom that is not compiled in is named; `display_errors=stderr` keeps
        // stdout clean if a `.so` can't be found. See the twin in `differential.rs::php_n_args`.
        let missing: Vec<&'static str> = [("bcmath", "extension=bcmath"), ("dom", "extension=dom")]
            .into_iter()
            .filter(|(ext, _)| !builtin(ext))
            .map(|(_, d)| d)
            .collect();
        let mut args = vec!["-n"];
        if !missing.is_empty() {
            args.extend(["-d", "display_errors=stderr"]);
            for d in missing {
                args.extend(["-d", d]);
            }
        }
        args
    })
    .as_slice()
}

/// Write `php_src` to a per-label temp file, run it with `php -n` (no php.ini → hermetic), return
/// stdout. Panics if php exits non-zero.
fn run_php(php: &str, php_src: &str, label: &str) -> String {
    let safe: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let path = std::env::temp_dir().join(format!("phorj_lift_rt_{safe}.php"));
    std::fs::write(&path, php_src).expect("write temp php");
    let out = Command::new(php)
        .args(php_n_args(php))
        .arg(&path)
        .output()
        .expect("spawn php");
    let _ = std::fs::remove_file(&path);
    assert!(
        out.status.success(),
        "php exited non-zero for {label}:\n{}\n--- php ---\n{php_src}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 php stdout")
}

/// The round-trip: lift `php_src` → Phorj, then assert the lifted Phorj run three ways
/// (interpreter, VM, transpiled-back PHP) all equal the **original** PHP's stdout.
fn roundtrip(php: &str, label: &str, php_src: &str) {
    let phorj =
        lift::lifter::lift_source(php_src).unwrap_or_else(|e| panic!("{label}: lift failed: {e}"));

    let expected = run_php(php, php_src, &format!("{label}_orig"));

    let interp = cmd_treewalk(&phorj).unwrap_or_else(|e| {
        panic!("{label}: lifted Phorj failed on the interpreter: {e}\n--- phorj ---\n{phorj}")
    });
    assert_eq!(
        interp, expected,
        "{label}: interpreter ≠ original PHP\n--- phorj ---\n{phorj}"
    );

    let vm =
        cmd_run(&phorj).unwrap_or_else(|e| panic!("{label}: lifted Phorj failed on the VM: {e}"));
    assert_eq!(vm, expected, "{label}: VM ≠ original PHP");

    let php_back = cli::cmd_transpile(&phorj)
        .unwrap_or_else(|e| panic!("{label}: lifted Phorj failed to transpile back: {e}"));
    assert_eq!(
        run_php(php, &php_back, &format!("{label}_back")),
        expected,
        "{label}: transpiled-back PHP ≠ original PHP\n--- php ---\n{php_back}"
    );
}

/// DEC-588 (ruled 2026-11-23): `trimAscii` follows PHP 8.6's default `trim()` list, form feed included.
/// On PHP 8.6+ the lifted program agrees with its original on every leg. On an older PHP the
/// original keeps the form feed and the lift strips it: the DISCLOSED split (KNOWN_ISSUES
/// TRIM-FORM-FEED-LIFT-85), asserted here so it can neither widen nor vanish unnoticed.
#[test]
fn trim_of_a_form_feed_follows_php_8_6() {
    let Some(php) = php_or_gate("trim_of_a_form_feed_follows_php_8_6") else {
        return;
    };
    let src = r#"<?php
echo '[' . trim("\x0Cx\x0C") . ']';"#;
    let version: u32 = run_php(&php, "<?php echo PHP_VERSION_ID;", "php_version_id")
        .trim()
        .parse()
        .expect("PHP_VERSION_ID is an integer");
    if version >= 80600 {
        roundtrip(&php, "trim_form_feed", src);
        return;
    }
    assert_eq!(
        run_php(&php, src, "trim_form_feed_orig"),
        "[\u{c}x\u{c}]",
        "PHP {version} keeps \\f"
    );
    let phorj = lift::lifter::lift_source(src).expect("lift ok");
    assert_eq!(cmd_treewalk(&phorj).expect("interpreter"), "[x]");
    assert_eq!(cmd_run(&phorj).expect("vm"), "[x]");
    let back = cli::cmd_transpile(&phorj).expect("transpile back");
    assert_eq!(run_php(&php, &back, "trim_form_feed_back"), "[x]");
}

#[test]
fn lift_recognizes_tostring_as_attribute() {
    // DEC-331 D9b: PHP `__toString` lifts to a phorj `#[ToString]` method named `toString`
    // (the reverse of the transpiler's `__toString` delegate). Pure lift — no php needed.
    let php = "<?php class M { public function __construct(public int $c) {} \
               public function __toString(): string { return \"m\"; } }";
    let phorj = lift::lifter::lift_source(php).expect("lift ok");
    assert!(
        phorj.contains("#[ToString]"),
        "expected #[ToString] in:\n{phorj}"
    );
    assert!(
        phorj.contains("function toString()"),
        "expected a `toString` method in:\n{phorj}"
    );
    assert!(
        !phorj.contains("__toString"),
        "the PHP magic name must be gone:\n{phorj}"
    );
}

#[test]
fn lift_roundtrip_preserves_behavior() {
    let Some(php) = php_or_gate("lift_roundtrip_preserves_behavior") else {
        return;
    };

    // LIFT-ECHO-INT (2026-09-05): `echo <non-string>` now lifts to an interpolation, so an int echo and
    // a `.`-concat with an int operand round-trip too — the `int_echo` case below is the proof, and
    // the old "raw int echo is avoided on purpose" workaround is gone. Floats appear only where
    // phorj's rendering and PHP's precision-14 echo agree (`float_division` below: 3.5, 0.25, an exact
    // 2); a value like `1/3` would hit the known formatting divergence (KNOWN_ISSUES), unrelated to the lift.
    let cases: &[(&str, &str)] = &[
        (
            "int_echo",
            r#"<?php function half(int $n): int { return intdiv($n, 2); } echo half(7) . "|" . half(8) . "|"; echo 42; echo true;"#,
        ),
        // Two PHP enums may share a case name (`A::X`, `B::X`); a bare phorj `new X()` is then
        // `E-VARIANT-AMBIGUOUS`. The lift writes every case qualified, `new A.X()`, as the pattern
        // side already did, so such a file lifts and agrees with its original.
        (
            "two_enums_share_a_case_name",
            r#"<?php
enum A { case X; case Y; }
enum B { case X; case Z; }
$a = A::X;
$b = B::X;
echo $a === A::X ? "ax|" : "no|";
echo $b === B::X ? "bx|" : "no|";
echo $a === A::Y ? "ay" : "not-ay";"#,
        ),
        (
            "concat",
            r#"<?php function greet(string $n): string { return "Hi, " . $n; } echo greet("Phorj");"#,
        ),
        // Row 5n (§LIFT-UNICODE-ESCAPE): every PHP escape class on BOTH lexer paths, in one program, so a
        // divergence names its escape. The hard bytes (NUL, ESC, VT, FF, a three-escape UTF-8 sequence)
        // also cross the transpile-back leg, which nothing had run before. `\{` keeps its backslash in
        // PHP and `$x` still interpolates after it — PHP has no escaped hole.
        // DEC-534 (row 5q): a union of two Map-typed class constants — scout Text.php's shape — lifts to
        // `Map.union`, and the LEFT value wins on the shared key `é` on every leg, as PHP `+` does.
        (
            "map_union_of_constants",
            r#"<?php
final class Fold {
    private const array LOWER = ['à' => 'a', 'é' => 'e'];
    private const array UPPER = ['À' => 'A', 'é' => 'X'];
    public static function show(): string {
        $out = "";
        foreach (self::LOWER + self::UPPER as $k => $v) { $out .= $k . "=" . $v . ";"; }
        return $out;
    }
}
echo Fold::show();"#,
        ),
        // DEC-524 (row 5j): scout TenureSignal.php's shape — a `readonly` property that is NOT promoted,
        // computed once in the constructor body. It lifts to an immutable field assigned in the
        // constructor, which the ctor-once rule accepts, on every leg.
        (
            "readonly_assigned_in_ctor",
            r#"<?php
final readonly class TenureSignal {
    public int $length;
    public function __construct(public string $evidence, ?int $length = null) {
        $this->length = $length ?? substr_count($evidence, 'e');
    }
}
$a = new TenureSignal("lease");
$b = new TenureSignal("x", 9);
echo $a->length . "|" . $b->length . "|" . $a->evidence;"#,
        ),
        // DEC-515 row 5d: `@var`-declared locals keep their shape — a call-initialized list read by
        // element field, an empty list filled from a binder, and a nullable tuple replaced under a
        // `=== null ||` guard. Compared against the ORIGINAL PHP's stdout on every leg.
        (
            "var_declared_shaped_locals",
            r#"<?php
/** @return list<array{id: int, name: string}> */
function load(): array { return [['id' => 3, 'name' => 'c'], ['id' => 7, 'name' => 'g'], ['id' => 5, 'name' => 'e']]; }
/** @param list<array{id: int, name: string}> $rows */
function best(array $rows): string {
    /** @var array{id: int, name: string}|null $seen */
    $seen = null;
    foreach ($rows as $r) {
        if ($seen === null || $r['id'] > $seen['id']) {
            $seen = ['id' => $r['id'], 'name' => $r['name']];
        }
    }
    if ($seen !== null) { return $seen['name']; }
    return "-";
}
function total(): int {
    /** @var list<array{id: int, name: string}> $rows */
    $rows = load();
    /** @var list<array{id: int, name: string}> $kept */
    $kept = [];
    foreach ($rows as $r) { if ($r['id'] > 4) { $kept[] = $r; } }
    $sum = 0;
    foreach ($kept as $k) { $sum += $k['id']; }
    return $sum + $rows[0]['id'];
}
function none(): string {
    /** @var list<array{id: int, name: string}> $empty */
    $empty = [];
    return best($empty);
}
echo best(load()) . "|" . total() . "|" . none();"#,
        ),
        // DEC-537 row 5t: PHP's first-match idiom — `$seen` is null-tested and assigned in the block
        // the test narrowed. Before row 5t the lifted assignment failed `E-ASSIGN-TYPE` (`to seen: null`).
        (
            "first_match_under_a_null_test",
            r#"<?php
/** @param list<array{id: int, name: string}> $rows */
function first(array $rows): string {
    /** @var array{id: int, name: string}|null $seen */
    $seen = null;
    foreach ($rows as $r) {
        if ($seen === null) {
            $seen = $r;
        }
    }
    if ($seen === null) {
        return "none";
    }
    return $seen['name'];
}
function noRows(): string {
    /** @var list<array{id: int, name: string}> $rows */
    $rows = [];
    return first($rows);
}
function some(): string {
    /** @var list<array{id: int, name: string}> $rows */
    $rows = [['id' => 1, 'name' => 'a'], ['id' => 2, 'name' => 'b']];
    return first($rows);
}
echo some() . "|" . noRows();"#,
        ),
        // DEC-536 row 5s: scout `Rent/Core/Dedup.php`'s per-key write into a list element —
        // `$kept[$i]['tags'][] = …` lifts to `kept[i].tags = List.append(kept[i].tags, …)`, a named-tuple
        // field write through a mutable place.
        (
            "tuple_field_write_through_a_list_element",
            r#"<?php
/** @param list<array{id: int, tags: list<string>}> $rows */
function dedup(array $rows): string {
    /** @var list<array{id: int, tags: list<string>}> $kept */
    $kept = [];
    foreach ($rows as $r) {
        if (count($kept) > 0 && $kept[0]['id'] === $r['id']) {
            $kept[0]['tags'][] = 'dup';
        } else {
            $kept[] = $r;
        }
    }
    return count($kept) . " " . count($kept[0]['tags']) . " " . $kept[0]['tags'][1];
}
function run(): string {
    /** @var list<array{id: int, tags: list<string>}> $rows */
    $rows = [['id' => 1, 'tags' => ['a']], ['id' => 1, 'tags' => ['b']]];
    return dedup($rows);
}
echo run();"#,
        ),
        // DEC-538 (row 5u): PHP spread over lists lifts to `List.concat`/`List.flatten`. The map case
        // overwrites keys 1 and 3 AFTER insertion, so the lifted `Map.values` must keep PHP's
        // insertion order (an overwrite stays in place) — measured before the build, pinned here.
        (
            "spread_over_lists",
            r#"<?php
/**
 * @param list<int> $a
 * @param list<int> $b
 * @return list<int>
 */
function mix(array $a, array $b, int $x): array { return [...$a, $x, ...$b]; }
/**
 * @param list<int> $a
 * @param list<int> $b
 * @return list<int>
 */
function two(array $a, array $b): array { return [...$b, ...$a]; }
/**
 * @param list<string> $xs
 * @return list<string>
 */
function front(array $xs): array {
    /** @var list<string> $r */
    $r = ["c"];
    array_unshift($r, ...$xs);
    return $r;
}
/** @return list<int> */
function merged(): array {
    $m = [3 => [30], 1 => [10, 11], 2 => [20]];
    $m[1] = [99];
    $m[5] = [50];
    $m[3] = [31, 32];
    return array_merge(...array_values($m));
}
/** @param list<int> $xs */
function show(array $xs): string {
    $s = "";
    foreach ($xs as $x) { $s = $s . $x . ","; }
    return $s;
}
/** @param list<string> $xs */
function words(array $xs): string {
    $s = "";
    foreach ($xs as $x) { $s = $s . $x . ","; }
    return $s;
}
function run(): string {
    /** @var list<int> $a */
    $a = [1, 2];
    /** @var list<int> $b */
    $b = [8, 9];
    return show(mix($a, $b, 5)) . "|" . show(two($a, $b)) . "|" . words(front(["a", "b"])) . "|"
        . show(merged());
}
echo run();"#,
        ),
        // Row 5v: `foreach ($xs as [$a, $b])` / `list($a, $b)` lift to phorj's tuple loop, a nested
        // pair included (distinct synthetic binders), and a binder name reused AFTER the loop is a
        // fresh declaration — PHP's binders leak out of the loop, phorj's are loop-scoped.
        (
            "foreach_destructure",
            r#"<?php
/** @return array{string, int} */
function pair(string $w, int $n): array { return [$w, $n]; }
/** @return list<array{string, int}> */
function pairs(): array { return [pair('a', 1), pair('b', 2), pair('c', 3)]; }
function run(): string {
    $s = "";
    foreach (pairs() as [$w, $n]) { $s = $s . $w . $n . ","; }
    foreach (pairs() as list($w, $n)) {
        foreach (pairs() as [$v, $m]) {
            if ($m === $n) { $s = $s . $v; }
        }
    }
    $w = "|end";
    return $s . $w;
}
echo run();"#,
        ),
        (
            "string_escapes",
            r#"<?php
function esc(): string { return "u\u{2019}|x\xE2\x80\x99|o\101|z\08|e\e|v\v|f\f|d\$|q\'|b\{|n\n"; }
function sq(): string { return 'n\n|t\t|z\0|q\'|s\\|d\"'; }
function hole(string $x): string { return "h\{$x}\u{2019}\$"; }
echo esc(); echo "|"; echo sq(); echo "|"; echo hole("X");"#,
        ),
        // Row 4b: a ternary / `match` in a `.` chain lifts into an interpolation hole, whose block
        // braces must be escaped or the draft does not lex. Covers a non-string arm (the hole must
        // stringify `1` exactly as PHP's `.` does) and scout `NtfyChannel.php`'s nested shape — the
        // conditional inside an inner concat that is a call argument inside the outer hole.
        // Row 4d: `match (true)` lifts to an if-chain. `||` must short-circuit exactly as PHP stops at
        // the first `=== true` condition, and a `default` written FIRST is still the fallback.
        // Row 4h (INIT-CHAIN): PHP property defaults on a parent and a grandparent lift to field
        // initializers that run on every subclass construction, with and without an own constructor.
        (
            "inherited_property_defaults",
            r#"<?php
class A { public int $x = 1; }
class B extends A { public int $y = 2; }
class C extends B { public int $z = 3; public function __construct(public int $w) {} }
$b = new B(); $c = new C(9);
echo $b->x . " " . $b->y . "|" . $c->x . " " . $c->y . " " . $c->z . " " . $c->w;"#,
        ),
        (
            "match_true_chain",
            r#"<?php
function k(int $n): string { return match (true) { $n < 0, $n > 9 => 'out', $n === 5 => 'five', default => 'in' }; }
function d(int $n): string { return match (true) { default => 'd', $n === 1 => 'one', $n === 2 => 'two' }; }
echo k(-1); echo "|"; echo k(12); echo "|"; echo k(5); echo "|"; echo k(3);
echo "|"; echo d(2); echo "|"; echo d(1); echo "|"; echo d(9);"#,
        ),
        // LIFT-MATCH-DEFAULT-ORDER: a value `match` tries `default` last wherever it is written; the
        // lift kept the order and phorj's first-match `match` returned the fallback for `3`.
        (
            "match_default_written_first_or_middle",
            r#"<?php
function f(int $n): string { return match ($n) { default => 'd', 3 => 'three' }; }
function g(int $n): string { return match ($n) { 1, 2 => 'low', default => 'd', 3 => 'three' }; }
echo f(3) . "|" . f(4) . "|" . g(1) . "|" . g(3) . "|" . g(7);"#,
        ),
        // Row 4e: scout's TenureClassifier shape. A `?callable` ctor param typed by a PARENTHESIZED
        // docblock signature defaults through a ternary to a `static fn` or `\Closure::fromCallable`,
        // lands in a `\Closure` property typed by `@var`, is passed on as an argument, and is called
        // as a PARAMETER whose result feeds `??` — the call-value stash row 5x fixed in the VM.
        (
            "callable_signature_field_and_param",
            r#"<?php
final class Src { public function __construct(public int $bp) {} }
final class Reg {
    /** @param callable(string): ?Src $profileFor resolves a key */
    public static function effective(string $key, callable $profileFor): int {
        $p = $profileFor($key) ?? new Src(-1);
        return $p->bp;
    }
}
final class Classifier {
    /** @var \Closure(string): ?Src */
    private \Closure $profileFor;
    /** @param (callable(string): ?Src)|null $profileFor */
    public function __construct(?callable $profileFor = null) {
        $this->profileFor = $profileFor === null
            ? static fn (string $key): ?Src => null
            : \Closure::fromCallable($profileFor);
    }
    public function classify(string $key): int { return Reg::effective($key, $this->profileFor); }
}
$none = new Classifier();
$some = new Classifier(function (string $k): ?Src { if ($k === 'a') { return new Src(7); } return null; });
echo $none->classify('a'); echo "|"; echo $some->classify('a'); echo "|"; echo $some->classify('b');"#,
        ),
        // Row 4f: a named function's first-class callable is a phorj function reference — mapped
        // over a list (`xs.map(cs)`) and bound to a local that is then called.
        (
            "first_class_callable_of_a_named_function",
            r#"<?php
function cs(string $s): int { return substr_count($s, 'c'); }
/** @param list<string> $xs
 * @return list<int> */
function counts(array $xs): array { return array_map(cs(...), $xs); }
$f = cs(...);
$ns = counts(['a', 'bcd']);
echo $ns[0]; echo "|"; echo $ns[1]; echo "|"; echo $f('ccx');"#,
        ),
        // Row 4g: arities the registry cannot place — one-array `min`/`max` and a three-value fold.
        // (`substr` to the end no longer lifts, DEC-677/DEC-775; `mb_substr`'s form is a lift-only test:
        // the oracle's `php -n` has no mbstring.)
        (
            "builtins_by_arity",
            r#"<?php
/** @param list<int> $xs */
function lo(array $xs): int { return min($xs); }
/** @param list<int> $xs */
function hi(array $xs): int { return max($xs); }
function m3(int $a, int $b, int $c): int { return min($a, $b, $c) * 100 + max($a, $b, $c); }
echo lo([4, 1, 7]); echo "|"; echo hi([4, 1, 7]); echo "|"; echo m3(5, 2, 9);"#,
        ),
        // Row 4h: PHP's untyped `[]` where the program declared the collection — a strict `=== []` /
        // `!== []` on a declared list and map (both operand orders), and a nested `return [];` that
        // must construct the declared return type.
        (
            "empty_array_tests_and_returns",
            r#"<?php
/** @param list<int> $xs */
function none(array $xs): string { return $xs === [] ? 'empty' : 'some'; }
/** @param array<string, int> $m */
function keyed(array $m): string { return [] !== $m ? 'keyed' : 'bare'; }
/** @return list<int> */
function evens(int $n): array {
    if ($n < 1) { return []; }
    $out = [];
    for ($i = 2; $i <= $n; $i += 2) { $out[] = $i; }
    return $out;
}
/** @var list<int> $noInts */
$noInts = [];
/** @var array<string, int> $noKeys */
$noKeys = [];
echo none($noInts); echo "|"; echo none([3]); echo "|"; echo keyed(['a' => 1]); echo "|"; echo keyed($noKeys);
echo "|"; echo count(evens(0)); echo "|"; echo count(evens(6));"#,
        ),
        // Row 4i: builtins whose native takes another argument order. `str_replace` over arrays
        // re-replaces left to right (`ab` → `bb` → `cc`), which is exactly a chain of `replace`.
        (
            "reordered_builtins",
            r#"<?php
/** @param list<string> $xs */
function has(array $xs, string $x): string { return in_array($x, $xs, true) ? 'yes' : 'no'; }
/** @param list<string> $xs */
function joined(array $xs): string { return implode('+', $xs); }
function words(string $s): int { return count(explode(' ', $s)); }
function swap(string $s): string { return str_replace(['a', 'b'], ['b', 'c'], $s); }
function strip(string $s): string { return str_replace(['-', '_'], '', str_replace('x', 'y', $s)); }
function say(string $who, string $what): string { return sprintf('%s said « %s » at 100%%', $who, $what); }
echo has(['a', 'b'], 'b'); echo "|"; echo has(['a'], 'z'); echo "|"; echo joined(['p', 'q', 'r']);
echo "|"; echo words('one two three'); echo "|"; echo swap('ab'); echo "|"; echo strip('a-x_b');
echo "|"; echo say('Ann', 'hi'); echo "|"; echo PHP_INT_MAX;"#,
        ),
        // Row 4j: a user exception class extending a PHP builtin lifts onto its DEC-421 counterpart,
        // inheriting the message constructor; thrown through a static factory and caught by type.
        (
            "user_exception_extends_a_builtin",
            r#"<?php
final class ParseFailureException extends \RuntimeException {
    public static function at(string $w): self { return new self('bad ' . $w); }
}
try { throw ParseFailureException::at('x'); } catch (ParseFailureException $e) { echo 'caught'; }
try { throw new ParseFailureException('y'); } catch (\RuntimeException $e) { echo '|base'; }"#,
        ),
        // Row 4j2(b), DEC-547: `fold` throws through a static factory, `classify` and the method
        // `Guard.run` reach it through calls, and only the top level catches — so the lift declares
        // `throws` on each and spells every intermediate call `f(…)?`. The run proves `?` changes
        // nothing at run time: both the thrown and the normal path print what PHP printed.
        (
            "throws_synthesized_and_propagated",
            r#"<?php
final class BadInputException extends \RuntimeException {
    public static function at(string $w): self { return new self('bad ' . $w); }
}
function fold(string $s): string { if ($s === '') { throw BadInputException::at('fold'); } return $s; }
function classify(string $s): string { return fold($s) . '!'; }
final class Guard {
    public function run(string $s): string { return $this->check($s) . '?'; }
    private function check(string $s): string { return classify($s); }
    public function safe(string $s): string { try { return fold($s); } catch (\RuntimeException $e) { return 'safe'; } }
}
$g = new Guard();
try { echo classify('a'); echo '|'; echo $g->run('b'); echo '|'; echo $g->safe(''); echo '|'; echo $g->run(''); }
catch (BadInputException $e) { echo '|caught:' . $e->getMessage(); }"#,
        ),
        // PHP's text of a float (14 digits) and of a bool (`1` or nothing), in every place it makes one.
        (
            "float_and_bool_text",
            r#"<?php
final class Shop {
    public float $rate = 0.1;
    public function __construct(private float $price) {}
    public function total(float $n): float { return $this->price * $n * (1.0 + $this->rate); }
    public function free(): bool { return $this->price < 0.5; }
}
/**
 * @param list<float> $xs
 * @param list<bool> $bs
 */
function show(array $xs, array $bs, ?float $m): string {
    $s = '';
    foreach ($xs as $x) { $s .= $x; $s .= ' ' . -$x . " $x "; }
    foreach ($bs as $b) { $s .= "[$b]" . !$b; }
    return $s . implode(',', $xs) . implode(',', $bs) . ($m === null ? 'none' : $m);
}
$shop = new Shop(0.7);
echo $shop->total(3.0), ' ', $shop->rate * 3.0, ' <', $shop->free(), '> <', 1 < 2, ">\n";
echo show([0.1 + 0.2, 100000000000000000000.0, 0.00000015, 123456789012345678.0, 7.0], [true, false], 2 / 3), "\n";
echo (string) (1 / 3), sprintf(' %s %s ', 0.1 + 0.7, 2 > 1), true, false, 1.0, "\n";
"#,
        ),
        // A `foreach` or `catch` variable is a local of the whole function in PHP.
        (
            "loop_variables_outlive_the_loop",
            r#"<?php
/** @param list<int> $xs */
function last(int $x, array $xs): int { foreach ($xs as $x) { } return $x; }
/** @param array<string, int> $m */
function pairs(string $k, array $m): string {
    $out = $k;
    foreach ($m as $k => $v) { $v = $v * 2; $out .= $k . $v; }
    return $out . $k;
}
function caught(int $e): string {
    try { if ($e > 1) { throw new \InvalidArgumentException('big'); } return 'ok'; }
    catch (\InvalidArgumentException $e) { return $e->getMessage(); }
}
/** @var list<int> $none */
$none = [];
echo last(9, [1, 2]), last(9, $none), ' ', pairs('z', ['a' => 1, 'b' => 2]), ' ', caught(1), caught(2), "\n";
"#,
        ),
        // A clause that names a parent class takes what PHP's takes, and the message is the error's own.
        (
            "catch_by_ancestry",
            r#"<?php
final class QuotaException extends \OutOfBoundsException {}
function fail(int $n): string {
    if ($n === 1) { throw new \OutOfRangeException('range'); }
    if ($n === 2) { throw new QuotaException('quota'); }
    if ($n === 3) { throw new \UnderflowException('under'); }
    if ($n === 4) { throw new \LogicException('logic'); }
    return 'none';
}
function arm(int $n): string {
    try { return fail($n); }
    catch (\RuntimeException $e) { return 'run:' . $e->getMessage(); }
    catch (\Exception $e) { return 'any:' . $e->getMessage(); }
}
function all(int $n): string { try { return fail($n); } catch (\Exception $e) { return $e->getMessage(); } }
foreach ([0, 2, 3, 4] as $n) { echo arm($n), '|', all($n), "\n"; }"#,
        ),
        // Row 4p: a binder over a DECLARED property reads its shape's fields, and a keyed literal
        // written into a returned builder local becomes the declared tuple. The run proves the
        // tuple writes and field reads print what PHP's arrays printed.
        (
            "shapes_from_properties_and_builders",
            r#"<?php
final class Bands {
    /** @param array<string, array{max: int, zone: string}> $bands */
    public function __construct(public array $bands) {}
    public function total(): int {
        $n = 0;
        foreach ($this->bands as $code => $band) { $n += $band['max']; echo $code . ':' . $band['zone'] . ','; }
        return $n;
    }
}
/** @return array<int, array{tag: string, text: string}> */
function collect(string $s): array {
    $hits = [];
    $hits[3] = ['tag' => 'a', 'text' => $s];
    if ($s !== '') { $hits[7] = ['tag' => 'b', 'text' => $s . '!']; }
    $hits[9] = $s === 'x' ? ['tag' => 'c', 'text' => 'yes'] : ['tag' => 'c', 'text' => 'no'];
    return $hits;
}
/** @return array<string, array{max: int, zone: string}> */
function table(): array {
    $t = [];
    $t['A'] = ['max' => 4, 'zone' => 'north'];
    $t['B'] = ['max' => 6, 'zone' => 'south'];
    return $t;
}
$b = new Bands(table());
echo $b->total();
/** @var array<int, array{tag: string, text: string}> $hs */
$hs = collect('x');
foreach ($hs as $k => $h) { echo '|' . $k . '=' . $h['tag'] . $h['text']; }"#,
        ),
        // twes row T1: a ternary in STATEMENT position is an `if` statement — nested arms too.
        (
            "ternary_as_statement",
            r#"<?php
function g(int $n): void { echo $n, ','; }
function f(bool $a, bool $b): void { $a ? g(1) : ($b ? g(2) : g(3)); }
f(true, false); f(false, true); f(false, false);"#,
        ),
        // Row 4p4, DEC-550: a binder over a statically resolved call — `$this->m()`, `self::m()`, a
        // same-file function, one propagating a checked exception (`?`) — reads the callee's
        // DECLARED `@return` shape, so `$h['tag']` is a field read on every leg.
        (
            "shapes_from_declared_call_returns",
            r#"<?php
final class NoInputException extends \RuntimeException {}
final class Scan {
    /** @return list<array{tag: string, at: int}> */
    private function hits(string $s): array {
        if ($s === '') { throw new NoInputException('empty'); }
        return [['tag' => $s, 'at' => 1], ['tag' => $s . '!', 'at' => 4]];
    }
    /** @return array<string, array{tag: string, at: int}> */
    private static function fixed(): array {
        $out = [];
        $out['k'] = ['tag' => 'fixed', 'at' => 9];
        return $out;
    }
    public function report(string $s): string {
        $r = '';
        foreach ($this->hits($s) as $h) { $r .= $h['tag'] . '@' . $h['at'] . ','; }
        foreach (self::fixed() as $k => $h) { $r .= $k . '=' . $h['tag']; }
        return $r;
    }
}
/** @return list<array{x: int}> */
function rows(): array { return [['x' => 2], ['x' => 5]]; }
$n = 0;
foreach (rows() as $r) { $n += $r['x']; }
echo $n, ' ';
try { echo (new Scan())->report('ab'); } catch (NoInputException $e) { echo 'none'; }"#,
        ),
        // Row 4q, DEC-548: a reassigned parameter lifts to a mutable local copy — through `=`, `*=`,
        // `++` and an append — with the signature (and the named argument `bp:`) untouched, and a
        // closure capturing the parameter seeing the copy.
        (
            "reassigned_parameters_copy",
            r#"<?php
function cap(int $bp): int { if ($bp > 9) { $bp = 9; } return $bp; }
/** @param list<int> $xs */
function grow(array $xs, int $n): int { $xs[] = $n; $n++; $total = 0; foreach ($xs as $x) { $total += $x; } return $total + $n; }
function scale(int $k): int { $k *= 3; $f = fn (int $m): int => $m + $k; return $f(1); }
/**
 * @param list<int> $xs
 * @return list<int>
 */
function sorted(array $xs): array { usort($xs, fn (int $a, int $b): int => $b <=> $a); return $xs; }
echo cap(bp: 12); echo '|'; echo cap(4); echo '|'; echo grow([1, 2], 3); echo '|'; echo scale(2);
echo '|'; echo sorted([3, 1, 2])[0];"#,
        ),
        // Row 4n, DEC-545/549: PHP's `trim($s)` lifts to `s.trimAscii()` and transpiles back to
        // `trim($s, " \t\n\r\0\x0B\x0C")`, the list explicit. The characters here are trimmed by every
        // PHP; the form feed, which only 8.6+ trims by default (DEC-588), is the separate test below.
        (
            "trim_default_set",
            r#"<?php
function clean(string $s): string { return '[' . trim($s) . ']'; }
echo clean(" \t\n\r\0\x0Bx y \n"); echo '|'; echo clean("\0x\x0B"); echo '|'; echo clean('');"#,
        ),
        // DEC-643 (NAMED-ARG-EVAL-ORDER): PHP evaluates named arguments in the order written and passes
        // them by name. The lift keeps `f(b: …, a: …)` verbatim, and every Phorj leg now agrees with it.
        (
            "named_args_written_order",
            r#"<?php
function t(string $s, int $v): int { echo $s; return $v; }
function f(int $a, int $b): int { return $a * 10 + $b; }
echo f(b: t('b', 2), a: t('a', 1));"#,
        ),
        (
            "concat_conditional_holes",
            r#"<?php
function h(string $s): string { return '[' . $s . ']'; }
function tags(string $t): string { return 'Tags: ' . h(($t === '' ? '' : $t . ',') . 'k'); }
function n(bool $b): string { return 'n=' . ($b ? 1 : 2); }
function v(int $x): string { return 'v=' . match ($x) { 1 => 'one', default => 'many' } . '!'; }
echo tags('hot'); echo "|"; echo tags(''); echo "|"; echo n(true); echo "|"; echo n(false);
echo "|"; echo v(1); echo "|"; echo v(7);"#,
        ),
        // DEC-397 hoist: `$b` is first assigned inside an always-executing `if (true)` and read after
        // it. Before the hoist this lifted to a declaration INSIDE the block, so the outer `$b = …`
        // was `E-ASSIGN-UNKNOWN`. The point of putting it HERE rather than only in a unit test is that
        // this harness compares the lifted program's stdout against the ORIGINAL PHP's on all three
        // legs — which is exactly what catches a hoist that compiles but changes the answer.
        (
            "hoist_out_of_an_always_executing_block",
            r#"<?php
function pick(): string {
    if (true) { $b = "first"; }
    $b = "second";
    return $b;
}
echo pick();"#,
        ),
        // LIFT-NS: a namespaced file with an aliased `use`. Before this slice `namespace`/`use` were in
        // the parser's UNSUPPORTED_KW, so this shape — i.e. every Symfony/Laravel/Doctrine file — could
        // not be lifted at all. The namespace must reach the phorj `package` (PascalCase-ized, since
        // `E-PKG-CASE` is enforced) without changing what the program PRINTS on any of the three legs.
        (
            "namespace_and_aliased_use",
            r#"<?php
namespace app\cli_tools;
use App\Support\Helper as H;
function shout(string $s): string { return $s . "!"; }
echo shout("ns");"#,
        ),
        // Row 5g (DEC-523/529): PHP `/` is FLOAT division, phorj's `/` on two ints is not. The values
        // are chosen so PHP's precision-14 echo and phorj's float rendering agree (`1/3` would not):
        // a non-exact quotient, a negative one, an EXACT one (PHP's int 2 and the lift's float 2.0
        // both print `2`), and `/=` so the compound-assign path is compared against real PHP too.
        (
            "float_division",
            r#"<?php
function ratio(int $a, int $b): float { return $a / $b; }
function halvedTwice(int $n): float { $x = (float) $n; $x /= 2; return $x / -2; }
echo ratio(7, 2), "|", ratio(-7, 2), "|", ratio(6, 3), "|", ratio(1, 4), "|", halvedTwice(10);"#,
        ),
        // DEC-532 (row 5l): PHP 8 throw-expressions in the four positions phorj allows — `??`, a ternary
        // branch, a `match` arm — each thrown AND not thrown. Every throw is caught in its own function
        // (the lifter derives no `throws` clause, KNOWN_ISSUES §LIFT-THROWS), so the draft checks.
        (
            "throw_expressions",
            r#"<?php
function setting(?string $value): string {
    try { return $value ?? throw new \RuntimeException("missing"); }
    catch (\RuntimeException $e) { return "default"; }
}
function half(int $n): int {
    try { return $n % 2 === 0 ? intdiv($n, 2) : throw new \InvalidArgumentException("odd"); }
    catch (\InvalidArgumentException $e) { return -1; }
}
function weekday(int $day): string {
    try { return match ($day) { 1 => "Monday", 2 => "Tuesday", default => throw new \LogicException("none") }; }
    catch (\LogicException $e) { return "?"; }
}
echo setting("dark"), "|", setting(null), "|", half(10), "|", half(7), "|", weekday(2), "|", weekday(9);"#,
        ),
        // DEC-531 (row 5k): reserved-word MEMBERS keep their names (`match`, a promoted `type`, the
        // named argument `type:` on `new`), reserved-word LOCALS become `<word>Value` — and the lifted
        // program prints what the original PHP prints, on all three legs.
        // DEC-533 (row 5m): PHP 8.3 `const array` constants lift to phorj collection constants that
        // keep their names — a string map read through `strtr`-style lookups, nested bands, a
        // `string|null` map, a negative scalar — and print what the original PHP prints.
        (
            "collection_constants",
            r#"<?php
final class Text {
    private const array FOLD = ['à' => 'a', 'é' => 'e'];
    public const array BANDS = ['A' => [10, 20], 'B' => [30]];
    private const array NAMES = ['inli' => 'inli', 'x' => null];
    private const int FLOOR = -5;
    public static function fold(string $c): string { return self::FOLD[$c]; }
    public static function band(string $k, int $i): int { return self::BANDS[$k][$i]; }
    public static function name(string $k): string { return self::NAMES[$k] ?? 'none'; }
    public static function floor(): int { return self::FLOOR * 2; }
}
echo Text::fold('é'), "|", Text::band('A', 1), "|", Text::name('x'), "|", Text::name('inli'), "|", Text::floor();"#,
        ),
        (
            "keyword_names",
            r#"<?php
final class Rule {
    public function __construct(public string $type) {}
    public static function match(int $x): int { return $x * 2; }
}
function describe(string $type, int $class): string { $new = "$type/$class"; return $new; }
$r = new Rule(type: "lease");
echo $r->type, "|", Rule::match(4), "|", describe(class: 3, type: "T");"#,
        ),
        (
            "if_elseif_else",
            r#"<?php
function sign(int $n): string {
    if ($n < 0) { return "neg"; } elseif ($n === 0) { return "zero"; } else { return "pos"; }
}
echo sign(-3) . sign(0) . sign(7);"#,
        ),
        (
            "for_loop_string_build",
            r#"<?php
function stars(int $n): string {
    $s = "";
    for ($i = 0; $i < $n; $i++) { $s = $s . "*"; }
    return $s;
}
echo stars(5);"#,
        ),
        (
            "class_ctor_method",
            r#"<?php
class Box {
    public function __construct(private string $v) {}
    public function get(): string { return $this->v; }
}
$b = new Box("boxed");
echo $b->get();"#,
        ),
        (
            "match_strings",
            r#"<?php
function name(int $c): string {
    return match ($c) { 0 => "red", 1 => "green", 2 => "blue", default => "?" };
}
echo name(1) . name(9);"#,
        ),
        (
            // A-6 ↔ lift: a keyless PHP `foreach ($xs as $x)` lifts to Phorj `foreach (xs as x)`
            // (element type inferred) and round-trips behavior-identically.
            "foreach",
            r#"<?php
function joined(): string {
    $xs = ["a", "b", "c"];
    $out = "";
    foreach ($xs as $x) { $out = $out . $x; }
    return $out;
}
echo joined();"#,
        ),
        (
            // C-1: PHP double-quoted interpolation — simple `$var`, simple public `$o->prop`, and
            // complex `{$o->method()}` — lifts to Phorj `"{…}"` holes and round-trips identically.
            "string_interpolation",
            r#"<?php
class Box {
    public function __construct(public string $label) {}
    public function next(): int { return 42; }
}
function describe(string $who, Box $b): string {
    return "Hi $who, label=$b->label next={$b->next()}";
}
$b = new Box("crate");
echo describe("Ada", $b);"#,
        ),
        (
            // Contextual `var`: a PHP variable/parameter literally named `$var` lifts to a Phorj
            // value named `var` (not mangled) and round-trips — the original motivating bug. PHP
            // allows `$var`; Phorj now does too (`var` is the inference keyword only at a binding
            // start). Here `$var` is a parameter (read) and also a top-level local (a `var var = …`
            // declaration), both kept verbatim.
            "var_as_identifier",
            r#"<?php
function tag(string $var): string {
    return "[" . $var . "]";
}
$var = tag("hi");
echo $var;"#,
        ),
        // A function of the program has the name of what the draft writes for one of PHP's.
        (
            "own_function_beside_a_native",
            r#"<?php
/** @param list<int> $xs */
function length(array $xs): int { return -1; }
/** @param list<int> $xs */
function f(array $xs): int { return count($xs); }
function contains(string $h, string $n): bool { return str_contains($h, $n); }
/** @param list<string> $xs */
function joinAll(array $xs): string { return implode("-", $xs); }
function map(int $x): string { return "own"; }
function upper(string $s): string { return "own"; }
function repeat(string $s, int $n): string { return "own"; }
function abs2(int $n): int { return abs($n); }
function max3(int $a, int $b, int $c): int { return max($a, $b, $c); }
echo joinAll(["p", "q"]) . f([1, 2, 3]) . "|" . length([1]) . "|";
echo contains("abc", "b") ? "y" : "n";
echo contains("abc", "z") ? "y" : "n";
echo ucwords("a b"), str_repeat("ab", 2), repeat("ab", 2), map(1), upper("a"), abs2(-4);
foreach (array_map(fn (int $x): int => $x * 2, [1, 2]) as $x) { echo $x; }
echo max3(1, 5, 2);"#,
        ),
        // A function the draft makes of an enum's method.
        (
            "enum_method_beside_a_native",
            r#"<?php
enum Suit {
    case A;
    public static function contains(string $s, string $n): bool { return false; }
    public static function replace(string $s, string $a, string $b): string { return "own"; }
}
echo str_contains("abc", "b") ? "y" : "n";
echo Suit::contains("abc", "b") ? "y" : "n";
echo str_replace("b", "x", "abc") . Suit::replace("abc", "b", "x");"#,
        ),
        // PHP keeps a list and a map in one type, phorj has `filter` and `map` for each.
        (
            "own_filter_beside_the_natives",
            r#"<?php
/** @param list<int> $xs
 * @return list<int> */
function filter(array $xs): array { return array_filter($xs, fn (int $x): bool => $x > 1); }
/** @param array<string, int> $m
 * @return array<string, int> */
function map(array $m, int $by): array { return array_map(fn (int $x): int => $x + $by, $m); }
/** @param list<int> $xs
 * @return list<int> */
function twice(array $xs): array { return array_map(fn (int $x): int => $x * 2, $xs); }
foreach (filter([1, 2, 3]) as $x) { echo $x; }
foreach (twice([1, 2]) as $x) { echo $x; }
foreach (map(["a" => 1, "b" => 2], 3) as $k => $x) { echo $k, $x; }"#,
        ),
        // The module is the one of what the call is made on.
        (
            "array_map_over_a_map_alone",
            r#"<?php
/** @param array<string, int> $m
 * @return array<string, int> */
function up(array $m): array { return array_map(fn (int $x): int => $x + 1, $m); }
foreach (up(["a" => 1, "b" => 2]) as $k => $x) { echo $k, $x; }"#,
        ),
        // A method of a class of the program has that name.
        (
            "own_methods_beside_the_natives",
            r#"<?php
final class Bag {
    /** @param list<int> $xs */
    public function __construct(private array $xs) {}
    public function length(): int { return count($this->xs) + 10; }
    public function contains(string $h): bool { return str_contains($h, "b"); }
    /** @return list<int> */
    public function filter(): array { return array_filter($this->xs, fn (int $x): bool => $x > 1); }
}
$b = new Bag([1, 2, 3]);
echo $b->length(), $b->contains("abc") ? "y" : "n", count([4, 5]);
foreach ($b->filter() as $x) { echo $x; }"#,
        ),
    ];

    // Every fixture runs even after one fails, and the failing labels are listed together: a
    // panic at the first one left every later fixture unexercised on PHP 8.6 while DEC-588 (8.6's
    // `trim()` default set, since ruled) kept `gate-php86` red on `trim_default_set`.
    let mut failed = Vec::new();
    for (label, php_src) in cases {
        if std::panic::catch_unwind(|| roundtrip(&php, label, php_src)).is_err() {
            failed.push(label);
        }
    }
    assert!(
        failed.is_empty(),
        "{} lift round-trip fixture(s) failed (each panic is printed above): {failed:?}",
        failed.len()
    );
}
