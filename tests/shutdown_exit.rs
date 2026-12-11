//! SHUTDOWN-HANDLER-EXIT-LEAKS: `Runtime.exit(n)` inside a `Runtime.onShutdown` handler ends the
//! program with `n` and no later handler runs — PHP's `exit()` inside a `register_shutdown_function`
//! callback (DEC-238: `Runtime.exit` is "the PHP exit() semantic"; DEC-497: `onShutdown` maps to
//! `register_shutdown_function`, "byte-identical on all three legs"). The native legs used to report
//! the exit as a handler fault (`phg: a Runtime.onShutdown handler faulted (__phorj_exit__:9)`), run
//! the next handler, and exit with the program's own code.
//!
//! Each case runs the shipped binary on a file (both engines), the library entry points
//! `cmd_run_exit` / `cmd_treewalk_exit` (a built binary runs the first), and, without
//! concurrency, the transpiled PHP under the oracle (`PHORJ_PHP`, as `tests/differential.rs`).

use std::path::PathBuf;
use std::process::Command;

const HEAD: &str = "package Main;\nimport Core.Output;\nimport Core.Runtime;\nimport Core.Runtime.{Entry, EntryKind};\n";

/// The two handlers every case registers: the first prints and exits 9, the second must never run.
const HANDLERS: &str = "    Runtime.onShutdown(function(): void { Output.printLine(\"h1\"); Runtime.exit(9); });\n    Runtime.onShutdown(function(): void { Output.printLine(\"h2\"); });\n";

fn write(tag: &str, src: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("phorj_shutdown_exit_{}_{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("main.phg");
    std::fs::write(&file, src).expect("write source");
    file
}

/// Run the binary on `src` with the given engine flag: (stdout, stderr, exit code).
fn bin(tag: &str, src: &str, leg: &[&str]) -> (String, String, i32) {
    let file = write(tag, src);
    let out = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("run")
        .args(leg)
        .arg(&file)
        .output()
        .expect("run phg");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().expect("exit code"),
    )
}

/// Both engines through the binary: same stdout and code, no sentinel and no "faulted" report.
fn native(tag: &str, src: &str, stdout: &str, code: i32) -> [String; 2] {
    let mut errs = [String::new(), String::new()];
    for (i, leg) in [&[][..], &["--tree-walker"][..]].iter().enumerate() {
        let (out, err, rc) = bin(tag, src, leg);
        assert_eq!(out, stdout, "{tag} {leg:?} stdout\nstderr:\n{err}");
        assert_eq!(rc, code, "{tag} {leg:?} exit code\nstderr:\n{err}");
        assert!(
            !err.contains("__phorj_exit__"),
            "{tag} {leg:?} leaked the sentinel:\n{err}"
        );
        assert!(
            !err.contains("handler faulted"),
            "{tag} {leg:?} reported the exit as a fault:\n{err}"
        );
        assert!(!err.contains("panicked"), "{tag} {leg:?} panicked:\n{err}");
        errs[i] = err;
    }
    errs
}

/// The PHP oracle, gated as `tests/differential.rs` gates it.
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").is_ok_and(|v| v == "1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .arg("-v")
        .output()
        .is_ok_and(|o| o.status.success());
    if ok {
        return Some(cand);
    }
    assert!(
        std::env::var("PHORJ_REQUIRE_PHP").map_or(true, |v| v != "1"),
        "php required (PHORJ_REQUIRE_PHP=1) but not found on PATH or $PHORJ_PHP"
    );
    None
}

/// The transpiled program under the oracle: (stdout, exit code).
fn php(tag: &str, src: &str) -> Option<(String, i32)> {
    let php = php_bin()?;
    let php_src = phorj::cli::cmd_transpile(src).expect("transpile ok");
    let file = write(tag, src).with_extension("php");
    std::fs::write(&file, &php_src).expect("write php");
    let out = Command::new(php)
        .arg("-n")
        .arg(&file)
        .output()
        .expect("run php");
    Some((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().expect("php exit code"),
    ))
}

