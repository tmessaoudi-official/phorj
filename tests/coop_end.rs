//! How a program that uses concurrency ENDS, on the shipped binary, on both native legs (the PHP leg
//! is excluded for concurrency, Invariant 14): `Runtime.exit` from any task is a clean exit with its
//! code, and the `Runtime.onShutdown` handlers run however the program ended (DEC-204, DEC-497), as
//! they do in a program without `spawn`.
//!
//! Each case pins literal stdout, exit code and stderr per leg: before the fix both legs agreed on
//! the wrong behaviour (`runtime error: __phorj_exit__:3`, exit 1, no handler), so a test that only
//! compared the legs would have passed.

use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

const HEAD: &str = "package Main;
import Core.Output;
import Core.Runtime;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
";

/// Run `src` on `leg` (`None` = the VM, `Some("--tree-walker")`): (stdout, exit code, stderr).
fn run(tag: &str, src: &str, leg: Option<&str>) -> (String, i32, String) {
    let dir = std::env::temp_dir().join(format!("phorj-coop-end-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("main.phg");
    std::fs::write(&file, format!("{HEAD}{src}")).expect("write program");
    let mut cmd = Command::new(BIN);
    cmd.arg("run");
    if let Some(flag) = leg {
        cmd.arg(flag);
    }
    let out = cmd.arg(&file).output().expect("run phg");
    let _ = std::fs::remove_dir_all(&dir);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status
            .code()
            .expect("phg exits with a code, not a signal"),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Both legs print `stdout`, exit `code`, never leak the exit sentinel and never panic.
fn both_legs(tag: &str, src: &str, stdout: &str, code: i32) -> [String; 2] {
    [None, Some("--tree-walker")].map(|leg| {
        let (out, rc, err) = run(tag, src, leg);
        let name = leg.unwrap_or("vm");
        assert_eq!(out, stdout, "{tag} stdout on {name}\nstderr: {err}");
        assert_eq!(rc, code, "{tag} exit code on {name}\nstderr: {err}");
        assert!(
            !err.contains("__phorj_exit__"),
            "{tag} leaked the sentinel on {name}: {err}"
        );
        assert!(!err.contains("panicked"), "{tag} panicked on {name}: {err}");
        err
    })
}

#[test]
fn shutdown_handlers_run_after_a_concurrent_main() {
    let src = r#"function work(int n): int { Output.printLine("work {n}"); return n; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Runtime.onShutdown(function() => Output.printLine("cleanup ran"));
    Task<int> t = spawn work(1);
    Output.printLine("joined {t.join()}");
}
"#;
    both_legs("shut", src, "work 1\njoined 1\ncleanup ran\n", 0);
}

#[test]
fn exit_in_a_spawned_task_ends_the_program_with_its_code() {
    let src = r#"function work(int n): int {
    Output.printLine("work {n}");
    if (n > 0) { Runtime.exit(3); }
    return n;
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Runtime.onShutdown(function() => Output.printLine("cleanup ran"));
    Task<int> t = spawn work(1);
    Output.printLine("joined {t.join()}");
}
"#;
    for err in both_legs("exitspawn", src, "work 1\ncleanup ran\n", 3) {
        assert_eq!(err, "", "a clean exit prints nothing on stderr");
    }
}

#[test]
fn exit_in_main_ends_the_program_before_a_pending_task_runs() {
    let src = r#"function work(int n): int { Output.printLine("work {n}"); return n; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Task<int> t = spawn work(1);
    Output.printLine("before");
    Runtime.exit(4);
}
"#;
    both_legs("exitmain", src, "before\n", 4);
}

/// A task spawns a child and exits in the same resume: the child is registered but has not run. It
/// must not run after the exit, not even while the handlers run (they drive the scheduler again).
#[test]
fn a_task_spawned_just_before_an_exit_never_runs() {
    let src = r#"function child(int n): int { Output.printLine("child ran"); return n; }
function outer(int n): int {
    Task<int> c = spawn child(n);
    Output.printLine("outer");
    if (n > 0) { Runtime.exit(5); }
    return c.join();
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Runtime.onShutdown(function() => Output.printLine("cleanup ran"));
    Task<int> t = spawn outer(1);
    Output.printLine("joined {t.join()}");
}
"#;
    both_legs("abandon", src, "outer\ncleanup ran\n", 5);
}

