//! The VERDICT on a request's head (RFC 9112), before any handler runs: how long the body is, or the
//! fixed response the request is refused with. A head that two readers can take differently is refused
//! whole: with a proxy in front, what one of them takes for a header or a second request would never
//! have been seen by the other.

use super::framing::{REJECT_400, REJECT_413, REJECT_431, REJECT_501, REJECT_505};
use crate::native::http::is_token;

/// The most header lines a request may have. Each costs the program far more memory than its bytes.
const MAX_HEADERS: usize = 1000;

/// `Ok(body_len)` — `0` when there is no body — or the fixed reject response:
/// * a request line that is not `method target HTTP/1.x`, one blank between each — §3, 400; another
///   major version — 505;
/// * a line break or a NUL inside a line, a line that is no `name: value` (a line folded onto the one
///   before included), a name that is not a token, so also one with a blank before its colon — §2.2,
///   §5.1, §5.2, 400;
/// * no `Host`, several, or one that is no authority, in HTTP/1.1 — §3.2, 400;
/// * `Transfer-Encoding` beside `Content-Length` — §6.3 ¶3, 400 (request smuggling shape);
/// * `Transfer-Encoding` alone — no transfer coding is implemented: §6.1, 501;
/// * several `Content-Length` fields that differ — §6.3 ¶5 MUST 400 (identical copies are one value);
/// * a `Content-Length` that is not `1*DIGIT` (`abc`, `-1`, `+5`, a 24-digit value) — §6.3, 400;
/// * a declared body over the cap in force — 413 (`maxBodySize`);
/// * more than [`MAX_HEADERS`] header lines — 431.
pub(super) fn framing_verdict(head: &[u8]) -> Result<usize, &'static [u8]> {
    verdict_at(head, crate::native::http::body_cap())
}

/// [`framing_verdict`] against a given body cap.
pub(super) fn verdict_at(head: &[u8], cap: usize) -> Result<usize, &'static [u8]> {
    let text = std::str::from_utf8(head).map_err(|_| REJECT_400)?;
    let text = text.strip_suffix("\r\n\r\n").unwrap_or(text);
    let mut lines = text.split("\r\n");
    let needs_host = request_line(lines.next().unwrap_or_default())?;
    let mut lengths: Vec<&str> = Vec::new();
    let mut hosts: Vec<&str> = Vec::new();
    let mut transfer_encoding = false;
    for (n, line) in lines.enumerate() {
        if n == MAX_HEADERS {
            return Err(REJECT_431);
        }
        let (name, value) = line.split_once(':').ok_or(REJECT_400)?;
        if !is_token(name) || value.contains(['\r', '\n', '\0']) {
            return Err(REJECT_400);
        }
        let value = value.trim_matches([' ', '\t']);
        if name.eq_ignore_ascii_case("content-length") {
            lengths.push(value);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            transfer_encoding = true;
        } else if name.eq_ignore_ascii_case("host") {
            hosts.push(value);
        }
    }
    match hosts[..] {
        [] if !needs_host => {}
        [host] if host.bytes().all(in_an_authority) => {}
        _ => return Err(REJECT_400),
    }
    if transfer_encoding {
        return Err(if lengths.is_empty() {
            REJECT_501
        } else {
            REJECT_400
        });
    }
    let Some(first) = lengths.first() else {
        return Ok(0);
    };
    if lengths.iter().any(|l| l != first) {
        return Err(REJECT_400);
    }
    if first.is_empty() || !first.bytes().all(|b| b.is_ascii_digit()) {
        return Err(REJECT_400);
    }
    // Not representable at all (a 24-digit value) is malformed — 400, like `abc`; only a value that
    // parses and exceeds the cap is 413.
    let n: usize = first.parse().map_err(|_| REJECT_400)?;
    if n > cap {
        return Err(REJECT_413);
    }
    Ok(n)
}

/// Check the request line; whether its version asks for a `Host` header.
fn request_line(line: &str) -> Result<bool, &'static [u8]> {
    let words: Vec<&str> = line.split(' ').collect();
    let [method, target, version] = words[..] else {
        return Err(REJECT_400);
    };
    // A path, a whole URL, `*` for the server itself, or the `host:port` of a CONNECT.
    let named = target.starts_with('/')
        || target.contains("://")
        || target == "*"
        || (method == "CONNECT" && !target.is_empty());
    if !is_token(method) || !named || target.bytes().any(|b| b < b' ' || b == 0x7f) {
        return Err(REJECT_400);
    }
    let digits: Vec<u8> = version
        .strip_prefix("HTTP/")
        .map(|v| v.bytes().collect())
        .unwrap_or_default();
    match digits[..] {
        [b'1', b'.', minor] if minor.is_ascii_digit() => Ok(minor != b'0'),
        [major, b'.', minor] if major.is_ascii_digit() && minor.is_ascii_digit() => Err(REJECT_505),
        _ => Err(REJECT_400),
    }
}

