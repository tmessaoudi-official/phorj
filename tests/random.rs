//! `Core.Random` tests.
//!
//! The seeded generator (`seed`, `nextInt`, `nextFloat`, `intBetween`) is `pure: true`: the
//! transpiler hand-rolls the same xorshift64 in PHP (`__phorj_rng_*`), so a seeded program prints the
//! same on the tree-walker, the VM and PHP. The byte-identity differential still skips every
//! `import Core.Random;` program, because the module also holds the OS-entropy `secure*` natives
//! (`uses_impure_native` in `tests/differential.rs`), so the PHP leg is checked here.

use phorj::cli::{cmd_run, cmd_treewalk};
use std::process::Command;
use std::sync::Mutex;

/// `RANDOM_STATE` is a process global, so these tests must not interleave their seed/advance calls
/// (a concurrent `seed` between this program's `seed` and `next` would corrupt the stream). Serialize
/// them; poison-tolerant so one failure doesn't cascade.
static RNG_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn seeded_random_is_deterministic_and_run_matches_vm() {
    let _g = RNG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Random;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Random.seed(42);
    for (int i in 0..5) {
        Output.printLine("{Random.intBetween(1, 6)}");
    }
}"#;
    // A fixed seed replays the same stream on repeated runs (the global is reset by `seed`).
    let first = cmd_treewalk(src).unwrap();
    let again = cmd_treewalk(src).unwrap();
    assert_eq!(
        first, again,
        "a fixed seed must be reproducible across runs"
    );

    // The two Rust backends share the generator, so they agree (only the PHP leg is quarantined).
    let vm = cmd_run(src).unwrap();
    assert_eq!(first, vm, "interp ≡ VM under a shared generator");

    // Five rolls, each a valid d6.
    let lines: Vec<&str> = first.lines().collect();
    assert_eq!(lines.len(), 5, "five rolls");
    for l in &lines {
        let n: i64 = l.parse().expect("roll is an int");
        assert!((1..=6).contains(&n), "roll {n} out of d6 range");
    }
}

#[test]
fn distinct_seeds_diverge_across_backends_consistently() {
    let _g = RNG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prog = |seed: i64| {
        format!(
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Random;
#[Entry(kind: EntryKind.Cli)] function main() -> void {{
    Random.seed({seed});
    Output.printLine("{{Random.nextInt()}}");
}}"#
        )
    };
    let a = cmd_treewalk(&prog(1)).unwrap();
    let b = cmd_treewalk(&prog(2)).unwrap();
    assert_ne!(a, b, "distinct seeds should produce distinct output");
    // Each backend agrees with itself on the same seed.
    assert_eq!(cmd_run(&prog(1)).unwrap(), a);
}

/// The PHP oracle (`PHORJ_PHP`), or `None` to skip the PHP leg loudly; with `PHORJ_REQUIRE_PHP=1` a
/// missing PHP fails instead.
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("SKIP random php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it");
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
    }
    ok.then_some(cand)
}

/// Transpile `src` and run it under `php`: (exit success, stdout, stdout + stderr).
fn run_php(php: &str, src: &str, tag: &str) -> (bool, String, String) {
    let code = phorj::cli::cmd_transpile(src).expect("transpiles");
    let dir = std::env::temp_dir().join(format!("phorj-random-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.php");
    std::fs::write(&file, &code).unwrap();
    // Warnings on stdout (as plain `php -n`), so a float-cast warning fails the exact compare even
    // where the system php.ini hides it.
    let out = Command::new(php)
        .args(["-d", "display_errors=1", "-d", "display_startup_errors=0"])
        .args(["-d", "error_reporting=-1"])
        .arg(&file)
        .output()
        .expect("php runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let all = format!("{stdout}{}", String::from_utf8_lossy(&out.stderr));
    (out.status.success(), stdout, all)
}

fn seeded(body: &str) -> String {
    format!(
        r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Random;
#[Entry(kind: EntryKind.Cli)] function main() -> void {{
    Random.seed(42);
{body}}}"#
    )
}

/// The three legs print `expected` exactly (PHP's stdout compared whole: a cast warning lands there).
fn three_legs(src: &str, expected: &str, tag: &str) {
    assert_eq!(cmd_treewalk(src).as_deref(), Ok(expected), "tree-walker");
    assert_eq!(cmd_run(src).as_deref(), Ok(expected), "vm");
    if let Some(php) = php_bin() {
        let (ok, stdout, all) = run_php(&php, src, tag);
        assert!(ok, "php leg failed: {all}");
        assert_eq!(stdout, expected, "php leg");
    }
}

const MIN: &str = "-9223372036854775807 - 1";
const MAX: &str = "9223372036854775807";