#[test]
fn shutdown_handlers_run_after_a_task_faults() {
    let src = r#"function work(int n): int { return 10 / n; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Runtime.onShutdown(function() => Output.printLine("cleanup ran"));
    Task<int> t = spawn work(0);
    Output.printLine("joined {t.join()}");
}
"#;
    for err in both_legs("fault", src, "cleanup ran\n", 1) {
        assert!(
            err.contains("division by zero"),
            "the fault is still reported: {err}"
        );
    }
}

/// A handler that blocks forever is reported like a faulting handler; the program's own result stands.
#[test]
fn a_handler_that_deadlocks_is_reported_and_the_exit_code_stands() {
    let src = r#"function work(int n): int { return n; }
#[Entry(kind: EntryKind.Cli)] function main(): int {
    Channel<int> ch = Channel.create();
    Runtime.onShutdown(function() => Output.printLine("got {ch.receive()}"));
    Task<int> t = spawn work(2);
    Output.printLine("joined {t.join()}");
    return 6;
}
"#;
    for err in both_legs("handlerdeadlock", src, "joined 2\n", 6) {
        assert!(
            err.contains("Runtime.onShutdown") && err.contains("deadlock"),
            "the handler's deadlock is reported: {err}"
        );
    }
}

/// Every handler runs even when an earlier one blocks forever, as on the synchronous paths: each
/// handler is its own task, so the first one's deadlock does not drop the second. A handler that
/// never finishes counts as a faulted one, so the program exits 1.
#[test]
fn a_blocked_handler_does_not_stop_the_next_one() {
    let src = r#"function work(int n): int { return n; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Channel<int> ch = Channel.create();
    Runtime.onShutdown(function() => Output.printLine("got {ch.receive()}"));
    Runtime.onShutdown(function() => Output.printLine("second ran"));
    Task<int> t = spawn work(2);
    Output.printLine("joined {t.join()}");
}
"#;
    for err in both_legs("twohandlers", src, "joined 2\nsecond ran\n", 1) {
        assert!(
            err.contains("deadlock"),
            "the first handler's deadlock is reported: {err}"
        );
    }
}

/// PER-TASK-STATICS: every task of a run reads and writes ONE set of statics. Before the fix each task
/// built its own engine with its own copy, so both legs printed `task sees 5` and `main sees 10`.
#[test]
fn every_task_shares_the_statics_of_the_run() {
    let src = r#"class Counter { public static mutable int n = 0; }
function inner(int k): int { Counter.n = Counter.n + k; Output.printLine("inner sees {Counter.n}"); return k; }
function outer(int k): int {
    Counter.n = Counter.n + k;
    Output.printLine("outer sees {Counter.n}");
    Task<int> t = spawn inner(100);
    return t.join();
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Counter.n = 10;
    Task<int> t = spawn outer(5);
    int r = t.join();
    Output.printLine("main sees {Counter.n}");
}
"#;
    both_legs(
        "sharedstatics",
        src,
        "outer sees 15\ninner sees 115\nmain sees 115\n",
        0,
    );
}

/// A computed initializer runs once, before `main`, and a spawned task reads its value (it read
/// `unit`, a value that is not an `int`).
#[test]
fn a_computed_static_is_initialised_once_for_every_task() {
    let src = r#"function seed(): int { Output.printLine("seed ran"); return 7; }
class Cfg { public static int n = seed(); }
function read(int k): int { Output.printLine("task sees {Cfg.n + k}"); return k; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("main sees {Cfg.n}");
    Task<int> t = spawn read(1);
    int r = t.join();
}
"#;
    both_legs(
        "computedstatic",
        src,
        "seed ran\nmain sees 7\ntask sees 8\n",
        0,
    );
}

