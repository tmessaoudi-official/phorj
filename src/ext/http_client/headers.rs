//! The headers of one request: what a caller may set, and the request head written from them.
//!
//! The client frames the message itself: one connection per request, closed after it, with a body whose
//! length it knows. A second word on any of that (another `Content-Length`, a `Transfer-Encoding`, two
//! `Host` lines) lets a proxy and the server cut the same bytes differently, which is request smuggling.
//! So a caller's framing header is refused unless it says what the client says, and no header the client
//! writes is ever written twice.

use super::protocol::{default_port, Url};

/// Written by the client; a caller's own copy has passed [`check`] and is not written again.
const FRAMING: [&str; 2] = ["content-length", "connection"];
/// What describes a body: a redirect that drops the body drops these too.
const OF_THE_BODY: [&str; 5] = [
    "content-length",
    "content-type",
    "content-encoding",
    "content-language",
    "content-location",
];

fn is(name: &str, of: &[&str]) -> bool {
    of.iter().any(|s| name.eq_ignore_ascii_case(s))
}

/// Whether `n` is a header name (an RFC 9110 `token`): no blank, no control character, no separator.
fn is_token(n: &str) -> bool {
    !n.is_empty()
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Refuse the header set of a request with a body of `body_len` bytes when a line of it could forge
/// another (CR, LF, NUL, a name that is not a token) or disagrees with how the client frames it.
pub(super) fn check(headers: &[(String, String)], body_len: usize) -> Result<(), String> {
    let bad = |m: String| Err(format!("<<InvalidUrlError>>Core.HttpClientModule: {m}"));
    for (n, v) in headers {
        let shown = n.escape_debug();
        if !is_token(n) || v.contains(['\r', '\n', '\0']) {
            return bad(format!("header `{shown}` contains a forbidden character"));
        }
        let same = |s: &&(String, String)| s.0.eq_ignore_ascii_case(n);
        let once = is(n, &["host", "content-length", "connection"]);
        if once && headers.iter().filter(same).count() > 1 {
            return bad(format!("header `{shown}` is given twice"));
        }
        if is(n, &["transfer-encoding"]) {
            return bad(format!(
                "header `{shown}` cannot be set: the client sends the body whole, with its length"
            ));
        }
        if is(n, &["content-length"]) && v.trim() != body_len.to_string() {
            return bad(format!(
                "header `{shown}` disagrees with the body, which is {body_len} bytes long"
            ));
        }
        if is(n, &["connection"]) && !v.trim().eq_ignore_ascii_case("close") {
            return bad(format!(
                "header `{shown}` can only be `close`: the client opens one connection per request"
            ));
        }
    }
    Ok(())
}

/// `host` or `host:port`, an IPv6 address in brackets.
fn authority(url: &Url) -> String {
    let host = if url.host.contains(':') {
        format!("[{}]", url.host)
    } else {
        url.host.clone()
    };
    if url.port == default_port(url.https) {
        host
    } else {
        format!("{host}:{}", url.port)
    }
}

/// The request line and headers, up to and with the blank line. `headers` has passed [`check`]. A
/// caller's `Host` or `Accept-Encoding` stands in for the client's.
pub(super) fn head(
    method: &str,
    url: &Url,
    headers: &[(String, String)],
    body_len: usize,
) -> String {
    let given = |name: &str| headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
    let mut req = format!("{method} {} HTTP/1.1\r\n", url.target);
    if !given("host") {
        req.push_str(&format!("Host: {}\r\n", authority(url)));
    }
    req.push_str("Connection: close\r\n");
    if !given("accept-encoding") {
        req.push_str("Accept-Encoding: identity\r\n");
    }
    if body_len > 0 || matches!(method, "POST" | "PUT" | "PATCH") || given("content-length") {
        req.push_str(&format!("Content-Length: {body_len}\r\n"));
    }
    for (n, v) in headers {
        if !is(n, &FRAMING) {
            req.push_str(&format!("{n}: {v}\r\n"));
        }
    }
    req.push_str("\r\n");
    req
}

/// The headers left when a redirect turns the request into a `GET` without its body.
pub(super) fn without_body(headers: &mut Vec<(String, String)>) {
    headers.retain(|(n, _)| !is(n, &OF_THE_BODY));
}
