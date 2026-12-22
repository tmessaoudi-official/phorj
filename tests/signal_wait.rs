//! DEC-863: a signal ends a wait for a child process or for a lock another process holds. Once a program
//! has the shutdown handler in, a signal only raises a flag: both waits went on, no handler ran, and
//! only a second signal ended the program, with 130.
//!
//! Each case runs the shipped binary on both engines and signals it after it wrote a marker file.
#![cfg(all(unix, feature = "signals", feature = "green"))]

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const HEAD: &str = r#"package Main;
import Core.Output;
import Core.Runtime;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
"#;

/// Installs the handler; the shutdown handler itself still runs a program.
const ARM: &str = r#"    Runtime.onShutdown(function(): void { Output.printLine("cleanup"); });
    if (Runtime.isShuttingDown()) { Output.printLine("early"); }
"#;

struct Run {
    child: Child,
    dir: PathBuf,
    what: String,
}

/// Start `imports` + `main`'s text `body` on `leg`; `DIR` is the test's folder.
fn start(dir: PathBuf, leg: &[&str], imports: &str, body: &str) -> Run {
    let file = dir.join("main.phg");
    let src = format!(
        "{HEAD}{imports}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{ARM}{body}\n}}\n"
    )
    .replace("DIR", dir.to_str().expect("utf-8 path"));
    std::fs::write(&file, src).expect("write program");
    let child = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("run")
        .args(leg)
        .arg(&file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start phg");
    Run {
        child,
        what: format!("{} {leg:?}", dir.display()),
        dir,
    }
}

fn dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("phorj_signal_wait_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

impl Run {
    /// Signal the program once it wrote its marker and had time to start waiting; it must then end by
    /// itself with exit code 0. Returns what it printed.
    fn stopped(mut self) -> String {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !self.dir.join("ready").exists() {
            if Instant::now() > deadline || self.child.try_wait().expect("try_wait").is_some() {
                let _ = self.child.kill();
                let out = self.child.wait_with_output().expect("output");
                panic!(
                    "{}: never wrote its marker\n{}",
                    self.what,
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(300));
        let kill = Command::new("sh")
            .arg("-c")
            .arg(format!("kill -TERM {}", self.child.id()))
            .status()
            .expect("run sh kill");
        assert!(kill.success(), "kill failed");
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.child.try_wait().expect("try_wait").is_none() {
            if Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("{}: went on waiting", self.what);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let out = self.child.wait_with_output().expect("output");
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{}\n{err}", self.what);
        let _ = std::fs::remove_dir_all(&self.dir);
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

const LEGS: [&[&str]; 2] = [&[], &["--tree-walker"]];

const PROCESS: &str = "import Core.Process;\nimport Core.Process.ProcessError;\nimport Core.Process.ProcessOptions;\nimport Core.Process.ProcessResult;\n";

/// The child is killed and its output kept. After the signal the program can still run another one, or
/// it could not clean up.
#[test]
fn a_signal_ends_the_wait_for_a_child() {
    // The second program closes its output early, so the wait is for its end alone.
    for (script, seen) in [
        ("echo part; touch DIR/ready; exec sleep 60", "part\n"),
        ("exec >&- 2>&-; touch DIR/ready; exec sleep 60", ""),
    ] {
        for leg in LEGS {
            let body = format!(
                r#"    try {{ discard Process.runWith("sh", ["-c", "{script}"], new ProcessOptions()); }}
    catch (ProcessError e) {{ Output.printLine("[{{e.stdout}}] {{e.message}}"); }}
    ProcessResult after = Process.run("echo", ["tidy"]);
    Output.printLine("{{after.exitCode}} {{after.stdout}}");"#
            );
            assert_eq!(
                start(dir("child"), leg, PROCESS, &body).stopped(),
                format!(
                    "[{seen}] Process.runWith: `sh` was killed because this program was asked to stop\n\
                     0 tidy\n\ncleanup\n"
                )
            );
        }
    }
}

const LOCK: &str =
    "import Core.File;\nimport Core.FileSystemModule.FileSystem;\nimport Core.FileSystemModule.FileSystemError;\n";

/// This test process holds the lock for as long as the program runs. In the second program a task
/// waits for it while another one works.
#[test]
fn a_signal_ends_the_wait_for_a_lock() {
    let wait = r#"    File.write("DIR/ready", "x");
    try { FileSystem.withLock("DIR/lock", function(): void throws FileSystemError { Output.printLine("held"); }); }
    catch (FileSystemError e) { Output.printLine("refused: {e.message}"); }"#;
    let task = format!(
        r#"    Task<int> t = spawn answer();
{wait}
    Output.printLine("{{t.join()}}");"#
    );
    let count = "function answer(): int { return 41 + 1; }\n";
    for (tag, imports, body, tail) in [
        ("lock", LOCK.to_string(), wait.to_string(), ""),
        ("task", format!("{LOCK}{count}"), task, "42\n"),
    ] {
        for leg in LEGS {
            let dir = dir(tag);
            let path = dir.join("lock");
            let held = std::fs::File::create(&path).expect("lock file");
            held.lock().expect("lock");
            let want = format!(
                "refused: Core.FileSystemModule.withLock: `{}`: another process holds the lock, and this \
                 program was asked to stop\n{tail}cleanup\n",
                path.display()
            );
            assert_eq!(start(dir, leg, &imports, &body).stopped(), want, "{leg:?}");
        }
    }
}
