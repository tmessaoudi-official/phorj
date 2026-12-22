//! Plan row R4 (first-real-app readiness, gap G4): a slow request must not hold up the others, and
//! state every request must see lives outside the program. `phg serve` answers the first with
//! workers: each worker is an OS thread with its own copy of the program, so a handler that blocks
//! (here a child process) blocks only its own worker. The second is the file-under-lock pattern of
//! `examples/web/shared-state/`.
//!
//! These tests drive the shipped binary over real sockets. They assert ORDER, not a millisecond
//! budget: with two workers `/hit` answers while `/slow` is still running and `/slow`'s count then
//! includes that hit; with one worker `/hit` waits until `/slow` is done. The measured figures are in
//! `examples/web/README.md` § "Share-nothing workers".
//!
//! Unix only: the slow route runs the `sleep` program (as `tests/cli_argv.rs` gates its own).
#![cfg(unix)]
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// The served program; `STORE` and `STARTED` are replaced by paths private to each test run. `/slow`
/// writes `STARTED` once it is inside its handler, so the test knows the worker is taken.
const PROGRAM: &str = r#"package Main;

import Core.Http;
import Core.Http.Request;
import Core.Http.Response;
import Core.Http.ServeConfig;
import Core.Process;
import Core.Process.ProcessError;
import Core.Process.ProcessOptions;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

class Counter {
    mutable static int hits = 0;
}

class Box {
    public mutable int n = 0;

    public function bump(): int {
        this.n = this.n + 1;
        return this.n;
    }
}

function bump(string store): int throws FileSystemError {
    return FileSystem.withLock(
        store,
        function(): int throws FileSystemError { FileSystem.appendText(store, "x")?; return FileSystem.size(store)?; }
    )?;
}

function readCount(string store): int throws FileSystemError {
    return FileSystem.withLock(store, function(): int throws FileSystemError { return FileSystem.size(store)?; })?;
}

function mark(string path): void throws FileSystemError {
    FileSystem.writeText(path, "in")?;
}

function route(Request req, string store, Box box): Response {
    try {
        if (req.path == "/slow") {
            mark("STARTED");
            discard Process.runWith("sleep", ["3"], new ProcessOptions(timeout: 20));
            return Response.text(200, "count={readCount(store)}");
        }
        if (req.path == "/hit") {
            return Response.text(200, "hits={bump(store)}");
        }
        Counter.hits = Counter.hits + 1;
        return Response.text(200, "static={Counter.hits} captured={box.bump()}");
    } catch (FileSystemError e) {
        return Response.text(500, e.message);
    } catch (ProcessError e) {
        return Response.text(500, e.message);
    }
}

#[Entry(kind: EntryKind.Web)]
function web(): void {
    Box box = new Box();
    Http.serve(
        new ServeConfig(port: 0, workers: 2, timeout: 30),
        function(Request req): Response { return route(req, "STORE", box); }
    );
}
"#;

