//! The command-line tools, run as a user runs them: the examples in `--help`, `benchmark --vs-php` and the
//! project folders whose names are not plain ASCII.

use std::path::PathBuf;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

fn phg(args: &[&str]) -> (String, bool) {
    let out = Command::new(BIN).args(args).output().unwrap();
    let text = [out.stdout, out.stderr].concat();
    (String::from_utf8(text).unwrap(), out.status.success())
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj_tools_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The oracle, or `None` when there is none or the run asks for no PHP.
fn oracle() -> Option<String> {
    let php = std::env::var("PHORJ_PHP").ok()?;
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    Command::new(&php).arg("-v").output().ok()?;
    Some(php)
}

/// Every program a help page shows after `-e '…'` runs as it is printed.
#[test]
fn the_programs_in_the_help_pages_run() {
    let mut ran = 0;
    for verb in [
        "run",
        "check",
        "disassemble",
        "parse",
        "lex",
        "transpile",
        "benchmark",
    ] {
        let (page, _) = phg(&[verb, "--help"]);
        for shown in page.split("-e '").skip(1) {
            let Some((program, _)) = shown.split_once('\'') else {
                continue;
            };
            if !program.starts_with("package") {
                continue;
            }
            let (said, ok) = phg(&[verb, "-e", program]);
            assert!(ok, "phg {verb} -e '{program}': {said}");
            ran += 1;
        }
    }
    assert!(ran >= 2, "only {ran} programs found");
}

/// The PHP a benchmark is measured against is the one asked for, and its label says what it ran with.
#[test]
fn a_benchmark_names_the_php_it_timed() {
    let dir = scratch("bench");
    let file = dir.join("b.phg");
    let text = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n\
                #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { Output.printLine(\"x\"); }\n";
    std::fs::write(&file, text).unwrap();
    let bench = |php: &str| {
        let mut run = Command::new(BIN);
        run.args(["benchmark", file.to_str().unwrap(), "--vs-php"]);
        let out = run.env("PHORJ_PHP", php).output().unwrap();
        String::from_utf8([out.stdout, out.stderr].concat()).unwrap()
    };
    let said = bench("/no/such/php");
    assert!(said.contains("`/no/such/php` does not run"), "{said}");
    if let Some(php) = oracle() {
        let said = bench(&php);
        for part in ["PHP 8.", "OPcache o", "JIT o", "php.ini: "] {
            assert!(said.contains(part), "no `{part}`: {said}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A class outside the folder of the entry file is found from there.
#[test]
fn a_split_build_finds_a_class_outside_the_entry_folder() {
    let Some(php) = oracle() else {
        eprintln!("SKIP: no php");
        return;
    };
    let dir = scratch("split");
    let write = |path: &str, text: &str| {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        "vendor/Acme/Shop/Box.phg",
        "package Acme.Shop;\nclass Box { constructor(public int n) {} }\n",
    );
    write(
        "bin/main.phg",
        "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n\
         import Acme.Shop.Box;\n\
         #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { Output.print(\"{new Box(7).n}\"); }\n",
    );
    write(
        "host.php",
        "<?php\nrequire __DIR__ . '/bin/_phorj/runtime.php';\n\\Main\\main();\n",
    );
    // From the project's folder and from the entry's own.
    for (from, entry) in [(".", "bin/main.phg"), ("bin", "main.phg")] {
        let mut build = Command::new(BIN);
        build
            .current_dir(dir.join(from))
            .args(["build", entry, "--php"]);
        let out = build.output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let ran = Command::new(&php)
            .arg("-n")
            .arg(dir.join("host.php"))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&ran.stdout),
            "7",
            "from {from}: {ran:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
