//! The process's SINGLE signal-shutdown registration point (DEC-204, DEC-487).
//!
//! `ctrlc::set_handler` may be called **once per process** — a second call returns
//! `MultipleHandlers` and the second caller silently gets nothing. Before this module there was
//! exactly one caller (`serve::install_shutdown_handler`), so that was invisible; `Runtime.isShuttingDown`
//! (the checkpoint that also lets `Time.sleep` wake early, DEC-487/DEC-663) makes a second caller real, and a CLI program that sleeps inside a
//! `phg serve` worker would have been the first to lose. Everything that wants to know "has the
//! process been asked to stop?" goes through [`flag`], which installs at most once.
//!
//! Without the `signals` feature (the WASM playground has no signals) the flag exists but is never
//! set, so callers behave exactly as they did before signals were introduced.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};

static FLAG: OnceLock<Arc<AtomicBool>> = OnceLock::new();

/// Where the install stands: nothing tried, a checkpoint found a disposition the parent chose
/// (an inherited ignore: `nohup`, a script's `&`) and left it, or the handler is in. `ctrlc` installs
/// SIGINT, SIGTERM and SIGHUP together, so in `KEPT_PARENTS` none is caught and the other two still
/// kill as before (INHERITED-IGNORE-DROPS-GRACEFUL-STOP, DEC-663 Q2, PENDING).
static STATE: AtomicU8 = AtomicU8::new(UNTRIED);
const UNTRIED: u8 = 0;
const KEPT_PARENTS: u8 = 1;
const INSTALLED: u8 = 2;

/// A second signal this soon after the first is the same request: two signals sent back to back
/// arrive microseconds apart, and `serve` must still drain and the handlers still run (DEC-663,
/// PENDING: the window is a judgment, not ruled).
#[cfg(feature = "signals")]
const SAME_REQUEST: std::time::Duration = std::time::Duration::from_secs(1);

fn the_flag() -> &'static Arc<AtomicBool> {
    FLAG.get_or_init(|| Arc::new(AtomicBool::new(false)))
}

/// The shared shutdown flag, for `serve`, which installs over whatever the parent set (as it always
/// did). Idempotent: every caller gets the SAME flag, so `serve`'s accept loop and an in-flight
/// `Time.sleep` observe one signal.
#[must_use]
pub fn flag() -> Arc<AtomicBool> {
    install_with(true);
    Arc::clone(the_flag())
}

/// Install the handler from the cooperative checkpoint, `Runtime.isShuttingDown` (DEC-498); since
/// DEC-663 Q1 (c) a `Time.sleep` no longer installs, it only wakes early once this has run. A program
/// that never polls keeps the default disposition, so a signal kills it as it always did; and a signal the parent chose to ignore stays
/// ignored, because `phg run` never caught one before.
pub fn install() {
    install_with(false);
}

/// Serializes the install: two threads reaching their first checkpoint together must not both call
/// `ctrlc` (the loser's `MultipleHandlers` would read as a parent's disposition).
static INSTALL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn install_with(overwrite: bool) {
    // The fast path every later checkpoint takes, without the lock.
    match STATE.load(Ordering::SeqCst) {
        INSTALLED => return,
        KEPT_PARENTS if !overwrite => return,
        _ => {}
    }
    let _guard = INSTALL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let state = STATE.load(Ordering::SeqCst);
    if state == INSTALLED || (state == KEPT_PARENTS && !overwrite) {
        return;
    }
    let flag = Arc::clone(the_flag());
    #[cfg(feature = "signals")]
    {
        // `ctrlc` runs this on EVERY signal and never restores the default disposition, so a later
        // signal must end the process itself, or a program that stopped checking the flag could not
        // be stopped (DEC-663 Q1: 130 = 128 + SIGINT, for every signal `ctrlc` catches).
        let mut first: Option<std::time::Instant> = None;
        let handler = move || match first {
            None => {
                first = Some(std::time::Instant::now());
                flag.store(true, Ordering::SeqCst);
            }
            Some(at) if at.elapsed() < SAME_REQUEST => {}
            Some(_) => std::process::exit(130),
        };
        let done = if overwrite {
            ctrlc::set_handler(handler)
        } else {
            ctrlc::try_set_handler(handler)
        };
        let next = match done {
            Ok(()) => INSTALLED,
            // A disposition the parent set is the parent's choice; a checkpoint leaves it alone.
            Err(ctrlc::Error::MultipleHandlers) if !overwrite => KEPT_PARENTS,
            Err(e) => {
                eprintln!("phg: could not install shutdown handler ({e}); a signal will hard-kill");
                INSTALLED
            }
        };
        STATE.store(next, Ordering::SeqCst);
    }
    #[cfg(not(feature = "signals"))]
    {
        let _ = flag;
        STATE.store(INSTALLED, Ordering::SeqCst);
    }
}

/// Whether a signal now raises the flag instead of ending the process: a native that waits must then
/// look at the flag itself.
#[must_use]
pub fn catches_signals() -> bool {
    cfg!(feature = "signals") && STATE.load(Ordering::SeqCst) == INSTALLED
}

