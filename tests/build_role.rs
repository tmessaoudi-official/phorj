//! DEC-653 (a), plan row R5: what a binary built by `phg build` runs is decided at BUILD time.
//!
//! A program whose only entry is `#[Entry(kind: EntryKind.Web)]` builds a binary that SERVES; a
//! Cli-only one builds a binary that runs; a program with both needs `--role web|cli`
//! (`E-BUILD-ROLE-AMBIGUOUS` otherwise), and `--role` naming an entry the program lacks is
//! `E-BUILD-ROLE-ABSENT`. A served binary takes its settings from the program's `ServeConfig`, never
//! from its argv: the argv stays the program's (`Process.arguments()`).
//!
//! These tests need `llvm-objcopy` (the host build embeds with it). They ASSERT it rather than skip:
//! the gate and cross-build CI jobs install it, and a skip here would let the role go untested.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::Duration;

const BIN: &str = env!("CARGO_BIN_EXE_phg");

/// The imports every program here uses; each entry below carries its own on top.
const HEADER: &str = "package Main;\n\
import Core.Process;\n\
import Core.String;\n\
import Core.Runtime.Entry;\n\
import Core.Runtime.EntryKind;\n";

/// The Web entry: port 0 from the program's own config, and a body that shows the program's argv.
const WEB: (&str, &str) = (
    "import Core.Http;\n\
import Core.Http.Request;\n\
import Core.Http.Response;\n\
import Core.Http.ServeConfig;\n",
    "#[Entry(kind: EntryKind.Web)]\n\
function web(): void {\n\
\x20   Http.serve(new ServeConfig(port: 0, timeout: 10), function(Request req): Response {\n\
\x20       string args = String.join(Process.arguments(), \",\");\n\
\x20       return Response.text(200, \"web args=[{args}]\");\n\
\x20   });\n\
}\n",
);

const CLI: (&str, &str) = (
    "import Core.Output;\n",
    "#[Entry(kind: EntryKind.Cli)]\n\
function main(): void {\n\
\x20   string args = String.join(Process.arguments(), \",\");\n\
\x20   Output.printLine(\"cli args=[{args}]\");\n\
}\n",
);

/// A scratch directory removed on drop.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("phorj-build-role-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Scratch(dir)
    }

    /// Write `app.phg`: the shared imports, each entry's own imports, then the entries.
    fn program(&self, entries: &[(&str, &str)]) -> PathBuf {
        let imports: String = entries.iter().map(|e| e.0).collect();
        let bodies: String = entries.iter().map(|e| e.1).collect();
        let file = self.0.join("app.phg");
        std::fs::write(&file, format!("{HEADER}{imports}{bodies}")).expect("write program");
        file
    }

    fn out(&self) -> PathBuf {
        self.0.join("app-bin")
    }
}

fn require_objcopy() {
    let obj = std::env::var("PHORJ_OBJCOPY").unwrap_or_else(|_| "llvm-objcopy".into());
    let ok = Command::new(&obj)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(
        ok,
        "{obj} is required by the host `phg build` (CONTRIBUTING.md)"
    );
}

/// `phg build <file> -o <out> <extra…>`.
fn build(file: &Path, out: &Path, extra: &[&str]) -> Output {
    require_objcopy();
    Command::new(BIN)
        .arg("build")
        .arg(file)
        .arg("-o")
        .arg(out)
        .args(extra)
        .stdin(Stdio::null())
        .output()
        .expect("spawn phg build")
}

