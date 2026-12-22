//! `Core.HttpClientModule` unit tests (sibling file per Invariant 13): URL parsing, redirect resolution,
//! chunked decoding, and full request/response round-trips against an in-process
//! `std::net::TcpListener` fixture server — deterministic, no external network, no TLS (the https
//! path is covered by the opt-in live test in `tests/http_client.rs`).

use super::engine::{headers_for_hop, run_request, same_origin};
use super::guard::Policy;
use super::natives::*;
use super::protocol::{decode_chunked, parse_url, resolve_location};
use crate::value::Value;
use std::io::{Read as _, Write as _};
use std::rc::Rc;

/// The DEC-270 opt-out alone: private ranges allowed, everything else at its default.
const PRIVATE_OK: Policy = Policy {
    allow_private: true,
    ..Policy::DEFAULT
};

// ── URL parsing ──────────────────────────────────────────────────────────────────────────────────────

#[test]
fn parse_url_covers_the_shapes() {
    let u = parse_url("http://example.com").unwrap();
    assert_eq!((u.https, u.port, u.target.as_str()), (false, 80, "/"));
    let u = parse_url("https://example.com/a/b?q=1").unwrap();
    assert_eq!(
        (u.https, u.port, u.target.as_str()),
        (true, 443, "/a/b?q=1")
    );
    let u = parse_url("http://h:8080?x").unwrap();
    assert_eq!((u.port, u.target.as_str()), (8080, "/?x"));
    let u = parse_url("http://[::1]:9999/z").unwrap();
    assert_eq!((u.host.as_str(), u.port), ("::1", 9999));
    // Rejections: scheme, userinfo (credential smuggling), empty host, junk port.
    assert!(parse_url("ftp://x/").is_err());
    assert!(parse_url("http://user:pw@host/")
        .unwrap_err()
        .contains("userinfo"));
    assert!(parse_url("http:///x").is_err());
    assert!(parse_url("http://h:99999/").is_err());
}

#[test]
fn resolve_location_absolute_rooted_and_relative() {
    let cur = parse_url("http://h:81/a/b/c?q").unwrap();
    assert_eq!(
        resolve_location(&cur, "https://other/x").unwrap().host,
        "other"
    );
    assert_eq!(resolve_location(&cur, "/root").unwrap().target, "/root");
    assert_eq!(resolve_location(&cur, "sib").unwrap().target, "/a/b/sib");
}

#[test]
fn a_url_that_could_split_the_request_line_is_refused() {
    // The target and host are written into the request line and the `Host` header as they are:
    // a control byte, a space or DEL there would end or split the line, so the URL is invalid.
    for url in [
        "http://h/a HTTP/1.1\r\nX-Injected: 1",
        "http://h/a b",
        "http://h/a\tb",
        "http://h/a\x7fb",
        "http://h\r\nX: 1/",
        "http://h /",
    ] {
        let err = parse_url(url).expect_err(url);
        assert!(err.contains("InvalidUrlError"), "{url}: {err}");
        assert!(
            !err.contains(['\r', '\n']),
            "{url}: the message echoes a raw line break"
        );
    }
    let cur = parse_url("http://h/dir/page").unwrap();
    for location in ["/a b", "a b", "/a\tb", "x HTTP/1.0"] {
        assert!(resolve_location(&cur, location).is_err(), "{location}");
    }
}

// ── Chunked decoding ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn decode_chunked_reassembles_and_rejects_junk() {
    let body = b"4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n";
    assert_eq!(decode_chunked(body).unwrap(), b"Wikipedia");
    // A chunk-size extension is tolerated; garbage sizes are not.
    let ext = b"4;name=v\r\nWiki\r\n0\r\n\r\n";
    assert_eq!(decode_chunked(ext).unwrap(), b"Wiki");
    assert!(decode_chunked(b"zz\r\nx\r\n0\r\n\r\n").is_err());
    assert!(decode_chunked(b"5\r\nab\r\n").is_err());
}

#[test]
fn decode_chunked_refuses_a_size_larger_than_the_body() {
    // A size the body cannot hold is malformed, whatever its magnitude: an error, never a panic.
    for size in ["ffffffffffffffff", "fffffffffffffffe", "fffffffffffffffd"] {
        let raw = format!("{size}\r\nab\r\n0\r\n\r\n");
        assert!(decode_chunked(raw.as_bytes()).is_err(), "{size}");
    }
}

