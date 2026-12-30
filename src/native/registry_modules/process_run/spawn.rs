//! Running the child: spawn, drain both pipes under a byte cap, wait under a deadline (DEC-472,
//! DEC-654). Split from `mod.rs` (Invariant 13): that file is the surface, this one the mechanics.
//!
//! **Both pipes are drained on their own threads.** Waiting for the child while it writes to a full
//! pipe would deadlock: it blocks on write, we block waiting for it to exit, and no deadline fires
//! because nothing moves.
//!
//! **The output is bounded (DEC-654).** A child's stdout and stderr are each held in memory up to
//! `max_output` bytes (64 MiB by default, `0` = no bound). A reader that would pass the cap stops
//! at it and reports it; the child is then killed. How a call ended is an [`End`], never a guess from
//! the captured bytes: a truncated `ProcessResult` would be indistinguishable from a program that
//! printed less.
//!
//! **The input has its own thread too** (DEC-759): a child that answers while it reads fills its output
//! pipe before we have written everything, and one thread doing both would wait on it for ever.
//!
//! The readers fill shared buffers, so what a child wrote before it was killed is still readable
//! (DEC-758) when something it started keeps the pipe open and the reader never sees its end. The call
//! takes the buffer away as it returns, and a reader that finds it gone stops: whatever that process
//! writes later is neither read nor held.

use super::Opts;
use crate::shutdown::Watch;
use crate::value::alloc;
use crate::value::faults::FAULT_OUT_OF_MEMORY;
use std::io::{ErrorKind, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How a call ended, with the captured (stdout, stderr).
#[derive(Debug)]
pub(super) enum End {
    /// The child ended with this exit code (-1 when a signal ended it).
    Done(i64),
    /// It could not be started; the system's own text.
    NoStart(String),
    /// It was killed at the deadline.
    Timeout,
    /// It ended, but a process it started held its output open past the deadline (DEC-680).
    Open,
    /// It was killed because this program was asked to stop (DEC-863).
    Stopped,
    /// It was killed for writing past the cap to this stream (0 = stdout, 1 = stderr).
    Over(usize),
}

/// What a reader thread reports about its stream.
enum Event {
    Eof,
    Over(usize),
    /// There is no memory for more of it.
    Full,
}

/// What one stream wrote so far; `None` once the call has returned.
type Shared = Arc<Mutex<Option<Vec<u8>>>>;

/// How long a killed child's pipes may take to end. Its own ends close with it; only a process it
/// started can hold them open longer, and that one is not waited for.
const SETTLE: Duration = Duration::from_millis(200);

/// Read `r` into `buf` to its end, or stop as soon as `buf` would hold more than `cap` bytes
/// (`cap == 0`: no bound), keeping the first `cap`, or when there is no memory for more. Reports which. Returns, closing the pipe, when the
/// call is over.
fn drain(mut r: impl Read, cap: usize, idx: usize, buf: &Shared, tx: &Sender<Event>) {
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let n = match r.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let mut shared = buf.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(held) = shared.as_mut() else {
            return;
        };
        let room = if cap > 0 { cap - held.len() } else { n };
        if alloc::reserve(held, n.min(room)).is_err() {
            let _ = tx.send(Event::Full);
            return;
        }
        held.extend_from_slice(&chunk[..n.min(room)]);
        if n > room {
            let _ = tx.send(Event::Over(idx));
            return;
        }
    }
    let _ = tx.send(Event::Eof);
}

/// What the stream wrote, taken from its reader for good.
fn take(buf: &Shared) -> Vec<u8> {
    let held = buf.lock().unwrap_or_else(PoisonError::into_inner).take();
    held.expect("a buffer is taken once, when its call returns")
}

/// Kill and reap the child, then give the `open` pipes that remain a moment to end.
fn kill(child: &mut Child, rx: &Receiver<Event>, open: usize) {
    // Kill FIRST and reap, so no way out leaves the child running.
    let _ = child.kill();
    let _ = child.wait();
    let until = Instant::now() + SETTLE;
    for _ in 0..open {
        if rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .is_err()
        {
            break;
        }
    }
}

