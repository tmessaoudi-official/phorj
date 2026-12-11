//! Tests for `Process.run` / `runWith` (DEC-472) and the output cap (DEC-654).

use super::*;
use std::time::Duration;

fn run(program: &str, args: &[&str]) -> Result<(String, String, i64), String> {
    let o = Opts::default();
    let a: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let v = spawn_and_wait("Process.run", program, &a, &o)?;
    let Value::Instance(i) = v else {
        panic!("expected a ProcessResult")
    };
    let s = |n: &str| match i.get_field(n) {
        Some(Value::Str(s)) => s.to_string(),
        other => panic!("{n}: {other:?}"),
    };
    let code = match i.get_field("exitCode") {
        Some(Value::Int(n)) => n,
        other => panic!("exitCode: {other:?}"),
    };
    Ok((s("stdout"), s("stderr"), code))
}

#[test]
fn captures_stdout_and_a_zero_exit() {
    let (out, err, code) = run("echo", &["hello", "world"]).expect("echo runs");
    assert_eq!(out, "hello world\n");
    assert_eq!(err, "");
    assert_eq!(code, 0);
}

/// A non-zero exit is a RESULT, not a fault — the caller decides whether it means failure.
/// Faulting here would make `grep` finding nothing indistinguishable from `grep` being missing.
#[test]
fn a_non_zero_exit_is_a_result_not_a_fault() {
    let (_, _, code) = run("false", &[]).expect("`false` runs, it just exits 1");
    assert_eq!(code, 1);
}

/// THE security property DEC-472 exists for: no shell parses the argv, so metacharacters are
/// literal data. If this ever regresses, `Process.run` becomes a command-injection surface.
#[test]
fn nothing_is_shell_interpreted() {
    let (out, _, _) = run("echo", &["a > b ; rm -rf / && whoami | cat"]).expect("echo runs");
    assert_eq!(
        out, "a > b ; rm -rf / && whoami | cat\n",
        "the argument must arrive LITERALLY — no redirect, no chaining, no substitution"
    );
    // A second guard on the same property: `$HOME` is not expanded, because nothing expands it.
    let (out2, _, _) = run("echo", &["$HOME"]).expect("echo runs");
    assert_eq!(out2, "$HOME\n");
}

#[test]
fn stderr_is_captured_separately_from_stdout() {
    let (out, err, _) = run("sh", &["-c", "echo o; echo e 1>&2"]).expect("sh runs");
    assert_eq!(out, "o\n");
    assert_eq!(err, "e\n");
}

#[test]
fn a_missing_program_is_an_error_not_a_panic() {
    let e = run("phorj-no-such-program-xyz", &[]).expect_err("must not start");
    assert!(e.contains("cannot start"), "{e}");
}

/// The timeout kills the child and FAULTS. Both halves matter: a timeout that returned a
/// `ProcessResult` would make "we gave up" indistinguishable from an exit status, and one that
/// did not kill would leak the process.
#[test]
fn a_timeout_kills_the_child_and_faults() {
    let o = Opts {
        timeout_secs: 1,
        ..Opts::default()
    };
    let t0 = std::time::Instant::now();
    let e = spawn_and_wait("Process.runWith", "sleep", &["30".to_string()], &o)
        .expect_err("must time out");
    assert!(e.contains("timeout"), "{e}");
    assert!(
        t0.elapsed() < Duration::from_secs(10),
        "must give up at the deadline, not run the full 30s: {:?}",
        t0.elapsed()
    );
}

#[test]
fn cwd_and_env_are_honoured() {
    let o = Opts {
        cwd: Some("/tmp".to_string()),
        ..Opts::default()
    };
    let v = spawn_and_wait("Process.runWith", "pwd", &[], &o).expect("pwd runs");
    let Value::Instance(i) = v else { panic!() };
    assert!(
        matches!(i.get_field("stdout"), Some(Value::Str(s)) if s.trim() == "/tmp"),
        "cwd must be honoured"
    );

    let o2 = Opts {
        env: vec![("PHORJ_TEST_VAR".to_string(), "set-by-test".to_string())],
        ..Opts::default()
    };
    let v2 = spawn_and_wait(
        "Process.runWith",
        "sh",
        &[
            "-c".to_string(),
            "printf %s \"$PHORJ_TEST_VAR\"".to_string(),
        ],
        &o2,
    )
    .expect("sh runs");
    let Value::Instance(i2) = v2 else { panic!() };
    assert!(
        matches!(i2.get_field("stdout"), Some(Value::Str(s)) if &*s == "set-by-test"),
        "env must reach the child"
    );
}

fn capped(max_output: i64, script: &str) -> Result<Value, String> {
    let o = Opts {
        max_output,
        ..Opts::default()
    };
    spawn_and_wait(
        "Process.runWith",
        "sh",
        &["-c".to_string(), script.to_string()],
        &o,
    )
}

