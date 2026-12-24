//! SIGNAL-HANDLER-NEVER-INSTALLED-OUTSIDE-SERVE: a signal reaches a `phg run` program through the
//! cooperative checkpoints DEC-497 rules — it wakes `Time.sleep` early and flips
//! `Runtime.isShuttingDown()` (DEC-498), so the program returns and its `Runtime.onShutdown` handlers
//! run. Before, only `phg serve` installed the handler, so Ctrl-C killed every `phg run` program cold.
//!
//! The handler is installed by the first checkpoint (`isShuttingDown` or serve; since DEC-663 Q1 (c)
//! a `Time.sleep` is not one, it only wakes early once installed); a program that never reaches one
//! keeps the default disposition, and a checkpoint leaves a
//! signal the parent ignored ignored. Once installed, a first signal sets the flag; a second within a
//! second is the same request, a later one exits 130 (DEC-663 Q1).
//!
//! Each case runs the shipped binary on both engines and sends SIGINT with the shell's `kill`
//! builtin, after the program has written a marker file: every program installs the handler BEFORE
//! it writes the marker, so the signal can never land before the install.
#![cfg(all(unix, feature = "signals"))]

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
    launch(tag, leg, imports, body, "")
}

/// `start`, with the signals named in `ignore` (`"INT"`, `"HUP"`, `""` for none) inherited as ignored
/// (`trap '' <sig>; exec phg …`: a script's `&` hands down SIGINT, `nohup` SIGHUP). `{go}` in `body` is the
/// path of a file the test creates.
fn launch(tag: &str, leg: &[&str], imports: &str, body: &str, ignore: &str) -> (Child, PathBuf) {
    let d = dir(tag);
    let marker = d.join("ready");
    let src = format!(
        "{HEAD}{imports}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{}\n}}\n",
        body.replace("{marker}", &marker.display().to_string())
            .replace("{go}", &d.join("go").display().to_string())
    );
    let file = d.join("main.phg");
    std::fs::write(&file, src).expect("write source");
    let mut cmd = if ignore.is_empty() {
        own_dispositions_are_default();
        Command::new(env!("CARGO_BIN_EXE_phg"))
    } else {
        let mut c = Command::new("sh");
        c.arg("-c")
            .arg(format!("trap '' {ignore}; exec \"$0\" \"$@\""))
            .arg(env!("CARGO_BIN_EXE_phg"));
        c
    };
    let mut child = cmd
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

/// The tests that expect a graceful stop need the default dispositions: a checkpoint keeps an inherited
/// ignore (DEC-663), so a suite started from a shell that ignores SIGINT (a script's `cargo test &`)
/// would time out with no hint why. Linux only (`/proc`); elsewhere nothing is checked.
fn own_dispositions_are_default() {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return;
    };
    let Some(mask) = status
        .lines()
        .find_map(|l| l.strip_prefix("SigIgn:"))
        .and_then(|m| u64::from_str_radix(m.trim(), 16).ok())
    else {
        return;
    };
    // SIGHUP = 1, SIGINT = 2, SIGTERM = 15: bit n - 1.
    let caught = (1 << 0) | (1 << 1) | (1 << 14);
    assert_eq!(
        mask & caught,
        0,
        "this test process inherited SIGHUP, SIGINT or SIGTERM as ignored (SigIgn {mask:#x}); phg keeps \
         that, so no graceful stop can be tested: run the suite from a shell that does not ignore them"
    );
}

fn sigint(child: &Child) {
    shell(&format!("kill -INT {}", child.id()));
}

