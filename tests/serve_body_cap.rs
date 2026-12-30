//! SERVE-MAX-BODY-SIZE-INERT — `ServeConfig.maxBodySize` is the request-body cap (UNIFIED-SPEC D4:
//! "`ServeConfig.maxBodySize` as the cap", `>= 1`, default 8 MiB). It was range-checked and then
//! dropped: `phg serve` capped every body at its own fixed 8 MiB, so a program that lowered the cap
//! still took 8 MiB bodies, and one that raised it was refused above 8 MiB.
//!
//! These tests drive the shipped binary (`phg serve --address 127.0.0.1:0`), because the defect was
//! the value going missing between the resolved settings and the loop: a test on the framing alone
//! passes whatever the CLI hands over. Each read site is reached: a fresh connection and a kept-alive
//! one, on the single-threaded path and on the pool.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// The served program: echoes the length of the body it received, under the given cap (`None`:
/// `maxBodySize` left unset).
fn program(cap: Option<i64>) -> String {
    let cfg = cap.map_or(String::new(), |c| format!("maxBodySize: {c}"));
    format!(
        "package Main;\n\
         import Core.Bytes;\n\
         import Core.Http;\n\
         import Core.Http.Request;\n\
         import Core.Http.Response;\n\
         import Core.Http.ServeConfig;\n\
         import Core.Runtime.Entry;\n\
         import Core.Runtime.EntryKind;\n\
         #[Entry(kind: EntryKind.Web)]\n\
         function web(): void {{\n\
         \x20   Http.serve(new ServeConfig({cfg}), function(Request req): Response {{\n\
         \x20       return Response.text(200, \"{{Bytes.length(req.body.bytes())}}\");\n\
         \x20   }});\n\
         }}\n"
    )
}