#[test]
fn an_exit_in_a_handler_after_a_clean_end_sets_the_code_and_skips_the_rest() {
    let src = format!("{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    Output.printLine(\"main\");\n}}\n");
    native("clean", &src, "main\nh1\n", 9);
    assert_eq!(
        phorj::cli::cmd_run_exit(&src).expect("vm -e"),
        ("main\nh1\n".to_string(), 9),
        "vm -e"
    );
    assert_eq!(
        phorj::cli::cmd_treewalk_exit(&src).expect("tw -e"),
        ("main\nh1\n".to_string(), 9),
        "tw -e"
    );
    if let Some(got) = php("clean", &src) {
        assert_eq!(got, ("main\nh1\n".to_string(), 9), "php");
    }
}

#[test]
fn an_exit_in_a_handler_overrides_the_program_exit_code() {
    let src = format!("{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    Output.printLine(\"main\");\n    Runtime.exit(4);\n}}\n");
    native("afterexit", &src, "main\nh1\n", 9);
    assert_eq!(
        phorj::cli::cmd_run_exit(&src).expect("vm -e"),
        ("main\nh1\n".to_string(), 9),
        "vm -e"
    );
    assert_eq!(
        phorj::cli::cmd_treewalk_exit(&src).expect("tw -e"),
        ("main\nh1\n".to_string(), 9),
        "tw -e"
    );
    if let Some(got) = php("afterexit", &src) {
        assert_eq!(got, ("main\nh1\n".to_string(), 9), "php");
    }
}

/// The same in a program that uses `spawn` (no PHP leg: concurrency is excluded, Invariant 14).
#[test]
fn an_exit_in_a_handler_of_a_concurrent_program_sets_the_code_and_skips_the_rest() {
    let src = format!("{HEAD}function work(int k): int {{ Output.printLine(\"work {{k}}\"); return k; }}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    Task<int> t = spawn work(1);\n    int r = t.join();\n}}\n");
    native("coop", &src, "work 1\nh1\n", 9);
    assert_eq!(
        phorj::cli::cmd_run_exit(&src).expect("vm -e"),
        ("work 1\nh1\n".to_string(), 9),
        "vm -e"
    );
    assert_eq!(
        phorj::cli::cmd_treewalk_exit(&src).expect("tw -e"),
        ("work 1\nh1\n".to_string(), 9),
        "tw -e"
    );
}

/// A concurrent program that itself ends with `Runtime.exit(4)`: the handler's exit still wins.
#[test]
fn an_exit_in_a_handler_overrides_the_exit_code_of_a_concurrent_program() {
    let src = format!("{HEAD}function work(int k): int {{ Output.printLine(\"work {{k}}\"); return k; }}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    Task<int> t = spawn work(1);\n    int r = t.join();\n    Runtime.exit(4);\n}}\n");
    native("coopexit", &src, "work 1\nh1\n", 9);
    assert_eq!(
        phorj::cli::cmd_run_exit(&src).expect("vm -e"),
        ("work 1\nh1\n".to_string(), 9),
        "vm -e"
    );
    assert_eq!(
        phorj::cli::cmd_treewalk_exit(&src).expect("tw -e"),
        ("work 1\nh1\n".to_string(), 9),
        "tw -e"
    );
}

/// A task a handler spawns exits: the run ends there too, with that code.
#[test]
fn an_exit_in_a_task_a_handler_spawned_ends_the_shutdown() {
    let src = format!("{HEAD}function quit(int k): int {{ Output.printLine(\"quit {{k}}\"); Runtime.exit(k); return k; }}\nfunction work(int k): int {{ return k; }}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n    Runtime.onShutdown(function(): void {{ Task<int> t = spawn quit(7); int r = t.join(); Output.printLine(\"after join\"); }});\n    Runtime.onShutdown(function(): void {{ Output.printLine(\"h2\"); }});\n    Task<int> t = spawn work(1);\n    int r = t.join();\n    Output.printLine(\"main\");\n}}\n");
    native("spawnedquit", &src, "main\nquit 7\n", 7);
}