/// Whether `b` may stand in a `Host` header: a name or an address, and a port.
fn in_an_authority(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~%!$&'()*+;=:[]".contains(&b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(head: &str) -> Result<usize, &'static [u8]> {
        verdict_at(format!("{head}\r\n\r\n").as_bytes(), 1 << 20)
    }

    #[test]
    fn a_request_line_is_a_method_a_target_and_a_version() {
        let first = |line: &str| verdict(&format!("{line}\r\nHost: h"));
        for good in [
            "GET / HTTP/1.1",
            "GET /a?b#c HTTP/1.1",
            "PURGE /é HTTP/1.1",
            "GET http://h/a HTTP/1.1",
            "OPTIONS * HTTP/1.1",
            "CONNECT h:443 HTTP/1.1",
            "GET / HTTP/1.0",
        ] {
            assert_eq!(first(good), Ok(0), "{good}");
        }
        for bad in [
            "",
            "GET /",
            "GET  / HTTP/1.1",
            "GET / HTTP/1.1 ",
            " GET / HTTP/1.1",
            "GET / a HTTP/1.1",
            "GET\t/ HTTP/1.1",
            "GET /\t HTTP/1.1",
            "GET /\n HTTP/1.1",
            "GET a HTTP/1.1",
            "G(T / HTTP/1.1",
            "GET / http/1.1",
            "GET / HTTP/1.10",
            "GET / HTTP/11",
            "GET / HTTP/1.x",
        ] {
            assert_eq!(first(bad), Err(REJECT_400), "{bad:?}");
        }
        assert_eq!(first("PRI * HTTP/2.0"), Err(REJECT_505));
    }

    /// Each of these is one header to one reader and two, or none, to another.
    #[test]
    fn a_line_that_can_be_read_two_ways_is_refused() {
        for bad in [
            "A: b\nContent-Length: 5",
            "A: b\rContent-Length: 5",
            "A: b\0c",
            "A: b\r\n Content-Length: 5",
            "A: b\r\n\tc",
            "no colon",
            ": no name",
            "Content-Length : 5",
            "\u{a0}Content-Length: 5",
            "\u{b}Transfer-Encoding: chunked",
            "Content-Length: 5\u{a0}",
            "Content-Length: 5, 5",
        ] {
            let got = verdict(&format!("POST / HTTP/1.1\r\nHost: h\r\n{bad}"));
            assert_eq!(got, Err(REJECT_400), "{bad:?}");
        }
        assert_eq!(
            verdict_at(b"GET / HTTP/1.1\r\nHost: h\r\nA: \xff\r\n\r\n", 0),
            Err(REJECT_400)
        );
    }

    #[test]
    fn http_1_1_names_one_host() {
        for (head, want) in [
            ("GET / HTTP/1.1", Err(REJECT_400)),
            ("GET / HTTP/1.1\r\nHost: a\r\nHost: a", Err(REJECT_400)),
            ("GET / HTTP/1.1\r\nHost: a, b", Err(REJECT_400)),
            ("GET / HTTP/1.1\r\nHost: a/b", Err(REJECT_400)),
            ("GET / HTTP/1.1\r\nHost: u@a", Err(REJECT_400)),
            ("GET / HTTP/1.0\r\nHost: a\r\nHost: b", Err(REJECT_400)),
            ("GET / HTTP/1.0", Ok(0)),
            ("GET / HTTP/1.1\r\nHost:", Ok(0)),
            ("GET / HTTP/1.1\r\nhost: [::1]:80", Ok(0)),
        ] {
            assert_eq!(verdict(head), want, "{head:?}");
        }
    }

    #[test]
    fn the_number_of_headers_is_bounded() {
        let with = |n: usize| {
            let more = "\r\nA: b".repeat(n - 1);
            verdict(&format!("GET / HTTP/1.1\r\nHost: h{more}"))
        };
        assert_eq!(with(MAX_HEADERS), Ok(0));
        assert_eq!(with(MAX_HEADERS + 1), Err(REJECT_431));
    }
}
