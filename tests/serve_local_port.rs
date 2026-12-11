//! DEC-655 (a), plan row R6: `ServeConfig(port: 0)` binds a port the OS picks, the startup banner names
//! it, and every `Request` carries the port it arrived on as `req.localPort`.
//!
//! These tests drive the shipped binary with the port set ONLY by the program's `ServeConfig` (no
//! `--address`), because the two halves meet nowhere else: the config's range check (which refused 0)
//! and the value the handler reads. Each read site is reached: a fresh connection and a kept-alive
//! one, on the single-threaded path and on the pool, and a request rebuilt by a wither on the served
//! thread.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// The served program: answers `<req.localPort> <the same request after a wither>.localPort`.
const PROGRAM: &str = "package Main;\n\
import Core.Http;\n\
import Core.Http.Request;\n\
import Core.Http.Response;\n\
import Core.Http.ServeConfig;\n\
import Core.Runtime.Entry;\n\
import Core.Runtime.EntryKind;\n\
#[Entry(kind: EntryKind.Web)]\n\
function web(): void {\n\
\x20   Http.serve(new ServeConfig(port: 0, timeout: 10), function(Request req): Response {\n\
\x20       Request again = req.withHeader(\"x-probe\", \"1\");\n\
\x20       return Response.text(200, \"{req.localPort} {again.localPort}\");\n\
\x20   });\n\
}\n";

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

fn start(workers: usize) -> Server {
    let dir =
        std::env::temp_dir().join(format!("phorj-local-port-{}-{workers}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("serve.phg");
    std::fs::write(&file, PROGRAM).expect("write program");
    let mut child = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("serve")
        .arg(&file)
        .args(["--workers", &workers.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn phg serve");
    // The banner names the port the OS picked: `phg serve: listening on http://127.0.0.1:PORT`.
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
    assert_ne!(
        port, 0,
        "the banner must name the port the OS picked, not 0"
    );
    std::thread::spawn(move || for _ in lines {});
    Server { child, port, dir }
}

/// One GET on `c`; returns the response body.
fn get(c: &mut TcpStream) -> String {
    c.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
        .expect("write request");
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
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let len: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .map_or(0, |v| v.trim().parse().expect("content-length"));
    while buf.len() < head_end + len {
        let got = c.read(&mut chunk).expect("read body");
        assert!(got > 0, "connection closed mid-body");
        buf.extend_from_slice(&chunk[..got]);
    }
    String::from_utf8_lossy(&buf[head_end..head_end + len]).to_string()
}

fn served_requests_carry_the_bound_port(workers: usize) {
    let s = start(workers);
    let want = format!("{0} {0}", s.port);
    let connect = || {
        let c = TcpStream::connect(("127.0.0.1", s.port)).expect("connect");
        c.set_read_timeout(Some(Duration::from_secs(20)))
            .expect("client timeout");
        c
    };
    // A fresh connection, then a second request on the same kept-alive socket.
    let mut c = connect();
    assert_eq!(get(&mut c), want, "first request");
    assert_eq!(get(&mut c), want, "kept-alive request");
    // A second connection.
    let mut d = connect();
    assert_eq!(get(&mut d), want, "second connection");
}

#[test]
fn port_zero_serves_and_every_request_knows_its_port_single_threaded() {
    served_requests_carry_the_bound_port(1);
}

#[test]
fn port_zero_serves_and_every_request_knows_its_port_on_the_pool() {
    served_requests_carry_the_bound_port(3);
}
