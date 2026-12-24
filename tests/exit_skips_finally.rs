//! EXIT-RUNS-FINALLY: `Runtime.exit(n)` ends the program at once and runs no pending `finally`
//! block, as PHP's `exit()` does (DEC-238: `Runtime.exit` is "the PHP exit() semantic"). The VM and
//! the transpiled PHP skipped them; the tree-walker, the reference oracle, ran every `finally`
//! between the exit and `main`. A fault is not an exit: DEC-762 rules that cleanup runs on a fault,
//! so the last case pins that the tree-walker still runs `finally` there.
//!
//! Each case runs the shipped binary on both engines (and `--no-jit`), the library entry points
//! `cmd_run_exit` / `cmd_treewalk_exit`, and the transpiled PHP under the oracle (`PHORJ_PHP`).

use std::path::PathBuf;
use std::process::Command;

const HEAD: &str = "package Main;\nimport Core.Output;\nimport Core.Runtime;\nimport Core.Runtime.{Entry, EntryKind};\n";

fn write(tag: &str, src: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "phorj_exit_skips_finally_{}_{tag}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("main.phg");
    std::fs::write(&file, src).expect("write source");
    file
}

/// The binary on every native leg: the same stdout and exit code.
fn native(tag: &str, src: &str, stdout: &str, code: i32) {
    let file = write(tag, src);
    for leg in [&[][..], &["--no-jit"][..], &["--tree-walker"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_phg"))
            .arg("run")
            .args(leg)
            .arg(&file)
            .output()
            .expect("run phg");
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            stdout,
            "{tag} {leg:?} stdout\nstderr:\n{err}"
        );
        assert_eq!(
            out.status.code(),
            Some(code),
            "{tag} {leg:?} exit code\nstderr:\n{err}"
        );
    }
}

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

/// Every leg, the library entry points and the oracle agree on `stdout` and `code`.
fn every_leg(tag: &str, body: &str, stdout: &str, code: i32) {
    let src = format!("{HEAD}{body}");
    native(tag, &src, stdout, code);
    let want = (stdout.to_string(), i64::from(code));
    assert_eq!(
        phorj::cli::cmd_run_exit(&src).expect("vm -e"),
        want,
        "{tag} vm -e"
    );
    assert_eq!(
        phorj::cli::cmd_treewalk_exit(&src).expect("tw -e"),
        want,
        "{tag} tw -e"
    );
    if let Some(php) = php_bin() {
        let php_src = phorj::cli::cmd_transpile(&src).expect("transpile ok");
        let file = write(tag, &src).with_extension("php");
        std::fs::write(&file, &php_src).expect("write php");
        let out = Command::new(php)
            .arg("-n")
            .arg(&file)
            .output()
            .expect("run php");
        assert_eq!(
            (
                String::from_utf8_lossy(&out.stdout).into_owned(),
                out.status.code().expect("php exit code")
            ),
            (stdout.to_string(), code),
            "{tag} php"
        );
    }
}

#[test]
fn an_exit_in_a_try_body_skips_its_finally() {
    every_leg(
        "body",
        "#[Entry(kind: EntryKind.Cli)] function main(): void {\n    try {\n        Output.printLine(\"body\");\n        Runtime.exit(3);\n    } finally {\n        Output.printLine(\"finally\");\n    }\n}\n",
        "body\n",
        3,
    );
}

#[test]
fn an_exit_in_a_catch_and_deep_in_a_call_skips_every_pending_finally() {
    every_leg(
        "nested",
        "class OopsError implements Error { public string message = \"\"; }\nfunction leave(): void {\n    try { Runtime.exit(5); } finally { Output.printLine(\"inner\"); }\n}\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n    try {\n        try {\n            throw new OopsError();\n        } catch (OopsError e) {\n            Output.printLine(\"caught\");\n            leave();\n        } finally {\n            Output.printLine(\"middle\");\n        }\n    } finally {\n        Output.printLine(\"outer\");\n    }\n}\n",
        "caught\n",
        5,
    );
}

#[test]
fn an_exit_inside_a_finally_ends_the_program_there() {
    every_leg(
        "infinally",
        "#[Entry(kind: EntryKind.Cli)] function main(): void {\n    try {\n        try {\n            Output.printLine(\"body\");\n        } finally {\n            Output.printLine(\"first\");\n            Runtime.exit(6);\n        }\n    } finally {\n        Output.printLine(\"outer\");\n    }\n}\n",
        "body\nfirst\n",
        6,
    );
}

#[test]
fn an_exit_in_a_using_block_does_not_close_the_handle() {
    every_leg(
        "using",
        "import Core.ClosableModule;\nimport Core.ClosableModule.Closable;\nclass Handle implements Closable {\n    function close(): void { Output.printLine(\"close\"); }\n}\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n    using (Handle h = new Handle()) {\n        Output.printLine(\"body\");\n        Runtime.exit(4);\n    }\n}\n",
        "body\n",
        4,
    );
}

#[test]
fn debug_dd_skips_every_pending_finally() {
    every_leg(
        "dd",
        "import Core.DebugModule;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n    try {\n        Debug.dd(7);\n    } finally {\n        Output.printLine(\"finally\");\n    }\n}\n",
        "7\n",
        1,
    );
}

/// A fault is not an exit (DEC-762: cleanup runs on a fault): the oracle still runs `finally`.
#[test]
fn the_tree_walker_still_runs_finally_on_a_fault() {
    let src = format!(
        "{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n    var xs = [1];\n    try {{\n        Output.printLine(\"{{xs[5]}}\");\n    }} finally {{\n        Output.printLine(\"finally\");\n    }}\n}}\n"
    );
    let failure = phorj::cli::cmd_treewalk_exit(&src).expect_err("the program faults");
    assert_eq!(
        failure.stdout, "finally\n",
        "tree-walker skipped finally on a fault"
    );
    // TREEWALK-FAULT-LINE-AFTER-FINALLY: the `finally` that ran must not move the fault's line or
    // its stack trace; the VM reports the faulting line, and so must the oracle.
    let vm = phorj::cli::cmd_run_exit(&src).expect_err("the program faults");
    assert_eq!(failure.message, vm.message, "fault line or trace");
    assert!(failure.message.contains("at 8"), "{}", failure.message);
}

/// TREEWALK-FAULT-LINE-AFTER-FINALLY, the throw half: an uncaught throw that a `finally` runs after
/// is reported by the oracle at the `throw`, not at the last line the `finally` ran.
#[test]
fn an_uncaught_throw_keeps_its_line_after_a_finally() {
    let src = format!(
        "{HEAD}class XError implements Error {{ public string message = \"\"; }}\n#[Entry(kind: EntryKind.Cli)] function main(): void throws XError {{\n    try {{\n        throw new XError();\n    }} finally {{\n        Output.printLine(\"f1\");\n        Output.printLine(\"f2\");\n    }}\n}}\n"
    );
    let failure = phorj::cli::cmd_treewalk_exit(&src).expect_err("uncaught");
    assert_eq!(failure.stdout, "f1\nf2\n");
    assert!(
        failure.message.starts_with("runtime error at 8:"),
        "{}",
        failure.message
    );
}