/// A running `phg serve`, killed on drop.
struct Server {
    child: Child,
    port: u16,
    /// The program and the server's `TMPDIR`: a body over 256 KiB spills to a file there.
    dir: std::path::PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start(tag: &str, cap: Option<i64>, workers: usize) -> Server {
    start_limited(tag, cap, workers, "unlimited", "10")
}

/// The same under `ulimit -v`, with `timeout` seconds for a request to be whole.
fn start_limited(
    tag: &str,
    cap: Option<i64>,
    workers: usize,
    limit: &str,
    timeout: &str,
) -> Server {
    let dir = std::env::temp_dir().join(format!("phorj-body-cap-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("serve.phg");
    std::fs::write(&file, program(cap)).expect("write program");
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(format!("ulimit -v {limit} && exec \"$0\" \"$@\""))
        .arg(env!("CARGO_BIN_EXE_phg"))
        .arg("serve")
        .arg(&file)
        .args(["--address", "127.0.0.1:0", "--timeout", timeout])
        .args(["--workers", &workers.to_string()])
        .env("TMPDIR", &dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn phg serve");
    // The banner names the port the OS picked: `phg serve: listening on http://127.0.0.1:PORT`.
    let mut lines = BufReader::new(child.stderr.take().expect("stderr")).lines();
    let mut seen = Vec::new();
    let port = loop {
        let Some(Ok(line)) = lines.next() else {
            let _ = child.kill();
            panic!("phg serve exited before listening:\n{}", seen.join("\n"));
        };
        if let Some(rest) = line.strip_prefix("phg serve: listening on http://127.0.0.1:") {
            break rest.trim().parse().expect("port");
        }
        seen.push(line);
    };
    // Keep draining stderr so the server never blocks on a full pipe.
    std::thread::spawn(move || for _ in lines {});
    Server { child, port, dir }
}

fn connect(s: &Server) -> TcpStream {
    let c = TcpStream::connect(("127.0.0.1", s.port)).expect("connect");
    c.set_read_timeout(Some(Duration::from_secs(20)))
        .expect("client timeout");
    c
}

/// Send one POST declaring an `n`-byte body; return the status line and the response body.
fn post(c: &mut TcpStream, n: usize) -> (String, String) {
    send(c, n, true)
}

/// Send only the head of a POST declaring `n` bytes: the framing answers 413 on the head, and an
/// unread body would reset the connection under the response.
fn post_head(c: &mut TcpStream, n: usize) -> String {
    send(c, n, false).0
}

fn send(c: &mut TcpStream, n: usize, body: bool) -> (String, String) {
    let mut req = format!("POST / HTTP/1.1\r\nHost: x\r\nContent-Length: {n}\r\n\r\n").into_bytes();
    if body {
        req.resize(req.len() + n, b'A');
    }
    c.write_all(&req).expect("write request");
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let got = c.read(&mut chunk).expect("read response");
        assert!(got > 0, "connection closed before a response");
        buf.extend_from_slice(&chunk[..got]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let len: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .map_or(0, |v| v.trim().parse().expect("content-length"));
    while buf.len() < head_end + len {
        let got = c.read(&mut chunk).expect("read body");
        assert!(got > 0, "connection closed mid-body");
        buf.extend_from_slice(&chunk[..got]);
    }
    let status = head.lines().next().unwrap_or_default().to_string();
    let body = String::from_utf8_lossy(&buf[head_end..head_end + len]).to_string();
    (status, body)
}

fn lowered_cap_is_enforced(workers: usize) {
    let s = start(&format!("low-{workers}"), Some(64), workers);
    // Kept-alive: a body at the cap is served, then one over it on the SAME socket is refused.
    let mut c = connect(&s);
    assert_eq!(post(&mut c, 64), ("HTTP/1.1 200 OK".into(), "64".into()));
    let status = post_head(&mut c, 65);
    assert!(
        status.starts_with("HTTP/1.1 413 "),
        "kept-alive, 65 over 64: {status}"
    );
    // A fresh connection over the cap.
    let status = post_head(&mut connect(&s), 100_000);
    assert!(
        status.starts_with("HTTP/1.1 413 "),
        "fresh, 100000 over 64: {status}"
    );
}

#[test]
fn a_lowered_cap_refuses_a_larger_body_single_worker() {
    lowered_cap_is_enforced(1);
}

#[test]
fn a_lowered_cap_refuses_a_larger_body_pool() {
    lowered_cap_is_enforced(2);
}

#[test]
fn a_raised_cap_accepts_a_body_past_the_default() {
    let s = start("high", Some(16 * 1024 * 1024), 1);
    let n = 9_000_000; // past the 8 MiB default
    assert_eq!(
        post(&mut connect(&s), n),
        ("HTTP/1.1 200 OK".into(), n.to_string())
    );
    let status = post_head(&mut connect(&s), 16 * 1024 * 1024 + 1);
    assert!(
        status.starts_with("HTTP/1.1 413 "),
        "one byte over the raised cap: {status}"
    );
}

#[test]
fn an_unset_cap_is_the_8_mib_default() {
    let s = start("default", None, 1);
    let (status, body) = post(&mut connect(&s), 8_388_608);
    assert_eq!(
        (status.as_str(), body.as_str()),
        ("HTTP/1.1 200 OK", "8388608")
    );
    // The body is over 256 KiB, so it went through a temporary file: none is left behind.
    let left: Vec<_> = std::fs::read_dir(&s.dir)
        .expect("the server's TMPDIR")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(left, ["serve.phg"]);
    let status = post_head(&mut connect(&s), 8_388_609);
    assert!(
        status.starts_with("HTTP/1.1 413 "),
        "one byte over the default: {status}"
    );
}

/// A cap of more than the machine has: a body that does not fit, or fits once and not twice (the program gets
/// a copy), ends its request and not the server.
#[test]
fn a_body_past_the_memory_ends_its_request_only() {
    let s = start_limited("memory", Some(2_000_000_000), 1, "1600000", "120");
    for (n, says) in [(1_200_000_000, "503"), (500_000_000, "500")] {
        let mut c = connect(&s);
        c.set_read_timeout(Some(Duration::from_secs(120)))
            .expect("client timeout");
        let head = format!("POST / HTTP/1.1\r\nHost: x\r\nContent-Length: {n}\r\n\r\n");
        c.write_all(head.as_bytes()).expect("write the head");
        let piece = vec![b'A'; 1 << 20];
        let mut left = n;
        // The server stops reading when it has no room: the rest cannot be written then.
        while left > 0 && c.write_all(&piece[..left.min(piece.len())]).is_ok() {
            left -= left.min(piece.len());
        }
        let mut answer = Vec::new();
        let _ = c.read_to_end(&mut answer);
        let answer = String::from_utf8_lossy(&answer);
        // A connection closed with bytes unread may lose the answer on the way.
        assert!(
            (left > 0 && answer.is_empty()) || answer.starts_with(&format!("HTTP/1.1 {says} ")),
            "{n}: {answer:.200}"
        );
        let (status, body) = post(&mut connect(&s), 1000);
        assert_eq!(
            (status.as_str(), body.as_str()),
            ("HTTP/1.1 200 OK", "1000"),
            "after {n}"
        );
    }
}