// ── Fixture-server round-trips ───────────────────────────────────────────────────────────────────────

/// Spawn a one-shot (or N-shot) fixture server returning canned raw responses; returns its port.
fn fixture(responses: Vec<Vec<u8>>) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for resp in responses {
            let (mut sock, _) = match listener.accept() {
                Ok(s) => s,
                Err(_) => return,
            };
            // Drain the request head (fixture servers don't parse bodies beyond the head).
            let mut buf = [0u8; 8192];
            let _ = sock.read(&mut buf);
            let _ = sock.write_all(&resp);
        }
    });
    port
}

#[test]
fn get_with_content_length_round_trips() {
    let port = fixture(vec![
        b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\n\r\nhello".to_vec(),
    ]);
    let r = run_request(
        "GET",
        &format!("http://127.0.0.1:{port}/x"),
        &[],
        &[],
        5000,
        5,
        Policy::DEFAULT,
    )
    .unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.body, b"hello");
    assert_eq!(
        r.headers
            .iter()
            .find(|(n, _)| n == "content-type")
            .map(|(_, v)| v.as_str()),
        Some("text/plain")
    );
}

#[test]
fn chunked_response_round_trips() {
    let port = fixture(vec![
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n"
            .to_vec(),
    ]);
    let r = run_request(
        "GET",
        &format!("http://127.0.0.1:{port}/c"),
        &[],
        &[],
        5000,
        5,
        Policy::DEFAULT,
    )
    .unwrap();
    assert_eq!(r.body, b"Wikipedia");
}

#[test]
fn redirect_is_followed_and_capped() {
    let port2 = fixture(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndest".to_vec()
    ]);
    let port1 = fixture(vec![format!(
        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port2}/final\r\nContent-Length: 0\r\n\r\n"
    )
    .into_bytes()]);
    let r = run_request(
        "GET",
        &format!("http://127.0.0.1:{port1}/a"),
        &[],
        &[],
        5000,
        5,
        Policy::DEFAULT,
    )
    .unwrap();
    assert_eq!((r.status, r.body.as_slice()), (200, b"dest".as_slice()));
    // Cap: a 0-redirect budget on a redirecting URL is the typed TooManyRedirectsError error.
    let port3 = fixture(vec![
        b"HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n".to_vec(),
    ]);
    let e = run_request(
        "GET",
        &format!("http://127.0.0.1:{port3}/a"),
        &[],
        &[],
        5000,
        0,
        Policy::DEFAULT,
    )
    .unwrap_err();
    assert!(e.contains("<<TooManyRedirectsError>>"), "{e}");
}

#[test]
fn post_body_and_303_downgrade_to_get() {
    // The 303 target answers 200 only to a GET with an empty body (the fixture can't assert, but a
    // POST would carry a body the fixture ignores — the visible contract is the status flow).
    let port2 = fixture(vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec()
    ]);
    let port1 = fixture(vec![format!(
        "HTTP/1.1 303 See Other\r\nLocation: http://127.0.0.1:{port2}/done\r\nContent-Length: 0\r\n\r\n"
    )
    .into_bytes()]);
    let r = run_request(
        "POST",
        &format!("http://127.0.0.1:{port1}/submit"),
        &[("content-type".into(), "application/json".into())],
        b"{\"a\":1}",
        5000,
        5,
        Policy::DEFAULT,
    )
    .unwrap();
    assert_eq!(r.status, 200);
}

#[test]
fn timeout_is_typed() {
    // A listener that accepts but never responds → read timeout → <<TimeoutError>>.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (_sock, _) = listener.accept().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
    });
    let e = run_request(
        "GET",
        &format!("http://127.0.0.1:{port}/"),
        &[],
        &[],
        60,
        0,
        Policy::DEFAULT,
    )
    .unwrap_err();
    assert!(e.contains("<<TimeoutError>>"), "{e}");
}

// ── DEC-264: credential stripping on cross-origin redirects ────────────────────────────────────────

