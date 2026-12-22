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

/// Has the process been signalled to stop? Cheap enough to poll inside a sleep loop.
#[must_use]
pub fn signalled() -> bool {
    FLAG.get().is_some_and(|f| f.load(Ordering::SeqCst))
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
/// now-empty list instead of mutating the vector being iterated, and a second drain runs nothing —
/// so `Runtime.exit` inside a handler cannot re-run the whole set.
#[must_use]
pub fn take_handlers() -> Vec<crate::value::Value> {
    HANDLERS.with(|h| std::mem::take(&mut *h.borrow_mut()))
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
