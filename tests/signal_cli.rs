//! SIGNAL-HANDLER-NEVER-INSTALLED-OUTSIDE-SERVE: a signal reaches a `phg run` program through the
//! cooperative checkpoints DEC-497 rules — it wakes `Time.sleep` early and flips
//! `Runtime.isShuttingDown()` (DEC-498), so the program returns and its `Runtime.onShutdown` handlers
//! run. Before, only `phg serve` installed the handler, so Ctrl-C killed every `phg run` program cold.
//!
//! The handler is installed by the first checkpoint (`Time.sleep` that sleeps, `isShuttingDown`,
//! serve); a program that never reaches one keeps the default disposition. Once installed, a first
//! signal sets the flag and a second one exits 130 (DEC-663, PENDING: the built option).
//!
//! Each case runs the shipped binary on both engines and sends SIGINT with the shell's `kill`
//! builtin, after the program has written a marker file: every program installs the handler BEFORE
//! it writes the marker, so the signal can never land before the install.
#![cfg(unix)]

use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const HEAD: &str = "package Main;\nimport Core.Output;\nimport Core.File;\nimport Core.Runtime;\nimport Core.Runtime.{Entry, EntryKind};\n";

/// The imports of a program that sleeps.
const TIME: &str = "import Core.Time;\nimport Core.Time.Duration;\n";

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("phorj_signal_cli_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

/// Start `phg run [leg] main.phg` on `imports` + `body` (the text of `main`, `{marker}` replaced by the marker
/// path) and wait until the program has written the marker.
fn start(tag: &str, leg: &[&str], imports: &str, body: &str) -> (Child, PathBuf) {
    let d = dir(tag);
    let marker = d.join("ready");
    let src = format!(
        "{HEAD}{imports}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{}\n}}\n",
        body.replace("{marker}", &marker.display().to_string())
    );
    let file = d.join("main.phg");
    std::fs::write(&file, src).expect("write source");
    let mut child = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("run")
        .args(leg)
        .arg(&file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn phg");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !marker.exists() {
        if let Some(st) = child.try_wait().expect("try_wait") {
            panic!("{tag} {leg:?} ended before its marker: {st:?}");
        }
        assert!(
            Instant::now() < deadline,
            "{tag} {leg:?} never wrote its marker"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    (child, d)
}

fn sigint(child: &Child) {
    let st = Command::new("sh")
        .arg("-c")
        .arg(format!("kill -INT {}", child.id()))
        .status()
        .expect("run sh kill");
    assert!(st.success(), "kill -INT failed");
}

/// Wait for the child, at most `secs`; kill it and fail past that.
fn finish(mut child: Child, secs: u64, what: &str) -> (String, String, ExitStatus) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if child.try_wait().expect("try_wait").is_some() {
            break;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("{what}: still running after {secs}s");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().expect("output");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status,
    )
}

fn legs() -> [&'static [&'static str]; 2] {
    [&[], &["--tree-walker"]]
}

fn cleanup(d: &Path) {
    let _ = std::fs::remove_dir_all(d);
}

/// A signal wakes a long `Time.sleep`; `main` returns and the handlers run (DEC-487, DEC-497).
#[test]
fn a_signal_wakes_a_sleep_and_the_handlers_run() {
    for leg in legs() {
        let (child, d) = start(
            "woken",
            leg,
            TIME,
            "    Runtime.onShutdown(function(): void { Output.printLine(\"cleanup\"); });\n    Time.sleep(Duration.milliseconds(1));\n    File.write(\"{marker}\", \"x\");\n    Time.sleep(Duration.seconds(120));\n    Output.printLine(\"woke\");",
        );
        let t = Instant::now();
        sigint(&child);
        let (out, err, st) = finish(child, 60, "woken");
        assert!(t.elapsed() < Duration::from_secs(60), "{leg:?} slept on");
        assert_eq!(out, "woke\ncleanup\n", "{leg:?} stdout\nstderr:\n{err}");
        assert_eq!(st.code(), Some(0), "{leg:?} status\nstderr:\n{err}");
        cleanup(&d);
    }
}

/// The DEC-498 watch loop: `isShuttingDown()` turns true, the loop ends, the handlers run.
#[test]
fn a_signal_ends_a_watch_loop_and_the_handlers_run() {
    for leg in legs() {
        let (child, d) = start(
            "watch",
            leg,
            TIME,
            "    Runtime.onShutdown(function(): void { Output.printLine(\"cleanup\"); });\n    mutable int n = 0;\n    while (!Runtime.isShuttingDown()) {\n        if (n == 0) { File.write(\"{marker}\", \"x\"); }\n        n = n + 1;\n        Time.sleep(Duration.milliseconds(20));\n    }\n    Output.printLine(\"stopped\");",
        );
        sigint(&child);
        let (out, err, st) = finish(child, 60, "watch");
        assert_eq!(out, "stopped\ncleanup\n", "{leg:?} stdout\nstderr:\n{err}");
        assert_eq!(st.code(), Some(0), "{leg:?} status\nstderr:\n{err}");
        cleanup(&d);
    }
}

/// `isShuttingDown()` is a checkpoint by itself (DEC-498): a busy loop that polls it and never sleeps
/// still installs the handler, so the signal ends the loop and the handlers run.
#[test]
fn a_signal_ends_a_busy_watch_loop_that_never_sleeps() {
    for leg in legs() {
        let (child, d) = start(
            "busy",
            leg,
            "",
            "    Runtime.onShutdown(function(): void { Output.printLine(\"cleanup\"); });\n    mutable int n = 0;\n    while (!Runtime.isShuttingDown()) {\n        if (n == 0) { File.write(\"{marker}\", \"x\"); }\n        n = 1;\n    }\n    Output.printLine(\"stopped\");",
        );
        sigint(&child);
        let (out, err, st) = finish(child, 60, "busy");
        assert_eq!(out, "stopped\ncleanup\n", "{leg:?} stdout\nstderr:\n{err}");
        assert_eq!(st.code(), Some(0), "{leg:?} status\nstderr:\n{err}");
        cleanup(&d);
    }
}

/// A program that never reaches a checkpoint keeps the default disposition: one SIGINT kills it by
/// the signal, and no handler runs (DEC-497's disclosed consequence).
#[test]
fn a_program_with_no_checkpoint_dies_by_the_signal() {
    for leg in legs() {
        let (child, d) = start(
            "nocheck",
            leg,
            "",
            "    Runtime.onShutdown(function(): void { Output.printLine(\"cleanup\"); });\n    File.write(\"{marker}\", \"x\");\n    mutable int n = 0;\n    while (n >= 0) { n = n + 0; }",
        );
        sigint(&child);
        let (out, err, st) = finish(child, 60, "nocheck");
        assert_eq!(
            st.signal(),
            Some(2),
            "{leg:?} status {st:?}\nstderr:\n{err}"
        );
        assert_eq!(out, "", "{leg:?} stdout");
        cleanup(&d);
    }
}

/// Once installed, a first signal only sets the flag — a loop that no longer checks keeps running —
/// and a second signal ends the process with 130, so the program is never unkillable.
#[test]
fn a_second_signal_exits_130_when_the_program_stopped_checking() {
    for leg in legs() {
        let (child, d) = start(
            "second",
            leg,
            TIME,
            "    Runtime.onShutdown(function(): void { Output.printLine(\"cleanup\"); });\n    Time.sleep(Duration.milliseconds(1));\n    File.write(\"{marker}\", \"x\");\n    mutable int n = 0;\n    while (n >= 0) { n = n + 0; }",
        );
        let mut child = child;
        sigint(&child);
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            child.try_wait().expect("try_wait").is_none(),
            "{leg:?}: the first signal ended a program that installed the handler"
        );
        sigint(&child);
        let (out, err, st) = finish(child, 60, "second");
        assert_eq!(
            st.code(),
            Some(130),
            "{leg:?} status {st:?}\nstderr:\n{err}"
        );
        assert_eq!(out, "", "{leg:?} stdout");
        cleanup(&d);
    }
}
