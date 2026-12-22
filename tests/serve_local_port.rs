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

/// `engine` is the extra `phg serve` flag: none for the VM (the default), `--tree-walker` for the
/// oracle. Each engine builds its handler in its own place (`serve::web_handlers`), and the port reaches
/// the request only when that handler runs on the thread the transport recorded it on.
fn start(workers: usize, engine: &[&str]) -> Server {
    let dir = std::env::temp_dir().join(format!(
        "phorj-local-port-{}-{workers}-{}",
        std::process::id(),
        engine.len()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("serve.phg");
    std::fs::write(&file, PROGRAM).expect("write program");
    let mut child = Command::new(env!("CARGO_BIN_EXE_phg"))
        .arg("serve")
        .arg(&file)
        .args(["--workers", &workers.to_string()])
        .args(engine)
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

fn served_requests_carry_the_bound_port(workers: usize, engine: &[&str]) {
    let s = start(workers, engine);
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
    served_requests_carry_the_bound_port(1, &[]);
}

#[test]
fn port_zero_serves_and_every_request_knows_its_port_on_the_pool() {
    served_requests_carry_the_bound_port(3, &[]);
}

#[test]
fn port_zero_serves_and_every_request_knows_its_port_on_the_tree_walker() {
    served_requests_carry_the_bound_port(1, &["--tree-walker"]);
    served_requests_carry_the_bound_port(3, &["--tree-walker"]);
}

/// The PHP oracle (`PHORJ_PHP`, else `php`), or `None` when absent (a failure under
/// `PHORJ_REQUIRE_PHP=1`) or skipped (`PHORJ_SKIP_PHP=1`).
fn php_bin() -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .args(["-n", "-r", "echo 1;"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        eprintln!("SKIP local-port php leg: php not found");
        return None;
    }
    Some(cand)
}

#[test]
fn an_off_socket_request_says_zero_on_every_leg_even_with_server_port_in_the_environment() {
    // PHP's CLI copies the environment into `$_SERVER`, so a bare `$_SERVER['SERVER_PORT']` twin
    // printed 8080 here while the three native legs printed 0. A CLI run serves no request.
    const SRC: &str = "package Main;\n\
import Core.Output;\n\
import Core.Http.Request;\n\
import Core.Runtime.Entry;\n\
import Core.Runtime.EntryKind;\n\
#[Entry(kind: EntryKind.Cli)]\n\
function main(): void {\n\
\x20   Request r = Request.fake(\"GET\", \"/\");\n\
\x20   Request claims = r.withHeader(\"x-a\", \"1\").withLocalPort(8443);\n\
\x20   Output.printLine(\"{r.localPort} {claims.localPort} {claims.withBody(b\\\"x\\\").withCookie(\\\"k\\\", \\\"v\\\").localPort}\");\n\
\x20   Output.printLine(\"{claims.withLocalPort(0).localPort} {claims.headers.get(\\\"x-a\\\") ?? \\\"lost\\\"}\");\n\
}\n";
    let dir = std::env::temp_dir().join(format!("phorj-local-port-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("prog.phg");
    std::fs::write(&file, SRC).expect("write program");
    let f = file.to_str().expect("utf-8 path");
    let bin = env!("CARGO_BIN_EXE_phg");
    let mut legs: Vec<(String, Command)> = Vec::new();
    for (name, flags) in [
        ("vm", vec!["run"]),
        ("no-jit", vec!["run", "--no-jit"]),
        ("tree-walker", vec!["run", "--tree-walker"]),
    ] {
        let mut c = Command::new(bin);
        c.args(flags).arg(f);
        legs.push((name.to_string(), c));
    }
    if let Some(php) = php_bin() {
        let code = phorj::cli::cmd_transpile(SRC).expect("transpiles");
        let php_file = dir.join("prog.php");
        std::fs::write(&php_file, code).expect("write php");
        let mut c = Command::new(php);
        c.arg("-n").arg(&php_file);
        legs.push(("php".to_string(), c));
    }
    for (name, mut c) in legs {
        let o = c.env("SERVER_PORT", "8080").output().expect("run leg");
        assert!(
            o.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            "0 8443 8443\n0 1\n",
            "{name}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// DEC-690: the PHP leg names a port only where the server itself sets it. PHP's own test server does,
/// whatever port the client's `Host` claims.
#[test]
fn the_php_leg_reports_the_port_of_the_server_not_of_the_host_header() {
    const SRC: &str = r#"package Main;
import Core.Output;
import Core.Http.Request;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Request? r = Request.parse(b"GET / HTTP/1.1\x0d\x0aHost: evil.example:9\x0d\x0a\x0d\x0a");
    Output.printLine("{r?.localPort ?? -1} {r?.withHeader("x-a", "1")?.localPort ?? -1}");
}
"#;
    let Some(php) = php_bin() else { return };
    let dir = std::env::temp_dir().join(format!("phorj-local-port-php-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let code = phorj::cli::cmd_transpile(SRC).expect("transpiles");
    assert!(
        code.contains("PHP_SAPI === 'fpm-fcgi' && str_starts_with($_SERVER['SERVER_SOFTWARE'] ?? '', 'nginx/')"),
        "only nginx's own port is taken from an fpm server"
    );
    std::fs::write(dir.join("index.php"), code).expect("write php");
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .expect("a free port")
        .port();
    let child = Command::new(php)
        .args(["-n", "-S", &format!("127.0.0.1:{port}"), "index.php"])
        .current_dir(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn php -S");
    let _server = Server { child, port, dir };
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let mut c = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(c) => break c,
            Err(e) if std::time::Instant::now() > deadline => panic!("php -S: {e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    c.write_all(b"GET / HTTP/1.1\r\nHost: evil.example:9\r\nConnection: close\r\n\r\n")
        .expect("write request");
    let mut answer = String::new();
    c.read_to_string(&mut answer).expect("read response");
    assert!(answer.ends_with(&format!("{port} {port}\n")), "{answer}");
}