fn assert_built(o: &Output) {
    assert!(
        o.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// A running server, killed on drop.
struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Spawn `cmd` and read the port from its `phg serve: listening on …` banner.
fn start(mut cmd: Command) -> Server {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn server");
    let mut lines = BufReader::new(child.stderr.take().expect("stderr")).lines();
    let mut seen = Vec::new();
    let port: u16 = loop {
        let Some(Ok(line)) = lines.next() else {
            let _ = child.kill();
            let _ = child.wait();
            panic!("exited before listening:\n{}", seen.join("\n"));
        };
        if let Some(rest) = line.strip_prefix("phg serve: listening on http://127.0.0.1:") {
            break rest.trim().parse().expect("port");
        }
        seen.push(line);
    };
    assert_ne!(port, 0, "the banner names the port the OS picked");
    std::thread::spawn(move || for _ in lines {});
    Server { child, port }
}

/// One `GET /` with `Connection: close`; returns (status line, body).
fn get(port: u16) -> (String, String) {
    let mut c = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    c.set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    c.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .expect("write request");
    let mut buf = Vec::new();
    c.read_to_end(&mut buf).expect("read response");
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, body) = text.split_once("\r\n\r\n").expect("a head and a body");
    (
        head.lines().next().unwrap_or("").to_string(),
        body.to_string(),
    )
}

#[test]
fn a_web_only_program_builds_a_binary_that_serves_like_phg_serve() {
    let s = Scratch::new("web-only");
    let file = s.program(&[WEB]);
    assert_built(&build(&file, &s.out(), &[]));
    let built = start(Command::new(s.out()));
    let (status, body) = get(built.port);
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    assert_eq!(body, "web args=[]");
    // Parity with the verb the binary stands in for, on the same request.
    let mut serve = Command::new(BIN);
    serve.arg("serve").arg(&file);
    let served = start(serve);
    assert_eq!(get(served.port), (status, body));
}

#[test]
fn a_served_binary_takes_no_flags_from_its_argv() {
    let s = Scratch::new("web-argv");
    let file = s.program(&[WEB]);
    assert_built(&build(&file, &s.out(), &[]));
    // `--address` would be a `phg serve` flag; here it is the program's argument, and the port stays
    // the one the program's `ServeConfig(port: 0)` asked for.
    let mut cmd = Command::new(s.out());
    cmd.args(["--address", "127.0.0.1:1"]);
    let built = start(cmd);
    assert_ne!(built.port, 1);
    assert_eq!(get(built.port).1, "web args=[--address,127.0.0.1:1]");
}

#[test]
fn a_program_with_both_entries_needs_a_role() {
    let s = Scratch::new("both-none");
    let file = s.program(&[WEB, CLI]);
    let o = build(&file, &s.out(), &[]);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("E-BUILD-ROLE-AMBIGUOUS"), "{err}");
    assert!(
        err.contains("--role web") && err.contains("--role cli"),
        "{err}"
    );
    assert!(!s.out().exists(), "a refused build leaves no binary");
}

#[test]
fn role_cli_builds_a_binary_that_runs_the_cli_entry() {
    let s = Scratch::new("both-cli");
    let file = s.program(&[WEB, CLI]);
    assert_built(&build(&file, &s.out(), &["--role", "cli"]));
    let run = Command::new(s.out())
        .args(["a", "b"])
        .stdin(Stdio::null())
        .output()
        .expect("run built binary");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "cli args=[a,b]\n");
}

#[test]
fn role_web_builds_a_binary_that_serves_the_web_entry() {
    let s = Scratch::new("both-web");
    let file = s.program(&[WEB, CLI]);
    assert_built(&build(&file, &s.out(), &["--role", "web"]));
    let built = start(Command::new(s.out()));
    assert_eq!(get(built.port).1, "web args=[]");
}

#[test]
fn a_role_the_program_does_not_declare_is_refused() {
    for (tag, parts, role) in [("absent-web", CLI, "web"), ("absent-cli", WEB, "cli")] {
        let s = Scratch::new(tag);
        let file = s.program(&[parts]);
        let o = build(&file, &s.out(), &["--role", role]);
        assert_eq!(o.status.code(), Some(1), "{tag}: {o:?}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains("E-BUILD-ROLE-ABSENT"), "{tag}: {err}");
        assert!(!s.out().exists(), "{tag}: a refused build leaves no binary");
    }
}

#[test]
fn a_cli_only_program_still_builds_a_binary_that_runs() {
    let s = Scratch::new("cli-only");
    let file = s.program(&[CLI]);
    assert_built(&build(&file, &s.out(), &[]));
    let run = Command::new(s.out())
        .stdin(Stdio::null())
        .output()
        .expect("run built binary");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "cli args=[]\n");
}

