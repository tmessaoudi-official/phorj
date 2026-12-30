//! `Process.run` / `Process.runWith` — shell-free process execution (DEC-472).
//! `Process.which` — the PATH lookup that starts no process (DEC-658) — is in `which.rs`.
//!
//! **There is deliberately no string-to-shell form.** `Process.run("rm -rf " + dir)` cannot be
//! written, because `program` and `args` are separate and the argv vector is passed to the OS
//! directly: no shell parses it, so quoting, globbing and `;`/`&&`/backtick injection have nowhere
//! to happen. That is the ruling's first clause and the reason this surface exists at all.
//!
//! Surface ruled 2026-09-04: `run(program, args)` for the common case, `runWith(program, args,
//! options)` when timeout, cwd or env are needed — natives take a fixed parameter list, so the knobs
//! ride on an injected `ProcessOptions` class rather than on optional trailing arguments.
//!
//! **A killed child is never a result.** It has no meaningful exit code, and returning one in a
//! `ProcessResult` would make "we gave up" indistinguishable from "the program exited with that
//! status" — precisely the conflation DEC-503 removed from `Json.parse`. The child is killed at its
//! deadline, or when a captured stream passes its bound (DEC-654: 64 MiB by default,
//! `ProcessOptions.maxOutput`, `0` = no bound; `spawn.rs`). `runWith` then THROWS a `ProcessError`
//! (DEC-758), and so it does when the program cannot be started; a native cannot throw, so it is a
//! static method of the injected `Process` class (`process_prelude.rs`) over the native here, which
//! answers with a `ProcessOutcome`. Plain `run` faults (DEC-767): its caller set no limit, so its cap
//! is a safety net.
//!
//! Impure by construction (it observes and changes the world), so it is `pure: false` and its
//! examples are differential-quarantined like the rest of `Core.Process`.

use crate::native::*;
use crate::types::Ty;
use crate::value::{alloc, HKey, Instance, Value};
use std::rc::Rc;
use std::sync::Arc;

mod spawn;
mod which;
use spawn::{spawn_and_wait, End};

/// The default bound on each of a child's captured streams, in bytes (DEC-654): 64 MiB.
pub(crate) const DEFAULT_MAX_OUTPUT: i64 = 64 * 1024 * 1024;

/// Options read off a `ProcessOptions` instance; the plain `run` takes the defaults.
struct Opts {
    timeout_secs: i64,
    cwd: Option<String>,
    env: Vec<(String, String)>,
    /// Bytes per stream, `0` = no bound (DEC-654).
    max_output: i64,
    /// What the child reads on its standard input; `None` = an empty input (DEC-759).
    stdin: Option<Arc<[u8]>>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            timeout_secs: 0,
            cwd: None,
            env: Vec::new(),
            max_output: DEFAULT_MAX_OUTPUT,
            stdin: None,
        }
    }
}

/// Refuses a negative limit: `0` is how a program says "no limit" (DEC-878).
fn limit(name: &str, n: i64) -> Result<i64, String> {
    if n < 0 {
        return Err(format!(
            "Process.runWith: `{name}` must not be negative (0 means no limit)"
        ));
    }
    Ok(n)
}

