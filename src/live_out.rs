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
//! `capturing` counter) and in a cooperative green task, whose fragments the scheduler merges.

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

/// After a native ran: write out every finished line.
pub(crate) fn after_native(held: bool, out: &mut String) {
    if held || out.is_empty() || !LIVE.load(Ordering::Relaxed) {
        return;
    }
    if let Some(end) = out.rfind('\n') {
        drain(out, end + 1);
    }
}

fn drain(out: &mut String, n: usize) {
    crate::cli::write_stdout(&out[..n]);
    out.drain(..n);
}
