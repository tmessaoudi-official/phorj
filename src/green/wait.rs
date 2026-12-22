//! How a green task waits INSIDE a native (`FileSystem.withLock` on a lock another task holds).
//!
//! All tasks share one OS thread, so a native that blocks it stops the very task it waits for. Such a
//! native returns [`WAIT_SENTINEL`] instead; the engine suspends the task (`Trap::Wait`) and calls the
//! native again when the task is woken. Two things wake it: another task that calls [`wake`] (it
//! released the lock), or, for something no task here can do ([`wait_outside`]: another process holds
//! the lock), the run loop, which lets the task try again every few milliseconds.
//!
//! Natives get no engine handle, so this state is per thread, like the natives' own.

use super::sched::TaskId;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// What a native returns to have its task suspended and the call made again. Only under
/// [`current`]`().is_some()`: elsewhere nothing would catch it.
pub const WAIT_SENTINEL: &str = "__phorj_wait__";

/// How long a task waiting on something outside the program sleeps between two tries.
const RETRY: Duration = Duration::from_millis(10);

/// A task of the running program. Task ids start over with each program, so the run is part of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RunTask {
    task: TaskId,
    run: u64,
}

thread_local! {
    static CURRENT: Cell<Option<TaskId>> = const { Cell::new(None) };
    static RUN: Cell<u64> = const { Cell::new(0) };
    static WOKEN: RefCell<Vec<RunTask>> = const { RefCell::new(Vec::new()) };
    static OUTSIDE: RefCell<Vec<TaskId>> = const { RefCell::new(Vec::new()) };
    static LAST_TRY: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The task running now, or `None` when the program runs without the scheduler: a native may then
/// block the thread, for there is no other task.
pub fn current() -> Option<RunTask> {
    CURRENT.get().map(|task| RunTask {
        task,
        run: RUN.get(),
    })
}

impl RunTask {
    /// Whether the scheduler may still run this task. Not after its program ended or faulted.
    pub fn alive(self) -> bool {
        self.run == RUN.get()
    }
}

/// Have `task` try its native again.
pub fn wake(task: RunTask) {
    WOKEN.with_borrow_mut(|w| w.push(task));
}

/// The running task waits for something outside the program: let it try again on its own.
pub fn wait_outside(task: RunTask) {
    OUTSIDE.with_borrow_mut(|o| {
        if !o.contains(&task.task) {
            o.push(task.task);
        }
    });
}

/// Mark `task` as the one running while `step` runs.
pub(super) fn running<R>(task: TaskId, step: impl FnOnce() -> R) -> R {
    CURRENT.set(Some(task));
    let r = step();
    CURRENT.set(None);
    r
}

/// The tasks woken since the last call, in order.
pub(super) fn take_woken() -> Vec<TaskId> {
    WOKEN
        .take()
        .into_iter()
        .filter(|t| t.alive())
        .map(|t| t.task)
        .collect()
}

/// The tasks waiting on something outside whose next try is due. `idle` says no other task can run:
/// the thread then sleeps until the try is due, so the answer is empty only when no task waits so.
pub(super) fn take_due(idle: bool) -> Vec<TaskId> {
    if OUTSIDE.with_borrow(Vec::is_empty) {
        return Vec::new();
    }
    let left = LAST_TRY
        .get()
        .and_then(|at| RETRY.checked_sub(at.elapsed()));
    match left {
        Some(left) if idle => std::thread::sleep(left),
        Some(_) => return Vec::new(),
        None => {}
    }
    LAST_TRY.set(Some(Instant::now()));
    OUTSIDE.take()
}

/// The program ended, or a shutdown handler did: no task of it runs again.
pub(super) fn abandon_all() {
    RUN.set(RUN.get() + 1);
    WOKEN.take();
    OUTSIDE.take();
}
