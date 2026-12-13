//! G11c (DEC-744) — `FileSystem.realPath(path)` resolves every link and every `.`/`..` against the
//! disk and returns the absolute path; the file must exist. On the tree-walker, the VM and the
//! transpiled PHP, each in a fresh folder.
//!
//! The failures carry the same kind on every leg: a missing file or a dangling link is
//! `FileSystemNotFoundError`, a file used as a folder (`f/`, `f/x`) `FileSystemNotADirectoryError`, a
//! link loop or a target whose name is not UTF-8 a plain `FileSystemIoError`, and `""` names nothing (`FileSystemNotFoundError`; PHP's own
//! `realpath('')` answers the working directory). `..` after a link is taken from the link's TARGET, as
//! the OS does, not by text.
//!
//! Unix only: making links on Windows needs a privilege CI does not have. The Windows `\\?\` prefix
//! that `canonicalize` returns there is stripped by a pure function unit-tested in
//! `src/native/fs_real_path.rs`.
#![cfg(unix)]

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.FileSystemModule.FileSystemIoError;
import Core.FileSystemModule.FileSystemNotFoundError;
import Core.FileSystemModule.FileSystemNotADirectoryError;
import Core.String;
import Core.Process;

function show(string root, string p): void {
  string at = String.replace(p, root, "ROOT");
  try { Output.printLine(at + " -> " + String.replace(FileSystem.realPath(p), root, "ROOT")); }
  catch (FileSystemNotFoundError e) { Output.printLine(at + " -> not found"); }
  catch (FileSystemNotADirectoryError e) { Output.printLine(at + " -> not a directory"); }
  catch (FileSystemIoError e) { Output.printLine(at + " -> io error"); }
  catch (FileSystemError e) { Output.printLine(at + " -> other " + e.message); }
}
"#;

fn program(root: &str) -> String {
    let r = root;
    format!(
        r#"{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{
  string r = "{r}";
  show(r, r + "/f");
  show(r, r + "/link-to-f");
  show(r, r + "/d/../f");
  show(r, r + "/rel-link");
  show(r, r + "/link-to-sub/..");
  show(r, r + "/d/./sub//");
  show(r, "f");
  show(r, ".");
  show(r, r + "/missing");
  show(r, r + "/dangling");
  show(r, r + "/f/");
  show(r, r + "/f/x");
  show(r, r + "/loop1");
  show(r, "");
  // The link leads to a file whose name is not UTF-8: a `string` cannot hold the answer.
  show(r, r + "/link-to-bad");
  // Another process retargets the link: the second call must see the new target. PHP caches
  // `realpath` answers, and only a change made by this process clears that cache by itself.
  show(r, r + "/link-to-t");
  discard Process.run("ln", ["-sfn", r + "/f", r + "/link-to-t"]);
  show(r, r + "/link-to-t");
}}
"#
    )
}

const EXPECTED: &str = "ROOT/f -> ROOT/f
ROOT/link-to-f -> ROOT/f
ROOT/d/../f -> ROOT/f
ROOT/rel-link -> ROOT/f
ROOT/link-to-sub/.. -> ROOT/d
ROOT/d/./sub// -> ROOT/d/sub
f -> ROOT/f
. -> ROOT
ROOT/missing -> not found
ROOT/dangling -> not found
ROOT/f/ -> not a directory
ROOT/f/x -> not a directory
ROOT/loop1 -> io error
 -> not found
ROOT/link-to-bad -> io error
ROOT/link-to-t -> ROOT/t
ROOT/link-to-t -> ROOT/f
";

