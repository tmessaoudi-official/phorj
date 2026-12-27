//! `Core.FileSystemModule` advisory file LOCKING — the native half of DEC-348.
//!
//! **The mechanism, verified rather than assumed.** `std::fs::File::{lock, try_lock, unlock}` are
//! stable on the pinned toolchain [Verified 2026-07-31: compiled and ran all three under rustc
//! 1.97.1], and on Linux they take a **`flock()`** lock — the same space PHP's `flock()` uses
//! [Verified: `/proc/locks` shows `FLOCK ADVISORY WRITE` for the holding process, and a Rust holder
//! blocks a PHP `LOCK_EX|LOCK_NB` probe while a PHP holder blocks Rust's `try_lock`, reproducibly in
//! both directions]. That bidirectional interop is the whole point of the feature: a phorj program
//! and the PHP it transpiles to must contend for the same lock.
//!
//! **Why an int handle and not a new `Value` variant.** The OS lock lives on an open file
//! description, so something must keep the `File` alive between acquire and release. `Core.Database`
//! does this with `Value::Db` + `Rc<dyn Any>`; that is a heavier mechanism than this needs. Here the
//! native returns an opaque **`int` ticket** into a thread-local slab, and the prelude's `FileLock`
//! carries it — so DEC-348 adds no `Op` and no `Value`, matching DEC-364's discipline.
//!
//! **The lock is released by `FileLock.close()`, which `using` calls on every exit path.** That is
//! the "release guaranteed by construction — no leak path" the ruling asked for, and it is why
//! DEC-348 was sequenced after DEC-364 rather than hand-rolling a `try`/`finally` per call site.
//!
//! **DISCLOSURE — cross-platform (mandated by the DEC-348 ruling).** Everything verified above was
//! verified on **Linux**. Windows is a shipped target, its file-lock semantics may be **mandatory**
//! rather than advisory, and the Windows CI job (`fs-windows`, DEC-710) runs only single-process lock
//! tests, never a second holder — so the cross-process guarantee there is `[Unverified]` and says so in `FEATURES.md`, the prelude, and the example.

use super::fs_bodies::one_path;
use super::fs_error::classify;
use crate::green::wait::{self, RunTask};
use crate::shutdown::Watch;
use crate::value::Value;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::sync::Mutex;

/// `lockForProcess` locks (R3, DEC-652/713): held until the process exits.
/// Process-wide, not thread-local: `phg serve` workers are threads of one process, and each worker's
/// call must see the others' lock (`true`), never contend with it.
static PROCESS_LOCKS: Mutex<Vec<(LockKey, File)>> = Mutex::new(Vec::new());

fn process_locks() -> std::sync::MutexGuard<'static, Vec<(LockKey, File)>> {
    // A poisoned table only means another thread panicked while holding it; the Vec is never left
    // half-updated (one insertion per call), so its contents stay valid.
    PROCESS_LOCKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `lockForProcess(path)`: a non-blocking exclusive lock kept until the process exits. `true` when
/// this process holds it (a repeat call included), `false` when another process does.
pub(super) fn lock_for_process_inner(args: &[Value]) -> Result<Value, String> {
    const OP: &str = "lockForProcess";
    let path = one_path(args, OP)?;
    // Held across check, open, try_lock and insert: two workers racing must both get `true`.
    let mut held = process_locks();
    let f = open_for_lock(path).map_err(|e| classify(OP, path, &e))?;
    let key = lock_key(&f, path).map_err(|e| classify(OP, path, &e))?;
    if held.iter().any(|(k, _)| *k == key) {
        return Ok(Value::Bool(true));
    }
    match f.try_lock() {
        Ok(()) => {
            held.push((key, f));
            Ok(Value::Bool(true))
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(Value::Bool(false)),
        Err(std::fs::TryLockError::Error(e)) => Err(classify(OP, path, &e)),
    }
}

/// Which file a lock is on: the file itself, so that a second name of it (a hard or symbolic link)
/// is the same lock, as it is to the OS.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum LockKey {
    #[cfg(unix)]
    Inode { dev: u64, ino: u64 },
    #[cfg(not(unix))]
    Path(std::path::PathBuf),
}

