//! The PHP twins run under the oracle (`PHORJ_PHP`) on paths a Phorj program cannot set up: no
//! native makes a symlink or reads the process id, so these call the helpers directly.

use super::FS_DURABLE_HELPERS;
use std::process::Command;

/// Runs `body` after the helpers under the oracle; `None` when no oracle is configured and
/// `PHORJ_REQUIRE_PHP` is unset (the gate sets it, so a missing PHP fails there).
fn run_php(dir: &std::path::Path, body: &str) -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let php = match std::env::var("PHORJ_PHP") {
        Ok(p) => p,
        Err(_) if std::env::var_os("PHORJ_REQUIRE_PHP").is_some() => {
            panic!("PHORJ_REQUIRE_PHP is set but PHORJ_PHP is not")
        }
        Err(_) => {
            eprintln!("SKIP: PHORJ_PHP is not set");
            return None;
        }
    };
    let script = dir.join("harness.php");
    std::fs::write(&script, format!("<?php\n{FS_DURABLE_HELPERS}\n{body}\n")).unwrap();
    let out = Command::new(php)
        .arg("-n")
        .arg(&script)
        .arg(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "php failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(String::from_utf8(out.stdout).unwrap())
}

#[test]
fn the_php_temp_writer_never_follows_a_link_at_its_temp_name() {
    // A dangling link planted at the first temp name: `fopen($t, 'x')` would create the link's target
    // and the rename would then put the LINK in place of the file. The native leg's O_EXCL refuses it.
    let d = std::env::temp_dir().join(format!("phorj-php-temp-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let body = r#"$d = $argv[1];
symlink("$d/elsewhere", "$d/.b.json.tmp-" . getmypid() . "-0");
$t = __phorj_fs_temp_write($d, "$d/b.json", "data", null);
echo $t === null ? "null" : basename($t), "\n";
echo file_exists("$d/elsewhere") ? "followed" : "not followed", "\n";"#;
    if let Some(out) = run_php(&d, body) {
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[1], "not followed", "{out}");
        assert!(lines[0].ends_with("-1"), "the next free temp name: {out}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_php_temp_has_its_final_mode_before_the_first_byte() {
    // WRITEATOMIC-TEMP-READABLE on the PHP leg: the temp `__phorj_fs_temp_open` hands back, before any
    // byte is written, already has the mode the result keeps (0600 must never be 0644 first).
    let d = std::env::temp_dir().join(format!("phorj-php-temp-mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let body = r#"$d = $argv[1];
foreach ([0600, 0644] as $m) {
    [$t, $h] = __phorj_fs_temp_open($d, "$d/conf.toml", $m);
    clearstatcache();
    echo decoct(fileperms($t) & 0777), " ", filesize($t), "\n";
    fclose($h); unlink($t);
}"#;
    if let Some(out) = run_php(&d, body) {
        assert_eq!(out, "600 0\n644 0\n", "the mode of the empty temp");
    }
    let _ = std::fs::remove_dir_all(&d);
}
