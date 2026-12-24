//! `Core.Process` / `Core.Environment` — the ambient-environment natives (M-Batteries kickoff,
//! `docs/specs/2026-06-25-process-io-quarantine-seam-design.md`).
//!
//! These are the first `pure: false` natives: their results depend on the *process* (its argv / env
//! vars), not the program text. So a program that calls one is **quarantined** from the byte-identity
//! differential — the PHP leg runs in a separate process whose argv/env need not match the Rust
//! process, and the output isn't a fixed golden (it depends on the machine). They are tested
//! separately under a controlled environment in `tests/process.rs`, with a walkthrough (not a gated
//! example) under `examples/process/`.
//!
//! - `Core.Process.arguments() -> List<string>` — program arguments (everything after `phg run f.phg --`).
//! - `Core.Environment.get(name) -> string?` — one environment variable, or `null` if unset.
//! - `Core.Environment.all() -> Map<string, string>` — every environment variable, **sorted by key** (Q4) so
//!   the result is stable (OS iteration order is not).

use super::*;
use crate::types::Ty;
use crate::value::{HKey, Value};
use std::rc::Rc;
use std::sync::RwLock;

/// Program arguments visible to `Core.Process.arguments()`. A process global because a `phg run` is one
/// program in one process (Q3-b): the CLI populates it from the `--`-terminated tail before running,
/// a standalone built binary from the real `argv`, and `tests/process.rs` directly. `RwLock` (not
/// `OnceLock`) so tests can set it per-case.
static PROCESS_ARGS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Set the arguments returned by `Core.Process.arguments()`. Called before running a program.
pub fn set_process_args(args: Vec<String>) {
    if let Ok(mut g) = PROCESS_ARGS.write() {
        *g = args;
    }
}

