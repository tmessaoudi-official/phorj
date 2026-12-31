//! A program on every leg: the VM with native code and without, the tree-walker and the PHP it becomes.

use std::fs;
use std::process::Command;

pub const BIN: &str = env!("CARGO_BIN_EXE_phg");

pub fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .args(["-n", "-r", "echo 1;"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("SKIP php leg: php not found; set PHORJ_REQUIRE_PHP=1 to require it");
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        return None;
    }
    Some(cand)
}

fn out(argv: &[&str]) -> String {
    let o = Command::new(argv[0]).args(&argv[1..]).output().unwrap();
    assert!(
        o.status.success(),
        "{argv:?}: {}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// The stdout of `src`, the same on every leg. `name` is of this test alone.
pub fn every_leg(name: &str, src: &str) -> String {
    let dir = std::env::temp_dir().join(format!("phorj-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.phg");
    fs::write(&file, src).unwrap();
    let f = file.to_str().unwrap();
    let vm = out(&[BIN, "run", f]);
    assert_eq!(out(&[BIN, "run", "--no-jit", f]), vm, "no-jit");
    assert_eq!(out(&[BIN, "run", "--tree-walker", f]), vm, "tree-walker");
    let code = phorj::cli::cmd_transpile(src).expect("transpiles");
    if let Some(php) = php_bin() {
        let php_file = dir.join("prog.php");
        fs::write(&php_file, code).unwrap();
        let strict = ["-n", "-d", "error_reporting=-1", "-d", "display_errors=1"];
        let mut argv = vec![php.as_str()];
        argv.extend(strict);
        argv.push(php_file.to_str().unwrap());
        assert_eq!(out(&argv), vm, "php");
    }
    let _ = fs::remove_dir_all(&dir);
    vm
}