#[cfg(unix)]
fn lock_key(f: &File, _path: &str) -> std::io::Result<LockKey> {
    use std::os::unix::fs::MetadataExt;
    let m = f.metadata()?;
    Ok(LockKey::Inode {
        dev: m.dev(),
        ino: m.ino(),
    })
}

/// The standard library gives no stable file identity here: the canonical path stands for the file.
#[cfg(not(unix))]
fn lock_key(_f: &File, path: &str) -> std::io::Result<LockKey> {
    std::fs::canonicalize(path).map(LockKey::Path)
}

/// Open the lock file for a scoped lock. DEC-713: on a file this process holds for its lifetime the
/// lock would contend with the process's own `flock` (per open file description) and `withLock` would
/// wait forever, so that is refused.
fn open_scoped(op: &str, path: &str) -> Result<(File, LockKey), String> {
    let f = open_for_lock(path).map_err(|e| classify(op, path, &e))?;
    let key = lock_key(&f, path).map_err(|e| classify(op, path, &e))?;
    if process_locks().iter().any(|(k, _)| *k == key) {
        return Err(format!(
            "Core.FileSystemModule.{op}: `{path}`: this process holds it until exit (lockForProcess)"
        ));
    }
    Ok((f, key))
}

/// A lock this thread's program holds.
struct Held {
    file: File,
    key: LockKey,
    /// The green task that took it; `None` when the program runs without the scheduler.
    by: Option<RunTask>,
}

thread_local! {
    /// Live lock tickets → the open `File` whose file description holds the lock. Dropping the
    /// `File` would release the lock, so the slab existing IS the lock being held.
    static LOCKS: RefCell<HashMap<i64, Held>> = RefCell::new(HashMap::new());
    /// Ticket counter. Starts at 1 so **0 can mean "not acquired"** in `lockTryAcquire`'s result
    /// without needing an optional payload across the native boundary.
    static NEXT_TICKET: Cell<i64> = const { Cell::new(1) };
    /// The green tasks waiting for each lock, first come first served (DEC-841).
    static LINES: RefCell<Vec<(LockKey, VecDeque<RunTask>)>> = const { RefCell::new(Vec::new()) };
    /// The green tasks waiting for a lock another process holds, each since when.
    static WATCHES: RefCell<Vec<(RunTask, Watch)>> = const { RefCell::new(Vec::new()) };
}

/// How long a wait that watches for a signal sleeps between two tries.
const RETRY: std::time::Duration = std::time::Duration::from_millis(10);

/// `0` — the `lockTryAcquire` result meaning *the lock is held by someone else*. Not an error: a
/// failed try is the expected outcome the caller asked about.
pub(super) const NOT_ACQUIRED: i64 = 0;

/// Open (creating if absent) the lock file. Never truncates: taking a lock must not destroy the
/// content the lock exists to protect.
fn open_for_lock(path: &str) -> std::io::Result<File> {
    File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)
}

fn store(file: File, key: LockKey) -> i64 {
    let ticket = NEXT_TICKET.with(|n| {
        let t = n.get();
        n.set(t + 1);
        t
    });
    let by = wait::current();
    LOCKS.with(|m| m.borrow_mut().insert(ticket, Held { file, key, by }));
    ticket
}

/// Who holds `key` here: `None` when no lock of this thread is on it.
fn holder(key: &LockKey) -> Option<Option<RunTask>> {
    LOCKS.with_borrow(|m| m.values().find(|h| h.key == *key).map(|h| h.by))
}

/// The first task in line for `key`, tasks of a program that ended left out.
fn first_in_line(key: &LockKey) -> Option<RunTask> {
    LINES.with_borrow_mut(|lines| {
        for (_, line) in lines.iter_mut() {
            line.retain(|t| t.alive());
        }
        lines.retain(|(_, line)| !line.is_empty());
        lines
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, line)| line.front().copied())
    })
}

