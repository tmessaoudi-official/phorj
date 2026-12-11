//! Writing a command's output to stdout without panicking when the write fails (R9-B-5).
//!
//! `print!` panics when stdout is closed: Rust ignores SIGPIPE, so a reader that stops early
//! (`phg run x | head`) turns the write into an `EPIPE` error and `print!` into exit 101 with a
//! backtrace, on every engine.

use std::io::{self, Write};

/// The status when the reader has closed stdout: 128 + SIGPIPE, what a shell reports for a process
/// SIGPIPE ended (`seq 1e6 | head`). The PHP leg also fails silently there, with its own status 255
/// (PHP bails out on an aborted output), as a native fault exits 1 where PHP exits 255.
pub const EXIT_STDOUT_CLOSED: i32 = 141;

/// Write `text` to stdout and flush it. When the write fails the process exits: quietly with
/// [`EXIT_STDOUT_CLOSED`] when the reader has gone, with status 1 and a one-line message on any
/// other error (a full disk behind `> file`).
pub fn write_stdout(text: &str) {
    let mut out = io::stdout().lock();
    if let Err(e) = out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        std::process::exit(stdout_failure_status(&e));
    }
}

/// The exit status for a failed stdout write, reporting it on stderr unless the reader has gone.
fn stdout_failure_status(e: &io::Error) -> i32 {
    if e.kind() == io::ErrorKind::BrokenPipe {
        return EXIT_STDOUT_CLOSED;
    }
    // A failing stderr has nowhere left to report to; the exit status still says it failed.
    let _ = writeln!(io::stderr(), "phg: cannot write to stdout: {e}");
    1
}