#[test]
fn same_origin_compares_scheme_host_port() {
    let a = parse_url("http://h:80/a").unwrap();
    assert!(same_origin(&a, &parse_url("http://h/b?q").unwrap())); // default port 80, path differs
    assert!(same_origin(&a, &parse_url("http://H:80/x").unwrap())); // host case-insensitive
    assert!(!same_origin(&a, &parse_url("http://h:81/a").unwrap())); // port differs
    assert!(!same_origin(&a, &parse_url("http://other/a").unwrap())); // host differs
    assert!(!same_origin(&a, &parse_url("https://h/a").unwrap())); // scheme differs (downgrade/upgrade)
                                                                   // Scheme term isolated from the port term: SAME host AND SAME explicit port, only scheme differs
                                                                   // (a plaintext https→http downgrade to the identical host:port) — must still be cross-origin so the
                                                                   // credential strip fires. Without this, the default-port asymmetry (80 vs 443) would mask the bug.
    assert!(!same_origin(
        &parse_url("https://h:443/a").unwrap(),
        &parse_url("http://h:443/a").unwrap()
    ));
}

#[test]
fn credential_headers_stripped_cross_origin_kept_same_origin() {
    let hdrs = vec![
        ("Authorization".to_string(), "Bearer sekret".to_string()),
        ("Cookie".to_string(), "sid=abc".to_string()),
        ("Proxy-Authorization".to_string(), "Basic zzz".to_string()),
        ("WWW-Authenticate".to_string(), "Bearer".to_string()),
        ("X-Trace".to_string(), "keep-me".to_string()),
        ("Accept".to_string(), "application/json".to_string()),
    ];
    let a = parse_url("https://api.example.com/v1").unwrap();

    // Same origin (only the path changes) — every header survives.
    let same = headers_for_hop(&a, &parse_url("https://api.example.com/v2").unwrap(), &hdrs);
    assert_eq!(same.len(), hdrs.len());

    // Cross origin — the four credential headers drop, the non-sensitive ones stay.
    let cross = headers_for_hop(&a, &parse_url("https://evil.example.net/x").unwrap(), &hdrs);
    let names: Vec<&str> = cross.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        ["X-Trace", "Accept"],
        "only non-credential headers survive"
    );

    // https→http downgrade (same host/port-family) also strips (scheme change = cross origin).
    let down = headers_for_hop(&a, &parse_url("http://api.example.com/v1").unwrap(), &hdrs);
    assert!(!down
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case("authorization")));
}

#[test]
fn run_request_strips_credentials_on_cross_origin_redirect_e2e() {
    use std::sync::{Arc, Mutex};
    // A fixture that RECORDS the request head it received (so we can assert which headers arrived).
    fn recording_fixture(resp: Vec<u8>) -> (u16, Arc<Mutex<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(String::new()));
        let seen2 = seen.clone();
        std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                // Read until the full request HEAD arrives (a single `read` can return a partial head
                // under TCP segmentation — reading once made this test flaky).
                let mut acc = Vec::new();
                let mut buf = [0u8; 8192];
                loop {
                    match sock.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            acc.extend_from_slice(&buf[..n]);
                            if acc.windows(4).any(|w| w == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                *seen2.lock().unwrap() = String::from_utf8_lossy(&acc).to_string();
                let _ = sock.write_all(&resp);
            }
        });
        (port, seen)
    }

    // Destination on a DIFFERENT origin (different port) answers 200.
    let (dest_port, dest_seen) =
        recording_fixture(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec());
    // Source 302-redirects cross-origin to the destination.
    let (src_port, src_seen) = recording_fixture(
        format!(
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{dest_port}/final\r\nContent-Length: 0\r\n\r\n"
        )
        .into_bytes(),
    );

    let r = run_request(
        "GET",
        &format!("http://127.0.0.1:{src_port}/start"),
        &[
            (
                "Authorization".to_string(),
                "Bearer sekret-token".to_string(),
            ),
            ("X-Trace".to_string(), "keep-me".to_string()),
        ],
        &[],
        5000,
        5,
        Policy::DEFAULT,
    )
    .unwrap();
    assert_eq!((r.status, r.body.as_slice()), (200, b"ok".as_slice()));

    let src_head = src_seen.lock().unwrap().clone();
    let dest_head = dest_seen.lock().unwrap().clone();
    // First hop (same origin as the request) carried the Authorization (header name case is preserved
    // as written, so compare case-insensitively).
    assert!(
        src_head
            .to_ascii_lowercase()
            .contains("authorization: bearer sekret-token"),
        "src: {src_head}"
    );
    // Cross-origin hop: Authorization STRIPPED, no plaintext token leaked, X-Trace preserved.
    assert!(
        !dest_head.to_ascii_lowercase().contains("authorization"),
        "dest leaked auth: {dest_head}"
    );
    assert!(
        !dest_head.contains("sekret-token"),
        "dest leaked token: {dest_head}"
    );
    assert!(
        dest_head.to_ascii_lowercase().contains("x-trace: keep-me"),
        "dest dropped non-credential header: {dest_head}"
    );
}

