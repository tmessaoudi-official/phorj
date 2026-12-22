//! How a fault leaves a program: the `finally` and `using` cleanup it passes runs (DEC-762), it stays
//! uncatchable, it keeps the line and the trace of the place where it happened, and the
//! `Runtime.onShutdown` handlers run after it by one rule on every leg (DEC-850).
//!
//! Each case runs the shipped binary on both engines and the transpiled PHP under the oracle, and pins
//! the literal stdout and exit code: before the fix two legs could agree on the wrong one.

use std::path::PathBuf;
use std::process::Command;

const HEAD: &str = "package Main;
import Core.Output;
import Core.Runtime;
import Core.Runtime.{Entry, EntryKind};
class OopsError implements Error { constructor(public string message) {} }
function div(int a): int { return 1 / a; }
";

fn file(tag: &str, src: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj_fault_ends_{}_{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("main.phg");
    std::fs::write(&file, format!("{HEAD}{src}")).expect("write source");
    file
}

/// Run a command: (stdout, stderr, exit code).
fn run(cmd: &mut Command) -> (String, String, i32) {
    let out = cmd.output().expect("run");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().expect("an exit code, not a signal"),
    )
}

/// Both engines: the pinned stdout and exit code, and the same stderr, which is returned.
fn native(tag: &str, src: &str, stdout: &str, code: i32) -> String {
    let file = file(tag, src);
    let bin = env!("CARGO_BIN_EXE_phg");
    let vm = run(Command::new(bin).arg("run").arg(&file));
    let tw = run(Command::new(bin).args(["run", "--tree-walker"]).arg(&file));
    for (leg, (out, err, rc)) in [("vm", &vm), ("tree-walker", &tw)] {
        assert!(!err.contains("panicked"), "{tag} {leg} panicked:\n{err}");
        assert!(!err.contains("__phorj_"), "{tag} {leg} leaked:\n{err}");
        assert_eq!((out.as_str(), *rc), (stdout, code), "{tag} {leg}\n{err}");
    }
    assert_eq!(vm.1, tw.1, "{tag}: the two engines report the same thing");
    vm.1
}

/// The PHP oracle, gated as `tests/differential.rs` gates it.
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").is_ok_and(|v| v == "1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    if Command::new(&cand)
        .arg("-v")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Some(cand);
    }
    assert!(
        std::env::var("PHORJ_REQUIRE_PHP").map_or(true, |v| v != "1"),
        "php required (PHORJ_REQUIRE_PHP=1) but not found on PATH or $PHORJ_PHP"
    );
    None
}

/// All three legs. PHP prints an uncaught error on stdout too (`display_errors`), so it is told not
/// to; its exit code for one is 255 where Phorj's is 1, so a failing program pins `php_code`.
fn legs(tag: &str, src: &str, stdout: &str, code: i32, php_code: i32) -> String {
    let err = native(tag, src, stdout, code);
    if let Some(php) = php_bin() {
        let text = phorj::cli::cmd_transpile(&format!("{HEAD}{src}")).expect("transpile");
        let path = file(tag, src).with_extension("php");
        std::fs::write(&path, &text).expect("write php");
        let (out, perr, rc) = run(Command::new(php)
            .args(["-n", "-d", "display_errors=0"])
            .arg(&path));
        assert_eq!(
            (out.as_str(), rc),
            (stdout, php_code),
            "{tag} php\n{perr}\n{text}"
        );
    }
    err
}

#[test]
fn a_fault_runs_every_finally_it_passes_and_keeps_its_place() {
    let src = r#"function deep(int n): int {
    try {
        if (n == 0) { return div(0); }
        return deep(n - 1);
    } catch (OopsError e) {
        Output.printLine("NO");
    } finally {
        Output.printLine("f{n}");
    }
    return 7;
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    try { int k = deep(2); } finally { Output.printLine("main cleanup"); }
    Output.printLine("NO");
}
"#;
    let err = legs("deep", src, "f0\nf1\nf2\nmain cleanup\n", 1, 255);
    assert!(
        err.contains("runtime error at 6: division by zero"),
        "{err}"
    );
    assert!(err.contains("→ div                line 6"), "{err}");
    assert!(err.contains("main               line 19"), "{err}");
    assert_eq!(
        err.matches("deep  ").count(),
        3,
        "one frame per call\n{err}"
    );
}

#[test]
fn a_fault_in_a_catch_body_runs_the_finally() {
    let src = r#"function boom(): int throws OopsError { throw new OopsError("x"); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    try { int k = boom(); }
    catch (OopsError e) { Output.printLine("caught"); int z = div(0); }
    finally { Output.printLine("fin"); }
}
"#;
    let err = legs("catchbody", src, "caught\nfin\n", 1, 255);
    assert!(err.contains("division by zero"), "{err}");
    assert!(
        !err.contains("boom"),
        "the caught throw left no frame\n{err}"
    );
}

