//! `for (int i in a..b)` counts (RANGE-FOR-BUILDS-LIST): it holds no list whatever its width, on every
//! leg. Each case pins the literal output, because the engines agreed with each other on the old fault.

use std::path::PathBuf;
use std::process::Command;

const HEAD: &str = "package Main;
import Core.List;
import Core.Output;
import Core.Runtime.{Entry, EntryKind};
function size(List<int> xs): int { return List.length(xs); }
function say(string what, int n): int { Output.print(\"{what} \"); return n; }
";

fn file(tag: &str, src: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj_range_loop_{}_{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("main.phg");
    std::fs::write(&file, format!("{HEAD}{src}")).expect("write source");
    file
}

fn run(leg: &str, cmd: &mut Command) -> String {
    let out = cmd.output().expect("run");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{leg}: {:?}\n{err}", out.status);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The PHP oracle, gated as `tests/differential.rs` gates it.
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").is_ok_and(|v| v == "1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    if Command::new(&cand)
        .arg("-v")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Some(cand);
    }
    assert!(
        std::env::var("PHORJ_REQUIRE_PHP").map_or(true, |v| v != "1"),
        "php required (PHORJ_REQUIRE_PHP=1) but not found on PATH or $PHORJ_PHP"
    );
    None
}

/// The VM with and without native code, the tree-walker and the PHP all print `expected`. Returns the
/// PHP source.
fn legs(tag: &str, body: &str, expected: &str) -> String {
    let src = format!("#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n");
    let file = file(tag, &src);
    let bin = env!("CARGO_BIN_EXE_phg");
    for flags in [
        &["run"][..],
        &["run", "--no-jit"],
        &["run", "--tree-walker"],
    ] {
        let leg = format!("{tag} {flags:?}");
        let got = run(&leg, Command::new(bin).args(flags).arg(&file));
        assert_eq!(got, expected, "{leg}");
    }
    let php = run(tag, Command::new(bin).arg("transpile").arg(&file));
    if let Some(php_bin) = php_bin() {
        let path = file.with_extension("php");
        std::fs::write(&path, &php).expect("write php");
        let got = run(
            &format!("{tag} php"),
            Command::new(php_bin)
                .args(["-n", "-d", "display_errors=1", "-d", "memory_limit=16M"])
                .arg(&path),
        );
        assert_eq!(got, expected, "{tag} php\n{php}");
    }
    php
}

/// Wider than the longest list a range may build (10 000 000): it used to fault `range too large`.
/// PHP runs it in 16 MB, so it builds nothing either.
#[test]
fn a_wide_range_loop_runs() {
    legs(
        "wide",
        "    mutable int n = 0;
    for (int i in 0..10000001) { n = i; }
    Output.printLine(\"{n}\");
    for (int i in 0..9000000000000000000) { if (i == 3) { break; } n = i; }
    Output.printLine(\"{n}\");",
        "10000000\n2\n",
    );
}

/// The last value of an inclusive range may be the largest integer: the count must stop there, not
/// overflow (and in PHP not turn into a float and run forever).
#[test]
fn an_inclusive_loop_reaches_the_largest_integer() {
    legs(
        "max",
        "    int top = 9223372036854775807;
    for (int i in 9223372036854775805..=top) { Output.printLine(\"{i}\"); }
    for (int i in 9223372036854775806..=9223372036854775807) { Output.printLine(\"{i}\"); }
    for (int i in top..=top) { if (i > 0) { continue; } Output.printLine(\"never\"); }
    for (int i in top..top) { Output.printLine(\"never\"); }
    Output.printLine(\"done\");",
        "9223372036854775805\n9223372036854775806\n9223372036854775807\n\
         9223372036854775806\n9223372036854775807\ndone\n",
    );
}

/// An empty or backwards range runs no turn, a one-value inclusive one runs once.
#[test]
fn empty_and_single_ranges() {
    legs(
        "empty",
        "    int lo = 5;
    for (int i in lo..5) { Output.print(\"a{i} \"); }
    for (int i in lo..2) { Output.print(\"b{i} \"); }
    for (int i in lo..=2) { Output.print(\"c{i} \"); }
    for (int i in lo..=5) { Output.print(\"d{i} \"); }
    for (int i in -2..=1) { Output.print(\"e{i} \"); }
    Output.printLine(\"\");",
        "d5 e-2 e-1 e0 e1 \n",
    );
}

/// Both bounds are read once, the start first, before the first turn: a body that changes a variable
/// the end was read from does not move the end.
#[test]
fn the_bounds_are_read_once_and_in_order() {
    legs(
        "bounds",
        "    mutable int n = 3;
    for (int i in say(\"from\", 0)..say(\"to\", n)) { n = n + 10; Output.print(\"{i} \"); }
    Output.printLine(\"{n}\");",
        "from to 0 1 2 33\n",
    );
}

/// `break` and `continue` in nested range loops, with body locals live, and a closure that keeps the
/// value of its own turn.
#[test]
fn nested_loops_break_continue_and_closures() {
    let php = legs(
        "nested",
        "    int rows = 3;
    int cols = 4;
    mutable List<() => int> kept = new List<() => int>();
    for (int r in 0..rows) {
        int base = r * 10;
        for (int c in 0..=cols) {
            int cell = base + c;
            if (c == 1) { continue; }
            if (c == 3) { break; }
            Output.print(\"{cell} \");
        }
        if (r == 1) { continue; }
        kept = List.append(kept, function() => r * 100);
    }
    for (int k in 0..2) { var f = kept[k]; Output.print(\"{f()} \"); }
    Output.printLine(\"\");",
        "0 2 10 12 20 22 0 200 \n",
    );
    assert!(php.contains("for ($r = 0, $__phorj_r"), "{php}");
}

/// A range used as a value still builds its list, and still refuses one too large to hold.
#[test]
fn a_range_value_is_still_a_list() {
    legs(
        "value",
        "    List<int> xs = 1..=3;
    for (int x in xs) { Output.print(\"{x} \"); }
    Output.printLine(\"{size(xs)}\");",
        "1 2 3 3\n",
    );
    let file = file(
        "toolarge",
        "#[Entry(kind: EntryKind.Cli)] function main(): void { List<int> xs = 0..10000001; Output.printLine(\"{size(xs)}\"); }",
    );
    for flags in [&["run"][..], &["run", "--tree-walker"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_phg"))
            .args(flags)
            .arg(&file)
            .output()
            .expect("run");
        assert_eq!(out.status.code(), Some(1), "{flags:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("range too large"), "{flags:?}: {err}");
    }
}