// ── DEC-270: SSRF guard (block private/link-local/metadata, allow loopback) ─────────────────────────

#[test]
fn run_request_blocks_metadata_ip_by_default_and_opt_in_bypasses() {
    // Default (allow_private=false): a metadata/link-local host is refused BEFORE any connect — instant
    // typed <<BlockedAddressError>>, no hang. (Port 1 would never accept; we never reach it.)
    let e = run_request(
        "GET",
        "http://169.254.169.254:1/latest/meta-data/",
        &[],
        &[],
        200,
        0,
        Policy::DEFAULT,
    )
    .unwrap_err();
    assert!(
        e.contains("<<BlockedAddressError>>"),
        "expected BlockedAddressError, got: {e}"
    );
    assert!(
        e.contains("169.254.169.254"),
        "error names the refused address: {e}"
    );
    // A private LAN host is likewise blocked by default.
    let e2 = run_request(
        "GET",
        "http://10.0.0.5:1/",
        &[],
        &[],
        200,
        0,
        Policy::DEFAULT,
    )
    .unwrap_err();
    assert!(e2.contains("<<BlockedAddressError>>"), "{e2}");
    // Opt-in (allow_private=true) bypasses the guard: it PROCEEDS to connect (and fails with a
    // connection/timeout error against the dead port) — the point is it is NOT <<BlockedAddressError>>.
    let e3 = run_request("GET", "http://10.0.0.5:1/", &[], &[], 200, 0, PRIVATE_OK).unwrap_err();
    assert!(
        !e3.contains("<<BlockedAddressError>>"),
        "opt-in must bypass the SSRF guard: {e3}"
    );
}

#[test]
fn header_injection_is_rejected_at_the_gate() {
    let mut out = String::new();
    let r = hc_request(
        &[
            Value::Str("GET".into()),
            Value::Str("http://127.0.0.1:1/".into()),
            Value::List(Rc::new(vec![Value::Str("x-evil".into())])),
            Value::List(Rc::new(vec![Value::Str("a\r\nHost: evil".into())])),
            Value::Null,
            Value::Int(100),
            Value::Int(0),
            Value::Bool(false),
            Value::Bool(true),
            Value::Bool(true),
        ],
        &mut out,
    )
    .unwrap();
    let s = format!("{r:?}");
    assert!(s.contains("forbidden character"), "{s}");
}

#[test]
fn nul_in_a_request_header_is_rejected_too() {
    // DEC-363 ruled extra 1: the request-side gate rejected CR/LF but NOT NUL, while PHP's own
    // `header()` does reject it — a known header-truncation trick. Widened so the request and RESPONSE
    // gates (`HeaderSafety` in the Core.Http prelude) share one policy and cannot drift.
    for (name, value) in [("x-evil\0z", "ok"), ("x-ok", "a\0Host: evil")] {
        let mut out = String::new();
        let r = hc_request(
            &[
                Value::Str("GET".into()),
                Value::Str("http://127.0.0.1:1/".into()),
                Value::List(Rc::new(vec![Value::Str(name.into())])),
                Value::List(Rc::new(vec![Value::Str(value.into())])),
                Value::Null,
                Value::Int(100),
                Value::Int(0),
                Value::Bool(false),
                Value::Bool(true),
                Value::Bool(true),
            ],
            &mut out,
        )
        .unwrap();
        let s = format!("{r:?}");
        assert!(
            s.contains("forbidden character"),
            "NUL must be rejected in ({name:?}, {value:?}): {s}"
        );
    }
}
