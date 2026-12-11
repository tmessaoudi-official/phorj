//! `Core.Runtime` — process introspection for MANUAL benchmarking (M-DOGFOOD W1).
//!
//! These read the live process — a monotonic high-resolution clock and resident memory — so they
//! are inherently NON-DETERMINISTIC and marked `pure: false`. A program importing `Core.Runtime` is
//! therefore QUARANTINED from the byte-identity differential (exactly like `Core.Time` /
//! `Core.Process`): its output varies per run, so it cannot be a gated example. This is the
//! sanctioned "roll your own benchmark harness" seam that complements the external
//! `phg benchmark --vs-php` — the user asked to time and measure memory from inside a program, and this
//! is how without breaking the `interp ≡ VM ≡ PHP` spine (quarantine, not identity).
//!
//! PHP emission is best-effort-EQUIVALENT, not byte-identical (the quarantine makes identity moot):
//! `monotonicNanos → hrtime(true)`, `memoryBytes → memory_get_usage(true)`, `peakMemoryBytes →
//! memory_get_peak_usage(true)`, `resetPeakMemory → memory_reset_peak_usage()` (PHP 8.2+).
//!
//! Memory sampling is Linux-only (`/proc/self/status`, via `crate::mem`); on a platform where it is
//! unavailable the byte counters return `0` (documented — never a panic).

use super::*;
use crate::types::Ty;
use crate::value::Value;
use std::sync::OnceLock;
use std::time::Instant;

/// Process-start reference for the monotonic clock. `monotonicNanos()` returns nanoseconds elapsed
/// since this point — monotonic and immune to wall-clock adjustments (unlike `Core.Time`). Lazily
/// initialized on first read (`Instant::now()` cannot run at `const` init).
fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

fn runtime_monotonic_nanos(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => {
            let ns = start().elapsed().as_nanos();
            Ok(Value::Int(i64::try_from(ns).unwrap_or(i64::MAX)))
        }
        _ => Err("Runtime.monotonicNanos expects ()".into()),
    }
}

/// Current resident set size in bytes (`0` if the platform can't sample it).
fn runtime_memory_bytes(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => Ok(Value::Int(kb_to_bytes(crate::mem::current_rss_kb()))),
        _ => Err("Runtime.memoryBytes expects ()".into()),
    }
}

/// Peak resident set size in bytes since process start (or the last `resetPeakMemory`).
fn runtime_peak_memory_bytes(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => Ok(Value::Int(kb_to_bytes(crate::mem::peak_rss_kb()))),
        _ => Err("Runtime.peakMemoryBytes expects ()".into()),
    }
}

fn runtime_reset_peak_memory(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [] => {
            crate::mem::reset_peak_rss();
            Ok(Value::Unit)
        }
        _ => Err("Runtime.resetPeakMemory expects ()".into()),
    }
}