/// Put `me` in line for `key`, where it keeps the place it has.
fn stand_in_line(key: &LockKey, me: RunTask) {
    LINES.with_borrow_mut(|lines| match lines.iter_mut().find(|(k, _)| k == key) {
        Some((_, line)) if line.contains(&me) => {}
        Some((_, line)) => line.push_back(me),
        None => lines.push((key.clone(), VecDeque::from([me]))),
    });
}

/// Take `me` out of every line but `stay`'s, and wake whoever is first in a line it leaves.
fn leave_lines(me: RunTask, stay: Option<&LockKey>) {
    let left: Vec<LockKey> = LINES.with_borrow_mut(|lines| {
        let mut left = Vec::new();
        for (key, line) in lines.iter_mut() {
            if Some(&*key) != stay && line.contains(&me) {
                line.retain(|t| *t != me);
                left.push(key.clone());
            }
        }
        left
    });
    for key in left {
        if holder(&key).is_none() {
            first_in_line(&key).into_iter().for_each(wait::wake);
        }
    }
}

/// `lockAcquire(path)` — wait until the exclusive lock is held, then return its ticket. An `Err`
/// here becomes `FileSystemResult.Err`, which the prelude turns into a typed `FileSystemError`
/// (the `wrap` convention shared with every other `Core.Native.FileSystem` body), except the wait of
/// a green task, which the engine takes (`green::wait`).
///
/// DEC-841: while one green task waits, the others go on. A lock this program holds and will not
/// release while the caller waits (the same task asks twice, or a shutdown handler asks after the
/// holder was ended) is an error instead of a wait for ever.
pub(super) fn lock_acquire_inner(args: &[Value]) -> Result<Value, String> {
    let path = one_path(args, "withLock")?;
    let me = wait::current();
    let mut waits_for = None;
    let r = acquire(path, me, &mut waits_for);
    if let Some(me) = me {
        leave_lines(me, waits_for.as_ref());
        if waits_for.is_none() {
            WATCHES.with_borrow_mut(|w| w.retain(|(t, _)| *t != me));
        }
    }
    r
}

/// One try for [`lock_acquire_inner`]. `waits_for` is the lock the task stands in line for.
fn acquire(
    path: &str,
    me: Option<RunTask>,
    waits_for: &mut Option<LockKey>,
) -> Result<Value, String> {
    let (f, key) = open_scoped("withLock", path)?;
    let held = holder(&key);
    let Some(me) = me else {
        if held.is_some() {
            return Err(never_released(path));
        }
        block(&f, path)?;
        return Ok(Value::Int(store(f, key)));
    };
    let mut wait_here = |outside: bool| {
        stand_in_line(&key, me);
        if outside {
            wait::wait_outside(me);
        }
        *waits_for = Some(key.clone());
        Err(wait::WAIT_SENTINEL.to_string())
    };
    match held {
        // The holder will release it.
        Some(Some(by)) if by != me && by.alive() => return wait_here(false),
        Some(_) => return Err(never_released(path)),
        None => {}
    }
    if first_in_line(&key).is_some_and(|first| first != me) {
        return wait_here(false);
    }
    match f.try_lock() {
        Ok(()) => Ok(Value::Int(store(f, key))),
        // Another process, or another thread of this one, holds it.
        Err(std::fs::TryLockError::WouldBlock) if stopped(me) => Err(asked_to_stop(path)),
        Err(std::fs::TryLockError::WouldBlock) => wait_here(true),
        Err(std::fs::TryLockError::Error(e)) => Err(classify("withLock", path, &e)),
    }
}

