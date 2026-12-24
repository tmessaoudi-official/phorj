//! DEC-758: `Process.runWith` throws a typed error when the child passes its time limit or its output
//! cap, carrying what was captured before the kill, and when the program cannot be started. The program
//! goes on afterwards, on every leg.
//!
//! DEC-759: `ProcessOptions.stdin` is what the child reads on its standard input.
//!
//! `Core.Process` is impure, so the differential quarantines its examples; these are the three-leg cases.

use phorj::cli::{cmd_check, cmd_run, cmd_transpile, cmd_treewalk};
use std::process::Command;

fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("SKIP process errors php leg: php not found; PHORJ_REQUIRE_PHP=1 requires it");
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
    }
    ok.then_some(cand)
}

/// All three legs print `expected` and succeed.
fn agree(src: &str, expected: &str, tag: &str) {
    assert_eq!(cmd_treewalk(src).as_deref(), Ok(expected), "tree-walker");
    assert_eq!(cmd_run(src).as_deref(), Ok(expected), "vm");
    let code = cmd_transpile(src).expect("transpiles");
    let Some(php) = php_bin() else { return };
    let dir = std::env::temp_dir().join(format!("phorj-procerr-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.php");
    std::fs::write(&file, &code).unwrap();
    let out = Command::new(php)
        .args(["-n", "-d", "display_errors=1", "-d", "error_reporting=-1"])
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "php: {stderr}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "php");
}

const HEAD: &str = r#"package Main;
import Core.Output;
import Core.List;
import Core.Process;
import Core.Process.ProcessOptions;
import Core.Process.ProcessError;
import Core.Process.ProcessTimeoutError;
import Core.Process.ProcessOutputLimitError;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function report(string script, ProcessOptions o): string {
    try {
        return "ended {Process.runWith("sh", ["-c", script], o).exitCode}";
    } catch (ProcessTimeoutError e) {
        return "slow [{e.stdout}] [{e.stderr}] {e.message}";
    } catch (ProcessOutputLimitError e) {
        return "long [{e.stdout}] [{e.stderr}] {e.message}";
    } catch (ProcessError e) {
        return "failed {e.message}";
    }
}
"#;

#[test]
fn a_killed_child_is_a_typed_error_with_its_output() {
    let src = format!(
        "{HEAD}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(report("echo out; echo err 1>&2; exec sleep 30", new ProcessOptions(timeout: 1)));
    Output.printLine(report("printf warn 1>&2; sleep 0.3; printf abcdefgh; exec sleep 30", new ProcessOptions(maxOutput: 5)));
    Output.printLine(report("exit 7", new ProcessOptions(timeout: 20)));
    Output.printLine("the program goes on");
}
"#
    );
    agree(
        &src,
        "slow [out\n] [err\n] Process.runWith: `sh` exceeded its 1s timeout and was killed\n\
         long [abcde] [warn] Process.runWith: `sh` wrote more than 5 bytes to stdout and was \
         killed (raise `maxOutput`, or set it to 0 for no limit)\n\
         ended 7\nthe program goes on\n",
        "killed",
    );
}

#[test]
fn a_program_that_cannot_start_is_the_base_error() {
    let src = format!(
        "{HEAD}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    try {
        discard Process.runWith("phorj-no-such-tool", new List<string>(), new ProcessOptions());
    } catch (ProcessTimeoutError | ProcessOutputLimitError e) {
        Output.printLine("wrong type");
    } catch (ProcessError e) {
        Output.printLine("{e.message} [{e.stdout}{e.stderr}]");
    }
    Output.printLine(report("true", new ProcessOptions()));
}
"#
    );
    agree(
        &src,
        "Process.runWith: cannot start `phorj-no-such-tool` []\nended 0\n",
        "nostart",
    );
}

/// PHP throws at an empty program name, and passes a variable without a name on as its value alone.
#[test]
fn what_no_system_starts_is_the_base_error() {
    let src = format!(
        "{HEAD}{}",
        r#"function start(string program, ProcessOptions o): void {
    try {
        var r = Process.runWith(program, ["-c", "echo \"[$A]\""], o);
        Output.printLine("{r.exitCode} {r.stdout}");
    } catch (ProcessError e) { Output.printLine(e.message); }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    start("", new ProcessOptions());
    start(" ", new ProcessOptions());
    start("sh", new ProcessOptions(cwd: ""));
    start("sh", new ProcessOptions(env: ["" => "x"]));
    start("sh", new ProcessOptions(env: ["PATH" => "/nope"]));
    start("sh", new ProcessOptions(cwd: "/usr", env: ["PATH" => "/nope:bin"]));
    start("sh", new ProcessOptions(env: ["A" => ""]));
}
"#
    );
    agree(
        &src,
        "Process.runWith: cannot start ``\nProcess.runWith: cannot start ` `\n\
         Process.runWith: cannot start `sh`\nProcess.runWith: cannot start `sh`\n\
         Process.runWith: cannot start `sh`\n0 []\n\n0 []\n\n",
        "nosystem",
    );
}

