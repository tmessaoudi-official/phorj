//! DEC-654 (PROCESS-OUTPUT-UNBOUNDED): `Process.run`/`runWith` bound each captured stream, on every
//! leg. Past `ProcessOptions.maxOutput` (64 MiB by default, `0` = no bound) the child is killed;
//! `runWith` then throws a `ProcessOutputLimitError` (DEC-758, `tests/process_errors.rs`) and the plain
//! `run`, whose caller set no cap, faults (DEC-767), with the same message on every leg.
//!
//! `Core.Process` is impure, so the differential quarantines its examples (`examples/process/run.phg`)
//! and the PHP helper `__phorj_proc_run` would otherwise run in no gate at all. These are its
//! targeted three-leg cases; every child here is deterministic (`head -c`, a shell loop).

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

/// The PHP oracle (`PHORJ_PHP`), or `None` to skip the PHP leg loudly; with `PHORJ_REQUIRE_PHP=1` a
/// missing PHP fails instead.
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("SKIP process cap php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it");
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
    }
    ok.then_some(cand)
}

/// Transpile `src` and run it under `php -n`, errors on stderr: (exit success, stdout, stderr).
fn run_php(php: &str, src: &str, tag: &str) -> (bool, String, String) {
    let code = cmd_transpile(src).expect("transpiles");
    let dir = std::env::temp_dir().join(format!("phorj-proccap-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.php");
    std::fs::write(&file, &code).unwrap();
    let out = Command::new(php)
        .args(["-n", "-d", "display_errors=stderr"])
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// A program running `script` under `sh -c` with `opts` (empty: the plain `Process.run`), then
/// printing the length of `stream`.
fn prog(script: &str, opts: &str, stream: &str) -> String {
    let (import, call) = if opts.is_empty() {
        ("", format!("Process.run(\"sh\", [\"-c\", \"{script}\"])"))
    } else {
        (
            "import Core.Process.ProcessOptions;\nimport Core.Process.ProcessError;\n",
            format!("Process.runWith(\"sh\", [\"-c\", \"{script}\"], new ProcessOptions({opts}))"),
        )
    };
    let (open, close) = if opts.is_empty() {
        ("", "")
    } else {
        (
            "try { ",
            "} catch (ProcessError e) { Output.printLine(e.message); }\n",
        )
    };
    format!(
        "package Main;\nimport Core.Output;\nimport Core.String;\nimport Core.Process;\n\
         import Core.Process.ProcessResult;\n{import}import Core.Runtime.Entry;\n\
         import Core.Runtime.EntryKind;\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
             {open}ProcessResult r = {call};\n\
             Output.printLine(\"len={{r.{stream}.length()}}\");\n\
         {close}}}"
    )
}

/// All three legs print `expected`.
fn agree_ok(src: &str, expected: &str, tag: &str) {
    assert_eq!(
        cmd_treewalk(src).as_deref(),
        Ok(expected),
        "tree-walker\n{src}"
    );
    assert_eq!(cmd_run(src).as_deref(), Ok(expected), "vm\n{src}");
    if let Some(php) = php_bin() {
        let (ok, stdout, stderr) = run_php(&php, src, tag);
        assert!(ok, "php leg failed: {stderr}");
        assert_eq!(stdout, expected, "php leg");
    }
}

/// All three legs fault, and each fault carries `needle`.
fn agree_fault(src: &str, needle: &str, tag: &str) {
    let tw = cmd_treewalk(src).expect_err("the tree-walker must fault");
    assert!(tw.contains(needle), "tree-walker: {tw}");
    let vm = cmd_run(src).expect_err("the vm must fault");
    assert!(vm.contains(needle), "vm: {vm}");
    if let Some(php) = php_bin() {
        let (ok, stdout, stderr) = run_php(&php, src, tag);
        assert!(!ok, "php must fault too, printed {stdout:?}");
        assert!(
            stdout.is_empty(),
            "php printed before the fault: {stdout:?}"
        );
        assert!(stderr.contains(needle), "php: {stderr}");
    }
}

#[test]
fn output_up_to_the_cap_is_a_result_on_every_leg() {
    let src = prog(
        "head -c 1000 /dev/zero | tr '\\\\0' x",
        "maxOutput: 1000",
        "stdout",
    );
    agree_ok(&src, "len=1000\n", "fits");
}

#[test]
fn one_byte_past_the_cap_throws_on_every_leg() {
    let src = prog(
        "head -c 1001 /dev/zero | tr '\\\\0' x",
        "maxOutput: 1000",
        "stdout",
    );
    agree_ok(
        &src,
        "Process.runWith: `sh` wrote more than 1000 bytes to stdout and was killed (raise \
         `maxOutput`, or set it to 0 for no limit)\n",
        "over",
    );
}

/// The plain `run` keeps the fault (DEC-767): a cap its caller did not set is a safety net.
#[test]
fn the_plain_run_faults_past_the_default_cap_on_every_leg() {
    let src = prog("head -c 67108865 /dev/zero", "", "stdout");
    agree_fault(
        &src,
        "Process.run: `sh` wrote more than 67108864 bytes to stdout and was killed",
        "plain",
    );
}

/// A child that never stops writing: returning at all proves it was killed, on every leg.
#[test]
fn an_endless_writer_on_stderr_is_killed_on_every_leg() {
    let src = prog(
        "while :; do echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx 1>&2; done",
        "maxOutput: 4096",
        "stderr",
    );
    agree_ok(
        &src,
        "Process.runWith: `sh` wrote more than 4096 bytes to stderr and was killed (raise \
         `maxOutput`, or set it to 0 for no limit)\n",
        "endless",
    );
}

#[test]
fn a_zero_cap_is_no_bound_on_every_leg() {
    let src = prog(
        "head -c 300000 /dev/zero | tr '\\\\0' x",
        "maxOutput: 0",
        "stdout",
    );
    agree_ok(&src, "len=300000\n", "unbounded");
}

/// The plain `run` and an options object that leaves `maxOutput` alone both take the 64 MiB
/// default. The PHP leg has it twice, as the emitted class's default and as the helper's for the
/// plain `run`, so both are checked in the emitted text.
#[test]
fn the_default_cap_reaches_the_php_leg() {
    for src in [
        prog("true", "", "stdout"),
        prog("true", "timeout: 5", "stdout"),
    ] {
        agree_ok(&src, "len=0\n", "default");
    }
    let plain = cmd_transpile(&prog("true", "", "stdout")).expect("transpiles");
    assert!(
        plain.contains("$o === null ? 67108864 :"),
        "the helper's default for the plain `run` must be 64 MiB:\n{plain}"
    );
    let with = cmd_transpile(&prog("true", "timeout: 5", "stdout")).expect("transpiles");
    assert!(
        with.contains("new ProcessOptions(5, null, null, 67108864, null)"),
        "ProcessOptions.maxOutput defaults to 64 MiB:\n{with}"
    );
}

/// The options argument is evaluated ONCE on every leg. The PHP leg used to paste the expression
/// once per field it read (`opts()->timeout, opts()->cwd, …`), so a side effect in it ran three
/// times there (four once `maxOutput` was added) and once natively.
#[test]
fn the_options_argument_is_evaluated_once_on_every_leg() {
    let src = "package Main;\nimport Core.Output;\nimport Core.String;\nimport Core.Process;\n\
               import Core.Process.ProcessResult;\nimport Core.Process.ProcessOptions;\n\
               import Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
               function opts(): ProcessOptions {\n\
                   Output.printLine(\"making options\");\n\
                   return new ProcessOptions(timeout: 5);\n\
               }\n\
               import Core.Process.ProcessError;\n\
               #[Entry(kind: EntryKind.Cli)] function main(): void throws ProcessError {\n\
                   ProcessResult r = Process.runWith(\"echo\", [\"hi\"], opts())?;\n\
                   Output.printLine(\"len={r.stdout.length()}\");\n\
               }";
    agree_ok(src, "making options\nlen=3\n", "once");
}