fn setup(root: &Path) {
    std::fs::create_dir_all(root.join("d/sub")).unwrap();
    std::fs::write(root.join("f"), "x").unwrap();
    std::fs::write(root.join("t"), "x").unwrap();
    symlink(root.join("f"), root.join("link-to-f")).unwrap();
    symlink("d/../f", root.join("rel-link")).unwrap();
    symlink(root.join("d/sub"), root.join("link-to-sub")).unwrap();
    symlink(root.join("nope"), root.join("dangling")).unwrap();
    symlink(root.join("loop2"), root.join("loop1")).unwrap();
    symlink(root.join("loop1"), root.join("loop2")).unwrap();
    symlink(root.join("t"), root.join("link-to-t")).unwrap();
    let bad = root.join(std::ffi::OsStr::from_bytes(b"\xff"));
    std::fs::write(&bad, "x").unwrap();
    symlink(&bad, root.join("link-to-bad")).unwrap();
}

fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = std::process::Command::new(&cand)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        eprintln!("SKIP php leg: php not found — set PHORJ_REQUIRE_PHP=1 to require it");
    }
    ok.then_some(cand)
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj-realpath-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// Both tests move the PROCESS's working directory; plain `cargo test` runs them as threads of one process.
static CWD: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn real_path_resolves_links_and_classifies_failures_on_every_leg() {
    let _cwd = CWD.lock().unwrap_or_else(|e| e.into_inner());
    let php = php_bin();
    for leg in ["tree", "vm", "php"] {
        let root = scratch(leg);
        setup(&root);
        let src = program(root.to_str().unwrap());
        // `f` and `.` are relative: they resolve against the folder the program runs in.
        std::env::set_current_dir(&root).unwrap();
        let got = match leg {
            "tree" => cmd_treewalk(&src).expect("runs on the tree-walker"),
            "vm" => cmd_run(&src).expect("runs on the VM"),
            _ => {
                let Some(php) = &php else { continue };
                let src_dir = scratch("php-src");
                let file = src_dir.join("prog.php");
                std::fs::write(&file, cmd_transpile(&src).expect("transpiles")).unwrap();
                let out = std::process::Command::new(php)
                    .arg(&file)
                    .current_dir(&root)
                    .output()
                    .expect("php runs");
                let _ = std::fs::remove_dir_all(&src_dir);
                assert!(
                    out.status.success(),
                    "php leg failed: {}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                String::from_utf8_lossy(&out.stdout).into_owned()
            }
        };
        std::env::set_current_dir(std::env::temp_dir()).unwrap();
        assert_eq!(got, EXPECTED, "{leg} leg output");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A relative path whose working directory was removed names nothing: `NotFound` on every leg, even
/// when the same name exists under `/` (`tmp`). The PHP walk must not start from `/` when `getcwd()`
/// answers `false`. Linux lets a process remove the directory it stands in.
#[cfg(target_os = "linux")]
#[test]
fn a_relative_path_under_a_removed_working_directory_is_not_found_on_every_leg() {
    let _cwd = CWD.lock().unwrap_or_else(|e| e.into_inner());
    let src = format!(
        r#"{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{
  show("/no-such-root", "tmp");
}}
"#
    );
    let want = "tmp -> not found\n";
    let gone = scratch("gone");
    std::env::set_current_dir(&gone).unwrap();
    std::fs::remove_dir(&gone).unwrap();
    let tree = cmd_treewalk(&src).expect("runs on the tree-walker");
    let vm = cmd_run(&src).expect("runs on the VM");
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    assert_eq!(tree, want, "tree leg");
    assert_eq!(vm, want, "vm leg");
    if let Some(php) = php_bin() {
        let src_dir = scratch("gone-src");
        let file = src_dir.join("prog.php");
        std::fs::write(&file, cmd_transpile(&src).expect("transpiles")).unwrap();
        // The shell enters the folder, removes it and only then starts php in it.
        let script = format!(
            "mkdir -p '{d}' && cd '{d}' && rmdir '{d}' && exec '{php}' '{f}'",
            d = gone.display(),
            f = file.display()
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&script)
            .output()
            .expect("sh runs");
        let _ = std::fs::remove_dir_all(&src_dir);
        assert!(
            out.status.success(),
            "php leg failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout), want, "php leg");
    }
}