/// Wait on this thread until `f` is locked. A signal ends the wait (DEC-863).
fn block(f: &File, path: &str) -> Result<(), String> {
    let watch = Watch::start();
    while watch.needed() {
        match f.try_lock() {
            Ok(()) => return Ok(()),
            Err(std::fs::TryLockError::WouldBlock) if watch.fired() => {
                return Err(asked_to_stop(path));
            }
            Err(std::fs::TryLockError::WouldBlock) => std::thread::sleep(RETRY),
            Err(std::fs::TryLockError::Error(e)) => return Err(classify("withLock", path, &e)),
        }
    }
    f.lock().map_err(|e| classify("withLock", path, &e))
}

/// Whether a signal came since `me` began to wait for another process's lock.
fn stopped(me: RunTask) -> bool {
    WATCHES.with_borrow_mut(|w| {
        w.retain(|(t, _)| t.alive());
        if !w.iter().any(|(t, _)| *t == me) {
            w.push((me, Watch::start()));
        }
        w.iter().any(|(t, watch)| *t == me && watch.fired())
    })
}

fn asked_to_stop(path: &str) -> String {
    format!(
        "Core.FileSystemModule.withLock: `{path}`: another process holds the lock, and this program was asked to stop"
    )
}

fn never_released(path: &str) -> String {
    format!(
        "Core.FileSystemModule.withLock: `{path}`: this program already holds the lock and cannot release it while it waits"
    )
}

/// `lockTryAcquire(path)` — take the lock if free, else return [`NOT_ACQUIRED`] (`0`).
///
/// `try_lock` returns `Result<(), TryLockError>` on this toolchain, and the two error cases mean
/// different things: `WouldBlock` is "someone else holds it" (a normal answer, `0`), while `Error(e)`
/// is a real I/O failure that must surface as a typed `FileSystemError`. Collapsing them would report
/// a permissions problem as ordinary contention.
pub(super) fn lock_try_acquire_inner(args: &[Value]) -> Result<Value, String> {
    let path = one_path(args, "tryWithLock")?;
    let (f, key) = open_scoped("tryWithLock", path)?;
    // Free, but the first task in line for it takes it next.
    if first_in_line(&key).is_some() {
        return Ok(Value::Int(NOT_ACQUIRED));
    }
    match f.try_lock() {
        Ok(()) => Ok(Value::Int(store(f, key))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(Value::Int(NOT_ACQUIRED)),
        Err(std::fs::TryLockError::Error(e)) => Err(classify("tryWithLock", path, &e)),
    }
}

/// `lockRelease(ticket)` — unlock and drop the file. **Idempotent**: releasing an unknown or
/// already-released ticket succeeds silently, because `FileLock.close()` must never throw (a
/// `Closable` whose `close` throws would have to be discharged at every `using` site —
/// `E-USING-CLOSE-THROWS`) and `using` may call it after an explicit release.
pub(super) fn lock_release_inner(args: &[Value]) -> Result<Value, String> {
    let ticket = match args {
        [Value::Int(i)] => *i,
        _ => return Err("Core.FileSystemModule.__lockRelease expects (int ticket)".to_string()),
    };
    if let Some(held) = LOCKS.with(|m| m.borrow_mut().remove(&ticket)) {
        // An unlock failure is not actionable and must not fault: dropping the file closes the
        // descriptor, which releases the flock anyway. Ignoring it here is the OS contract, not a
        // swallowed error.
        let _ = held.file.unlock();
        first_in_line(&held.key).into_iter().for_each(wait::wake);
    }
    Ok(Value::Bool(true))
}

/// Release every lock this thread's program still holds. `withLock` releases on every way out of its
/// closure but `Runtime.exit`, and under `phg serve` the process goes on after one: the next request
/// for that lock would wait for ever.
pub(super) fn release_all() {
    let held = LOCKS.with(|m| std::mem::take(&mut *m.borrow_mut()));
    for h in held.into_values() {
        let _ = h.file.unlock(); // as in `lock_release_inner`
    }
}

#[cfg(test)]
#[path = "fs_lock_tests.rs"]
mod tests;
