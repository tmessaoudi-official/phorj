//! Tests for `Process.run` / `runWith` (DEC-472) and the output cap (DEC-654).

use super::*;
use std::time::Duration;

fn run(program: &str, args: &[&str]) -> Result<(String, String, i64), String> {
    let o = Opts::default();
    let a: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let (end, [out, err]) = spawn_and_wait(program, &a, &o)?;
    let s = |b: Vec<u8>| String::from_utf8(b).unwrap();
    match end {
        End::Done(code) => Ok((s(out), s(err), code)),
        other => Err(failure("Process.run", program, &o, &other).unwrap().1),
    }
}

/// How `program` ended under `o`, with its captured stdout.
fn ended(program: &str, args: &[&str], o: &Opts) -> (End, String) {
    let a: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let (end, [out, _]) = spawn_and_wait(program, &a, o).expect("the call answers");
    (end, String::from_utf8(out).unwrap())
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

/// The timeout kills the child and says so. Both halves matter: a timeout that read as an ordinary end
/// would make "we gave up" indistinguishable from an exit status, and one that did not kill would leak
/// the process. What the child wrote before is kept.
#[test]
fn a_timeout_kills_the_child_and_is_its_own_end() {
    let o = Opts {
        timeout_secs: 1,
        ..Opts::default()
    };
    let t0 = std::time::Instant::now();
    let (end, out) = ended("sh", &["-c", "echo early; exec sleep 30"], &o);
    assert!(matches!(end, End::Timeout), "{end:?}");
    assert_eq!(out, "early\n");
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
    assert_eq!(ended("pwd", &[], &o).1, "/tmp\n", "cwd must be honoured");

    let o2 = Opts {
        env: vec![("PHORJ_TEST_VAR".to_string(), "set-by-test".to_string())],
        ..Opts::default()
    };
    let script = "printf %s \"$PHORJ_TEST_VAR\"";
    assert_eq!(
        ended("sh", &["-c", script], &o2).1,
        "set-by-test",
        "env must reach the child"
    );
}

fn capped(max_output: i64, script: &str) -> (End, String) {
    let o = Opts {
        max_output,
        ..Opts::default()
    };
    ended("sh", &["-c", script], &o)
}

/// DEC-654: a stream that passes the cap kills the child, naming the stream and keeping exactly the
/// capped bytes. The child here never stops writing, so returning at all proves it was killed.
#[test]
fn output_past_the_cap_kills_the_child() {
    let t0 = std::time::Instant::now();
    let (end, out) = capped(1000, "while :; do echo xxxxxxxxxxxxxxxx; done");
    assert!(matches!(end, End::Over(0)), "{end:?}");
    assert_eq!(out.len(), 1000);
    // 60s, not 10s: returning at all proves the kill; a tight bound measures the box (the
    // sleep oracle case recorded a 9.7s outlier under the parallel gate).
    assert!(t0.elapsed() < Duration::from_secs(60), "{:?}", t0.elapsed());
    let (end, _) = capped(1000, "while :; do echo xxxxxxxxxxxxxxxx 1>&2; done");
    assert!(matches!(end, End::Over(1)), "{end:?}");
}

/// A process the child started keeps the pipe open: the kill still ends the call, with the text
/// captured until then.
#[test]
fn a_timeout_does_not_wait_for_a_grandchild_holding_the_pipe() {
    let o = Opts {
        timeout_secs: 1,
        ..Opts::default()
    };
    let t0 = std::time::Instant::now();
    let (end, out) = ended("sh", &["-c", "sleep 40 & echo early; wait"], &o);
    assert!(matches!(end, End::Timeout), "{end:?}");
    assert_eq!(out, "early\n");
    // DEC-680: the program itself ended, which the report says.
    let (end, out) = ended("sh", &["-c", "sleep 40 & echo early"], &o);
    assert!(matches!(end, End::Open), "{end:?}");
    assert_eq!(out, "early\n");
    assert!(t0.elapsed() < Duration::from_secs(20), "{:?}", t0.elapsed());
}

/// The reader of a stream something else still holds stops with the call: with no cap it went on
/// reading into memory for as long as that process wrote. The writer sees the pipe close and ends.
#[test]
fn a_reader_stops_when_its_call_is_over() {
    let dir = std::env::temp_dir().join(format!("phorj-proc-reader-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let mark = dir.join("ended");
    let o = Opts {
        timeout_secs: 1,
        max_output: 0,
        ..Opts::default()
    };
    // The writer gives up by itself after 20 s, so a failing test leaves nothing running.
    let script = format!(
        "(trap '' PIPE; i=0; while [ $i -lt 200 ]; do echo x || break; i=$((i+1)); sleep 0.1; done; \
         echo $i > '{}') 2>/dev/null & sleep 30",
        mark.display()
    );
    let (end, _) = ended("sh", &["-c", &script], &o);
    assert!(matches!(end, End::Timeout), "{end:?}");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let wrote = loop {
        match std::fs::read_to_string(&mark) {
            Ok(s) if s.ends_with('\n') => break Some(s),
            _ if std::time::Instant::now() > until => break None,
            _ => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    let wrote = wrote.expect("the pipe stayed open after the call returned");
    assert!(
        wrote.trim().parse::<u32>().expect("a count") < 100,
        "{wrote}"
    );
}

/// The cap is inclusive: exactly `max_output` bytes is a result; `0` is no bound.
#[test]
fn output_up_to_the_cap_or_unbounded_is_a_result() {
    let (end, out) = capped(1000, "head -c 1000 /dev/zero");
    assert!(matches!(end, End::Done(0)) && out.len() == 1000, "{end:?}");
    let (end, out) = capped(0, "head -c 200000 /dev/zero");
    assert!(
        matches!(end, End::Done(0)) && out.len() == 200_000,
        "{end:?}"
    );
    let (end, _) = capped(1000, "head -c 1001 /dev/zero");
    assert!(matches!(end, End::Over(0)), "{end:?}");
}

/// The plain `run` and a `ProcessOptions` with no `maxOutput` both take the 64 MiB default.
#[test]
fn the_default_cap_is_64_mib() {
    assert_eq!(DEFAULT_MAX_OUTPUT, 67_108_864);
    assert_eq!(Opts::default().max_output, DEFAULT_MAX_OUTPUT);
}

/// DEC-654 also asks the timeout's kill to be proved, not inferred from the elapsed time: the child
/// records its pid, and after the call that pid no longer exists.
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
    let (end, _) = ended("sh", &["-c", &script], &o);
    assert!(matches!(end, End::Timeout), "{end:?}");
    let pid = std::fs::read_to_string(&pidf).expect("the child wrote its pid");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        !std::path::Path::new(&format!("/proc/{}", pid.trim())).exists(),
        "the timed-out child {} is still running",
        pid.trim()
    );
}

/// The overflow's kill, proved the same way: the endless writer records its pid (the shell runs the
/// loop itself, so `$$` is the writer), and after the call that pid no longer exists.
#[cfg(target_os = "linux")]
#[test]
fn an_overflow_leaves_no_child_running() {
    let dir = std::env::temp_dir().join(format!("phorj-proc-over-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let pidf = dir.join("pid");
    let script = format!("echo $$ > {}; while :; do echo x; done", pidf.display());
    let (end, _) = capped(1000, &script);
    assert!(matches!(end, End::Over(0)), "{end:?}");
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
        let (end, _) = ended("true", &[], &o);
        assert!(matches!(end, End::Done(0)), "timeout {secs}: {end:?}");
    }
}
