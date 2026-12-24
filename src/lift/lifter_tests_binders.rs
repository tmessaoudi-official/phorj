//! LIFT-BINDER-REDECLARES — a `foreach` or `catch` variable that repeats a live name, is assigned in its
//! block or is read after it gets a binder of its own (`lifter/keyword_locals/binders.rs`).

use super::lifter_tests::lift;
use crate::lift::lifter::lift_source;

fn checks_clean(out: &str) {
    let prog =
        crate::cli::parse_program(out).unwrap_or_else(|e| panic!("draft parses: {e:?}\n{out}"));
    crate::cli::check_and_expand(&prog, out)
        .unwrap_or_else(|e| panic!("draft type-checks: {e:?}\n{out}"));
}

/// Each body, what the draft must hold, and that it checks.
#[test]
fn a_binder_that_cannot_stay_as_written_gets_its_own_name() {
    for (src, want) in [
        // Repeats a parameter, not read later: renamed in the loop alone.
        (
            "function f(int $x, array $xs): int { $n = $x; foreach ($xs as $x) { $n += $x; } return $n; }",
            &["foreach (xs as xItem)", "n = n + xItem;"][..],
        ),
        // Read after the loop: the parameter's copy takes each value.
        (
            "function f(int $x, array $xs): int { foreach ($xs as $x) { echo $x; } return $x; }",
            &["mutable var xLocal = x;", "xLocal = xItem;", "return xLocal;"],
        ),
        // Assigned in the body.
        (
            "function f(array $xs): int { $n = 0; foreach ($xs as $x) { $x = $x * 2; $n += $x; } return $n; }",
            &["foreach (xs as x)", "mutable var xLocal = x;", "xLocal = xLocal * 2;"],
        ),
        // A local that is alive where the loop starts.
        (
            "function f(array $xs): int { $x = 1; $n = $x; foreach ($xs as $x) { $n += $x; } return $n; }",
            &["foreach (xs as xItem)"],
        ),
        // Assigned in two loops in a row: each has its own copy.
        (
            "function f(array $xs): int { $n = 0; foreach ($xs as $x) { $x++; $n += $x; } foreach ($xs as $x) { $x--; $n += $x; } return $n; }",
            &["mutable var xLocal = x;", "mutable var xLocal2 = x;"],
        ),
        // The key as well as the value, in a loop inside a loop.
        (
            "function f(array $xs): int { $n = 0; foreach ($xs as $i => $x) { foreach ($xs as $i => $x) { $n += $i + $x; } } return $n; }",
            &["iItem => xItem"],
        ),
    ] {
        let list = if src.contains("=>") { "array<int, int>" } else { "list<int>" };
        let out = lift(&format!("<?php\n/** @param {list} $xs */ {src}"));
        for w in want {
            assert!(out.contains(w), "{w}\n{out}");
        }
        checks_clean(&out);
    }
}

#[test]
fn a_caught_variable_gets_its_own_name_too() {
    let out = lift(
        "<?php
function g(int $n): int { if ($n > 1) { throw new \\InvalidArgumentException('big'); } return $n; }
function f(int $e): string { try { return 'ok' . g($e); } catch (\\InvalidArgumentException $e) { return $e->getMessage(); } }",
    );
    assert!(
        out.contains("eCaught)") && out.contains("eCaught.message"),
        "{out}"
    );
    checks_clean(&out);
}

