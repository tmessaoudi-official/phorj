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

use crate::value::alloc;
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

/// `more` at the end of `out`. The longer of the two stays where it is, so a long text is not there twice.
/// The fault leaves `out` as it was.
pub(crate) fn join(out: &mut String, mut more: String) -> Result<(), String> {
    if more.capacity() < out.capacity() {
        return alloc::push_str(out, &more);
    }
    alloc::reserve_str(&mut more, out.len())?;
    more.insert_str(0, out);
    *out = more;
    Ok(())
}

/// The text of an `Output.capture` that a fault or a throw ended: nothing receives it, so it follows what
/// `out` held before. The fault may be that the memory is used up: a text with no room is lost then.
pub(crate) fn give_back(out: &mut String, captured: String) {
    let _ = join(out, captured);
}

/// How the program ended, with the output of its shutdown handlers after its own. An output with no room for
/// `tail` is the fault of a program that had none.
#[cfg(all(feature = "green", not(target_arch = "wasm32")))]
pub(crate) fn with_tail(
    ended: Result<String, (String, String)>,
    tail: String,
) -> Result<String, (String, String)> {
    let (fault, mut out) = match ended {
        Ok(out) => (None, out),
        Err((fault, out)) => (Some(fault), out),
    };
    let full = join(&mut out, tail).err();
    let clean = |fault: &String| crate::chunk::exit_sentinel_code(fault).is_some();
    match (fault.filter(|f| full.is_none() || !clean(f)), full) {
        (Some(fault), _) | (None, Some(fault)) => Err((fault, out)),
        (None, None) => Ok(out),
    }
}

fn drain(out: &mut String, n: usize) {
    crate::cli::write_stdout(&out[..n]);
    out.drain(..n);
}

#[cfg(test)]
mod tests {
    use super::{give_back, last_finished_line};

    #[test]
    fn a_captured_text_nobody_takes_follows_the_output() {
        for (out, captured) in [
            ("", "abc"),
            ("before, at length ", "b"),
            ("a", "after, at length"),
            ("a", ""),
        ] {
            let mut all = out.to_string();
            give_back(&mut all, captured.to_string());
            assert_eq!(all, format!("{out}{captured}"));
        }
    }

    #[cfg(all(feature = "green", not(target_arch = "wasm32")))]
    #[test]
    fn the_output_of_the_handlers_follows_and_no_room_for_it_is_the_fault() {
        use super::with_tail;
        use crate::value::{alloc, faults::FAULT_OUT_OF_MEMORY};
        let exit = format!("{}0", crate::chunk::EXIT_SENTINEL_PREFIX);
        let own = "a fault of its own";
        let ended = |fault: Option<&str>| match fault {
            None => Ok("out ".to_string()),
            Some(fault) => Err((fault.to_string(), "out ".to_string())),
        };
        for fault in [None, Some(own), Some(exit.as_str())] {
            let (all, end) = ("out tail".to_string(), fault.map(str::to_string));
            let want = end.map_or(Ok(all.clone()), |fault| Err((fault, all)));
            assert_eq!(with_tail(ended(fault), "tail".to_string()), want);
        }
        let long = "x".repeat(1 << 20);
        alloc::on_machine(|| 100_000);
        for (fault, want) in [
            (None, FAULT_OUT_OF_MEMORY),
            (Some(own), own),
            (Some(exit.as_str()), FAULT_OUT_OF_MEMORY),
        ] {
            let ended = fault.map_or(Ok(long.clone()), |f| Err((f.to_string(), long.clone())));
            let (fault, out) = with_tail(ended, long.clone()).unwrap_err();
            assert_eq!((fault.as_str(), out.len()), (want, long.len()));
        }
    }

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