/// Has the process been signalled to stop? Cheap enough to poll inside a sleep loop.
#[must_use]
pub fn signalled() -> bool {
    FLAG.get().is_some_and(|f| f.load(Ordering::SeqCst))
}

/// Set by `phg serve`: a signal there stops new requests, and the ones in progress finish.
static DRAINS: AtomicBool = AtomicBool::new(false);

/// `serve`'s flag. A wait inside a request no longer ends at a signal: the drain lets it finish.
#[must_use]
pub fn serve_flag() -> Arc<AtomicBool> {
    DRAINS.store(true, Ordering::SeqCst);
    flag()
}

/// A native's watch for the signal that ends its wait (DEC-863). Only one that comes while it waits
/// counts: after a signal the program still cleans up, and that may itself run a program or take a lock.
/// Under `phg serve` none does.
pub struct Watch {
    before: bool,
}

impl Watch {
    /// How long a wait that watches may block before it looks.
    pub const SLICE: std::time::Duration = std::time::Duration::from_millis(50);

    #[must_use]
    pub fn start() -> Watch {
        Watch {
            before: signalled() || DRAINS.load(Ordering::SeqCst),
        }
    }

    /// Whether a signal can still end this wait; `false` lets the native block.
    #[must_use]
    pub fn needed(&self) -> bool {
        !self.before && catches_signals()
    }

    #[must_use]
    pub fn fired(&self) -> bool {
        !self.before && signalled()
    }
}

thread_local! {
    /// `Runtime.onShutdown` handlers, in REGISTRATION order (DEC-204, shape DEC-497).
    ///
    /// Thread-local rather than a global, and deliberately so: a handler is a `Value::Closure`, which
    /// owns `Rc`s and is therefore not `Send`. A process-wide registry would not compile, and forcing
    /// one would mean running user code on a thread that does not own its values. Each `phg serve`
    /// worker consequently keeps its own list, which is the correct semantics anyway — a worker
    /// cleans up what a worker registered.
    static HANDLERS: std::cell::RefCell<Vec<crate::value::Value>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Register a shutdown handler. Duplicate registrations are kept: registering the same closure twice
/// is the caller saying "run it twice", and silently de-duplicating `Value`s would need an equality
/// on closures that phorj does not define.
pub fn register(handler: crate::value::Value) {
    HANDLERS.with(|h| h.borrow_mut().push(handler));
}

/// Drain the handlers, returning them in registration order. Draining (rather than borrowing) is what
/// makes running them re-entrancy-safe: a handler that itself calls `Runtime.onShutdown` appends to a
/// now-empty list instead of mutating the vector being iterated; [`run_handlers`] drains again.
#[must_use]
pub fn take_handlers() -> Vec<crate::value::Value> {
    HANDLERS.with(|h| std::mem::take(&mut *h.borrow_mut()))
}

/// How the shutdown handlers ended, and so what they do to the program's exit code (DEC-850).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ended {
    /// The code a handler chose with `Runtime.exit(n)`: PHP's `exit()` in a shutdown function
    /// (DEC-238, DEC-497). No later handler ran.
    pub exit: Option<i64>,
    /// A handler faulted (reported to stderr; the rest still ran).
    pub faulted: bool,
}

impl Ended {
    /// The process exit code of a program that ended with `code` before its handlers ran: a handler's
    /// own exit wins, a faulting handler turns a success into 1, and a program that already failed
    /// keeps its code.
    #[must_use]
    pub fn exit_code(&self, code: i64) -> i64 {
        match self.exit {
            Some(n) => n,
            None if self.faulted && code == 0 => 1,
            None => code,
        }
    }
}

/// Run every handler through `run`, in registration order; one a handler registers runs after those
/// already waiting, as PHP does (DEC-850). A fault (`Err`) is reported and the rest still run, for the
/// reason one `finally` block does not skip another; the exit sentinel ends the shutdown. Every
/// engine drives its handlers through this, so the order and the exit code are one rule.
pub fn run_handlers(mut run: impl FnMut(crate::value::Value) -> Result<(), String>) -> Ended {
    let mut ended = Ended::default();
    loop {
        let batch = take_handlers();
        if batch.is_empty() {
            return ended;
        }
        for handler in batch {
            let Err(msg) = run(handler) else { continue };
            ended.exit = crate::chunk::exit_sentinel_code(&msg);
            if ended.exit.is_some() {
                let _never_run = take_handlers();
                return ended;
            }
            ended.faulted = true;
            eprintln!("phg: a Runtime.onShutdown handler faulted ({msg}); continuing shutdown");
        }
    }
}

/// Test-only: clear the flag so one case's signal cannot leak into the next.
#[cfg(test)]
pub(crate) fn reset_for_test() {
    if let Some(f) = FLAG.get() {
        f.store(false, Ordering::SeqCst);
    }
    let _ = take_handlers();
}

/// Test-only: raise the flag without a real signal.
#[cfg(test)]
pub(crate) fn raise_for_test() {
    flag().store(true, Ordering::SeqCst);
}