/// The value a loop leaves is read where the loop was left: in a `catch`, in a `finally`, after a `return`,
/// and after a second loop, which may run over nothing.
#[test]
fn a_loop_variable_read_by_a_handler_or_past_an_empty_loop_is_stored() {
    for body in [
        "try { foreach ($xs as $x) { if ($x > 1) { return 1; } } } finally { echo $x; } return 2;",
        "try { foreach ($xs as $x) { echo '.'; } return 1; } finally { echo $x; }",
        "try { foreach ($xs as $x) { throw new \\RuntimeException('t'); } return 1; } catch (\\RuntimeException $e) { return $x; }",
        "try { foreach ($xs as $x) { throw new \\RuntimeException('t'); } return 1; } catch (\\RuntimeException $e) { echo 'c'; } return $x;",
        "try { try { foreach ($xs as $x) { throw new \\LogicException('t'); } return 1; } catch (\\RuntimeException $e) { echo 'c'; } } catch (\\LogicException $e) { return $x; } return 3;",
        "try { echo 'b'; } catch (\\RuntimeException $e) { foreach ($xs as $x) { echo '.'; } return 1; } finally { echo $x; } return 2;",
        "foreach ($xs as $x) { echo '.'; } foreach ($xs as $x) { echo ';'; } return $x;",
        // One way through assigns it, the other reads what the loop left.
        "foreach ($xs as $x) { echo '.'; } if (count($xs) > 1) { $x = 5; } return $x;",
    ] {
        let out = lift(&format!(
            "<?php\n/** @param list<int> $xs */ function f(array $xs): int {{ $x = 9; {body} }}"
        ));
        let loops = out.matches("foreach (xs as ").count();
        assert_eq!(out.matches("    x = xItem").count(), loops, "{out}");
        checks_clean(&out);
    }
    // A handler that has its own value of the name reads nothing of the loop's.
    let out = lift(
        "<?php\n/** @param list<int> $xs */ function f(array $xs): int { try { foreach ($xs as $x) { echo $x; } return 1; } catch (\\RuntimeException $x) { echo $x->getMessage(); } return 2; }",
    );
    assert!(out.contains("foreach (xs as x)"), "{out}");
}

/// Two loops over one name, and a name first used after the loop, change nothing.
#[test]
fn an_ordinary_loop_keeps_its_variable() {
    let out = lift(
        "<?php
/** @param list<int> $xs */
function f(array $xs): int {
    $n = 0;
    foreach ($xs as $x) { $n += $x; }
    foreach ($xs as $x) { $n += $x; }
    foreach ($xs as $k => $v) { $n += $k + $v; }
    $x = 5;
    return $n + $x;
}",
    );
    assert!(!out.contains("Item"), "{out}");
    assert!(out.contains("foreach (xs as x)"), "{out}");
}

/// A `break` or a `continue` goes on after the loop, or with its next pass, whatever stands between; the
/// last pass goes on after the loop; and the start of a `for` runs once.
#[test]
fn a_loop_variable_read_where_a_jump_or_another_pass_goes_is_stored() {
    let inner = "foreach ([7, 8] as $x) { }";
    for body in [
        format!("foreach ([1, 2] as $i) {{ {inner} if ($i === 2) {{ break; }} $x = 50; }} echo $x;"),
        format!("foreach ([1, 2] as $i) {{ echo $x; {inner} if ($i === 2) {{ continue; }} $x = 50; }}"),
        format!("foreach ([1, 2] as $i) {{ if ($i === 2) {{ {inner} break; }} $x = 50; }} echo $x;"),
        format!("while (true) {{ {inner} if (g()) {{ break; }} $x = 50; }} echo $x;"),
        format!("while (true) {{ {inner} try {{ g(); break; }} catch (\\Exception $e) {{ $x = 1; }} $x = 2; }} echo $x;"),
        format!("foreach ([1, 2] as $i) {{ $x = 0; {inner} }} echo $x;"),
        format!("while (g()) {{ $x = 0; {inner} }} echo $x;"),
        format!("for ($x = 0; $x < 3; $x++) {{ {inner} }}"),
        format!("for ($i = 0; $i < 3; $i++) {{ echo $x; {inner} }}"),
        // The body is one `for`, whose start runs again.
        format!("foreach ([1, 2] as $i) {{ for ($y = $x; $y < 9; $y++) {{ {inner} }} }}"),
    ] {
        let out = lift_source(&format!("<?php\nfunction f(): void {{ $x = 100; {body} }}\n")).unwrap();
        assert!(out.contains("as xItem) {\n") && out.contains("x = xItem;"), "{body}\n{out}");
    }
    // Nothing reads the last value: the binder is only renamed.
    for body in [
        format!("foreach ([1, 2] as $i) {{ {inner} if ($i === 2) {{ continue; }} g(); }}"),
        format!("while (g()) {{ {inner} $x = 1; echo $x; }}"),
    ] {
        let out = lift_source(&format!(
            "<?php\nfunction f(): void {{ $x = 100; echo $x; {body} }}\n"
        ))
        .unwrap();
        assert!(
            out.contains("as xItem) {") && !out.contains("x = xItem;"),
            "{body}\n{out}"
        );
    }
}