/// The fault that ends the program is the newest one, as in PHP; its trace starts in the `finally`.
#[test]
fn a_fault_inside_a_finally_replaces_the_first() {
    let src = r#"function second(): int {
    try { int z = div(0); } finally { List<int> xs = [1]; Output.printLine("in second"); int q = xs[7]; }
    return 1;
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    try { int k = second(); } finally { Output.printLine("main cleanup"); }
}
"#;
    let err = legs("replaced", src, "in second\nmain cleanup\n", 1, 255);
    assert!(
        err.contains("runtime error at 8: list index out of range"),
        "{err}"
    );
    assert!(
        !err.contains("div  "),
        "the first fault's frames went\n{err}"
    );
}

/// Through a higher-order native: the closure's own `finally`, then the caller's.
#[test]
fn a_fault_in_a_callback_runs_both_sides() {
    let src = r#"import Core.List;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    List<int> ys = [1, 0, 2];
    try {
        List<int> k = List.map(ys, function(int v): int {
            try { return div(v); } finally { Output.printLine("v{v}"); }
        });
    } finally { Output.printLine("main cleanup"); }
}
"#;
    let file = file("callback", src);
    let bin = env!("CARGO_BIN_EXE_phg");
    for leg in [&["run"][..], &["run", "--tree-walker"][..]] {
        let (out, err, rc) = run(Command::new(bin).args(leg).arg(&file));
        assert_eq!(
            (out.as_str(), rc),
            ("v1\nv0\nmain cleanup\n", 1),
            "{leg:?}\n{err}"
        );
        assert!(err.contains("division by zero"), "{leg:?}\n{err}");
    }
}

#[test]
fn a_fault_closes_what_using_opened() {
    let src = r#"import Core.ClosableModule.Closable;
class Lock implements Closable {
    constructor(public string name) { Output.printLine("open {name}"); }
    function close(): void { Output.printLine("close {this.name}"); }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    using (Lock a = new Lock("a")) {
        using (Lock b = new Lock("b")) { int z = div(0); }
    }
}
"#;
    legs("using", src, "open a\nopen b\nclose b\nclose a\n", 1, 255);
}

/// A caught throw takes its frames with it: a later fault's trace names only the live calls.
#[test]
fn a_trace_after_a_caught_throw_names_only_live_calls() {
    let src = r#"function boom(int n): int throws OopsError { if (n > 0) { throw new OopsError("x"); } return n; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    for (int i in 0..3) { try { int k = boom(1); } catch (OopsError e) { Output.printLine("c"); } }
    int z = div(0);
}
"#;
    let err = legs("live", src, "c\nc\nc\n", 1, 255);
    assert!(!err.contains("boom  "), "{err}");
    assert!(err.contains("main               line 10"), "{err}");
}

/// The handlers every shutdown case registers: the first registers another, faults inside a nested
/// call with a `finally`, and must not be resumed after it; the second and the late one still run.
const HANDLERS: &str = r#"    Runtime.onShutdown(function(): void {
        Runtime.onShutdown(function(): void { Output.printLine("late"); });
        Output.printLine("h1");
        f(0);
        Output.printLine("NO");
    });
    Runtime.onShutdown(function(): void { Output.printLine("h2"); });
"#;
const F: &str =
    "function f(int a): void { try { int z = div(a); } finally { Output.printLine(\"fin\"); } }\n";

#[test]
fn a_faulting_handler_is_reported_the_rest_run_and_the_exit_code_is_one() {
    let src = format!("{F}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    Output.printLine(\"main\");\n}}\n");
    let err = legs("handler", &src, "main\nh1\nfin\nh2\nlate\n", 1, 1);
    assert_eq!(
        err.matches("handler faulted (division by zero)").count(),
        1,
        "{err}"
    );
}

#[test]
fn a_faulting_handler_keeps_the_exit_code_of_a_program_that_chose_one() {
    let src = format!("{F}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    Runtime.exit(3);\n}}\n");
    legs("handlerexit", &src, "h1\nfin\nh2\nlate\n", 3, 3);
    let src = format!(
        "{F}#[Entry(kind: EntryKind.Cli)] function main(): int {{\n{HANDLERS}    return 4;\n}}\n"
    );
    legs("handlerreturn", &src, "h1\nfin\nh2\nlate\n", 4, 4);
}

#[test]
fn a_faulting_handler_after_a_fault_keeps_the_programs_failure() {
    let src = format!(
        "{F}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{HANDLERS}    f(0);\n}}\n"
    );
    let err = legs("handlerfault", &src, "fin\nh1\nfin\nh2\nlate\n", 1, 255);
    assert!(
        err.contains("runtime error at 6: division by zero"),
        "{err}"
    );
}

/// A static initializer that exits, or faults, ends the program as `main` would: the handlers run.
#[test]
fn a_static_initializer_ends_the_program_like_main() {
    let src = |end: &str| {
        format!(
            r#"function reg(): int {{ Runtime.onShutdown(function(): void {{ Output.printLine("bye"); }}); Output.printLine("init"); return 1; }}
class S {{ static int x = reg(); static int y = {end}; }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine("NO"); }}
"#
        )
    };
    let quit = format!(
        "function quit(): int {{ Runtime.exit(4); }}\n{}",
        src("quit()")
    );
    legs("initexit", &quit, "init\nbye\n", 4, 4);
    let err = legs("initfault", &src("div(0)"), "init\nbye\n", 1, 255);
    assert!(err.contains("division by zero"), "{err}");
}
