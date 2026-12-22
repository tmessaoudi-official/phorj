//! A handler that recurses past the depth limit answers 500 and the server goes on, whatever the number of
//! workers. The threads of the worker pool had the default stack, which such a recursion overflows before
//! the limit is reached: that ends the process, not the request.
//!
//! The shipped binary is driven, on both engines: a stack overflow cannot be caught inside a test.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Duration;

const PROGRAM: &str = r#"package Main;
import Core.Http;
import Core.Http.Request;
import Core.Http.Response;
import Core.List;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function plain(int n): int { if (n <= 0) { return 0; } return 1 + plain(n - 1); }
function mapped(int n): int {
    if (n <= 0) { return 0; }
    return 1 + List.sum(List.map([n], function(int k): int { return mapped(k - 1); }));
}
#[Entry(kind: EntryKind.Web)]
function web(): void {
    Http.serve(new Http.ServeConfig(port: 0), function(Request r): Response {
        if (r.path == "/plain") { return Response.text(200, "{plain(100000)}"); }
        if (r.path == "/mapped") { return Response.text(200, "{mapped(100000)}"); }
        return Response.text(200, "{plain(100)}");
    });
}
"#;

fn status(port: u16, path: &str) -> String {
    let mut c = TcpStream::connect(("127.0.0.1", port)).expect("the server still listens");
    c.set_read_timeout(Some(Duration::from_secs(60)))
        .expect("timeout");
    c.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").as_bytes())
        .expect("send");
    let mut got = String::new();
    c.read_to_string(&mut got).expect("the server answers");
    got.lines().next().unwrap_or_default().to_string()
}

#[test]
fn a_handler_past_the_depth_limit_is_a_500_on_every_worker() {
    let dir = std::env::temp_dir().join(format!("phorj-deep-handler-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = dir.join("deep.phg");
    std::fs::write(&file, PROGRAM).expect("write program");
    for engine in [&[][..], &["--tree-walker"][..]] {
        for workers in ["1", "2"] {
            let mut child = Command::new(env!("CARGO_BIN_EXE_phg"))
                .arg("serve")
                .arg(&file)
                .args(["--workers", workers])
                .args(engine)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn phg serve");
            let mut lines = BufReader::new(child.stderr.take().expect("stderr")).lines();
            let port = loop {
                let line = lines.next().expect("the server listens").expect("text");
                if let Some(p) = line.strip_prefix("phg serve: listening on http://127.0.0.1:") {
                    break p.trim().parse().expect("port");
                }
            };
            std::thread::spawn(move || for _ in lines {});
            let got =
                ["/plain", "/mapped", "/ok"].map(|p| std::panic::catch_unwind(|| status(port, p)));
            let _ = child.kill();
            let _ = child.wait();
            let got = got.map(|r| r.unwrap_or_else(|_| "no answer".into()));
            assert_eq!(
                got,
                [
                    "HTTP/1.1 500 Internal Server Error",
                    "HTTP/1.1 500 Internal Server Error",
                    "HTTP/1.1 200 OK"
                ],
                "{engine:?}, {workers} workers"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
