//! `phg run` streams program stdout live (DEC-673, STDOUT-HELD-UNTIL-EXIT): a prompt printed
//! without a newline reaches the reader before `Input.readLine()` waits, and a finished line
//! reaches it while the program is still running. Both engines; the PHP leg is PHP's own echo.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const PROGRAM: &str = "package Main;\nimport Core.Output;\nimport Core.Input;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  Output.printLine(\"ready\");\n  Output.print(\"Name? \");\n  string? name = Input.readLine();\n  Output.printLine(\"hi {name ?? \\\"nobody\\\"}\");\n  Output.print(\"tail\");\n}\n";

/// Run `phg run [extra] prog.phg`, wait until `expect` has been printed, and only then feed
/// stdin; fail if `expect` does not arrive while the program is still waiting for its input.
fn shows_before_input(extra: &[&str], expect: &str) {
    let dir = std::env::temp_dir().join(format!(
        "phorj-live-stdout-{}-{}",
        std::process::id(),
        extra.len()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("prog.phg");
    std::fs::write(&file, PROGRAM).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("run")
        .args(extra)
        .arg(&file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 256];
        while let Ok(n) = stdout.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut seen = Vec::new();
    while !String::from_utf8_lossy(&seen).contains(expect) {
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(chunk) => seen.extend(chunk),
            Err(_) => {
                let _ = child.kill();
                panic!(
                    "{extra:?}: {expect:?} not on stdout while the program waits for input; got {:?}",
                    String::from_utf8_lossy(&seen)
                );
            }
        }
    }
    child.stdin.take().unwrap().write_all(b"Ada\n").unwrap();
    let status = child.wait().unwrap();
    while let Ok(chunk) = rx.recv_timeout(Duration::from_secs(5)) {
        seen.extend(chunk);
    }
    assert!(status.success(), "{extra:?}: {status}");
    assert_eq!(
        String::from_utf8_lossy(&seen),
        "ready\nName? hi Ada\ntail",
        "{extra:?}"
    );
}

#[test]
fn a_prompt_shows_before_the_read_waits_on_the_vm() {
    shows_before_input(&[], "ready\nName? ");
}

#[test]
fn a_prompt_shows_before_the_read_waits_on_the_tree_walker() {
    shows_before_input(&["--tree-walker"], "ready\nName? ");
}
