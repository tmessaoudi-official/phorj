//! A signal while the program waits for its stdin. Once a program has the shutdown handler in (its
//! first `Runtime.isShuttingDown()`), a signal only raises a flag, and a read of a silent stdin went on
//! waiting: the program never returned, no `Runtime.onShutdown` handler ran, and only a second signal
//! ended it, with 130. The read now ends as at end of input.
//!
//! Each case runs the shipped binary on both engines, stdin held open by the test, and signals it
//! after the program wrote a marker file, so never before the handler is in.
#![cfg(all(unix, feature = "signals"))]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const HEAD: &str = "package Main;
import Core.Output;
import Core.Input;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
";

struct Run {
    child: Child,
    dir: PathBuf,
    what: String,
}

impl Run {
    /// Start `body` (the text of `main`; `{marker}` is the marker's path) on `leg`.
    fn start(tag: &str, leg: &[&str], body: &str) -> Run {
        // An unused import is an error.
        let imports: String = ["File", "Runtime", "String"]
            .iter()
            .filter(|m| body.contains(&format!("{m}.")))
            .map(|m| format!("import Core.{m};\n"))
            .collect();
        let dir =
            std::env::temp_dir().join(format!("phorj_signal_read_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("main.phg");
        let body = body.replace("{marker}", &dir.join("ready").display().to_string());
        std::fs::write(
            &file,
            format!("{HEAD}{imports}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n{body}\n}}\n"),
        )
        .expect("write program");
        let child = Command::new(env!("CARGO_BIN_EXE_phg"))
            .arg("run")
            .args(leg)
            .arg(&file)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start phg");
        Run {
            child,
            dir,
            what: format!("{tag} {leg:?}"),
        }
    }

    fn send(&mut self, bytes: &[u8]) {
        let stdin = self.child.stdin.as_mut().expect("stdin");
        stdin.write_all(bytes).expect("write stdin");
        stdin.flush().expect("flush stdin");
    }

    /// Wait until the program wrote its marker, then a little, so that it is inside the read.
    fn until_reading(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !self.dir.join("ready").exists() {
            if Instant::now() > deadline || self.child.try_wait().expect("try_wait").is_some() {
                let _ = self.child.kill();
                panic!("{}: never wrote its marker", self.what);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    fn signal(&self, name: &str) {
        let st = Command::new("sh")
            .arg("-c")
            .arg(format!("kill -{name} {}", self.child.id()))
            .status()
            .expect("run sh kill");
        assert!(st.success(), "kill -{name} failed");
    }

    /// The program ends by itself with `code` and has printed `stdout`; stdin stays open meanwhile.
    fn ends(mut self, stdout: &str, code: i32) {
        let stdin = self.child.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.child.try_wait().expect("try_wait").is_none() {
            if Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("{}: the read went on waiting", self.what);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(stdin);
        let out = self.child.wait_with_output().expect("output");
        let _ = std::fs::remove_dir_all(&self.dir);
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            stdout,
            "{}\n{err}",
            self.what
        );
        assert_eq!(out.status.code(), Some(code), "{}\n{err}", self.what);
    }
}

const LEGS: [&[&str]; 2] = [&[], &["--tree-walker"]];

const ARM: &str = "    Runtime.onShutdown(function(): void { Output.printLine(\"cleanup\"); });
    if (Runtime.isShuttingDown()) { Output.printLine(\"early\"); }
";

/// The program returns and its handlers run, whichever signal asks it to stop.
#[test]
fn a_signal_ends_a_waiting_read_and_the_handlers_run() {
    for (leg, name) in LEGS.into_iter().zip(["INT", "TERM"]) {
        let mut run = Run::start(
            "line",
            leg,
            &format!("{ARM}    File.write(\"{{marker}}\", \"x\");\n    Output.printLine(Input.readLine() ?? \"none\");\n    if (Runtime.isShuttingDown()) {{ Output.printLine(\"stopping\"); }}"),
        );
        run.until_reading();
        run.signal(name);
        run.ends("none\nstopping\ncleanup\n", 0);
    }
}

/// A loop over the input: what came before the signal is read, the start of a line is not a line.
#[test]
fn a_signal_ends_a_loop_over_the_input_after_its_whole_lines() {
    for leg in LEGS {
        let mut run = Run::start(
            "loop",
            leg,
            &format!("{ARM}    mutable int n = 0;\n    for (string l in Input.lines()) {{ Output.printLine(\"<{{l}}>\"); n = n + 1; if (n == 2) {{ File.write(\"{{marker}}\", \"x\"); }} }}\n    Output.printLine(\"{{n}}\");"),
        );
        run.send(b"one\ntwo\nthr");
        run.until_reading();
        run.signal("INT");
        run.ends("<one>\n<two>\n2\ncleanup\n", 0);
    }
}

/// `readAll` gives what came before the signal.
#[test]
fn a_signal_ends_a_read_of_all_the_input() {
    for leg in LEGS {
        let mut run = Run::start(
            "all",
            leg,
            &format!("{ARM}    File.write(\"{{marker}}\", \"x\");\n    Output.printLine(\"<{{Input.readAll()}}>\");"),
        );
        run.send(b"one\ntw");
        run.until_reading();
        run.signal("INT");
        run.ends("<one\ntw>\ncleanup\n", 0);
    }
}

/// With no signal nothing changes: every byte arrives once and in order, input a read took before
/// the handler was in included, and the last line needs no terminator.
#[test]
fn reading_after_the_handler_is_in_loses_nothing() {
    let lines: Vec<String> = (0..20_000).map(|i| format!("line {i} é")).collect();
    let total: usize = lines.iter().map(|l| l.chars().count()).sum();
    for leg in LEGS {
        let mut run = Run::start(
            "bytes",
            leg,
            "    string first = Input.readLine() ?? \"none\";
    if (Runtime.isShuttingDown()) { Output.printLine(\"early\"); }
    string second = Input.readLine() ?? \"none\";
    mutable int n = 2;
    mutable int size = String.length(first) + String.length(second);
    mutable string last = \"\";
    for (string l in Input.lines()) { n = n + 1; size = size + String.length(l); last = l; }
    Output.printLine(\"{first}|{second}|{last}|{n}|{size}|{Input.readLine() ?? \"end\"}\");",
        );
        run.send(lines.join("\n").as_bytes());
        drop(run.child.stdin.take());
        run.ends(
            &format!("line 0 é|line 1 é|line 19999 é|20000|{total}|end\n"),
            0,
        );
    }
}

/// A program that never asked about signals keeps the default: the signal ends it.
#[test]
fn a_read_without_the_handler_dies_by_the_signal() {
    use std::os::unix::process::ExitStatusExt;
    for leg in LEGS {
        let mut run = Run::start(
            "default",
            leg,
            "    File.write(\"{marker}\", \"x\");\n    Output.printLine(Input.readLine() ?? \"none\");",
        );
        run.until_reading();
        run.signal("INT");
        let stdin = run.child.stdin.take();
        let out = run.child.wait_with_output().expect("output");
        drop(stdin);
        let _ = std::fs::remove_dir_all(&run.dir);
        assert_eq!(out.status.signal(), Some(2), "{leg:?}: {:?}", out.status);
        assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    }
}
