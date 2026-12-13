//! DEC-681 (2a) — on unix, `Process.which` never tries a `PATHEXT` extension, on all three legs
//! (VM, tree-walker, transpiled PHP). Off unix it does (`src/native/registry_modules/process_run/
//! which_tests.rs`, run on Windows by CI's `fs-windows`); the guard that keeps unix unchanged is one
//! line per leg (`cfg!(unix)` in `n_which`, `DIRECTORY_SEPARATOR === '/'` in `__phorj_proc_which`),
//! and only a child process with `PATHEXT` in its environment reaches it.
//!
//! The directory holds an executable `tool.exe` and nothing named `tool`: `tool` must be `null`
//! with `PATHEXT=.exe` set, while `tool.exe` by its full name is found in the same run, so the
//! `null` cannot come from a lookup that finds nothing at all.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// The PHP oracle as an absolute path (`PHORJ_PHP`, else `php` on this process's PATH), or `None`
/// to skip the PHP leg (`PHORJ_SKIP_PHP=1`, or no PHP, which fails under `PHORJ_REQUIRE_PHP=1`).
/// Absolute because each leg runs with the test's own PATH.
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let abs = Command::new(&cand)
        .args(["-n", "-r", "echo PHP_BINARY;"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .filter(|p| p.starts_with('/'));
    if abs.is_none() {
        eprintln!(
            "SKIP which pathext php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it"
        );
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
    }
    abs
}

const SRC: &str = "package Main;\nimport Core.Output;\nimport Core.String;\nimport Core.Process;\n\
import Core.Environment;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
#[Entry(kind: EntryKind.Cli)] function main(): void {\n\
string root = Environment.get(\"WHICH_ROOT\") ?? \"?\";\n\
Output.printLine(\"tool=\" + (Process.which(\"tool\") ?? \"null\").replace(root, \"<root>\"));\n\
Output.printLine(\"tool.exe=\" + (Process.which(\"tool.exe\") ?? \"null\").replace(root, \"<root>\"));\n}\n";

#[test]
fn pathext_is_never_tried_on_unix_on_every_leg() {
    let root = std::env::temp_dir().join(format!("phorj-which-pathext-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let exe = bin.join("tool.exe");
    fs::write(&exe, "#!/bin/sh\n").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    let file = root.join("prog.phg");
    fs::write(&file, SRC).unwrap();
    let run = |argv: &[&str]| {
        let out = Command::new(argv[0])
            .args(&argv[1..])
            .env_clear()
            .env("WHICH_ROOT", &root)
            .env("PATH", &bin)
            .env("PATHEXT", ".exe")
            .current_dir(&root)
            .output()
            .expect("leg runs");
        assert!(
            out.status.success(),
            "{argv:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let want = "tool=null\ntool.exe=<root>/bin/tool.exe\n";
    let f = file.to_str().unwrap();
    assert_eq!(run(&[BIN, "run", f]), want, "vm");
    assert_eq!(run(&[BIN, "run", "--tree-walker", f]), want, "tree-walker");
    if let Some(php) = php_bin() {
        let php_file = root.join("prog.php");
        fs::write(
            &php_file,
            phorj::cli::cmd_transpile(SRC).expect("transpiles"),
        )
        .unwrap();
        let pf = php_file.to_str().unwrap();
        assert_eq!(
            run(&[&php, "-n", "-d", "display_errors=stderr", pf]),
            want,
            "php"
        );
    }
    let _ = fs::remove_dir_all(&root);
}
