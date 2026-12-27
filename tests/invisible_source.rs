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

/// A file name, a word of the command line and a test's name are quoted in messages that are no
/// diagnostic: none of them reaches the terminal as a control character or writes a line of its own.
#[cfg(unix)]
#[test]
fn a_name_in_a_message_is_shown_and_obeyed_by_nothing() {
    let dir = project(
        "names",
        "package Lib;\nfunction greet(): string { return \"hi\"; }\n",
    );
    let bad = "a\u{1b}]0;PWN\u{7}\u{9b}1m\nerror: forged";
    let shown = r"a\u{1B}]0;PWN\u{7}\u{9B}1m\u{A}error: forged";
    let file = format!("{bad}.phg");
    let tests = format!("{bad}t.phg");
    std::fs::write(
        dir.join(&file),
        "package Main;function  f(): int{return 1;}",
    )
    .expect("a file");
    let blocks =
        "package Main;\nimport Core.Test;\ntest \"n\u{1b}[31m\" { Test.assertEqual(1, 2); }\n";
    std::fs::write(dir.join(&tests), blocks).expect("a test file");
    let missing = format!("{bad}.none");
    // Files with an error in them, or with none.
    let (types, syntax) = (format!("{bad}y.phg"), format!("{bad}s.phg"));
    let (good, php) = (format!("{bad}g.phg"), format!("{bad}.php"));
    let (tree, drafts) = (format!("{bad}d"), format!("{bad}out"));
    std::fs::create_dir_all(dir.join(&tree).join("two")).expect("a directory");
    for (name, text) in [
        (
            &types,
            "package Main;\nfunction f(): int { return \"s\"; }\n",
        ),
        (&syntax, "package Main;\nfunction (\n"),
        (&good, "package Main;\nfunction f(): int { return 1; }\n"),
        (&php, "<?php\nfunction f(int $a { return $a; }\n"),
        (
            &format!("{tree}/{php}"),
            "<?php\nfunction f(int $a { return $a; }\n",
        ),
        (
            &format!("{tree}/{bad}h.php"),
            "<?php\nfunction h(): int { return 1; }\n",
        ),
        (
            &format!("{tree}/two/{bad}h.php"),
            "<?php\nfunction i(): int { return 1; }\n",
        ),
        (
            &format!("{tree}/ok.php"),
            "<?php\nfunction g(): int { return 1; }\n",
        ),
    ] {
        std::fs::write(dir.join(name), text).expect("a file");
    }
    let verbs: [&[&str]; 8] = [
        &["run"],
        &["run", "--tree-walker"],
        &["check"],
        &["check", "--json"],
        &["transpile"],
        &["build"],
        &["serve"],
        &["test"],
    ];
    let mut wrong = Vec::new();
    for (args, name) in [
        (vec!["format", "--check", &file], shown),
        (vec!["format", &missing], shown),
        (vec!["run", &missing], shown),
        (vec!["parse", &missing], shown),
        (vec!["build", &missing], shown),
        (vec!["test", &missing], shown),
        (vec!["test", &tests], r"n\u{1B}[31m"),
        (vec!["serve", &missing], shown),
        (vec!["explain", bad], shown),
        (vec!["install"], "phorj.json"),
        (vec!["add", bad], "PWN\\u{7}\\u{9B}1m\n  error: forged"),
        (vec!["lift", &missing], shown),
        (vec!["lift", &php], "lift"),
        (vec!["lift", &tree, "-o", &drafts], shown),
        (vec!["rewrite-new", &good], shown),
        (vec!["rewrite-new", &missing], shown),
    ]
    .into_iter()
    .chain(verbs.iter().flat_map(|verb| {
        [(&types, ""), (&syntax, shown)].map(|(file, name)| {
            let args: Vec<&str> = verb.iter().copied().chain([file.as_str()]).collect();
            (args, name)
        })
    })) {
        let (_, stdout, stderr) = phg(&dir, &args);
        let said = format!("{stdout}{stderr}");
        let raw = |c: char| c.is_control() && c != '\n';
        let forged = said.contains("\nerror: forged");
        if !said.contains(name) || said.contains(raw) || forged {
            wrong.push(format!("{args:?}: {said:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let report =
        std::fs::read_to_string(dir.join(&drafts).join("LIFT-REPORT.md")).expect("a report");
    for name in [format!("{shown}.php"), format!("{shown}h.phg")] {
        assert!(report.contains(&name), "{report}");
    }
    assert!(!report.contains("\nerror: forged"), "{report}");
    std::fs::remove_dir_all(&dir).expect("remove the project");
}

/// A path is written into a message through `one_line`, and nowhere as it is.
#[test]
fn no_path_is_written_raw_into_a_message() {
    // Not a message: an argument of a program, an address, text a program gets or a file of its own. The package
    // manager makes its messages safe where it returns them.
    let other = ["src/ext/", "src/lsp/", "src/pm/", "src/tempdir.rs"];
    let mut raw = Vec::new();
    let mut dirs = vec![std::path::PathBuf::from("src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).expect("the sources").flatten() {
            let path = entry.path();
            let name = path.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if name.contains("tests") || other.iter().any(|o| name.starts_with(o)) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let shipped = text.split("#[cfg(test)]\nmod tests").next().unwrap_or("");
            for (i, line) in shipped.lines().enumerate() {
                let message = !line.contains("ELF_PE_SECTION");
                if message && line.matches(".display()").count() > line.matches("one_line(").count()
                {
                    raw.push(format!("{name}:{}: {}", i + 1, line.trim()));
                }
            }
        }
    }
    assert!(raw.is_empty(), "{}", raw.join("\n"));
}