/// RANDOM-FULL-RANGE-PANIC: a span of more than 2^63 values (the whole int range, or `[-1, MAX]`)
/// panicked the native legs (the span cast to a zero or negative i64) and broke the PHP leg (the span
/// overflowed to a float). Each draw lands in range, the legs agree, and a full-range draw takes
/// both signs; the d6 after the wide draws proves every leg consumed the same steps.
#[test]
fn int_between_over_more_than_half_the_int_range_is_uniform_on_every_leg() {
    let _g = RNG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut body = String::new();
    for _ in 0..12 {
        body.push_str(&format!(
            "    Output.printLine(\"{{Random.intBetween({MIN}, {MAX})}}\");\n"
        ));
    }
    // Each of these rejects about half its raw steps, so the redraw loop runs (a leg that accepted
    // the first step, or drew a different number of them, shows up here or in the d6).
    for _ in 0..8 {
        body.push_str(&format!(
            "    Output.printLine(\"{{Random.intBetween(-1, {MAX})}}\");\n"
        ));
    }
    for _ in 0..8 {
        body.push_str(&format!(
            "    Output.printLine(\"{{Random.intBetween({MIN}, 0)}}\");\n"
        ));
    }
    body.push_str("    Output.printLine(\"{Random.intBetween(1, 6)}\");\n");
    let src = seeded(&body);
    let out = cmd_treewalk(&src).expect("tree-walker runs");
    let vals: Vec<i64> = out.lines().map(|l| l.parse().expect("an int")).collect();
    assert_eq!(vals.len(), 29);
    let full = &vals[..12];
    assert!(
        full.iter().any(|v| *v < 0),
        "a full-range draw is negative: {full:?}"
    );
    assert!(
        full.iter().any(|v| *v > 0),
        "a full-range draw is positive: {full:?}"
    );
    for v in &vals[12..20] {
        assert!(*v >= -1, "[-1, MAX] draw {v} out of range");
    }
    for v in &vals[20..28] {
        assert!(*v <= 0, "[MIN, 0] draw {v} out of range");
    }
    assert!((1..=6).contains(&vals[28]), "d6 {} out of range", vals[28]);
    three_legs(&src, &out, "wide");
}

/// A span of at most 2^63 values keeps the seeded sequence it always had (pinned on the native legs
/// before the fix), and the PHP leg prints it without the float-cast warning `[0, MAX]` and
/// `[MIN, -1]` used to print.
#[test]
fn int_between_up_to_two_to_the_63_keeps_its_seeded_sequence() {
    let _g = RNG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = seeded(&format!(
        "    Output.printLine(\"{{Random.intBetween(0, {MAX})}} {{Random.intBetween({MIN}, -1)}} {{Random.intBetween(1, 6)}}\");\n    Output.printLine(\"{{Random.intBetween(1, 6)}} {{Random.intBetween(0, 9223372036854775806)}}\");\n"
    ));
    three_legs(
        &src,
        "6637030024780318471 -4253011835048140087 5\n3 7096064440829827694\n",
        "narrow",
    );
}

/// `hi < lo` faults with the native's message on every leg (the PHP twin had no check and died on
/// a modulo by zero instead).
#[test]
fn int_between_with_hi_below_lo_faults_with_the_same_message_on_every_leg() {
    let _g = RNG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = seeded(
        "    Output.printLine(\"before\");\n    Output.printLine(\"{Random.intBetween(5, 4)}\");\n",
    );
    let msg = "Random.intBetween: hi must be >= lo";
    let tw = cmd_treewalk(&src).expect_err("tree-walker faults");
    assert!(tw.contains(msg), "tree-walker: {tw}");
    let vm = cmd_run(&src).expect_err("vm faults");
    assert!(vm.contains(msg), "vm: {vm}");
    if let Some(php) = php_bin() {
        let (ok, stdout, all) = run_php(&php, &src, "order");
        assert!(!ok, "php leg must fault: {all}");
        assert!(
            stdout.starts_with("before\n"),
            "php ran up to the fault: {stdout}"
        );
        assert!(all.contains(msg), "php fault message: {all}");
    }
}

/// `nextInt` and `nextFloat` print the same on every leg (no test had run their PHP twins).
#[test]
fn next_int_and_next_float_agree_on_every_leg() {
    let _g = RNG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = seeded(
        "    Output.printLine(\"{Random.nextInt()} {Random.nextInt()}\");\n    Output.printLine(\"{Random.nextFloat()} {Random.nextFloat()} {Random.nextFloat()}\");\n",
    );
    let out = cmd_treewalk(&src).expect("tree-walker runs");
    assert_eq!(out.lines().count(), 2);
    three_legs(&src, &out, "next");
}