/// KiB → bytes, saturating; `None` (unsampleable platform) → `0`. Never panics (EV-7).
fn kb_to_bytes(kb: Option<u64>) -> i64 {
    kb.map(|kb| i64::try_from(kb.saturating_mul(1024)).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// `Runtime.exit(code)` — emits the clean-exit sentinel the backend run loops intercept
/// (`chunk::EXIT_SENTINEL_PREFIX` → a normal `(stdout, code)` completion on the Batch-1-B channel).
fn runtime_exit(args: &[Value], _out: &mut String) -> Result<Value, String> {
    match args {
        [Value::Int(code)] => Err(format!("{}{code}", crate::chunk::EXIT_SENTINEL_PREFIX)),
        _ => Err("Core.Runtime.exit expects (int code)".into()),
    }
}

/// The `Core.Runtime` registry entries. All `pure: false` — they read the live process, so a program
/// that imports this module is quarantined from the byte-identity differential (see the module docs).
/// `Runtime.onShutdown(fn)` — push the closure onto this thread's handler list.
fn runtime_on_shutdown(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [f @ Value::Closure(_)] => {
            crate::shutdown::register(f.clone());
            Ok(Value::Unit)
        }
        _ => Err("Runtime.onShutdown expects (function)".into()),
    }
}

/// `Runtime.isShuttingDown()` — has a signal asked the process to stop?
fn runtime_is_shutting_down(args: &[Value], _: &mut String) -> Result<Value, String> {
    if args.is_empty() {
        crate::shutdown::install();
        Ok(Value::Bool(crate::shutdown::signalled()))
    } else {
        Err("Runtime.isShuttingDown expects ()".into())
    }
}

pub(crate) fn runtime_natives() -> Vec<NativeFn> {
    vec![
        // `Runtime.exit(code)` (DEC-238 slice 2) — CLEAN deliberate termination: no trace, no error
        // framing, stdout flushed, the given process exit code. Distinct from `panic` (a FAULT with a
        // stack trace — bugs) and from `main`'s `return n` (structured completion). PHP-faithful
        // (`exit($code)`). NOTE: exit is IMMEDIATE — enclosing `finally` blocks do not run (the PHP
        // `exit()` semantic; documented in explain + FEATURES).
        NativeFn {
            module: "Core.Runtime",
            name: "exit",
            params: vec![Ty::Int],
            ret: Ty::Never,
            pure: false,
            eval: NativeEval::Pure(runtime_exit),
            lift_from: &[],
            php: |a| {
                format!(
                    "exit((int) {})",
                    a.first().cloned().unwrap_or_else(|| "0".into())
                )
            },
        },
        // `Runtime.onShutdown(fn)` (DEC-204, shape DEC-497) — register a zero-arg closure to run when
        // the program finishes. Registration only; the RUNNING happens where each backend still has
        // its call machinery in scope (after `main` returns, and inside `Runtime.exit`), because a
        // native body has no invoker of its own and a signal handler cannot run phorj code at all.
        NativeFn {
            module: "Core.Runtime",
            name: "onShutdown",
            params: vec![Ty::Function(vec![], Box::new(Ty::Void), Vec::new())],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(runtime_on_shutdown),
            // PHP's `register_shutdown_function` is core (no ini extension) and is the faithful
            // mapping for the normal-exit half — which is the whole half the oracle can test.
            lift_from: &["register_shutdown_function"],
            php: |a| format!("register_shutdown_function({})", parg(a, 0)),
        },
        // `Runtime.isShuttingDown()` (developer-ruled 2026-09-04) — the cooperating half of DEC-497.
        // Without it a `while (true) { …; Time.sleep(…) }` watch loop wakes early on Ctrl-C and then
        // loops forever, so `onShutdown` could never fire for the exact case DEC-487 was built for.
        NativeFn {
            module: "Core.Runtime",
            name: "isShuttingDown",
            params: vec![],
            ret: Ty::Bool,
            pure: false,
            eval: NativeEval::Pure(runtime_is_shutting_down),
            lift_from: &[],
            // Always `false` on the PHP leg, and that is CORRECT rather than a stub: PHP has no flag
            // to read without `pcntl`, so a loop transpiled to PHP simply never observes a shutdown.
            // Same disclosed divergence as `Time.sleep` (DEC-497) — a frozen/unsignalled program,
            // which is every program the oracle can express, agrees byte-for-byte.
            php: |_| "false".to_string(),
        },
        NativeFn {
            module: "Core.Runtime",
            name: "monotonicNanos",
            params: vec![],
            ret: Ty::Int,
            pure: false,
            eval: NativeEval::Pure(runtime_monotonic_nanos),
            lift_from: &[],
            php: |_| "hrtime(true)".to_string(),
        },
        NativeFn {
            module: "Core.Runtime",
            name: "memoryBytes",
            params: vec![],
            ret: Ty::Int,
            pure: false,
            eval: NativeEval::Pure(runtime_memory_bytes),
            lift_from: &[],
            php: |_| "memory_get_usage(true)".to_string(),
        },
        NativeFn {
            module: "Core.Runtime",
            name: "peakMemoryBytes",
            params: vec![],
            ret: Ty::Int,
            pure: false,
            eval: NativeEval::Pure(runtime_peak_memory_bytes),
            lift_from: &[],
            php: |_| "memory_get_peak_usage(true)".to_string(),
        },
        NativeFn {
            module: "Core.Runtime",
            name: "resetPeakMemory",
            params: vec![],
            ret: Ty::Void,
            pure: false,
            eval: NativeEval::Pure(runtime_reset_peak_memory),
            lift_from: &[],
            php: |_| "memory_reset_peak_usage()".to_string(),
        },
    ]
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
