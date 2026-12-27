//! The request head: which caller headers are refused, and what goes on the wire (`headers.rs`).

use super::engine::run_request;
use super::guard::Policy;
use super::headers::{check, head};
use super::url::parse_url;
use std::io::{Read as _, Write as _};
use std::sync::mpsc;

fn list(h: &[(&str, &str)]) -> Vec<(String, String)> {
    h.iter().map(|(n, v)| ((*n).into(), (*v).into())).collect()
}

fn written(method: &str, url: &str, h: &[(&str, &str)], body_len: usize) -> String {
    let h = list(h);
    check(&h, body_len).expect("accepted");
    head(method, &parse_url(url).expect("url"), &h, body_len)
}

#[test]
fn a_header_the_client_writes_is_written_once() {
    assert_eq!(
        written("GET", "http://h/x", &[("X-A", "1"), ("X-A", "2")], 0),
        "GET /x HTTP/1.1\r\nHost: h\r\nConnection: close\r\nAccept-Encoding: identity\r\nX-A: 1\r\nX-A: 2\r\n\r\n"
    );
    // The caller's own copies: `Host` and `Accept-Encoding` stand in, the framing ones agree.
    let own = [
        ("host", "v.example"),
        ("ACCEPT-encoding", "gzip"),
        ("connection", "Close"),
        ("content-LENGTH", "3"),
    ];
    assert_eq!(
        written("POST", "http://h:81/", &own, 3),
        "POST / HTTP/1.1\r\nConnection: close\r\nContent-Length: 3\r\nhost: v.example\r\nACCEPT-encoding: gzip\r\n\r\n"
    );
    // An IPv6 address is bracketed.
    assert!(written("GET", "http://[::1]:81/", &[], 0).contains("\r\nHost: [::1]:81\r\n"));
    assert!(written("GET", "https://[::1]/", &[], 0).contains("\r\nHost: [::1]\r\n"));
}

#[test]
fn a_header_that_contradicts_the_framing_is_refused() {
    let refused: [(&[(&str, &str)], &str); 14] = [
        (&[("Transfer-Encoding", "chunked")], "cannot be set"),
        (&[("transfer-encoding", "identity")], "cannot be set"),
        (&[("Content-Length", "4")], "which is 3 bytes long"),
        (&[("content-length", "")], "which is 3 bytes long"),
        (&[("content-length", "+3")], "which is 3 bytes long"),
        (
            &[("Content-Length", "3"), ("content-length", "3")],
            "given twice",
        ),
        (&[("Connection", "keep-alive")], "can only be `close`"),
        (&[("Host", "a"), ("host", "a")], "given twice"),
        (&[("", "v")], "forbidden character"),
        (&[(" X", "v")], "forbidden character"),
        (&[("Transfer-Encoding ", "chunked")], "forbidden character"),
        (&[("X:Y", "v")], "forbidden character"),
        (&[("X\r\nY", "v")], "forbidden character"),
        (&[("X", "a\nb")], "forbidden character"),
    ];
    for (h, why) in refused {
        let e = check(&list(h), 3).expect_err(&format!("{h:?}"));
        assert!(e.starts_with("<<InvalidUrlError>>"), "{h:?}: {e}");
        assert!(e.contains(why), "{h:?}: {e}");
        assert!(!e.contains(['\r', '\n']), "{h:?}: {e}");
    }
}

/// A server on this machine that answers `resp` once and hands back everything it was sent.
fn recording(resp: String) -> (u16, mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let mut got = Vec::new();
        let mut buf = [0u8; 4096];
        while !got.windows(4).any(|w| w == b"\r\n\r\n") {
            match sock.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => got.extend_from_slice(&buf[..n]),
            }
        }
        let _ = tx.send(String::from_utf8_lossy(&got).to_ascii_lowercase());
        let _ = sock.write_all(resp.as_bytes());
    });
    (port, rx)
}

/// A redirect that drops the body drops what described it, and a `Host` stays with its server.
#[test]
fn a_redirect_that_drops_the_body_drops_its_headers() {
    let (dest, dest_seen) = recording("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".into());
    let (src, src_seen) = recording(format!(
        "HTTP/1.1 303 See Other\r\nLocation: http://127.0.0.1:{dest}/n\r\nContent-Length: 0\r\n\r\n"
    ));
    let sent = list(&[
        ("Host", "first.example"),
        ("Content-Type", "text/plain"),
        ("Content-Length", "2"),
        ("Content-Encoding", "identity"),
        ("X-Trace", "keep"),
    ]);
    let r = run_request(
        "POST",
        &format!("http://127.0.0.1:{src}/"),
        &sent,
        b"hi",
        5000,
        5,
        Policy::LOOPBACK,
    )
    .expect("followed");
    assert_eq!(r.status, 200);
    let first = src_seen.recv().unwrap();
    assert!(first.contains("\r\nhost: first.example\r\n"), "{first}");
    assert_eq!(first.matches("content-length").count(), 1, "{first}");
    let second = dest_seen.recv().unwrap();
    assert!(second.starts_with("get /n http/1.1\r\n"), "{second}");
    assert!(
        second.contains(&format!("\r\nhost: 127.0.0.1:{dest}\r\n")),
        "{second}"
    );
    assert!(second.contains("\r\nx-trace: keep\r\n"), "{second}");
    assert!(!second.contains("content-"), "{second}");
    assert!(!second.contains("first.example"), "{second}");
}

/// Only a space and a tab are blanks (RFC 9110, 5.6.3): a length or a coding behind another one is not
/// what every reader on the way would take it for.
#[test]
fn a_header_value_is_trimmed_of_spaces_and_tabs_alone() {
    let read = |line: &str| {
        let raw = format!("HTTP/1.1 200 OK\r\n{line}\r\n\r\nWiki");
        super::protocol::read_response(&mut raw.as_bytes(), "GET")
    };
    for blank in ['\u{b}', '\u{c}', '\u{a0}', '\u{85}', '\u{2003}'] {
        let line = format!("Content-Length: {blank}4");
        assert!(read(&line).is_err(), "{line:?}");
        let line = format!("Transfer-Encoding: chunked{blank}");
        assert!(read(&line).is_err(), "{line:?}");
        let line = format!("X-A: {blank}v{blank}");
        let got = read(&line).expect("reads").headers;
        assert_eq!(got, list(&[("x-a", &format!("{blank}v{blank}"))]));
    }
    assert_eq!(read("Content-Length: \t4 \t").unwrap().body, b"Wiki");
}
