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
    run_src_limited(SRC, "main", leg, limit_kib)
}

/// Run `src` on `leg` under `ulimit -v` (KiB): (stdout, exit code, stderr).
fn run_src_limited(
    src: &str,
    tag: &str,
    leg: Option<&str>,
    limit_kib: u64,
) -> (String, i32, String) {
    let dir = std::env::temp_dir().join(format!("phorj-task-stack-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join(format!(
        "{tag}-{}.phg",
        leg.unwrap_or("vm").trim_start_matches('-')
    ));
    std::fs::write(&file, src).expect("write program");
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
    for leg in [None, Some("--no-jit"), Some("--tree-walker")] {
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

/// N small tasks, then a task recursing 3000 deep. Near the limit's edge, where the next stack is the one
/// refused, every task either gets the full stack or faults: a task on a smaller stack crashed the
/// tree-walker (SIGSEGV) while the VM printed (panel round 2 on TASK-STACK-MAP-PANIC). Sweeping N across
/// the edge, the two legs give the same output and exit code and neither crashes.
#[test]
fn near_the_limit_a_deep_task_gets_its_full_stack_or_faults_alike() {
    let (mut full, mut faulted) = (0, 0);
    for n in 20..=40 {
        let src = format!(
            "package Main;
import Core.Output;
import Core.List;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function square(int n): int {{ return n * n; }}
function rec(int n): int {{ if (n == 0) {{ return 0; }} return 1 + rec(n - 1); }}
#[Entry(kind: EntryKind.Cli)]
function main(): void {{
    mutable List<Task<int>> ts = new List<Task<int>>();
    for (int i in 1..={n}) {{ ts = List.append(ts, spawn square(i)); }}
    Output.printLine(\"spawned\");
    Task<int> d = spawn rec(3000);
    Output.printLine(\"deep {{d.join()}}\");
}}
"
        );
        let tag = format!("deep{n}");
        let vm = run_src_limited(&src, &tag, None, 8_000_000);
        let tw = run_src_limited(&src, &tag, Some("--tree-walker"), 8_000_000);
        for (name, (_, code, stderr)) in [("vm", &vm), ("tree-walker", &tw)] {
            assert!(
                *code == 0 || *code == 1,
                "n={n} {name}: exit {code}; stderr: {stderr}"
            );
        }
        assert_eq!((&vm.0, vm.1), (&tw.0, tw.1), "n={n}: the legs disagree");
        if vm.0.contains("deep 3000") {
            full += 1;
        } else if vm.1 == 1 {
            faulted += 1;
        }
    }
    // The sweep straddles the edge: some runs fit the deep task, some fault. Without both, every run
    // agrees trivially and the edge was never reached.
    assert!(
        full > 0 && faulted > 0,
        "the sweep missed the limit's edge: {full} runs fit, {faulted} faulted"
    );
}