fn process_args(_args: &[Value], _: &mut String) -> Result<Value, String> {
    let items = PROCESS_ARGS
        .read()
        .map(|g| {
            g.iter()
                .map(|s| Value::Str(s.as_str().into()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(Value::List(Rc::new(items)))
}

/// The current process args as a `Value::List<string>` — the value `Core.Process.arguments()` returns and
/// the value bound to `main`'s optional `List<string>` parameter (Batch-1 B). Single-sourced through
/// [`process_args`] so both surfaces stay identical.
pub fn process_args_value() -> Value {
    process_args(&[], &mut String::new()).unwrap_or_else(|_| Value::List(Rc::new(Vec::new())))
}

fn env_get(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        // An unset variable is `null` (string?); composes with `??` / if-let like any optional.
        [Value::Str(name)] => {
            Ok(std::env::var(name.as_str()).map_or(Value::Null, |v| Value::Str(v.into())))
        }
        _ => Err("Environment.get expects (string)".into()),
    }
}

fn env_all(_args: &[Value], _: &mut String) -> Result<Value, String> {
    // Sorted by key (Q4): OS env iteration order is unspecified, so a stable order makes the result
    // deterministic within the Rust backends (these are quarantined from the PHP oracle anyway).
    // A key or value that is not UTF-8 is left out (R9-G-2): `std::env::vars()` panicked on it, and
    // `get` already answers `null` for such a variable, so `all()` and `get()` agree on every key.
    // Whether to read it lossily instead is DEC-590 (PENDING).
    let mut pairs: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let map: Vec<(HKey, Value)> = pairs
        .into_iter()
        .map(|(k, v)| (HKey::Str(k.into()), Value::Str(v.into())))
        .collect();
    Ok(Value::Map(Rc::new(map.into())))
}

/// The PHP expression for the program's arguments, shared by `Process.arguments()`'s twin and the entry-point
/// bootstrap (`main(List<string>)`) so the two never read different variables. `$GLOBALS['argv']`, not `$argv`:
/// a PHP function does not see the global `$argv`, so the twin returned `[]` inside any function
/// (PROCESS-ARGS-PHP-SCOPE).
pub const PHP_PROGRAM_ARGS: &str = "array_slice($GLOBALS['argv'] ?? [], 1)";

/// The process's current directory, as the OS names it (DEC-743). A directory that can no longer be
/// read (removed while the process stands in it) or is not UTF-8 is a fault on every leg; whether it
/// should be a typed error instead is PENDING (DEC-748).
fn working_directory(_args: &[Value], _: &mut String) -> Result<Value, String> {
    let dir = std::env::current_dir().map_err(|e| {
        format!("Process.workingDirectory: the working directory cannot be read: {e}")
    })?;
    dir.into_os_string()
        .into_string()
        .map(|s| Value::Str(s.into()))
        .map_err(|_| "Process.workingDirectory: the working directory is not UTF-8".to_string())
}

/// The PHP twin of [`working_directory`]: `getcwd()` answers `false` when the directory cannot be read,
/// and a name that is not UTF-8 is refused as the native leg refuses it. A thread-safe (ZTS) PHP, as the
/// official `php:8.6-cli` image is, keeps its own copy of the directory and answers `"/"` instead of
/// `false` when it could not read it at start: there, a `"/"` that `/proc/self/cwd` contradicts (it reads
/// `… (deleted)`) is refused too. Off Linux there is no `/proc`, and `"/"` is taken as it is.
const PHP_WORKING_DIRECTORY: &str = "((($__phorj_cwd = getcwd()) !== false \
     && ($__phorj_cwd !== '/' || ($__phorj_cwdl = @readlink('/proc/self/cwd')) === false || $__phorj_cwdl === '/') \
     && preg_match('//u', $__phorj_cwd)) \
     ? $__phorj_cwd : throw new \\Error('Process.workingDirectory: the working directory cannot be read'))";

pub(crate) fn process_natives() -> Vec<NativeFn> {
    vec![
        NativeFn {
            module: "Core.Process",
            name: "arguments",
            params: vec![],
            ret: Ty::List(Box::new(Ty::String)),
            pure: false,
            eval: NativeEval::Pure(process_args),
            // PHP: the args after the script name (`$GLOBALS['argv']`, set under the CLI SAPI).
            lift_from: &[],
            php: |_| PHP_PROGRAM_ARGS.to_string(),
        },
        NativeFn {
            module: "Core.Process",
            name: "workingDirectory",
            params: vec![],
            ret: Ty::String,
            // It reads the process's state, so its answer depends on where the program runs.
            pure: false,
            eval: NativeEval::Pure(working_directory),
            lift_from: &["getcwd"],
            php: |_| PHP_WORKING_DIRECTORY.to_string(),
        },
        NativeFn {
            module: "Core.Environment",
            name: "get",
            params: vec![Ty::String],
            ret: Ty::Optional(Box::new(Ty::String)),
            pure: false,
            // `getenv` returns `false` when unset → coerce to `null`; a name holding a NUL byte names no
            // variable on the native legs, where `getenv` would throw `ValueError`. The arg is single-evaluated via
            // an assignment-expression temp (`$__phorj_env`), which Phorj variables never collide with.
            eval: NativeEval::Pure(env_get),
            lift_from: &[],
            php: |a| {
                format!(
                    "((str_contains($__phorj_env = {}, \"\\0\") || ($__phorj_env = getenv($__phorj_env)) === false) ? null : $__phorj_env)",
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.Environment",
            name: "all",
            params: vec![],
            ret: Ty::Map(Box::new(Ty::String), Box::new(Ty::String)),
            pure: false,
            eval: NativeEval::Pure(env_all),
            // `getenv()` (no arg) returns all vars as an assoc array (PHP 7.1+); `ksort` matches the
            // sorted-by-key Rust result.
            lift_from: &[],
            php: |_| "(function(){$e=getenv();ksort($e);return $e;})()".to_string(),
        },
    ]
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
