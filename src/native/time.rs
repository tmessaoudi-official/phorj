//! `Core.Time` — the clock seam (M-TIME, `docs/specs/2026-06-28-m-time-design.md`).
//!
//! This module holds the ONLY native part of the time library: reading the wall clock. Everything else
//! (`Instant`/`Duration`/`Date`/`DateTime`, all calendar + formatting math) is an **injected pure-Phorj
//! prelude** (`cli::inject_core_modules`, `Core.Time` row) that runs through the same backends + transpiler as user code,
//! so it is byte-identical by construction with zero hand-rolled-PHP divergence.
//!
//! Reading the wall clock is inherently non-deterministic, which would break the byte-identity spine. So
//! the clock is **freezable** (the `Core.Random` lesson): a process-global `RwLock<Option<i64>>` holds an
//! optional frozen epoch-milliseconds value. `Time.freeze(ms)` pins it so every shipped example/conformance
//! program is deterministic; `Time.unfreeze()` restores real-clock behavior; `Time.nowMilliseconds()` returns
//! the frozen value when set, else the real wall clock. The transpiler hand-rolls the SAME freezable
//! clock in PHP (`__phorj_now_*`), so a frozen program is byte-identical on interp/VM/transpiled PHP.
//!
//! These natives are `pure: false` — an unfrozen `nowMilliseconds()` depends on the environment, so it must not
//! be folded or treated as deterministic. A program that wants reproducible output freezes first.

use super::*;
use crate::types::Ty;
use crate::value::Value;
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The process-wide frozen clock. `None` = read the real wall clock; `Some(ms)` = a pinned epoch-milliseconds
/// value (set by `Time.freeze`). A `phg run` is one program in one process, and the Rust backends share
/// this so `interp ≡ VM`.
static FROZEN: RwLock<Option<i64>> = RwLock::new(None);

/// Current epoch-milliseconds: the frozen value if pinned, else the real wall clock. A pre-1970 system clock
/// (`duration_since` errs) is clamped to 0 — never panics.
fn now_millis() -> i64 {
    if let Some(ms) = *FROZEN.read().unwrap_or_else(|e| e.into_inner()) {
        return ms;
    }
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

fn time_now_millis(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => Ok(Value::Int(now_millis())),
        _ => Err("Time.nowMilliseconds expects ()".into()),
    }
}

fn time_freeze(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Int(ms)] => {
            *FROZEN.write().unwrap_or_else(|e| e.into_inner()) = Some(*ms);
            Ok(Value::Unit)
        }
        _ => Err("Time.freeze expects (int)".into()),
    }
}

fn time_unfreeze(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => {
            *FROZEN.write().unwrap_or_else(|e| e.into_inner()) = None;
            Ok(Value::Unit)
        }
        _ => Err("Time.unfreeze expects ()".into()),
    }
}

/// The `Core.Time` registry entries. `pure: false`: an unfrozen `nowMilliseconds()` reads the environment, so
/// it is never deterministic w.r.t. the program text (unlike `Core.Random`, whose state is seeded from a
/// constant). The PHP emission hand-rolls the same freezable clock (`__phorj_now_*`), so a *frozen*
/// program is byte-identical across all backends.
/// `Time.sleep(Duration)` (DEC-487) — suspend for the duration, or until the process is signalled.
///
/// Three properties, each of them load-bearing:
/// * **A frozen clock makes it a NO-OP.** `Time.freeze` exists so shipped examples are
///   deterministic; a `sleep` that really slept would make every example carrying one slow AND
///   wall-clock dependent, which is exactly what the frozen clock removes. A frozen program's
///   `sleep` therefore costs nothing on all three legs, and the PHP emission mirrors the check.
/// * **It is SIGINT-interruptible once the program has installed the handler** (it polled
///   `Runtime.isShuttingDown()`, or it serves; DEC-663 Q1 (c): the sleep itself does not install,
///   so a program that only sleeps dies on the first signal), by polling
///   [`crate::shutdown::signalled`] in short slices rather than one long `sleep`. A `--watch` loop is the reason DEC-487 exists, and a watch loop
///   you cannot Ctrl-C is worse than no sleep at all.
/// * **A non-positive duration returns immediately** rather than faulting — `Duration.minus` can
///   produce a negative, and "sleep until T" where T has passed is a no-op, not an error.
fn time_sleep(args: &[Value], _: &mut String) -> Result<Value, String> {
    let [d] = args else {
        return Err("Time.sleep expects (Duration)".into());
    };
    let Value::Instance(inst) = d else {
        return Err(format!(
            "Time.sleep expects a Duration, got {}",
            d.type_name()
        ));
    };
    let Some(Value::Int(ms)) = inst.get_field("ms") else {
        return Err("Time.sleep expects a Duration carrying an int `ms`".into());
    };
    if ms <= 0 || FROZEN.read().unwrap_or_else(|e| e.into_inner()).is_some() {
        return Ok(Value::Unit);
    }
    // Not a checkpoint (DEC-663 Q1 (c)): only `Runtime.isShuttingDown()` and `serve` install the
    // handler. The poll below still wakes the sleep early once one of them has.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms as u64);
    // 50 ms is the responsiveness/overhead trade: a Ctrl-C is noticed within one slice, and a
    // one-hour sleep costs 72 000 relaxed atomic loads, which is nothing.
    let slice = std::time::Duration::from_millis(50);
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        if crate::shutdown::signalled() {
            return Ok(Value::Unit);
        }
        std::thread::sleep(left.min(slice));
    }
    Ok(Value::Unit)
}

pub(crate) fn time_natives() -> Vec<NativeFn> {
    vec![
        NativeFn {
            module: "Core.Time",
            name: "sleep",
            // The injected `Duration` class (`cli::preludes`, TIME_PRELUDE) as a bare `Ty::Named`,
            // the same way `Core.Decimal` references `RoundingMode`.
            params: vec![Ty::Named("Duration".to_string(), vec![])],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(time_sleep),
            // `sleep`/`usleep` are core PHP, but neither is a faithful lift SOURCE: PHP's `sleep`
            // takes seconds and has no frozen-clock notion, so a lifted program would change
            // behaviour under `Time.freeze`.
            lift_from: &[],
            php: |a| format!("__phorj_sleep({}->ms)", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Time",
            name: "nowMilliseconds",
            params: vec![],
            ret: Ty::Int,
            pure: false,
            eval: NativeEval::Pure(time_now_millis),
            lift_from: &[],
            php: |_| "__phorj_now_millis()".to_string(),
        },
        NativeFn {
            module: "Core.Time",
            name: "freeze",
            params: vec![Ty::Int],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(time_freeze),
            lift_from: &[],
            php: |a| format!("__phorj_now_freeze({})", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Time",
            name: "unfreeze",
            params: vec![],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(time_unfreeze),
            lift_from: &[],
            php: |_| "__phorj_now_unfreeze()".to_string(),
        },
    ]
}

#[cfg(test)]
#[path = "time_tests.rs"]
mod tests;
