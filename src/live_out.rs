//! Live program stdout for `phg run` and built binaries (DEC-673, STDOUT-HELD-UNTIL-EXIT).
//!
//! Both backends append program output to an in-memory `String`. Under `phg run` that buffer is
//! drained to the real stdout after every native call, up to its last newline (line buffering),
//! and drained whole before a `Core.Input` read, so a prompt shows before the read waits and a
//! killed program has already printed its finished lines. What is left when the program ends or
//! faults is handed back as before (DEC-530), so the order of output and error does not change.
//!
//! The drain is off unless [`enable`] was called (only the run and embedded-binary entry points
//! call it: serve, test, benchmark, the LSP and the playground keep the whole buffer), and it is
//! held while the buffer is not the program's stdout: inside `Output.capture` (the backend's
//! `capturing` stack) and in a cooperative green task, whose fragments the scheduler merges.

use std::sync::atomic::{AtomicBool, Ordering};

static LIVE: AtomicBool = AtomicBool::new(false);

/// Turn the drain on for this process. Called once by `phg run` and by a built binary.
pub fn enable() {
    LIVE.store(true, Ordering::Relaxed);
}

/// Before native `idx` runs: a stdin read (`Core.Input`, or the raw `Core.Native.Input` it wraps)
/// first writes out everything printed so far, a prompt without its newline included.
pub(crate) fn before_native(idx: usize, held: bool, out: &mut String) {
    if held || out.is_empty() || !LIVE.load(Ordering::Relaxed) {
        return;
    }
    if matches!(
        crate::native::registry()[idx].module,
        "Core.Input" | "Core.Native.Input"
    ) {
        drain(out, out.len());
    }
}

/// After a native ran: write out every finished line. `from` is the buffer's length before the
/// native appended to it: only the new bytes are searched, so a long unfinished line is not read
/// again on every call.
pub(crate) fn after_native(held: bool, out: &mut String, from: usize) {
    if held || out.len() == from || !LIVE.load(Ordering::Relaxed) {
        return;
    }
    if let Some(end) = last_finished_line(out, from) {
        drain(out, end);
    }
}

/// Where the last line finished by the bytes after `from` ends, if one was.
fn last_finished_line(out: &str, from: usize) -> Option<usize> {
    out[from..].rfind('\n').map(|i| from + i + 1)
}

fn drain(out: &mut String, n: usize) {
    crate::cli::write_stdout(&out[..n]);
    out.drain(..n);
}

#[cfg(test)]
mod tests {
    use super::last_finished_line;

    /// PRINT-NO-NEWLINE-QUADRATIC: a call that finishes no line reads its own bytes only. Searching the
    /// whole buffer again would find the newline before `from` here, and in a long unfinished line it
    /// would read everything printed so far on every call.
    #[test]
    fn only_the_new_bytes_are_searched() {
        assert_eq!(last_finished_line("a\nbc", 3), None);
        assert_eq!(last_finished_line("abc", 0), None);
        assert_eq!(last_finished_line("ab\nc\nd", 2), Some(5));
        assert_eq!(last_finished_line("ab\n", 0), Some(3));
    }
}