/// DEC-654: a stream that passes the cap kills the child and faults, naming the stream. The
/// child here never stops writing, so returning at all proves it was killed.
#[test]
fn output_past_the_cap_kills_the_child_and_faults() {
    let t0 = std::time::Instant::now();
    let e = capped(1000, "while :; do echo xxxxxxxxxxxxxxxx; done").expect_err("must fault");
    assert!(
        e.contains("wrote more than 1000 bytes to stdout") && e.contains("killed"),
        "{e}"
    );
    // 60s, not 10s: returning at all proves the kill; a tight bound measures the box (the
    // sleep oracle case recorded a 9.7s outlier under the parallel gate).
    assert!(t0.elapsed() < Duration::from_secs(60), "{:?}", t0.elapsed());
    let e = capped(1000, "while :; do echo xxxxxxxxxxxxxxxx 1>&2; done").expect_err("must fault");
    assert!(e.contains("to stderr"), "{e}");
}

/// The cap is inclusive: exactly `max_output` bytes is a result; `0` is no bound.
#[test]
fn output_up_to_the_cap_or_unbounded_is_a_result() {
    let Value::Instance(i) = capped(1000, "head -c 1000 /dev/zero").expect("1000 bytes fit") else {
        panic!("expected a ProcessResult")
    };
    assert!(matches!(i.get_field("stdout"), Some(Value::Str(s)) if s.len() == 1000));
    let Value::Instance(i) = capped(0, "head -c 200000 /dev/zero").expect("no bound") else {
        panic!("expected a ProcessResult")
    };
    assert!(matches!(i.get_field("stdout"), Some(Value::Str(s)) if s.len() == 200_000));
    capped(1000, "head -c 1001 /dev/zero").expect_err("one byte over faults");
}

/// The plain `run` and a `ProcessOptions` with no `maxOutput` both take the 64 MiB default.
#[test]
fn the_default_cap_is_64_mib() {
    assert_eq!(DEFAULT_MAX_OUTPUT, 67_108_864);
    assert_eq!(Opts::default().max_output, DEFAULT_MAX_OUTPUT);
}

/// DEC-654 also asks the timeout's kill to be proved, not inferred from the elapsed time: the child
/// records its pid, and after the fault that pid no longer exists.
#[cfg(target_os = "linux")]
#[test]
fn a_timeout_leaves_no_child_running() {
    let dir = std::env::temp_dir().join(format!("phorj-proc-kill-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let pidf = dir.join("pid");
    let o = Opts {
        timeout_secs: 1,
        ..Opts::default()
    };
    let script = format!("echo $$ > {}; exec sleep 30", pidf.display());
    let e = spawn_and_wait("Process.runWith", "sh", &["-c".to_string(), script], &o)
        .expect_err("must time out");
    assert!(e.contains("timeout"), "{e}");
    let pid = std::fs::read_to_string(&pidf).expect("the child wrote its pid");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        !std::path::Path::new(&format!("/proc/{}", pid.trim())).exists(),
        "the timed-out child {} is still running",
        pid.trim()
    );
}

/// The overflow's kill, proved the same way: the endless writer records its pid (the shell runs the
/// loop itself, so `$$` is the writer), and after the fault that pid no longer exists.
#[cfg(target_os = "linux")]
#[test]
fn an_overflow_leaves_no_child_running() {
    let dir = std::env::temp_dir().join(format!("phorj-proc-over-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let pidf = dir.join("pid");
    let script = format!("echo $$ > {}; while :; do echo x; done", pidf.display());
    let e = capped(1000, &script).expect_err("must fault");
    assert!(e.contains("wrote more than 1000 bytes"), "{e}");
    let pid = std::fs::read_to_string(&pidf).expect("the child wrote its pid");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        !std::path::Path::new(&format!("/proc/{}", pid.trim())).exists(),
        "the overflowing child {} is still running",
        pid.trim()
    );
}

/// PROCESS-TIMEOUT-VALUE-OVERFLOW: a timeout too large for `Instant` panicked the native legs
/// (`overflow when adding duration to instant`) where PHP ran the program. A deadline that far away
/// is never reached, so it is no deadline.
#[test]
fn a_timeout_too_large_for_the_clock_is_no_deadline() {
    for secs in [i64::MAX, i64::MAX / 2, 1 << 62] {
        let o = Opts {
            timeout_secs: secs,
            ..Opts::default()
        };
        let v = spawn_and_wait("Process.runWith", "true", &[], &o)
            .unwrap_or_else(|e| panic!("timeout {secs}: {e}"));
        assert!(matches!(v, Value::Instance(_)), "timeout {secs}");
    }
}
