//! Tests of `fs_lock.rs` (split out to keep that file under the size cap).
use super::*;

/// A scratch lock path for one test. The PID is in the name deliberately: `cargo test --workspace`
/// runs several test binaries at once, and a FIXED `/tmp` path is shared state between them — which
/// is exactly how a lock test becomes flaky, since a concurrent holder is indistinguishable from
/// the contention the test is trying to create.
fn tmp(name: &str) -> String {
    let p = std::env::temp_dir().join(format!("phorj-lock-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&p);
    p.to_string_lossy().into_owned()
}

fn ticket_of(v: &Value) -> i64 {
    match v {
        Value::Int(t) => *t,
        other => panic!("expected an int ticket, got {other:?}"),
    }
}

#[test]
fn acquire_then_release_round_trips() {
    let p = tmp("round-trip");
    let t = ticket_of(&lock_acquire_inner(&[Value::Str(p.clone().into())]).unwrap());
    assert!(
        t > 0,
        "a real ticket must be non-zero (0 means not-acquired)"
    );
    assert_eq!(LOCKS.with(|m| m.borrow().len()), 1, "the lock must be held");
    lock_release_inner(&[Value::Int(t)]).unwrap();
    assert_eq!(
        LOCKS.with(|m| m.borrow().len()),
        0,
        "release must drop the File — that IS the unlock"
    );
    let _ = std::fs::remove_file(&p);
}

#[test]
fn release_is_idempotent_and_tolerates_unknown_tickets() {
    // `FileLock.close()` must never throw, so a double release (explicit + the one `using` runs)
    // and a bogus ticket both have to succeed.
    let p = tmp("idempotent");
    let t = ticket_of(&lock_acquire_inner(&[Value::Str(p.clone().into())]).unwrap());
    lock_release_inner(&[Value::Int(t)]).unwrap();
    lock_release_inner(&[Value::Int(t)]).unwrap();
    lock_release_inner(&[Value::Int(999_999)]).unwrap();
    let _ = std::fs::remove_file(&p);
}

/// The env var that turns [`lock_holder_child`] into a holder: the path to lock.
const HOLD_ENV: &str = "PHORJ_LOCK_TEST_HOLD";

/// Not a test of its own: [`try_acquire_reports_contention_as_zero_not_as_an_error`] re-runs this
/// test binary on this one function, as a second PROCESS that holds the lock. It takes the lock with
/// the same `lock_acquire_inner` the language uses, so the contention is real on every platform:
/// the earlier holder was `flock(1)`, which Windows does not have (CI `fs-windows`, 2026-12-12: the
/// holder died at once and the test timed out). It signals by writing `<path>.held` once it holds.
#[test]
#[ignore = "a helper process for the contention test, run only with its env var set"]
fn lock_holder_child() {
    let Ok(p) = std::env::var(HOLD_ENV) else {
        return;
    };
    let ticket = ticket_of(&lock_acquire_inner(&[Value::Str(p.clone().into())]).unwrap());
    assert_ne!(
        ticket, NOT_ACQUIRED,
        "the holder must hold the lock before it signals"
    );
    std::fs::write(format!("{p}.held"), b"held").unwrap();
    // The parent kills this process once it has tried; exiting releases the lock.
    std::thread::sleep(std::time::Duration::from_secs(30));
}

#[test]
fn try_acquire_reports_contention_as_zero_not_as_an_error() {
    // Held by ANOTHER process — same-process `flock` re-locks the same file description rather
    // than blocking, so contention can only be exercised across a process boundary.
    let p = tmp("contended");
    std::fs::write(&p, b"x").unwrap();
    // The holder SIGNALS once it actually holds the lock, by creating `<p>.held`. Waiting for that
    // file is an OBSERVABLE precondition; a fixed sleep was a guess that flaked under load.
    let held = format!("{p}.held");
    let _ = std::fs::remove_file(&held);
    let mut holder = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "native::fs_lock::tests::lock_holder_child",
            "--ignored",
        ])
        .env(HOLD_ENV, &p)
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("re-running this test binary as the lock holder");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !std::path::Path::new(&held).exists() {
        if let Some(status) = holder.try_wait().unwrap() {
            panic!("the lock holder exited before it took the lock: {status}");
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the external holder never signalled that it took the lock"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let got = lock_try_acquire_inner(&[Value::Str(p.clone().into())]).unwrap();
    let t = ticket_of(&got);
    let _ = holder.kill();
    let _ = holder.wait();
    let _ = std::fs::remove_file(&held);
    assert_eq!(
        t, NOT_ACQUIRED,
        "a contended try must answer 0 (not acquired), not raise an error"
    );
    let _ = std::fs::remove_file(&p);
}

/// DEC-713: without the guard, `withLock` on a path this process holds for its lifetime does not
/// fail, it WAITS FOREVER (a second file description contends with the process's own `flock`).
/// The scoped call runs on a thread with a deadline, so losing the guard turns red, not a hung gate.
#[test]
fn scoped_locks_refuse_a_path_held_for_the_process_instead_of_waiting() {
    let p = tmp("held-for-process");
    let arg = || vec![Value::Str(p.clone().into())];
    assert!(matches!(
        lock_for_process_inner(&arg()),
        Ok(Value::Bool(true))
    ));
    let (tx, rx) = std::sync::mpsc::channel();
    let path = p.clone();
    std::thread::spawn(move || {
        let r = lock_acquire_inner(&[Value::Str(path.into())]).map(|_| ());
        let _ = tx.send(r);
    });
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("withLock must refuse at once, not wait on this process's own lock");
    assert!(
        got.unwrap_err().contains("lockForProcess"),
        "withLock names the cause"
    );
    let tried = lock_try_acquire_inner(&arg()).map(|_| ());
    assert!(
        tried.unwrap_err().contains("lockForProcess"),
        "tryWithLock names the cause"
    );
}
