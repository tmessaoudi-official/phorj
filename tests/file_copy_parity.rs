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
    for (name, imports, body) in cases {
        for leg in ["tree", "vm", "php"] {
            let root = scratch(&format!("mode-{name}-{leg}"));
            let src_file = root.join("secret.toml");
            std::fs::write(&src_file, "token = 1\n").unwrap();
            std::fs::set_permissions(&src_file, std::fs::Permissions::from_mode(0o600)).unwrap();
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
            assert_eq!(out, "copied\n", "{name} on {leg}");
            let mode = std::fs::metadata(root.join("secret.bak"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            assert_eq!(
                mode, 0o600,
                "{name} on {leg}: the copy keeps the source's mode"
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}

#[test]
fn every_file_mutator_faults_on_every_leg_when_the_os_call_fails() {
    // Each call fails: the folder `missing` does not exist, nor does `nope`.
    let calls = [
        ("write", "File.write(\"{r}/missing/a.txt\", \"x\");"),
        ("append", "File.append(\"{r}/missing/a.txt\", \"x\");"),
        ("delete", "File.delete(\"{r}/nope\");"),
        ("rename", "File.rename(\"{r}/nope\", \"{r}/b\");"),
        ("copy", "int n = File.copy(\"{r}/nope\", \"{r}/b\");"),
    ];
    let php = php_bin();
    // Every verb is checked before failing, so one red run names every twin that goes on.
    let mut wrong = Vec::new();
    for (verb, call) in calls {
        let root = scratch(&format!("fail-{verb}"));
        let r = root.to_str().unwrap().replace('\\', "/");
        let src = program(
            "import Core.File;",
            &format!(
                "{}\nOutput.printLine(\"went on\");",
                call.replace("{r}", &r)
            ),
        );
        if cmd_treewalk(&src).is_ok() {
            wrong.push(format!("{verb}: the tree-walker went on"));
        }
        if cmd_run(&src).is_ok() {
            wrong.push(format!("{verb}: the VM went on"));
        }
        if let Some(php) = &php {
            let (ok, out) = run_php(php, &src, &format!("fail-{verb}"));
            if ok || out.contains("went on") {
                wrong.push(format!("{verb}: the PHP leg went on (exit ok={ok})"));
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
