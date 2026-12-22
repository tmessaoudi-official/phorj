//! SLEEP-USLEEP-OVERFLOW: the PHP half of `Time.sleep` passed `ms * 1000` to `usleep`, whose limit is
//! 4294967295 microseconds (about 71 minutes), so any longer sleep died at once on PHP with a
//! ValueError (a huge one with a TypeError, the product having become a float), while the native legs
//! sleep. The helper now sleeps in slices of at most one second; a long sleep must still be sleeping
//! after a moment, as the native legs are.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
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

#[test]
fn a_sleep_longer_than_usleep_allows_keeps_sleeping_on_php() {
    let Some(php) = php_bin() else { return };
    for ms in ["4294968", "9223372036854775807"] {
        let src = format!(
            "package Main;\nimport Core.Output;\nimport Core.Time;\nimport Core.Time.Duration;\n\
             import Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
             #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n    \
             Output.printLine(\"start\");\n    Time.sleep(Duration.milliseconds({ms}));\n    \
             Output.printLine(\"woke\");\n}}\n"
        );
        let code = phorj::cli::cmd_transpile(&src).expect("transpiles");
        let dir = std::env::temp_dir().join(format!("phorj-sleep-php-{}-{ms}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.php");
        std::fs::write(&file, code).unwrap();
        let mut child = Command::new(&php)
            .arg("-n")
            .arg(&file)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("php starts");
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(1500) {
            if let Some(st) = child.try_wait().unwrap() {
                let out = child.wait_with_output().unwrap();
                panic!(
                    "a sleep of {ms} ms ended at once on PHP ({st}): {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The sliced loop runs to the end: a sleep of 1200 ms (two slices, the second partial) wakes and
/// returns after at least that long, not at once and not never.
#[test]
fn a_sliced_sleep_on_php_wakes_after_the_time_asked() {
    let Some(php) = php_bin() else { return };
    let src = "package Main;\nimport Core.Output;\nimport Core.Time;\nimport Core.Time.Duration;\n\
               import Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
               #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    \
               Time.sleep(Duration.milliseconds(1200));\n    Output.printLine(\"woke\");\n}\n";
    let code = phorj::cli::cmd_transpile(src).expect("transpiles");
    let dir = std::env::temp_dir().join(format!("phorj-sleep-php-wake-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.php");
    std::fs::write(&file, code).unwrap();
    let mut child = Command::new(&php)
        .arg("-n")
        .arg(&file)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("php starts");
    let t = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break st;
        }
        if t.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            panic!("a sleep of 1200 ms had not woken after 10 s on PHP");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let elapsed = t.elapsed();
    let out = child.wait_with_output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        status.success(),
        "php failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "woke\n");
    assert!(
        elapsed >= Duration::from_millis(1200) && elapsed < Duration::from_secs(3),
        "woke after {elapsed:?}"
    );
}
