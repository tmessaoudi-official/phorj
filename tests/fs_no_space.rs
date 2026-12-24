//! G11a (DEC-742) — a write that fails because the disk is full throws `FileSystemNoSpaceError`, a
//! subclass of `FileSystemIoError`, on the tree-walker, the VM and the transpiled PHP.
//!
//! The full disk is `/dev/full` (Linux): every write to it fails with ENOSPC. Only verbs that write in
//! place are used on it: a verb that replaces, moves, copies or removes its target would act on the
//! device node itself (the suite may run as root).
//!
//! Not reached here: a full disk reported only by `fsync` (delayed allocation). Natively it classifies
//! the same way (`ErrorKind::StorageFull`); PHP's `fsync()` fails without a message, so the PHP twin
//! reports a plain `FileSystemIoError` there (disclosed in KNOWN_ISSUES.md).
#![cfg(target_os = "linux")]

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

const HEAD: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Bytes;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemIoError;
import Core.FileSystemModule.FileSystemNoSpaceError;
import Core.FileSystemModule.FileSystemError;
"#;

fn program(root: &str) -> String {
    format!(
        r#"{HEAD}#[Entry(kind: EntryKind.Cli)] function main(): void {{
  try {{ FileSystem.writeText("/dev/full", "x"); Output.printLine("writeText: no error"); }}
  catch (FileSystemNoSpaceError e) {{ Output.printLine("writeText: no space"); }}
  catch (FileSystemError e) {{ Output.printLine("writeText: other {{e.message}}"); }}
  try {{ FileSystem.appendText("/dev/full", "x"); Output.printLine("appendText: no error"); }}
  catch (FileSystemNoSpaceError e) {{ Output.printLine("appendText: no space"); }}
  catch (FileSystemError e) {{ Output.printLine("appendText: other {{e.message}}"); }}
  try {{ FileSystem.writeBytes("/dev/full", Bytes.fromString("x")); Output.printLine("writeBytes: no error"); }}
  catch (FileSystemNoSpaceError e) {{ Output.printLine("writeBytes: no space"); }}
  catch (FileSystemError e) {{ Output.printLine("writeBytes: other {{e.message}}"); }}
  try {{ FileSystem.copy("{root}/bad.txt", "/dev/full"); Output.printLine("copy: no error"); }}
  catch (FileSystemNoSpaceError e) {{ Output.printLine("copy: no space"); }}
  catch (FileSystemError e) {{ Output.printLine("copy: other {{e.message}}"); }}
  // Still a FileSystemIoError: code written before the subclass existed keeps catching it.
  try {{ FileSystem.writeText("/dev/full", "x"); }}
  catch (FileSystemIoError e) {{ Output.printLine("as io error: caught"); }}
  catch (FileSystemError e) {{ Output.printLine("as io error: missed"); }}
  // An I/O failure that is not a full disk stays a plain FileSystemIoError, though the full-disk
  // failures above left PHP's last-error slot holding "No space left on device".
  try {{ discard FileSystem.readText("{root}/bad.txt"); }}
  catch (FileSystemNoSpaceError e) {{ Output.printLine("not utf-8: wrongly no space"); }}
  catch (FileSystemIoError e) {{ Output.printLine("not utf-8: io error"); }}
  catch (FileSystemError e) {{ Output.printLine("not utf-8: other {{e.message}}"); }}
}}
"#
    )
}

const EXPECTED: &str =
    "writeText: no space\nappendText: no space\nwriteBytes: no space\ncopy: no space\n\
as io error: caught\nnot utf-8: io error\n";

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

fn scratch(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj-nospace-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_full_disk_throws_no_space_on_every_leg() {
    let php = php_bin();
    // `php-handler`: an application whose error handler throws for every error, the silenced ones too.
    for leg in ["tree", "vm", "php", "php-handler"] {
        let root = scratch(leg);
        std::fs::write(root.join("bad.txt"), [0xff, 0xfe]).unwrap();
        let src = program(root.to_str().unwrap());
        let got = match leg {
            "tree" => cmd_treewalk(&src).expect("runs on the tree-walker"),
            "vm" => cmd_run(&src).expect("runs on the VM"),
            _ => {
                let Some(php) = &php else { continue };
                let file = root.join("prog.php");
                std::fs::write(&file, cmd_transpile(&src).expect("transpiles")).unwrap();
                let before = root.join("before.php");
                let handler = "set_error_handler(function ($n, $m) { throw new Error($m); }); \
                     register_shutdown_function(function () { \
                     $h = new ReflectionFunction(set_error_handler(null)); \
                     if ($h->getNumberOfParameters() !== 2) { echo \"the handler is gone\\n\"; } });";
                let handler = if leg == "php" { "" } else { handler };
                std::fs::write(&before, format!("<?php {handler}")).unwrap();
                let out = std::process::Command::new(php)
                    .args(["-d", &format!("auto_prepend_file={}", before.display())])
                    .arg(&file)
                    .output()
                    .expect("php runs");
                assert!(
                    out.status.success(),
                    "php leg failed: {}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                String::from_utf8_lossy(&out.stdout).into_owned()
            }
        };
        assert_eq!(got, EXPECTED, "{leg} leg output");
        let _ = std::fs::remove_dir_all(&root);
    }
}