/// DEC-746 (2a): a program that declares no `#[Entry]` has nothing for its binary to start, so the
/// build is refused instead of writing a binary that fails when it starts. A `main` with no attribute
/// is not an entry (DEC-331/DEC-337: the name means nothing).
#[test]
fn a_program_with_no_entry_is_refused_and_writes_no_binary() {
    let s = Scratch::new("no-entry");
    let file = s.0.join("lib.phg");
    std::fs::write(
        &file,
        "package Main;\nimport Core.Output;\nfunction main(): void {\n    Output.printLine(\"x\");\n}\n",
    )
    .expect("write program");
    for extra in [&[][..], &["--role", "cli"][..]] {
        let o = build(&file, &s.out(), extra);
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(1), "{extra:?} stderr: {err}");
        let code = if extra.is_empty() {
            "E-BUILD-NO-ENTRY"
        } else {
            "E-BUILD-ROLE-ABSENT"
        };
        assert!(err.contains(code), "{extra:?} stderr: {err}");
        assert!(
            !s.out().exists(),
            "{extra:?}: a refused build wrote {:?}",
            s.out()
        );
    }
}

/// A Web entry whose handler faults on `GET /` (a division by zero only the request decides).
const FAULTING_WEB: (&str, &str) = (
    WEB.0,
    "#[Entry(kind: EntryKind.Web)]\n\
function web(): void {\n\
\x20   Http.serve(new ServeConfig(port: 0, timeout: 10), function(Request req): Response {\n\
\x20       // Process stays used (the header imports it): no arguments, so this adds 0.\n\
\x20       int zero = String.length(req.path) - 1 + String.length(String.join(Process.arguments(), \"\"));\n\
\x20       return Response.text(200, \"{10 / zero}\");\n\
\x20   });\n\
}\n",
);

/// The profile baked into a served binary decides what a fault shows: a release build answers a bare
/// 500 that leaks nothing, a `--dev` build the development page with the fault and its trace.
#[test]
fn a_served_binary_shows_fault_detail_only_when_built_with_dev() {
    let s = Scratch::new("web-fault");
    let file = s.program(&[FAULTING_WEB]);
    assert_built(&build(&file, &s.out(), &[]));
    let (status, body) = get(start(Command::new(s.out())).port);
    assert!(status.starts_with("HTTP/1.1 500"), "{status}");
    for leak in ["Runtime fault", "Stack trace", "division", "zero"] {
        assert!(
            !body.contains(leak),
            "a release build leaks {leak:?}: {body}"
        );
    }
    let dev = s.0.join("app-dev");
    assert_built(&build(&file, &dev, &["--dev"]));
    let (status, body) = get(start(Command::new(&dev)).port);
    assert!(status.starts_with("HTTP/1.1 500"), "{status}");
    assert!(body.contains("<h1>Runtime fault</h1>"), "{body}");
    assert!(body.contains("Stack trace"), "{body}");
}

#[test]
fn a_bad_role_value_is_a_usage_error() {
    let s = Scratch::new("bad-role");
    let file = s.program(&[CLI]);
    for extra in [&["--role", "desktop"][..], &["--role"][..]] {
        let o = build(&file, &s.out(), extra);
        assert_eq!(o.status.code(), Some(2), "{extra:?}: {o:?}");
    }
}

/// Deciding the role parses the program; that parse runs on the deep stack like the build's own, so
/// a nesting the build handles does not abort `phg build` first (2,000 nested `if` blocks did); past the
/// limit it is refused like any bad program.
#[test]
fn deciding_the_role_does_not_abort_on_deep_nesting() {
    let s = Scratch::new("deep");
    let file = s.0.join("app.phg");
    let build_nested = |n: usize| {
        let body = format!("{}{}", "if (true) {".repeat(n), "}".repeat(n));
        std::fs::write(
            &file,
            format!(
                "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{ {body} }}\n"
            ),
        )
        .expect("write program");
        build(&file, &s.out(), &[])
    };
    let o = build_nested(2000);
    assert_eq!(o.status.code(), Some(1), "{o:?}");
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("nests too deeply"),
        "{o:?}"
    );
    assert_built(&build_nested(phorj::limits::MAX_NEST_DEPTH - 12));
}