fn opts_from(v: &Value) -> Result<Opts, String> {
    let Value::Instance(inst) = v else {
        return Err(format!(
            "Process.runWith expects a ProcessOptions, got {}",
            v.type_name()
        ));
    };
    let timeout_secs = match inst.get_field("timeout") {
        Some(Value::Int(n)) => limit("timeout", n)?,
        _ => 0,
    };
    let cwd = match inst.get_field("cwd") {
        Some(Value::Str(s)) => {
            alloc::admit::<Copies>(s.len())?;
            Some(s.to_string())
        }
        _ => None,
    };
    let mut env = Vec::new();
    if let Some(Value::Map(m)) = inst.get_field("env") {
        let size = |(k, v): (&HKey, &Value)| match (k, v) {
            (HKey::Str(k), Value::Str(v)) => k.len() + v.len() + 64,
            _ => 0,
        };
        alloc::admit::<Copies>(m.iter().map(|(k, v)| size((k, v))).sum())?;
        for (k, val) in m.iter() {
            if let (HKey::Str(k), Value::Str(v)) = (k, val) {
                env.push((k.to_string(), v.to_string()));
            }
        }
        // Deterministic order: a map's iteration order must not leak into the child's environment
        // in a way that differs between runs or between backends.
        env.sort();
    }
    let max_output = match inst.get_field("maxOutput") {
        Some(Value::Int(n)) => limit("maxOutput", n)?,
        _ => DEFAULT_MAX_OUTPUT,
    };
    let stdin = match inst.get_field("stdin") {
        Some(Value::Bytes(b)) => {
            alloc::admit::<u8>(b.len())?;
            Some(Arc::from(b.as_slice()))
        }
        _ => None,
    };
    Ok(Opts {
        stdin,
        timeout_secs,
        cwd,
        env,
        max_output,
    })
}

/// What a text for the child is held as: ours, and the one the system takes.
type Copies = [u8; 2];

fn strings(v: &Value, who: &str) -> Result<Vec<String>, String> {
    match v {
        Value::List(items) => {
            let size = |i: &Value| 32 + if let Value::Str(s) = i { s.len() } else { 0 };
            alloc::admit::<Copies>(items.iter().map(size).sum())?;
            items
                .iter()
                .map(|i| match i {
                    Value::Str(s) => Ok(s.to_string()),
                    other => Err(format!(
                        "{who}: every argument must be a string, got {}",
                        other.type_name()
                    )),
                })
                .collect()
        }
        other => Err(format!(
            "{who} expects a List<string>, got {}",
            other.type_name()
        )),
    }
}

/// What to say about a call that did not run to its end: the `ProcessOutcome` kind and the text, the
/// same on the PHP leg. `None` = the child ended by itself.
fn failure(who: &str, program: &str, o: &Opts, end: &End) -> Option<(i64, String)> {
    let stream = |i: &usize| ["stdout", "stderr"][*i];
    Some(match end {
        End::Done(_) => return None,
        End::NoStart(_) => (1, format!("{who}: cannot start `{program}`")),
        End::Timeout => (
            2,
            format!(
                "{who}: `{program}` exceeded its {}s timeout and was killed",
                o.timeout_secs
            ),
        ),
        End::Open => (
            2,
            format!(
                "{who}: `{program}` ended, but a process it started kept its output open past the \
                 {}s timeout",
                o.timeout_secs
            ),
        ),
        End::Stopped => (
            4,
            format!("{who}: `{program}` was killed because this program was asked to stop"),
        ),
        End::Over(i) => (
            3,
            format!(
                "{who}: `{program}` wrote more than {} bytes to {} and was killed (raise \
                 `maxOutput`, or set it to 0 for no limit)",
                o.max_output,
                stream(i)
            ),
        ),
    })
}

/// Captured bytes as text: what is not UTF-8 becomes U+FFFD.
fn text(b: Vec<u8>) -> Result<Value, String> {
    let text = match String::from_utf8(b) {
        Ok(text) => text,
        Err(e) => {
            alloc::admit::<[u8; 3]>(e.as_bytes().len())?; // each bad byte becomes three
            String::from_utf8_lossy(e.as_bytes()).into_owned()
        }
    };
    Ok(Value::Str(text.into()))
}

fn instance(class: &str, fields: Vec<(&str, Value)>) -> Value {
    let names: Vec<&str> = fields.iter().map(|(n, _)| *n).collect();
    let inst = Instance::new(
        class.into(),
        crate::value::ClassLayout::from_sorted_names(&names),
    );
    for (name, v) in fields {
        inst.set_field(name, v);
    }
    Value::Instance(Rc::new(inst))
}

