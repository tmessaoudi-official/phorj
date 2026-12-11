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
//! **A timeout FAULTS rather than returning a result.** A killed process has no meaningful exit
//! code, and returning one in a `ProcessResult` would make "we gave up" indistinguishable from "the
//! program exited with that status" — precisely the conflation DEC-503 removed from `Json.parse`.
//! The process is killed first, then the call faults. **So does too much output** (DEC-654):
//! each captured stream is bounded, 64 MiB by default (`ProcessOptions.maxOutput`, `0` = no bound),
//! and a child that writes past it is killed and the call faults (`spawn.rs`).
//!
//! Impure by construction (it observes and changes the world), so it is `pure: false` and its
//! examples are differential-quarantined like the rest of `Core.Process`.

use crate::native::*;
use crate::types::Ty;
use crate::value::{HKey, Instance, Value};
use std::rc::Rc;

mod spawn;
mod which;
use spawn::spawn_and_wait;

/// The default bound on each of a child's captured streams, in bytes (DEC-654): 64 MiB.
pub(crate) const DEFAULT_MAX_OUTPUT: i64 = 64 * 1024 * 1024;

/// Options read off a `ProcessOptions` instance; the plain `run` takes the defaults.
struct Opts {
    timeout_secs: i64,
    cwd: Option<String>,
    env: Vec<(String, String)>,
    /// Bytes per stream, `<= 0` = no bound (DEC-654).
    max_output: i64,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            timeout_secs: 0,
            cwd: None,
            env: Vec::new(),
            max_output: DEFAULT_MAX_OUTPUT,
        }
    }
}

fn opts_from(v: &Value) -> Result<Opts, String> {
    let Value::Instance(inst) = v else {
        return Err(format!(
            "Process.runWith expects a ProcessOptions, got {}",
            v.type_name()
        ));
    };
    let timeout_secs = match inst.get_field("timeout") {
        Some(Value::Int(n)) => n,
        _ => 0,
    };
    let cwd = match inst.get_field("cwd") {
        Some(Value::Str(s)) => Some(s.to_string()),
        _ => None,
    };
    let mut env = Vec::new();
    if let Some(Value::Map(m)) = inst.get_field("env") {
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
        Some(Value::Int(n)) => n,
        _ => DEFAULT_MAX_OUTPUT,
    };
    Ok(Opts {
        timeout_secs,
        cwd,
        env,
        max_output,
    })
}

fn strings(v: &Value, who: &str) -> Result<Vec<String>, String> {
    match v {
        Value::List(items) => items
            .iter()
            .map(|i| match i {
                Value::Str(s) => Ok(s.to_string()),
                other => Err(format!(
                    "{who}: every argument must be a string, got {}",
                    other.type_name()
                )),
            })
            .collect(),
        other => Err(format!(
            "{who} expects a List<string>, got {}",
            other.type_name()
        )),
    }
}

fn result_value(stdout: String, stderr: String, code: i64) -> Value {
    let inst = Instance::new(
        "ProcessResult".into(),
        crate::value::ClassLayout::from_sorted_names(&["exitCode", "stderr", "stdout"]),
    );
    inst.set_field("stdout", Value::Str(stdout.into()));
    inst.set_field("stderr", Value::Str(stderr.into()));
    inst.set_field("exitCode", Value::Int(code));
    Value::Instance(Rc::new(inst))
}

fn n_run(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(p), list] => spawn_and_wait(
            "Process.run",
            p,
            &strings(list, "Process.run")?,
            &Opts::default(),
        ),
        _ => Err("Process.run expects (string, List<string>)".into()),
    }
}

fn n_run_with(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(p), list, opts] => {
            let o = opts_from(opts)?;
            spawn_and_wait("Process.runWith", p, &strings(list, "Process.runWith")?, &o)
        }
        _ => Err("Process.runWith expects (string, List<string>, ProcessOptions)".into()),
    }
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
                    "new ProcessResult(...__phorj_proc_run(\"Process.run\", {}, {}, null))",
                    parg(a, 0),
                    parg(a, 1)
                )
            },
        },
        NativeFn {
            module: "Core.Process",
            name: "runWith",
            params: vec![
                Ty::String,
                Ty::List(Box::new(Ty::String)),
                Ty::Named("ProcessOptions".to_string(), vec![]),
            ],
            ret: result(),
            pure: false,
            eval: NativeEval::Pure(n_run_with),
            lift_from: &[],
            php: |a| {
                format!(
                    // The options go over ONCE and the helper reads their fields: pasting the
                    // expression per field ran a side effect in it once per field on this leg.
                    "new ProcessResult(...__phorj_proc_run(\"Process.runWith\", {}, {}, {}))",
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
