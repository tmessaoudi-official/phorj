//! `FileSystem.walk` over a tree with directory links. It follows links but enters each real directory
//! once: a directory reached a second time (a loop back to an ancestor, or a second link to a directory
//! already walked) is skipped and not listed. A link to a file is listed under its own name. Every leg.
#![cfg(unix)]

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::sync::mpsc;
use std::time::Duration;

const EXPECTED: &str = "walk a.txt\nwalk alias.txt\nwalk sub/b.txt\n";

fn fixture(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("phorj-walk-links-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("a.txt"), "a").unwrap();
    std::fs::write(root.join("sub/b.txt"), "b").unwrap();
    std::os::unix::fs::symlink("..", root.join("sub/up")).unwrap();
    std::os::unix::fs::symlink("sub", root.join("twin")).unwrap();
    std::os::unix::fs::symlink("a.txt", root.join("alias.txt")).unwrap();
    root
}

fn program(root: &std::path::Path) -> String {
    format!(
        r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
#[Entry(kind: EntryKind.Cli)] function main(): void {{
  try {{
    List<string> all = FileSystem.walk("{}");
    for (string f in all) {{ Output.printLine("walk {{f}}"); }}
  }} catch (FileSystemError e) {{ Output.printLine("error {{e.message}}"); }}
}}
"#,
        root.display()
    )
}

/// Runs `f` on a thread with a 256 MB stack and a 60 s bound, so a walk that loops fails the test
/// instead of hanging the suite.
fn bounded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            let _ = tx.send(f());
        })
        .unwrap();
    rx.recv_timeout(Duration::from_secs(60))
        .expect("walk finished within 60 s (a loop through a directory link never ends)")
}

#[test]
fn walk_enters_each_real_directory_once_on_both_backends() {
    let root = fixture("native");
    let src = program(&root);
    let (tree, vm) = bounded(move || {
        let tree = cmd_treewalk(&src).expect("interpreter runs");
        let vm = cmd_run(&src).expect("VM runs");
        (tree, vm)
    });
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(tree, EXPECTED, "interpreter walk");
    assert_eq!(vm, tree, "interp ≡ VM");
}

#[test]
fn walk_enters_each_real_directory_once_on_php() {
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = std::env::var("PHORJ_SKIP_PHP").as_deref() != Ok("1")
        && std::process::Command::new(&php)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
    if !ok {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        eprintln!("SKIP walk php leg: php not found");
        return;
    }
    let root = fixture("php");
    let code = cmd_transpile(&program(&root)).expect("transpiles");
    let file = root.with_extension("php");
    std::fs::write(&file, code).unwrap();
    let out = std::process::Command::new(&php)
        .arg("-d")
        .arg("max_execution_time=30")
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_file(&file);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        EXPECTED,
        "php walk; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// One directory mounted at two paths is two directories, as it is for PHP's `realpath`. Needs a mount
/// namespace, so it says so and stops where the machine gives none.
#[cfg(target_os = "linux")]
#[test]
fn walk_enters_a_directory_mounted_twice_at_both_paths() {
    let root = std::env::temp_dir().join(format!("phorj-walk-mount-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("tree/x")).unwrap();
    std::fs::create_dir_all(root.join("tree/y")).unwrap();
    std::fs::write(root.join("tree/x/f"), "f").unwrap();
    let file = root.join("main.phg");
    std::fs::write(&file, program(&root.join("tree"))).unwrap();
    let script = "mount --bind \"$1/tree/x\" \"$1/tree/y\" || exit 77; \"$2\" run \"$3\"; \"$2\" run --tree-walker \"$3\"";
    let out = std::process::Command::new("unshare")
        .args(["-rm", "sh", "-c", script, "sh"])
        .arg(&root)
        .arg(env!("CARGO_BIN_EXE_phg"))
        .arg(&file)
        .output();
    let _ = std::fs::remove_dir_all(&root);
    let out = match out {
        Ok(o) if o.status.code() != Some(77) && !o.stdout.is_empty() => o,
        other => return eprintln!("SKIP walk over a bind mount: {other:?}"),
    };
    let want = "walk x/f\nwalk y/f\n";
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("{want}{want}"),
        "{out:?}"
    );
}