fn n_run(args: &[Value], _: &mut String) -> Result<Value, String> {
    let [Value::Str(p), list] = args else {
        return Err("Process.run expects (string, List<string>)".into());
    };
    alloc::admit::<[u8; 4]>(p.len())?; // copies for the system and for a message
    let o = Opts::default();
    let (end, [out, err]) = spawn_and_wait(p, &strings(list, "Process.run")?, &o)?;
    match (&end, failure("Process.run", p, &o, &end)) {
        (End::Done(code), _) => Ok(instance(
            "ProcessResult",
            vec![
                ("stdout", text(out)?),
                ("stderr", text(err)?),
                ("exitCode", Value::Int(*code)),
            ],
        )),
        (End::NoStart(why), Some((_, m))) => Err(format!("{m} ({why})")),
        (_, Some((_, m))) => Err(m),
        (_, None) => Err("Process.run: the call ended without a result (internal error)".into()),
    }
}

/// `Core.Native.Process.runWith` — the whole answer in one `ProcessOutcome`; the prelude's
/// `Process.runWith` turns it into a `ProcessResult` or a thrown `ProcessError`.
fn n_run_with(args: &[Value], _: &mut String) -> Result<Value, String> {
    let [Value::Str(p), list, opts] = args else {
        return Err("Process.runWith expects (string, List<string>, ProcessOptions)".into());
    };
    alloc::admit::<[u8; 4]>(p.len())?;
    let o = opts_from(opts)?;
    let (end, [out, err]) = spawn_and_wait(p, &strings(list, "Process.runWith")?, &o)?;
    let (kind, message) = failure("Process.runWith", p, &o, &end).unwrap_or_default();
    let code = if let End::Done(c) = end { c } else { -1 };
    Ok(instance(
        "ProcessOutcome",
        vec![
            ("kind", Value::Int(kind)),
            ("message", Value::Str(message.into())),
            ("stdout", text(out)?),
            ("stderr", text(err)?),
            ("exitCode", Value::Int(code)),
        ],
    ))
}

pub(super) fn process_run_natives() -> Vec<NativeFn> {
    let result = || Ty::Named("ProcessResult".to_string(), vec![]);
    vec![
        NativeFn {
            module: "Core.Process",
            name: "run",
            params: vec![Ty::String, Ty::List(Box::new(Ty::String))],
            ret: result(),
            pure: false,
            eval: NativeEval::Pure(n_run),
            // No lift: PHP's `exec`/`shell_exec`/`system` all take a SHELL STRING, which is exactly
            // the form DEC-472 refuses. Lifting one onto this would reintroduce the injection
            // surface under a safe-looking name.
            lift_from: &[],
            php: |a| {
                format!(
                    "new ProcessResult(...__phorj_proc_result(__phorj_proc_run(\"Process.run\", {}, {}, null)))",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.Native.Process",
            name: "runWith",
            params: vec![
                Ty::String,
                Ty::List(Box::new(Ty::String)),
                Ty::Named("ProcessOptions".to_string(), vec![]),
            ],
            ret: Ty::Named("ProcessOutcome".to_string(), vec![]),
            pure: false,
            eval: NativeEval::Pure(n_run_with),
            lift_from: &[],
            php: |a| {
                format!(
                    // The options go over ONCE and the helper reads their fields: pasting the
                    // expression per field ran a side effect in it once per field on this leg.
                    "new ProcessOutcome(...__phorj_proc_run(\"Process.runWith\", {}, {}, {}))",
                    parg(a, 0),
                    parg(a, 1),
                    parg(a, 2)
                )
            },
        },
        NativeFn {
            module: "Core.Process",
            name: "which",
            params: vec![Ty::String],
            ret: Ty::Optional(Box::new(Ty::String)),
            // It reads PATH and the file system, so its answer depends on the machine.
            pure: false,
            eval: NativeEval::Pure(which::n_which),
            // No lift: PHP has no PATH lookup builtin to lift from.
            lift_from: &[],
            php: |a| format!("__phorj_proc_which({})", parg(a, 0)),
        },
    ]
}

#[cfg(test)]
mod tests;
