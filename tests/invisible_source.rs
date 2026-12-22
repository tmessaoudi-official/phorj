//! DEC-684 end to end: a raw direction control stops every command, any other invisible character warns
//! under its file's path, in a project too, and the editor's JSON form carries both.

use std::process::{Command, Output};

const MAIN: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Lib;
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(Lib.greet()); }
";

fn project(tag: &str, library: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("phg-invisible-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(dir.join("Lib")).expect("the project folder");
    std::fs::write(dir.join("main.phg"), MAIN).expect("main.phg");
    std::fs::write(dir.join("Lib/lib.phg"), library).expect("lib.phg");
    dir
}

fn phg(dir: &std::path::Path, args: &[&str]) -> (Output, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_phg"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn phg");
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    (out, stdout, stderr)
}

#[test]
fn a_direction_control_in_a_library_comment_stops_every_command() {
    let lib = "package Lib;\n// \u{202E}x\nfunction greet(): string { return \"hi\"; }\n";
    let dir = project("refused", lib);
    for args in [
        &["run", "main.phg"][..],
        &["check", "main.phg"],
        &["transpile", "main.phg"],
        &["check", "--json", "main.phg"],
    ] {
        let (out, stdout, stderr) = phg(&dir, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {stdout}{stderr}");
        assert!(stderr.contains("lib.phg: "), "{args:?}: {stderr}");
        assert!(
            stderr.contains("at 2:4: raw direction control U+202E"),
            "{args:?}: {stderr}"
        );
        assert!(
            stderr.contains("[E-DIRECTION-CONTROL]"),
            "{args:?}: {stderr}"
        );
    }
    std::fs::remove_dir_all(&dir).expect("remove the project");
}

#[test]
fn another_invisible_character_warns_and_the_program_runs() {
    let lib = "package Lib;\nfunction greet(): string { return \"hi\u{200B}\"; }\n";
    let dir = project("warned", lib);
    let (out, stdout, stderr) = phg(&dir, &["run", "main.phg"]);
    assert!(out.status.success(), "{stderr}");
    assert_eq!(stdout, "hi\u{200B}\n");
    assert!(stderr.contains("lib.phg: "), "{stderr}");
    assert!(
        stderr.contains("warning at 2:38: invisible character U+200B"),
        "{stderr}"
    );
    assert_eq!(
        stderr.matches("W-INVISIBLE-CHARACTER").count(),
        1,
        "{stderr}"
    );
    let (out, stdout, stderr) = phg(&dir, &["check", "--json", "main.phg"]);
    assert!(out.status.success() && stderr.is_empty(), "{stderr}");
    assert!(
        stdout.contains("\"code\":\"W-INVISIBLE-CHARACTER\""),
        "{stdout}"
    );
    std::fs::remove_dir_all(&dir).expect("remove the project");
}