/// The capture can stop in the middle of a character, and a child may print any bytes: `stdout` is a
/// `string`, so what is not UTF-8 becomes U+FFFD, the same number of them on every leg.
#[test]
fn captured_bytes_are_text_on_every_leg() {
    let src = format!(
        "{HEAD}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(report("printf 'ab\\303\\251\\303\\251'; exec sleep 30", new ProcessOptions(maxOutput: 5)));
    Output.printLine(Process.run("printf", ["a\\377\\360\\237\\230x\\355\\240\\200\\360\\237\\230\\200\\342\\202"]).stdout);
}
"#
    );
    agree(
        &src,
        "long [ab\u{e9}\u{fffd}] [] Process.runWith: `sh` wrote more than 5 bytes to stdout and was \
         killed (raise `maxOutput`, or set it to 0 for no limit)\n\
         a\u{fffd}\u{fffd}x\u{fffd}\u{fffd}\u{fffd}\u{1f600}\u{fffd}\n",
        "bytes",
    );
}

/// A child whose own child still holds the pipe: the call ends when the pipe does, with all the text.
#[test]
fn output_written_after_the_child_ended_is_captured() {
    let src = format!(
        "{HEAD}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(Process.run("sh", ["-c", "(sleep 0.4; echo late) & echo early"]).stdout);
}
"#
    );
    agree(&src, "early\nlate\n\n", "late");
}

#[test]
fn run_with_must_be_caught_or_declared() {
    let src = format!(
        "{HEAD}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(report("true", new ProcessOptions()));
    discard Process.runWith("true", new List<string>(), new ProcessOptions());
}
"#
    );
    let e = cmd_check(&src).expect_err("an uncaught `throws` is refused");
    assert!(e.contains("ProcessError"), "{e}");
}

const STDIN_HEAD: &str = r#"package Main;
import Core.Output;
import Core.Bytes;
import Core.List;
import Core.String;
import Core.Process;
import Core.Process.ProcessOptions;
import Core.Process.ProcessError;
import Core.Process.ProcessTimeoutError;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function through(string script, ProcessOptions o): string {
    try {
        return Process.runWith("sh", ["-c", script], o).stdout;
    } catch (ProcessTimeoutError e) {
        return "slow [{e.stdout}]";
    } catch (ProcessError e) {
        return e.message;
    }
}
"#;

#[test]
fn a_child_reads_the_given_bytes() {
    let src = format!(
        "{STDIN_HEAD}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(through("cat", new ProcessOptions(stdin: Bytes.fromString("hello"))));
    // `null`, the default, and an empty input both end at once.
    Output.printLine("[{through("cat", new ProcessOptions())}] [{through("cat", new ProcessOptions(stdin: b""))}]");
    // Any byte goes through: no text conversion, a NUL and a non-UTF-8 byte included.
    Output.printLine(through("od -An -tx1", new ProcessOptions(stdin: b"a\x00\xff\x0a")));
    // A child that never reads, or stops reading, is not an error.
    bytes big = Bytes.fromString(String.repeat("0123456789", 100000));
    Output.printLine(through("exit 0", new ProcessOptions(stdin: big)) + "none");
    Output.printLine(through("head -c 3", new ProcessOptions(stdin: big)));
    // The time limit still holds while the input waits for a child that read a little and stopped.
    Output.printLine(through("echo up; head -c 8192 >/dev/null; exec sleep 30", new ProcessOptions(timeout: 1, stdin: big)));
}
"#
    );
    agree(
        &src,
        "hello\n[] []\n 61 00 ff 0a\n\nnone\n012\nslow [up\n]\n",
        "stdin",
    );
}

/// More than a pipe holds (64 KiB), echoed back while it is still being written: one thread writing all
/// of the input before reading any output would wait for ever.
#[test]
fn a_large_input_echoed_back_does_not_deadlock() {
    let src = format!(
        "{STDIN_HEAD}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    string text = String.repeat("0123456789abcdef", 200000);
    string back = through("cat", new ProcessOptions(timeout: 60, stdin: Bytes.fromString(text)));
    Output.printLine("{String.length(back)} {back == text}");
    Output.printLine(through("cat; cat", new ProcessOptions(timeout: 60, stdin: Bytes.fromString("once"))));
}
"#
    );
    agree(&src, "3200000 true\nonce\n", "echo");
}

