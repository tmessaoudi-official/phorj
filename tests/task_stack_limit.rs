//! A green task's native stack is a 256 MiB reservation (`src/green/coro.rs`, `TASK_STACK`), so an
//! address-space limit refuses it after a few dozen live tasks. That must end the program with a clean
//! runtime fault on both native legs (the PHP leg is excluded for concurrency, Invariant 14), never a
//! panic: corosensei's `Coroutine::new` panicked when its stack could not be mapped (exit 101).

#![cfg(all(unix, not(target_arch = "wasm32")))]

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// 400 live tasks: far more 256 MiB stacks than an 8 GB address space holds.
const SRC: &str = "package Main;
import Core.Output;
import Core.List;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function square(int n): int { return n * n; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(\"before\");
    mutable List<Task<int>> ts = new List<Task<int>>();
    for (int i in 1..=400) {
        ts = List.append(ts, spawn square(i));
    }
    mutable int s = 0;
    for (Task<int> t in ts) { s = s + t.join(); }
    Output.printLine(\"sum {s}\");
}
";

/// Run `SRC` on `leg` under `ulimit -v` (KiB): (stdout, exit code, stderr).
fn run_limited(leg: Option<&str>, limit_kib: u64) -> (String, i32, String) {
    let dir = std::env::temp_dir().join(format!("phorj-task-stack-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join(format!(
        "main-{}.phg",
        leg.unwrap_or("vm").trim_start_matches('-')
    ));
    std::fs::write(&file, SRC).expect("write program");
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!("ulimit -v {limit_kib} && exec \"$0\" \"$@\""))
        .arg(BIN)
        .arg("run");
    if let Some(flag) = leg {
        cmd.arg(flag);
    }
    let out = cmd.arg(&file).output().expect("run phg");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_task_stack_an_address_space_limit_refuses_is_a_clean_fault_on_both_legs() {
    for leg in [None, Some("--tree-walker")] {
        let (stdout, code, stderr) = run_limited(leg, 8_000_000);
        let name = leg.unwrap_or("vm");
        assert_eq!(code, 1, "{name}: exit code; stderr: {stderr}");
        assert!(
            stderr.contains("cannot start a task: out of memory") && !stderr.contains("panicked"),
            "{name}: {stderr}"
        );
        assert_eq!(
            stdout, "before\n",
            "{name}: output before the fault is kept"
        );
    }
}
