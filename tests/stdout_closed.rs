//! R9-B-5 BROKEN-PIPE: `phg run x | head` must not panic when the reader closes stdout early.
//! Before the fix every engine died in `std::io::stdio::_print` with exit 101 and a backtrace.
use std::io::Read;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// Far more than a pipe buffer (64 KiB on Linux), so the write blocks until the reader is gone and
/// then fails with EPIPE whatever the timing.
const BIG: &str = "package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    for (int i in 0..100000) {
        Output.printLine(\"line {i}\");
    }
}
";

/// Spawn `phg <args> -e BIG`, read one byte of stdout, close it, and return (status, stderr).
fn run_closing_stdout_early(args: &[&str]) -> (Option<i32>, String) {
    let mut child = Command::new(BIN)
        .args(args)
        .args(["-e", BIG])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn phg");
    let mut out = child.stdout.take().expect("stdout");
    let mut first = [0u8; 1];
    out.read_exact(&mut first).expect("the program prints");
    drop(out);
    let done = child.wait_with_output().expect("wait");
    (
        done.status.code(),
        String::from_utf8_lossy(&done.stderr).into_owned(),
    )
}

#[test]
fn a_reader_closing_stdout_ends_every_engine_quietly_with_the_sigpipe_status() {
    for args in [
        &["run"][..],
        &["run", "--tree-walker"],
        &["run", "--no-jit"],
    ] {
        let (code, stderr) = run_closing_stdout_early(args);
        assert!(!stderr.contains("panicked"), "{args:?} panicked: {stderr}");
        assert_eq!(
            code,
            Some(141),
            "{args:?}: 128 + SIGPIPE, a silent nonzero end like the PHP leg's 255; stderr: {stderr}"
        );
        assert_eq!(stderr, "", "{args:?}: nothing on stderr");
    }
}

/// The other failure: stdout is open but the write fails (a full disk). One line, status 1.
#[test]
fn a_failing_stdout_write_exits_one_with_one_line() {
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("/dev/full (Linux)");
    let out = Command::new(BIN)
        .args(["run", "-e", BIG])
        .stdout(full)
        .output()
        .expect("spawn phg");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked"), "panicked: {stderr}");
    assert_eq!(out.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.starts_with("phg: cannot write to stdout:") && stderr.lines().count() == 1,
        "one line: {stderr}"
    );
}
