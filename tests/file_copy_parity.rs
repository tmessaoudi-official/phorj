//! Two defects of the copy natives, found building R3 (2026-12-12), held on the three legs (the
//! tree-walker, the VM and the transpiled PHP):
//!
//! - FS-COPY-MODE: `FileSystem.copy` and `File.copy` of a `0600` file gave `0600` natively
//!   (`std::fs::copy` copies the permission bits) and the umask mode on PHP, whose `copy()` does not:
//!   the PHP leg widened a private file.
//! - FILE-COPY-FAILURE-SWALLOWED-PHP: every `Core.File` mutator faults natively when the OS call
//!   fails, while its PHP twin warned (or stayed silent) and the program went on.

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj-fcp-{tag}-{}", std::process::id()));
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

/// The PHP leg: (exit success, stdout).
fn run_php(php: &str, src: &str, tag: &str) -> (bool, String) {
    let code = cmd_transpile(src).expect("program transpiles");
    let dir = scratch(&format!("{tag}-phpsrc"));
    let file = dir.join("prog.php");
    std::fs::write(&file, code).unwrap();
    let out = std::process::Command::new(php)
        .arg("-n")
        .arg(&file)
        .output()
        .expect("php runs");
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn program(imports: &str, body: &str) -> String {
    format!(
        "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n\
         {imports}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n"
    )
}

#[cfg(unix)]
#[test]
fn a_copy_keeps_a_private_files_mode_on_every_leg() {
    use std::os::unix::fs::PermissionsExt;
    let cases = [
        (
            "fs",
            "import Core.FileSystemModule;\nimport Core.FileSystemModule.FileSystem;\nimport Core.FileSystemModule.FileSystemError;",
            "try { FileSystem.copy(\"{r}/secret.toml\", \"{r}/secret.bak\"); Output.printLine(\"copied\"); } catch (FileSystemError e) { Output.printLine(\"failed\"); }",
        ),
        (
            "file",
            "import Core.File;",
            "int n = File.copy(\"{r}/secret.toml\", \"{r}/secret.bak\"); Output.printLine(\"copied\");",
        ),
    ];
    let php = php_bin();
    // `existing`: the target is already there, readable by all; the copy replaces its bytes AND its mode.
    // `src_mode`: 0600 must not widen; 0755 must not narrow (the PHP twins open the target under a
    // `0077` umask, so only their `chmod` gives it the source's mode).
    let runs = cases
        .iter()
        .flat_map(|c| [(c, false), (c, true)])
        .flat_map(|(c, e)| [(c, e, 0o600), (c, e, 0o755)]);
    for ((name, imports, body), existing, src_mode) in runs {
        for leg in ["tree", "vm", "php"] {
            let root = scratch(&format!("mode-{name}-{existing}-{src_mode:o}-{leg}"));
            let src_file = root.join("secret.toml");
            std::fs::write(&src_file, "token = 1\n").unwrap();
            std::fs::set_permissions(&src_file, std::fs::Permissions::from_mode(src_mode)).unwrap();
            if existing {
                let old = root.join("secret.bak");
                std::fs::write(&old, "an older, longer copy\n").unwrap();
                std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o644)).unwrap();
            }
            let r = root.to_str().unwrap();
            let src = program(imports, &body.replace("{r}", r));
            let out = match leg {
                "tree" => cmd_treewalk(&src).expect("runs on the tree-walker"),
                "vm" => cmd_run(&src).expect("runs on the VM"),
                _ => match &php {
                    Some(php) => {
                        let (ok, out) = run_php(php, &src, &format!("mode-{name}"));
                        assert!(ok, "php leg failed: {out}");
                        out
                    }
                    None => continue,
                },
            };
            assert_eq!(
                out, "copied\n",
                "{name} on {leg}, existing target: {existing}, source {src_mode:o}"
            );
            assert_eq!(
                std::fs::read_to_string(root.join("secret.bak")).unwrap(),
                "token = 1\n",
                "{name} on {leg}, existing target: {existing}, source {src_mode:o}: the copy holds the source's bytes"
            );
            let mode = std::fs::metadata(root.join("secret.bak"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            assert_eq!(
                mode, src_mode,
                "{name} on {leg}, existing target: {existing}, source {src_mode:o}: the copy keeps the source's mode"
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}

#[test]
fn every_file_mutator_faults_on_every_leg_when_the_os_call_fails() {
    // Each call fails: the folder `missing` does not exist, nor does `nope`.
    // (label, verb, call); a folder is no file to copy, natively (`std::fs::copy`) as on PHP.
    let calls = [
        (
            "write",
            "write",
            "File.write(\"{r}/missing/a.txt\", \"x\");",
        ),
        (
            "append",
            "append",
            "File.append(\"{r}/missing/a.txt\", \"x\");",
        ),
        ("delete", "delete", "File.delete(\"{r}/nope\");"),
        ("rename", "rename", "File.rename(\"{r}/nope\", \"{r}/b\");"),
        (
            "copy",
            "copy",
            "int n = File.copy(\"{r}/nope\", \"{r}/b\");",
        ),
        (
            "copy a folder",
            "copy",
            "int n = File.copy(\"{r}\", \"{r}/b\");",
        ),
    ];
    let php = php_bin();
    // Every verb is checked before failing, so one red run names every twin that goes on.
    let mut wrong = Vec::new();
    for (label, verb, call) in calls {
        let root = scratch(&format!("fail-{}", label.replace(' ', "-")));
        let r = root.to_str().unwrap().replace('\\', "/");
        let src = program(
            "import Core.File;",
            &format!(
                "{}\nOutput.printLine(\"went on\");",
                call.replace("{r}", &r)
            ),
        );
        let fault = format!("File.{verb} failed");
        for (leg, res) in [("tree-walker", cmd_treewalk(&src)), ("VM", cmd_run(&src))] {
            match res {
                Ok(_) => wrong.push(format!("{label}: the {leg} went on")),
                Err(e) if !e.contains(&fault) => {
                    wrong.push(format!("{label}: the {leg} failed for another reason: {e}"))
                }
                Err(_) => {}
            }
        }
        if let Some(php) = &php {
            let (ok, out) = run_php(php, &src, &format!("fail-{}", label.replace(' ', "-")));
            if ok || out.contains("went on") || !out.contains(&fault) {
                wrong.push(format!(
                    "{label}: the PHP leg went on or failed otherwise (exit ok={ok}): {out}"
                ));
            }
        }
        if label == "copy a folder" && root.join("b").exists() {
            wrong.push(format!("{label}: a target was left behind"));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// `std::fs::copy` gives the source's mode only to a REGULAR target (it leaves `/dev/null` alone,
/// strace 2026-12-12); the PHP twins `chmod`ed any target. A FIFO stands in for a device node: its
/// mode must not move, and the reader gets the bytes.
#[cfg(unix)]
#[test]
fn a_copy_leaves_the_mode_of_a_target_that_is_not_a_regular_file() {
    use std::os::unix::fs::PermissionsExt;
    let cases = [
        (
            "fs",
            "import Core.FileSystemModule;\nimport Core.FileSystemModule.FileSystem;\nimport Core.FileSystemModule.FileSystemError;",
            "try { FileSystem.copy(\"{r}/secret.toml\", \"{r}/pipe\"); Output.printLine(\"copied\"); } catch (FileSystemError e) { Output.printLine(\"failed\"); }",
        ),
        (
            "file",
            "import Core.File;",
            "int n = File.copy(\"{r}/secret.toml\", \"{r}/pipe\"); Output.printLine(\"copied\");",
        ),
    ];
    let php = php_bin();
    for (name, imports, body) in cases {
        for leg in ["tree", "vm", "php"] {
            if leg == "php" && php.is_none() {
                continue;
            }
            let root = scratch(&format!("fifo-{name}-{leg}"));
            let src_file = root.join("secret.toml");
            std::fs::write(&src_file, "token = 1\n").unwrap();
            std::fs::set_permissions(&src_file, std::fs::Permissions::from_mode(0o600)).unwrap();
            let pipe = root.join("pipe");
            let made = std::process::Command::new("mkfifo").arg(&pipe).status();
            assert!(made.is_ok_and(|s| s.success()), "mkfifo");
            std::fs::set_permissions(&pipe, std::fs::Permissions::from_mode(0o644)).unwrap();
            let reader_path = pipe.clone();
            let reader = std::thread::spawn(move || std::fs::read_to_string(reader_path).unwrap());
            let r = root.to_str().unwrap();
            let src = program(imports, &body.replace("{r}", r));
            let out = match leg {
                "tree" => cmd_treewalk(&src).expect("runs on the tree-walker"),
                "vm" => cmd_run(&src).expect("runs on the VM"),
                _ => run_php(php.as_deref().unwrap(), &src, &format!("fifo-{name}")).1,
            };
            assert_eq!(out, "copied\n", "{name} on {leg}");
            assert_eq!(
                reader.join().unwrap(),
                "token = 1\n",
                "{name} on {leg}: the bytes"
            );
            let mode = std::fs::metadata(&pipe).unwrap().permissions().mode() & 0o7777;
            assert_eq!(
                mode, 0o644,
                "{name} on {leg}: a FIFO target keeps its own mode"
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}