/// The deadline holds whatever the child does with it: a process it started keeps the pipes open, it
/// ignores the polite signal, it closed its output early, or it never reads its input.
#[cfg(unix)]
#[test]
fn nothing_a_child_does_outlasts_its_timeout() {
    let src = format!(
        "{HEAD}{}",
        r#"#[Entry(kind: EntryKind.Cli)] function main(): void {
    bytes input = Bytes.fromString(String.repeat("x", 1000000));
    Output.printLine(report("sleep 20 & echo early; wait", new ProcessOptions(timeout: 1)));
    Output.printLine(report("sleep 20 & echo gone", new ProcessOptions(timeout: 1)));
    Output.printLine(report("trap '' TERM INT HUP; while :; do sleep 0.1; done", new ProcessOptions(timeout: 1)));
    Output.printLine(report("exec >&- 2>&-; exec sleep 20", new ProcessOptions(timeout: 1)));
    Output.printLine(report("exec sleep 20", new ProcessOptions(timeout: 1, stdin: input)));
}
"#
    )
    .replace("import Core.List;", "import Core.Bytes;\nimport Core.List;\nimport Core.String;");
    let killed = "Process.runWith: `sh` exceeded its 1s timeout and was killed\n";
    let open = "Process.runWith: `sh` ended, but a process it started kept its output open past the 1s timeout\n";
    let t0 = std::time::Instant::now();
    agree(
        &src,
        &format!(
            "slow [early\n] [] {killed}slow [gone\n] [] {open}{}",
            format!("slow [] [] {killed}").repeat(3)
        ),
        "outlast",
    );
    // Five deadlines of one second on three legs; a call that waited for its child would take 20 s.
    assert!(t0.elapsed().as_secs() < 40, "{:?}", t0.elapsed());
}

/// PHP leaves out a variable without a value and takes a whole-number name for no name: its text would then set
/// a variable of its own choice.
#[test]
fn a_variable_reaches_the_child_under_its_name() {
    let src = format!(
        "{HEAD}{}",
        r#"function start(Map<string, string> env): void {
    try {
        var r = Process.runWith("env", new List<string>(), new ProcessOptions(env: env));
        for (string line in r.stdout.split("\n")) { if (line.contains("KK")) { Output.printLine(line); } }
    } catch (ProcessError e) { Output.printLine(e.message); }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    start(["1" => "KK_X=yes"]);
    start(["KK_F" => "f g", "KK_G" => ""]);
    start(["-1" => "KK", "KK_E" => ""]);
}
"#
    )
    .replacen("package Main;\n", "package Main;\nimport Core.String;\n", 1);
    agree(&src, "1=KK_X=yes\nKK_F=f g\nKK_G=\n-1=KK\nKK_E=\n", "names");
}

/// The child's own PATH finds the program, under the name it was started with; what the system cannot start is
/// the same error. PHP's own PATH stays as it is.
#[cfg(unix)]
#[test]
fn the_childs_path_finds_its_program() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("phorj_child_path_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text, mode) in [
        ("hit", "#!/bin/sh\necho \"$1 $PATH\"\n", 0o755),
        ("h=t", "#!/bin/sh\necho \"eq $1\"\n", 0o755),
        ("-dash", "#!/bin/sh\necho \"dash $1\"\n", 0o755),
        ("bad", "#!/no/such/interpreter\n", 0o755),
        ("plain", "#!/bin/sh\n", 0o644),
    ] {
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    let d = dir.to_str().unwrap();
    let src = format!(
        "{HEAD}{}",
        r#"function start(string program, string path, string more): void {
    try {
        var r = Process.runWith(program, ["a b"], new ProcessOptions(env: ["PATH" => path, "PHORJ_M" => more]));
        Output.print("{r.exitCode} {r.stdout}");
    } catch (ProcessError e) { Output.printLine(e.message); }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    for (string more in ["", "m"]) {
        start("hit", "DIR", more); start("h=t", "/no:DIR:/bin", more); start("-dash", "DIR", more);
        start("bad", "DIR", more); start("plain", "DIR", more); start("hit", "/bin", more);
        start("DIR/hit", "/bin", more); start("hit", "", more);
    }
    start("true", "/bin:/usr/bin", "");
}
"#
        .replace("DIR", d)
    );
    let once = format!(
        "0 a b {d}\n0 eq a b\n0 dash a b\nProcess.runWith: cannot start `bad`\n\
         Process.runWith: cannot start `plain`\nProcess.runWith: cannot start `hit`\n0 a b /bin\n\
         Process.runWith: cannot start `hit`\n"
    );
    agree(&src, &format!("{once}{once}0 "), "childpath");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// DEC-878: `0` says "no limit"; a negative limit is a mistake, and nothing is started.
#[test]
fn a_negative_limit_is_a_fault() {
    let made = std::env::temp_dir().join(format!("phorj-neg-limit-{}", std::process::id()));
    for option in ["timeout", "maxOutput"] {
        let touch = format!("touch {}", made.display());
        let src = format!(
            "{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{
    Output.printLine(report(\"{touch}\", new ProcessOptions({option}: -1)));
}}\n"
        );
        let fault = format!("Process.runWith: `{option}` must not be negative (0 means no limit)");
        for (leg, r) in [("tree-walker", cmd_treewalk(&src)), ("vm", cmd_run(&src))] {
            let e = r.expect_err(leg);
            assert!(e.contains(&fault), "{leg}: {e}");
        }
        let code = cmd_transpile(&src).expect("transpiles");
        if let Some(php) = php_bin() {
            let code = code.trim_start_matches("<?php");
            let out = Command::new(php)
                .args(["-n", "-r", code])
                .output()
                .expect("php runs");
            let said = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
            assert!(
                !out.status.success() && said.contains(&fault),
                "php: {said}"
            );
        }
        assert!(!made.exists(), "{option}: the program ran");
    }
}