/// A running `phg serve`, killed on drop.
struct Server {
    child: Child,
    port: u16,
    dir: std::path::PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start(tag: &str, workers: usize, engine: &[&str]) -> Server {
    let dir =
        std::env::temp_dir().join(format!("phorj-share-nothing-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = dir.join("store.txt");
    std::fs::write(&store, "").expect("empty store");
    let file = dir.join("serve.phg");
    let started = dir.join("started.txt");
    let src = PROGRAM
        .replace("STORE", store.to_str().expect("utf-8 path"))
        .replace("STARTED", started.to_str().expect("utf-8 path"));
    std::fs::write(&file, src).expect("write program");
    let mut child = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("serve")
        .arg(&file)
        .args(["--workers", &workers.to_string()])
        .args(engine)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn phg serve");
    let mut lines = BufReader::new(child.stderr.take().expect("stderr")).lines();
    let mut seen = Vec::new();
    let port: u16 = loop {
        let Some(Ok(line)) = lines.next() else {
            let _ = child.kill();
            panic!("phg serve exited before listening:\n{}", seen.join("\n"));
        };
        if let Some(rest) = line.strip_prefix("phg serve: listening on http://127.0.0.1:") {
            break rest.trim().parse().expect("port");
        }
        seen.push(line);
    };
    std::thread::spawn(move || for _ in lines {});
    Server { child, port, dir }
}

/// One GET of `path` on a fresh connection; returns the response body.
fn get(port: u16, path: &str) -> String {
    let mut c = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    c.set_read_timeout(Some(Duration::from_secs(30)))
        .expect("client timeout");
    c.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes())
        .expect("write request");
    let mut buf = Vec::new();
    c.read_to_end(&mut buf).expect("read response");
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, body) = text.split_once("\r\n\r\n").expect("a response head");
    assert!(head.starts_with("HTTP/1.1 200"), "{path}: {head}");
    body.to_string()
}

/// Starts `/slow` on its own thread, waits until it is in flight, then sends `/hit`. Returns the
/// `/hit` body and the `/slow` body. The ordering evidence is server-side: `/slow` reads the store
/// AFTER its 3 s wait, so it sees `count=1` only if `/hit` ran during that wait. (A client-side
/// "had `/slow` answered yet" flag raced under load: with one worker the server answers `/slow` and
/// then `/hit` back to back, and the `/hit` client could read the flag before the `/slow` client
/// thread was scheduled to set it — 79 of 100 runs red under CPU load, 2026-12-11.)
fn hit_during_slow(s: &Server) -> (String, String) {
    let port = s.port;
    let slow = std::thread::spawn(move || get(port, "/slow"));
    // Wait until `/slow` is inside its handler (it writes the marker just before its 3 s child),
    // so its worker is taken before `/hit` is sent, whichever connection the server accepts first.
    let started = s.dir.join("started.txt");
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !started.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "`/slow` never reached its handler"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let hit = get(port, "/hit");
    let slow_body = slow.join().expect("slow client");
    (hit, slow_body)
}

fn a_blocked_worker_leaves_another_answering(tag: &str, engine: &[&str]) {
    let s = start(tag, 2, engine);
    let (hit, slow_body) = hit_during_slow(&s);
    assert_eq!(hit, "hits=1", "the hit is counted in the shared store");
    assert_eq!(
        slow_body, "count=1",
        "with two workers `/hit` must run while `/slow` waits: `/slow` re-reads the store after \
         its wait and sees the other worker's write"
    );
}

#[test]
fn a_blocked_worker_leaves_another_answering_on_the_vm() {
    a_blocked_worker_leaves_another_answering("vm", &[]);
}

#[test]
fn a_blocked_worker_leaves_another_answering_on_the_tree_walker() {
    a_blocked_worker_leaves_another_answering("tw", &["--tree-walker"]);
}

/// The bound, and the control that makes the test above mean something: with one worker the next
/// request waits behind the blocked one.
#[test]
fn one_worker_makes_the_next_request_wait() {
    let s = start("one", 1, &[]);
    let (hit, slow_body) = hit_during_slow(&s);
    assert_eq!(
        slow_body, "count=0",
        "with one worker `/hit` must wait until `/slow` is done, so `/slow` sees no hit"
    );
    assert_eq!(hit, "hits=1");
}

/// What a worker keeps between requests, as built: a static restarts at its initializer on every
/// request (the pinned per-request re-seed, DEC-695 PENDING), while an object the handler captured
/// lives as long as its worker (DEC-706 PENDING). One worker, so both requests meet the same one.
#[test]
fn a_static_restarts_per_request_while_a_captured_object_lives_with_its_worker() {
    for (tag, engine) in [("keep-vm", &[][..]), ("keep-tw", &["--tree-walker"][..])] {
        let s = start(tag, 1, engine);
        assert_eq!(get(s.port, "/state"), "static=1 captured=1", "{tag}");
        assert_eq!(get(s.port, "/state"), "static=1 captured=2", "{tag}");
    }
}