/// TREEWALK-FAULT-LINE-AFTER-HANDLERS: a fault's line and stack trace are the ones where `main`
/// faulted, not the line of the last shutdown handler that ran after it. The tree-walker took the
/// frame snapshot after running the handlers, which had moved the live top frame's line (it
/// reported `runtime error at 8` and `div line 8`, the second handler's line, where the VM said 5).
#[test]
fn a_fault_keeps_its_own_line_when_shutdown_handlers_run_after_it() {
    let src = format!("{HEAD}function div(int a, int b): int {{ return a / b; }}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n    Runtime.onShutdown(function(): void {{ Output.printLine(\"h1\"); }});\n    Runtime.onShutdown(function(): void {{ Output.printLine(\"h2\"); }});\n    Output.printLine(\"main\");\n    int z = div(1, 0);\n}}\n");
    for leg in [&[][..], &["--tree-walker"][..]] {
        let (out, err, rc) = bin("faultline", &src, leg);
        assert_eq!(out, "main\nh1\nh2\n", "{leg:?}\n{err}");
        assert_eq!(rc, 1, "{leg:?}\n{err}");
        assert!(
            err.contains("runtime error at 5: division by zero"),
            "{leg:?} fault line\n{err}"
        );
        assert!(
            err.contains("→ div                line 5"),
            "{leg:?} trace line\n{err}"
        );
    }
}

/// A fault in `main`, then a handler that exits 9: the fault is still reported, no later handler
/// runs, and the process exits 9, as PHP's `exit(9)` in a shutdown function sets the status after a
/// fatal error. The native legs exited 1 (the run-failure channel carried no code).
#[test]
fn an_exit_in_a_handler_after_a_fault_sets_the_code() {
    let src = format!("{HEAD}function div(int a, int b): int {{ return a / b; }}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    Output.printLine(\"main\");\n    int z = div(1, 0);\n}}\n");
    for err in native("faultexit", &src, "main\nh1\n", 9) {
        assert!(
            err.contains("division by zero"),
            "the fault is still reported:\n{err}"
        );
    }
    // `phg run -e` loads the source loose and exits through the same path as a file.
    let e = Command::new(env!("CARGO_BIN_EXE_phg"))
        .args(["run", "-e", &src])
        .output()
        .expect("run phg -e");
    let got = (String::from_utf8_lossy(&e.stdout), e.status.code());
    assert_eq!(
        (got.0.as_ref(), got.1),
        ("main\nh1\n", Some(9)),
        "phg run -e"
    );
    for (leg, got) in [
        ("vm -e", phorj::cli::cmd_run_exit(&src)),
        ("tw -e", phorj::cli::cmd_treewalk_exit(&src)),
    ] {
        let f = got.expect_err(leg);
        assert_eq!((f.stdout.as_str(), f.status()), ("main\nh1\n", 9), "{leg}");
        assert!(
            f.message.contains("division by zero"),
            "{leg}: {}",
            f.message
        );
    }
    if let Some((out, code)) = php("faultexit", &src) {
        assert_eq!(code, 9, "php\n{out}");
        assert!(
            out.starts_with("main\n") && out.ends_with("h1\n") && !out.contains("h2"),
            "php\n{out}"
        );
    }
}

/// The same when a task of a concurrent program faults.
#[test]
fn an_exit_in_a_handler_after_a_task_faults_sets_the_code() {
    let src = format!("{HEAD}function div(int a, int b): int {{ return a / b; }}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    Task<int> t = spawn div(1, 0);\n    int r = t.join();\n}}\n");
    for err in native("coopfaultexit", &src, "h1\n", 9) {
        assert!(
            err.contains("division by zero"),
            "the fault is still reported:\n{err}"
        );
    }
    for (leg, got) in [
        ("vm -e", phorj::cli::cmd_run_exit(&src)),
        ("tw -e", phorj::cli::cmd_treewalk_exit(&src)),
    ] {
        let f = got.expect_err(leg);
        assert_eq!((f.stdout.as_str(), f.status()), ("h1\n", 9), "{leg}");
    }
}

/// Without a handler exit, a fault still exits 1.
#[test]
fn a_fault_with_no_handler_exit_still_exits_one() {
    let src = format!("{HEAD}function div(int a, int b): int {{ return a / b; }}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n    Runtime.onShutdown(function(): void {{ Output.printLine(\"h1\"); }});\n    int z = div(1, 0);\n}}\n");
    native("faultone", &src, "h1\n", 1);
    assert_eq!(
        phorj::cli::cmd_run_exit(&src).expect_err("vm -e").status(),
        1,
        "vm -e"
    );
    assert_eq!(
        phorj::cli::cmd_treewalk_exit(&src)
            .expect_err("tw -e")
            .status(),
        1,
        "tw -e"
    );
}
