//! G11b (DEC-743) — `Process.workingDirectory()` returns the process's current directory, as the OS
//! reports it, on the tree-walker, the VM and the transpiled PHP.
//!
//! nextest runs every test in its own process, so changing the directory here touches no other test.
//! A directory that can no longer be read (removed while the process stands in it) faults on every leg:
//! whether it should instead be a typed, catchable error is PENDING (DEC-748).

use phorj::cli::{cmd_run, cmd_transpile, cmd_treewalk};

const PROGRAM: &str = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Process;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Output.printLine("[" + Process.workingDirectory() + "]");
}
"#;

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
    let dir = std::env::temp_dir().join(format!("phorj-cwd-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The OS reports the resolved directory (a /tmp that is a link reads as its target).
    dir.canonicalize().unwrap()
}

/// Both tests set the PROCESS's working directory, and plain `cargo test` (CI's `gate-php85`) runs them as threads of
/// one process: each holds this lock while it moves the directory.
static CWD: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn working_directory_is_the_current_directory_on_every_leg() {
    let _cwd = CWD.lock().unwrap_or_else(|e| e.into_inner());
    let here = scratch("here");
    let src_dir = scratch("src");
    let want = format!("[{}]\n", here.to_str().unwrap());
    std::env::set_current_dir(&here).unwrap();
    assert_eq!(
        cmd_treewalk(PROGRAM).expect("tree-walker"),
        want,
        "tree leg"
    );
    assert_eq!(cmd_run(PROGRAM).expect("vm"), want, "vm leg");
    if let Some(php) = php_bin() {
        let file = src_dir.join("prog.php");
        std::fs::write(&file, cmd_transpile(PROGRAM).expect("transpiles")).unwrap();
        let out = std::process::Command::new(php)
            .arg(&file)
            .current_dir(&here)
            .output()
            .expect("php runs");
        assert!(
            out.status.success(),
            "php: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout), want, "php leg");
    }
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    let _ = std::fs::remove_dir_all(&here);
    let _ = std::fs::remove_dir_all(&src_dir);
}

/// Linux lets a process remove the directory it stands in; the OS then refuses to name it.
#[cfg(target_os = "linux")]
#[test]
fn a_removed_working_directory_faults_on_every_leg() {
    let _cwd = CWD.lock().unwrap_or_else(|e| e.into_inner());
    let gone = scratch("gone");
    let src_dir = scratch("gone-src");
    std::env::set_current_dir(&gone).unwrap();
    std::fs::remove_dir(&gone).unwrap();
    let tree = cmd_treewalk(PROGRAM).expect_err("tree-walker faults");
    let vm = cmd_run(PROGRAM).expect_err("vm faults");
    assert!(tree.contains("Process.workingDirectory"), "tree: {tree}");
    assert!(vm.contains("Process.workingDirectory"), "vm: {vm}");
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    if let Some(php) = php_bin() {
        let file = src_dir.join("prog.php");
        std::fs::write(&file, cmd_transpile(PROGRAM).expect("transpiles")).unwrap();
        // The shell enters the folder, removes it and only then starts php in it. Errors go to
        // stderr, as in the differential: CI's image PHP has no php.ini and would print the
        // uncaught fault on stdout.
        let script = format!(
            "mkdir -p '{d}' && cd '{d}' && rmdir '{d}' && exec '{php}' -d display_errors=stderr '{f}'",
            d = gone.display(),
            f = file.display()
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&script)
            .output()
            .expect("sh runs");
        assert!(!out.status.success(), "php leg must fault");
        assert!(
            out.stdout.is_empty(),
            "nothing printed: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        let all = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(all.contains("Process.workingDirectory"), "php: {all}");
    }
    let _ = std::fs::remove_dir_all(&src_dir);
}