pub(super) fn spawn_and_wait(
    program: &str,
    args: &[String],
    o: &Opts,
) -> Result<(End, [Vec<u8>; 2]), String> {
    // The system would take it, and give the child a variable no program can name.
    if o.env.iter().any(|(name, _)| name.is_empty()) {
        let why = "an environment variable without a name".to_string();
        return Ok((End::NoStart(why), Default::default()));
    }
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(if o.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = &o.cwd {
        cmd.current_dir(dir);
    }
    for (k, v) in &o.env {
        cmd.env(k, v);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Ok((End::NoStart(e.to_string()), Default::default())),
    };
    if let (Some(input), Some(mut pipe)) = (o.stdin.clone(), child.stdin.take()) {
        // A child may stop reading before the end (`head -c 1`), which breaks the pipe under the write:
        // that is how it chose to read, not a failure of the call. Dropping the pipe is its end-of-file.
        std::thread::spawn(move || drop(pipe.write_all(&input)));
    }
    let cap = usize::try_from(o.max_output).unwrap_or(0);
    let (tx, rx) = mpsc::channel();
    let bufs: [Shared; 2] = std::array::from_fn(|_| Arc::new(Mutex::new(Some(Vec::new()))));
    if let Some(p) = child.stdout.take() {
        let (buf, tx) = (Arc::clone(&bufs[0]), tx.clone());
        std::thread::spawn(move || drain(p, cap, 0, &buf, &tx));
    }
    if let Some(p) = child.stderr.take() {
        let (buf, tx) = (Arc::clone(&bufs[1]), tx.clone());
        std::thread::spawn(move || drain(p, cap, 1, &buf, &tx));
    }
    drop(tx);
    let end = wait(&mut child, &rx, o).map_err(|e| match e.kind() {
        ErrorKind::OutOfMemory => FAULT_OUT_OF_MEMORY.to_string(),
        _ => format!("Process.run: `{program}` failed while running ({e})"),
    })?;
    Ok((end, bufs.map(|b| take(&b))))
}

/// What ends one wait for a reader.
enum Woke {
    Event(Event),
    /// Every reader is gone.
    Closed,
    Deadline,
    Signal,
}

fn next(rx: &Receiver<Event>, deadline: Option<Instant>, watch: &Watch) -> Woke {
    loop {
        let left = deadline.map(|d| d.saturating_duration_since(Instant::now()));
        let slice = watch.needed().then_some(Watch::SLICE);
        let got = match left.into_iter().chain(slice).min() {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(wait) => rx.recv_timeout(wait),
        };
        match got {
            Ok(ev) => return Woke::Event(ev),
            Err(RecvTimeoutError::Disconnected) => return Woke::Closed,
            Err(RecvTimeoutError::Timeout) if past(deadline) => return Woke::Deadline,
            Err(RecvTimeoutError::Timeout) if watch.fired() => return Woke::Signal,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

fn past(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|d| Instant::now() >= d)
}

/// Wait until both streams end and the child is gone, or kill it at the deadline, past the cap, when there
/// is no memory for its output (`ErrorKind::OutOfMemory`), or when this program is asked to stop.
fn wait(child: &mut Child, rx: &Receiver<Event>, o: &Opts) -> std::io::Result<End> {
    // A deadline past what `Instant` can hold is never reached, so it is no deadline; adding it
    // unchecked panicked the native legs (PROCESS-TIMEOUT-VALUE-OVERFLOW) where PHP waited.
    let deadline = (o.timeout_secs > 0)
        .then(|| Instant::now().checked_add(Duration::from_secs(o.timeout_secs as u64)))
        .flatten();
    let watch = Watch::start();
    let mut open = 2;
    while open > 0 {
        let end = match next(rx, deadline, &watch) {
            Woke::Event(Event::Eof) => {
                open -= 1;
                continue;
            }
            Woke::Closed => break,
            Woke::Event(Event::Over(i)) => {
                open -= 1;
                End::Over(i)
            }
            Woke::Event(Event::Full) => {
                kill(child, rx, open - 1);
                return Err(ErrorKind::OutOfMemory.into());
            }
            Woke::Deadline if child.try_wait()?.is_some() => End::Open,
            Woke::Deadline => End::Timeout,
            Woke::Signal => End::Stopped,
        };
        kill(child, rx, open);
        return Ok(end);
    }
    // Both streams are closed; the child may still be running (it closed them early).
    let status = if deadline.is_none() && !watch.needed() {
        child.wait()?
    } else {
        loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if past(deadline) || watch.fired() {
                let end = if past(deadline) {
                    End::Timeout
                } else {
                    End::Stopped
                };
                kill(child, rx, 0);
                return Ok(end);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    Ok(End::Done(i64::from(status.code().unwrap_or(-1))))
}