/// A shutdown handler of a concurrent program sees what the program wrote, as without `spawn`.
#[test]
fn a_shutdown_handler_reads_the_statics_the_program_wrote() {
    let src = r#"class Counter { public static mutable int n = 0; }
function work(int k): int { Counter.n = Counter.n + k; return k; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Runtime.onShutdown(function() => Output.printLine("handler sees {Counter.n}"));
    Counter.n = 10;
    Task<int> t = spawn work(1);
    int r = t.join();
}
"#;
    both_legs("handlerstatic", src, "handler sees 11\n", 0);
}

/// A literal initializer is in place for `main` and for every task without any write first (the
/// statics `main`'s engine collected seed the run's store).
#[test]
fn a_literal_static_reads_its_initial_value_in_every_task() {
    let src = r#"class Cfg { public static int base = 40; }
function read(int k): int { Output.printLine("task sees {Cfg.base + k}"); return k; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("main sees {Cfg.base}");
    Task<int> t = spawn read(2);
    int r = t.join();
}
"#;
    both_legs("literalstatic", src, "main sees 40\ntask sees 42\n", 0);
}

/// `spawn` of a method, a static method and a closure value: each runs as a task, after the statement
/// that follows the last `spawn`, and `join` gives its result. It used to queue an id no executor owned,
/// and the scheduler panicked on it (SPAWN-NON-FUNCTION-PANICS); then it ran at once, inside the
/// spawning task (SPAWN-METHOD-RUNS-INLINE; `src/cli/tests/spawn_calls.rs` has every form).
#[test]
fn spawning_a_method_or_a_closure_runs_it_as_a_task() {
    let src = r#"class A {
    constructor() {}
    function up(int n): int { Output.printLine("up {n}"); return n + 1; }
    static function twice(int n): int { Output.printLine("twice {n}"); return n * 2; }
}
function work(int n): int { return n; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    A a = new A();
    (int) => int neg = function(int n): int { return 0 - n; };
    Task<int> t = spawn a.up(1);
    Task<int> s = spawn A.twice(4);
    Task<int> c = spawn neg(3);
    Task<int> w = spawn work(5);
    Output.printLine("all started");
    Output.printLine("{t.join()} {s.join()} {c.join()} {w.join()}");
}
"#;
    both_legs(
        "spawnmethod",
        src,
        "all started\nup 1\ntwice 4\n2 8 -3 5\n",
        0,
    );
}

/// A task that waits inside `Output.capture`: what it captured so far stays captured, and what the
/// program printed before goes out in order. It used to hand the captured text to the scheduler and
/// panic when the capture ended (CAPTURE-WITH-TASK-PANICS).
#[test]
fn a_capture_that_waits_for_a_task_keeps_its_text() {
    let src = r#"function put(Channel<int> c): int { Output.printLine("put"); c.send(7); return 1; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Channel<int> c = Channel.create();
    Output.printLine("before");
    Task<int> t = spawn put(c);
    string s = Output.capture(function(): void {
        Output.print("a");
        string i = Output.capture(function(): void { Output.print("i"); Output.print("{c.receive()}"); });
        Output.print("[{i}]{t.join()}");
    });
    Output.printLine("cap={s}");
}
"#;
    both_legs("capturewait", src, "before\nput\ncap=a[i7]1\n", 0);
}

/// DEC-850 in a concurrent program: a handler registered by a handler runs, and one that faults makes
/// a successful program exit 1.
#[test]
fn a_faulting_handler_of_a_concurrent_program_exits_one() {
    let src = r#"function work(int n): int { return n; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Task<int> t = spawn work(5);
    Runtime.onShutdown(function(): void {
        Runtime.onShutdown(function(): void { Output.printLine("late"); });
        int z = 1 / (t.join() - 5);
    });
    Runtime.onShutdown(function(): void { Output.printLine("h2"); });
    Output.printLine("main");
}
"#;
    for err in both_legs("coophandler", src, "main\nh2\nlate\n", 1) {
        assert!(err.contains("handler faulted (division by zero)"), "{err}");
    }
}
