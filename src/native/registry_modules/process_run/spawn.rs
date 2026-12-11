//! Running the child: spawn, drain both pipes under a byte cap, wait under a deadline (DEC-472,
//! DEC-654). Split from `mod.rs` (Invariant 13): that file is the surface, this one the mechanics.
//!
//! **Both pipes are drained on their own threads.** Waiting for the child while it writes to a full
//! pipe would deadlock: it blocks on write, we block waiting for it to exit, and no deadline fires
//! because nothing moves.
//!
//! **The output is bounded (DEC-654).** A child's stdout and stderr are each held in memory up to
//! `max_output` bytes (64 MiB by default, `0` = no bound). A reader that would pass the cap stops
//! and reports it; the child is then killed and the call faults, the shape the timeout already has:
//! a truncated `ProcessResult` would be indistinguishable from a program that printed less.

use super::Opts;
use crate::value::Value;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What a reader thread reports; an overflow names its stream (0 = stdout, 1 = stderr).
enum Event {
    Eof,
    Over(usize),
}

const STREAMS: [&str; 2] = ["stdout", "stderr"];

/// Read `r` to its end, or stop as soon as it would hold more than `cap` bytes (`cap == 0`: no
/// bound). Reports which, then returns what it read.
fn drain(mut r: impl Read, cap: u64, idx: usize, tx: mpsc::Sender<Event>) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match r.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if cap > 0 && (buf.len() + n) as u64 > cap {
                    let _ = tx.send(Event::Over(idx));
                    return buf;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
        }
    }
    let _ = tx.send(Event::Eof);
    buf
}

fn kill(child: &mut Child) {
    // Kill FIRST and reap, so a fault never leaves the child running.
    let _ = child.kill();
    let _ = child.wait();
}

pub(super) fn spawn_and_wait(
    who: &str,
    program: &str,
    args: &[String],
    o: &Opts,
) -> Result<Value, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = &o.cwd {
        cmd.current_dir(dir);
    }
    for (k, v) in &o.env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Process.run: cannot start `{program}` ({e})"))?;
    let cap = u64::try_from(o.max_output).unwrap_or(0);
    let (tx, rx) = mpsc::channel();
    let (so, se) = (child.stdout.take(), child.stderr.take());
    let (tx2, tx1) = (tx.clone(), tx);
    let t_out = std::thread::spawn(move || so.map(|p| drain(p, cap, 0, tx1)).unwrap_or_default());
    let t_err = std::thread::spawn(move || se.map(|p| drain(p, cap, 1, tx2)).unwrap_or_default());
    // A deadline past what `Instant` can hold is never reached, so it is no deadline; adding it
    // unchecked panicked the native legs (PROCESS-TIMEOUT-VALUE-OVERFLOW) where PHP waited.
    let deadline = (o.timeout_secs > 0)
        .then(|| Instant::now().checked_add(Duration::from_secs(o.timeout_secs as u64)))
        .flatten();
    let timed_out = |child: &mut Child| {
        kill(child);
        format!(
            "Process.runWith: `{program}` exceeded its {}s timeout and was killed",
            o.timeout_secs
        )
    };
    // Until both streams end: an overflow or the deadline ends the call.
    let mut open = 2;
    while open > 0 {
        let ev = match deadline {
            None => rx.recv().ok(),
            Some(d) => match rx.recv_timeout(d.saturating_duration_since(Instant::now())) {
                Ok(ev) => Some(ev),
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(timed_out(&mut child)),
                Err(mpsc::RecvTimeoutError::Disconnected) => None,
            },
        };
        match ev {
            Some(Event::Eof) => open -= 1,
            Some(Event::Over(i)) => {
                kill(&mut child);
                return Err(format!(
                    "{who}: `{program}` wrote more than {cap} bytes to {} and was killed (raise \
                     `maxOutput`, or set it to 0 for no limit)",
                    STREAMS[i]
                ));
            }
            None => break,
        }
    }
    // Both streams are closed; the child may still be running (it closed them early).
    let status = match deadline {
        None => child.wait(),
        Some(d) => loop {
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st),
                Ok(None) if Instant::now() >= d => return Err(timed_out(&mut child)),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => break Err(e),
            }
        },
    }
    .map_err(|e| format!("Process.run: `{program}` failed while running ({e})"))?;
    let out = t_out.join().unwrap_or_default();
    let err = t_err.join().unwrap_or_default();
    Ok(super::result_value(
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        i64::from(status.code().unwrap_or(-1)),
    ))
}
