//! R3b (DEC-720) — the durable copy verbs of `Core.FileSystemModule`: `copyAtomic` (replaces the
//! target whole) and `copyNew` (never overwrites). Both keep the SOURCE's mode, set on the private
//! temp before any byte lands, and leave no temp file behind.
//!
//! Every behaviour runs on the three legs — the tree-walker, the VM and the transpiled PHP — each in
//! its own fresh folder.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::path::{Path, PathBuf};

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.FileSystemModule.FileSystemNotFoundError;
import Core.FileSystemModule.FileSystemAlreadyExistsError;
import Core.FileSystemModule.FileSystemIsADirectoryError;
"#;

fn program(body: &str) -> String {
    format!("{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n")
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj-fcd-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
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

fn run_php(php: &str, src: &str, tag: &str) -> String {
    let code = cmd_transpile(src).expect("program transpiles");
    let dir = scratch(&format!("{tag}-phpsrc"));
    let file = dir.join("prog.php");
    std::fs::write(&file, code).unwrap();
    let out = std::process::Command::new(php)
        .arg(&file)
        .output()
        .expect("php runs");
    assert!(
        out.status.success(),
        "php leg failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Run `make(root)` on every leg, each in a fresh `root` prepared by `setup`, and assert `expected`
/// plus `check(root)` after each run.
fn every_leg(
    tag: &str,
    setup: impl Fn(&Path),
    make: impl Fn(&str) -> String,
    expected: &str,
    check: impl Fn(&Path),
) {
    let php = php_bin();
    for leg in ["tree", "vm", "php"] {
        let root = scratch(&format!("{tag}-{leg}"));
        setup(&root);
        let src = make(&root.to_str().unwrap().replace('\\', "/"));
        let got = match leg {
            "tree" => cmd_treewalk(&src).expect("runs on the tree-walker"),
            "vm" => cmd_run(&src).expect("runs on the VM"),
            _ => match &php {
                Some(php) => run_php(php, &src, tag),
                None => {
                    let _ = std::fs::remove_dir_all(&root);
                    continue;
                }
            },
        };
        assert_eq!(got, expected, "{leg} leg output");
        check(&root);
        let _ = std::fs::remove_dir_all(&root);
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn text(p: PathBuf) -> String {
    std::fs::read_to_string(p).unwrap()
}

/// Each case prints one line: `ok` on success, else the error class it raised.
fn attempt(call: &str) -> String {
    format!(
        r#"  try {{ {call}; Output.printLine("ok"); }}
  catch (FileSystemNotFoundError e) {{ Output.printLine("not found"); }}
  catch (FileSystemAlreadyExistsError e) {{ Output.printLine("already exists"); }}
  catch (FileSystemIsADirectoryError e) {{ Output.printLine("is a directory"); }}
  catch (FileSystemError e) {{ Output.printLine("other: {{e.message}}"); }}
"#
    )
}

#[test]
fn the_copy_verbs_copy_the_bytes_refuse_what_they_must_and_leave_no_temp() {
    every_leg(
        "verbs",
        |root| {
            std::fs::write(root.join("src.txt"), "hello\nworld").unwrap();
            std::fs::write(root.join("old.txt"), "old, and longer than the source").unwrap();
            std::fs::write(root.join("kept.txt"), "kept").unwrap();
            std::fs::create_dir(root.join("dir")).unwrap();
        },
        |r| {
            let mut body = String::new();
            for call in [
                // copyAtomic replaces an existing target whole and creates a missing one.
                format!(r#"FileSystem.copyAtomic("{r}/src.txt", "{r}/old.txt")"#),
                format!(r#"FileSystem.copyAtomic("{r}/src.txt", "{r}/fresh.txt")"#),
                // copyNew creates, and refuses an existing name without touching it.
                format!(r#"FileSystem.copyNew("{r}/src.txt", "{r}/new.txt")"#),
                format!(r#"FileSystem.copyNew("{r}/src.txt", "{r}/kept.txt")"#),
                // The source is checked first: a missing one is NotFound even onto an existing name.
                format!(r#"FileSystem.copyNew("{r}/none.txt", "{r}/kept.txt")"#),
                format!(r#"FileSystem.copyAtomic("{r}/none.txt", "{r}/kept.txt")"#),
                // A folder as the source, a folder at the target, a missing target folder.
                format!(r#"FileSystem.copyAtomic("{r}/dir", "{r}/x.txt")"#),
                format!(r#"FileSystem.copyNew("{r}/dir", "{r}/x.txt")"#),
                format!(r#"FileSystem.copyAtomic("{r}/src.txt", "{r}/dir")"#),
                format!(r#"FileSystem.copyNew("{r}/src.txt", "{r}/dir")"#),
                format!(r#"FileSystem.copyAtomic("{r}/src.txt", "{r}/missing/x.txt")"#),
                format!(r#"FileSystem.copyNew("{r}/src.txt", "{r}/missing/x.txt")"#),
            ] {
                body.push_str(&attempt(&call));
            }
            program(&body)
        },
        "ok\nok\nok\nalready exists\nnot found\nnot found\nis a directory\nis a directory\n\
         is a directory\nis a directory\nnot found\nnot found\n",
        |root| {
            assert_eq!(
                names(root),
                [
                    "dir",
                    "fresh.txt",
                    "kept.txt",
                    "new.txt",
                    "old.txt",
                    "src.txt"
                ],
                "no temp file, no reservation and no folder were left behind"
            );
            assert!(
                names(&root.join("dir")).is_empty(),
                "nothing landed inside the folder"
            );
            for n in ["old.txt", "fresh.txt", "new.txt"] {
                assert_eq!(
                    text(root.join(n)),
                    "hello\nworld",
                    "{n} holds the source bytes"
                );
            }
            assert_eq!(
                text(root.join("kept.txt")),
                "kept",
                "a refused copy left the target alone"
            );
        },
    );
}

/// DEC-720: the copy takes the SOURCE's mode, whatever the replaced target had (unlike
/// `writeAtomic`, which keeps the target's, DEC-715).
#[cfg(unix)]
#[test]
fn the_copy_verbs_keep_the_sources_mode() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
    let set = |p: &Path, m: u32| {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
    };
    every_leg(
        "mode",
        |root| {
            for (n, m) in [("private", 0o600), ("exec", 0o755), ("open", 0o644)] {
                let p = root.join(n);
                std::fs::write(&p, n).unwrap();
                set(&p, m);
            }
            let t = root.join("locked.txt");
            std::fs::write(&t, "old").unwrap();
            set(&t, 0o600);
        },
        |r| {
            program(&format!(
                "{}{}{}",
                attempt(&format!(r#"FileSystem.copyNew("{r}/private", "{r}/a")"#)),
                attempt(&format!(r#"FileSystem.copyAtomic("{r}/exec", "{r}/b")"#)),
                attempt(&format!(
                    r#"FileSystem.copyAtomic("{r}/open", "{r}/locked.txt")"#
                )),
            ))
        },
        "ok\nok\nok\n",
        |root| {
            assert_eq!(mode(&root.join("a")), 0o600, "copyNew keeps 0600");
            assert_eq!(mode(&root.join("b")), 0o755, "copyAtomic keeps 0755");
            assert_eq!(
                mode(&root.join("locked.txt")),
                0o644,
                "a replaced 0600 target takes the 0644 source's mode"
            );
            assert_eq!(text(root.join("locked.txt")), "open");
        },
    );
}

/// A source whose read fails part-way (`/proc/self/mem` at offset 0: EIO) fails the copy after the
/// reservation and the temp exist; both are removed and a replaced target is left as it was.
#[cfg(target_os = "linux")]
#[test]
fn a_copy_whose_source_read_fails_leaves_nothing_behind() {
    every_leg(
        "abandon",
        |root| std::fs::write(root.join("kept.txt"), "kept").unwrap(),
        |r| {
            program(&format!(
                "{}{}",
                attempt(&format!(
                    r#"FileSystem.copyNew("/proc/self/mem", "{r}/new.txt")"#
                )),
                attempt(&format!(
                    r#"FileSystem.copyAtomic("/proc/self/mem", "{r}/kept.txt")"#
                )),
            ))
            .replace("other: {e.message}", "io error")
        },
        "io error\nio error\n",
        |root| {
            assert_eq!(names(root), ["kept.txt"], "no reservation and no temp left");
            assert_eq!(text(root.join("kept.txt")), "kept");
        },
    );
}

/// DEC-719: `copyNew` never writes through a link, a dangling one included.
#[cfg(unix)]
#[test]
fn copy_new_refuses_a_dangling_link() {
    every_leg(
        "link",
        |root| {
            std::fs::write(root.join("src.txt"), "x").unwrap();
            std::os::unix::fs::symlink(root.join("nowhere.txt"), root.join("link.txt")).unwrap();
        },
        |r| {
            program(&attempt(&format!(
                r#"FileSystem.copyNew("{r}/src.txt", "{r}/link.txt")"#
            )))
        },
        "already exists\n",
        |root| {
            assert!(
                !root.join("nowhere.txt").exists(),
                "nothing was written through the link"
            );
            assert_eq!(names(root), ["link.txt", "src.txt"]);
        },
    );
}