fn shell(script: &str) {
    let st = Command::new("sh")
        .arg("-c")
        .arg(script)
        .status()
        .expect("run sh kill");
    assert!(st.success(), "{script} failed");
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

/// Once the program has polled, a signal wakes a long `Time.sleep`; `main` returns and the handlers run
/// (DEC-487, DEC-497, DEC-663 Q1 (c)).
#[test]
fn a_signal_wakes_a_sleep_and_the_handlers_run() {
    for leg in legs() {
        let (child, d) = start(
            "woken",
            leg,
            TIME,
            "    Runtime.onShutdown(function(): void { Output.printLine(\"cleanup\"); });\n    if (Runtime.isShuttingDown()) { Output.printLine(\"early\"); }\n    File.write(\"{marker}\", \"x\");\n    Time.sleep(Duration.seconds(120));\n    Output.printLine(\"woke\");",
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

/// Two signals sent back to back are one request: the loop ends and the handlers run.
#[test]
fn two_signals_at_once_are_one_request() {
    for leg in legs() {
        let (child, d) = start(
            "pair",
            leg,
            TIME,
            "    Runtime.onShutdown(function(): void { while (!File.exists(\"{go}\")) { } Output.printLine(\"cleanup\"); });\n    mutable int n = 0;\n    while (!Runtime.isShuttingDown()) {\n        if (n == 0) { File.write(\"{marker}\", \"x\"); }\n        n = 1;\n        Time.sleep(Duration.milliseconds(20));\n    }\n    Output.printLine(\"stopped\");",
        );
        let pid = child.id();
        shell(&format!("kill -INT {pid}; kill -INT {pid}"));
        // The handler waits for this file, so the process is still running when the ctrl-c thread
        // takes the second signal: without the window that signal would exit 130 here.
        std::thread::sleep(Duration::from_millis(500));
        std::fs::write(d.join("go"), "x").expect("go file");
        let (out, err, st) = finish(child, 60, "pair");
        assert_eq!(out, "stopped\ncleanup\n", "{leg:?} stdout\nstderr:\n{err}");
        assert_eq!(st.code(), Some(0), "{leg:?} status\nstderr:\n{err}");
        cleanup(&d);
    }
}

/// A signal that lands while the program is working is held: the next `Time.sleep` returns at once
/// (DEC-498: `isShuttingDown` and `Time.sleep` read one flag), so a long sleep does not delay the exit.
#[test]
fn a_signal_during_work_makes_the_next_sleep_return_at_once() {
    for leg in legs() {
        let (child, d) = start(
            "held",
            leg,
            TIME,
            "    if (Runtime.isShuttingDown()) { Output.printLine(\"early\"); }\n    File.write(\"{marker}\", \"x\");\n    while (!File.exists(\"{go}\")) { }\n    Time.sleep(Duration.seconds(120));\n    if (Runtime.isShuttingDown()) { Output.printLine(\"stopping\"); }",
        );
        sigint(&child);
        std::fs::write(d.join("go"), "x").expect("go file");
        let (out, err, st) = finish(child, 60, "held");
        assert_eq!(out, "stopping\n", "{leg:?} stdout\nstderr:\n{err}");
        assert_eq!(st.code(), Some(0), "{leg:?} status\nstderr:\n{err}");
        cleanup(&d);
    }
}

/// A checkpoint leaves a signal the parent ignored ignored: `phg run` never caught one before, and
/// `nohup` or a script's `&` must keep shielding the program.
#[test]
fn a_checkpoint_keeps_an_inherited_ignore() {
    for leg in legs() {
        let (child, d) = launch(
            "ignored",
            leg,
            "",
            "    if (Runtime.isShuttingDown()) { Output.printLine(\"early\"); }\n    File.write(\"{marker}\", \"x\");\n    while (!File.exists(\"{go}\")) { }\n    if (Runtime.isShuttingDown()) { Output.printLine(\"caught\"); } else { Output.printLine(\"ignored\"); }",
            "INT",
        );
        sigint(&child);
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(d.join("go"), "x").expect("go file");
        let (out, err, st) = finish(child, 60, "ignored");
        assert_eq!(out, "ignored\n", "{leg:?} stdout\nstderr:\n{err}");
        assert_eq!(st.code(), Some(0), "{leg:?} status\nstderr:\n{err}");
        assert!(!err.contains("could not install"), "{leg:?} stderr:\n{err}");
        cleanup(&d);
    }
}

/// A signal the parent ignored stays ignored, and the others stop the program gracefully (DEC-663 Q2,
/// DEC-877): `nohup` hands down SIGHUP ignored, a script's `&` SIGINT.
#[cfg(target_os = "linux")]
#[test]
fn an_inherited_ignore_keeps_the_other_signals_graceful() {
    let body = "    Runtime.onShutdown(function(): void { Output.printLine(\"cleanup\"); });\n    if (Runtime.isShuttingDown()) { Output.printLine(\"early\"); }\n    File.write(\"{marker}\", \"x\");\n    Time.sleep(Duration.seconds(120));\n    Output.printLine(\"woke\");";
    for leg in legs() {
        for (tag, ignored, stops) in [
            ("nohup", "HUP", ["TERM", "INT"]),
            ("script", "INT", ["TERM", "HUP"]),
            ("term", "TERM", ["INT", "HUP"]),
        ] {
            for stop in stops {
                let tag = format!("{tag}-{stop}");
                let (mut child, d) = launch(&tag, leg, TIME, body, ignored);
                shell(&format!("kill -{ignored} {}", child.id()));
                std::thread::sleep(Duration::from_millis(300));
                assert!(
                    child.try_wait().expect("try_wait").is_none(),
                    "{leg:?}: SIG{ignored} ended a program whose parent ignored it"
                );
                shell(&format!("kill -{stop} {}", child.id()));
                let (out, err, st) = finish(child, 60, &tag);
                assert_eq!(st.code(), Some(0), "{leg:?} {tag} {st:?}\nstderr:\n{err}");
                assert_eq!(out, "woke\ncleanup\n", "{leg:?} {tag}");
                cleanup(&d);
            }
        }
    }
}

/// With all three ignored nothing is caught: none of them ends the program or its sleep.
#[cfg(target_os = "linux")]
#[test]
fn three_inherited_ignores_stay_ignored() {
    for leg in legs() {
        let (child, d) = launch(
            "three",
            leg,
            TIME,
            "    if (Runtime.isShuttingDown()) { Output.printLine(\"early\"); }\n    File.write(\"{marker}\", \"x\");\n    Time.sleep(Duration.seconds(2));\n    Output.printLine(\"{Runtime.isShuttingDown()}\");",
            "HUP INT TERM",
        );
        let at = Instant::now();
        for signal in ["HUP", "INT", "TERM"] {
            shell(&format!("kill -{signal} {}", child.id()));
        }
        let (out, err, st) = finish(child, 60, "three");
        assert_eq!(st.code(), Some(0), "{leg:?} {st:?}\nstderr:\n{err}");
        assert_eq!(out, "false\n", "{leg:?}");
        assert!(
            at.elapsed() > Duration::from_secs(1),
            "{leg:?}: woken early"
        );
        cleanup(&d);
    }
}
