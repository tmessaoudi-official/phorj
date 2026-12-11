//! PHG-STRIPS-OWN-FLAGS-FROM-PROGRAM-ARGV: every word after the `--` that ends the source spec belongs
//! to the program (`examples/process/README.md`, "`--` terminator"), even one spelled like a phg flag.
//! phg used to scan its own flags over the whole command line, so `phg run app.phg -- --json x` handed
//! the program `x` alone and also switched phg's own modes; a shebang script run as
//! `phg app.phg --help` printed phg's help.

use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_phg");

const PROG: &str = r#"package Main;
import Core.Output;
import Core.Process;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("[" + String.join(Process.arguments(), "|") + "]");
}
"#;

/// One file per test (`tag`): tests run as threads of one process under plain `cargo test`.
fn prog(tag: &str) -> String {
    let dir = std::env::temp_dir().join(format!("phorj-argv-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("app.phg");
    std::fs::write(&f, PROG).unwrap();
    f.to_str().unwrap().to_string()
}

fn phg(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().expect("phg runs")
}

fn prints(out: &Output, expected: &str) {
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{err}");
}

const FLAGS: [&str; 8] = [
    "--json",
    "--tree-walker",
    "--no-jit",
    "--vs-php",
    "--dump-on-fault",
    "--help",
    "-h",
    "x",
];

#[test]
fn words_after_the_separator_reach_the_program_verbatim() {
    let f = prog("run");
    let mut args = vec!["run", f.as_str(), "--"];
    args.extend(FLAGS);
    prints(&phg(&args), &format!("[{}]\n", FLAGS.join("|")));
    // A phg flag before the separator still applies and is not the program's.
    prints(
        &phg(&["run", "--tree-walker", &f, "--", "--no-jit"]),
        "[--no-jit]\n",
    );
    // The literal-path escape: the second `--` starts the argv.
    prints(
        &phg(&["run", "--", &f, "--", "--tree-walker"]),
        "[--tree-walker]\n",
    );
    prints(&phg(&["run", &f, "--", "--", "y"]), "[--|y]\n");
}

#[test]
fn a_script_run_by_path_gets_its_flag_shaped_arguments() {
    let f = prog("bare");
    prints(&phg(&[&f, "--help", "--json", "a"]), "[--help|--json|a]\n");
}

#[test]
fn check_ignores_flag_shaped_program_arguments() {
    let f = prog("check");
    let out = phg(&["check", &f, "--", "--json"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0));
    assert!(
        stdout.starts_with("OK"),
        "check took `--json` after `--` as its own: {stdout}"
    );
}

#[test]
fn inline_source_passes_flag_shaped_arguments_through() {
    prints(
        &phg(&["run", "-e", PROG, "--", "--json", "--help"]),
        "[--json|--help]\n",
    );
}

#[test]
fn a_dangling_separator_prints_usage_not_a_panic() {
    for words in [&["run", "--"][..], &["run", "-e"][..], &["check", "--"][..]] {
        let out = phg(words);
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{words:?}: {err}");
        assert!(!err.contains("panicked"), "{words:?}: {err}");
    }
}
