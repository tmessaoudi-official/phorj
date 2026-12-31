//! `Core.HttpClientModule` wire protocol: HTTP/1.1 response reading.

use crate::value::alloc;
use std::io::Read;

/// Response size cap: 64 MB — a DoS bound (PHP's curl has none by default; ours is explicit).
pub(super) const MAX_RESPONSE: usize = 64 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct RawResponse {
    pub status: u16,
    /// Header (lowercased-name, value) pairs in wire order.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// A response's status and headers.
type Head = (u16, Vec<(String, String)>);

/// The most bytes the headers of one answer may take, those of its interim answers included.
const MAX_HEADERS: usize = 1024 * 1024;

/// Read one head from `r` into `buf`, which may hold the start of it, and take it out of `buf`: what
/// is left there belongs to the body, or to the next head. `room` is what the headers may still take.
fn read_head(r: &mut impl Read, buf: &mut Vec<u8>, room: &mut usize) -> Result<Head, String> {
    let mut chunk = [0u8; 4096];
    let mut seen = 0; // bytes already searched
    let head_end = loop {
        if let Some(i) = buf[seen..].windows(4).position(|w| w == b"\r\n\r\n") {
            break seen + i;
        }
        seen = buf.len().saturating_sub(3); // the terminator may be cut by the read
        if buf.len() > *room {
            return Err(headers_err());
        }
        let n = r.read(&mut chunk).map_err(|e| classify_io(&e))?;
        if n == 0 {
            return Err(
                "<<ConnectionFailedError>>Core.HttpClientModule: connection closed before headers completed"
                    .into(),
            );
        }
        alloc::reserve(buf, n)?;
        buf.extend_from_slice(&chunk[..n]);
    };
    *room = room.checked_sub(head_end + 4).ok_or_else(headers_err)?;
    // Its text, where a wrong byte becomes three, then a name and a value for each line.
    let lines = buf[..head_end].iter().filter(|b| **b == b'\n').count();
    let line = 2 * (std::mem::size_of::<(String, String)>() + alloc::HEADERS);
    alloc::admit::<u8>(4 * head_end + lines * line)?;
    let head = parse_head(&String::from_utf8_lossy(&buf[..head_end]))?;
    buf.drain(..head_end + 4);
    Ok(head)
}

/// The status and headers a head states. What is read here decides where the body ends and what the
/// program is told, so a head another reader could take differently is refused: a line break or a NUL
/// inside a line, a line that is no header, a name with a blank in it.
fn parse_head(head: &str) -> Result<Head, String> {
    let bad = |what: &str, line: &str| {
        Err(format!(
            "<<ProtocolError>>Core.HttpClientModule: malformed {what} `{}`",
            line.escape_debug()
        ))
    };
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let Some(status) = status_of(status_line) else {
        return bad("status line", status_line);
    };
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if line.contains(['\r', '\n', '\0']) {
            return bad("header line", line);
        }
        if line.starts_with([' ', '\t']) {
            // A line that starts with a blank goes on with the value before it (RFC 9112, 5.2).
            let Some((_, value)) = headers.last_mut() else {
                return bad("header line", line);
            };
            value.push(' ');
            value.push_str(trim_blanks(line));
            continue;
        }
        match line.split_once(':') {
            Some((name, value)) if crate::native::http::is_token(name) => {
                headers.push((name.to_ascii_lowercase(), trim_blanks(value).to_string()));
            }
            _ => return bad("header line", line),
        }
    }
    Ok((status, headers))
}

/// `text` without the blanks around it, which are the space and the tab (RFC 9110, 5.6.3). `str::trim`
/// would also take a vertical tab or a no-break space, and read `Content-Length: \u{B}5` as 5.
pub(super) fn trim_blanks(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

/// The status a `HTTP/1.x 200 reason` line states, three digits.
fn status_of(line: &str) -> Option<u16> {
    let mut words = line.strip_prefix("HTTP/1.")?.splitn(3, ' ');
    let minor = words.next()?;
    let status = words.next()?;
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(minor, 1) || !digits(status, 3) || line.contains(['\r', '\n', '\0']) {
        return None;
    }
    status.parse().ok().filter(|s| *s >= 100)
}

/// How the end of a body is known.
#[derive(Debug, PartialEq)]
enum Framing {
    Length(usize),
    Chunked,
    /// By the close of the connection.
    Close,
}

/// How `headers` frame the body (RFC 9112, 6.3). A coding the client did not ask for cannot be undone,
/// and lengths that disagree leave no end to trust.
fn framing(headers: &[(String, String)]) -> Result<Framing, String> {
    let bad = |m: &str| Err(format!("<<ProtocolError>>Core.HttpClientModule: {m}"));
    let words = |name: &'static str| {
        headers
            .iter()
            .filter(move |(n, _)| n == name)
            .flat_map(|(_, v)| v.split(','))
            .map(trim_blanks)
    };
    let codings: Vec<&str> = words("transfer-encoding")
        .filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case("identity"))
        .collect();
    match codings[..] {
        [] => {}
        [one] if one.eq_ignore_ascii_case("chunked") => return Ok(Framing::Chunked),
        _ => return bad("unsupported Transfer-Encoding"),
    }
    let mut lengths = words("content-length");
    let Some(first) = lengths.next() else {
        return Ok(Framing::Close);
    };
    if lengths.any(|l| l != first) {
        return bad("the Content-Length headers disagree");
    }
    if first.is_empty() || !first.bytes().all(|b| b.is_ascii_digit()) {
        return bad("malformed Content-Length");
    }
    match first.parse() {
        Ok(len) if len <= MAX_RESPONSE => Ok(Framing::Length(len)),
        _ => Err(size_err()),
    }
}

/// Read the response to a `method` request from `r`: the interim answers (100, 103) are passed over,
/// then come the headers and the body - by `Content-Length`, chunked, or up to the close. An answer to
/// `HEAD`, a 101, a 204 and a 304 have no body, whatever their headers say (RFC 9112, 6.3).
/// TimeoutError/size violations are clean errors.
pub(crate) fn read_response(r: &mut impl Read, method: &str) -> Result<RawResponse, String> {
    let io = |e: std::io::Error| classify_io(&e);
    let mut chunk = [0u8; 4096];
    let mut body: Vec<u8> = Vec::with_capacity(2048);
    let mut room = MAX_HEADERS;
    let (status, headers) = loop {
        let head = read_head(r, &mut body, &mut room)?;
        if !(100..200).contains(&head.0) || head.0 == 101 {
            break head;
        }
    };
    if method == "HEAD" || matches!(status, 101 | 204 | 304) {
        return Ok(RawResponse {
            status,
            headers,
            body: Vec::new(),
        });
    }
    match framing(&headers)? {
        Framing::Chunked => body = super::chunked::read_chunked(r, body)?,
        Framing::Length(len) => {
            while body.len() < len {
                let n = r.read(&mut chunk).map_err(io)?;
                if n == 0 {
                    return Err(cut_short());
                }
                alloc::reserve(&mut body, n)?;
                body.extend_from_slice(&chunk[..n]);
            }
            body.truncate(len);
        }
        Framing::Close => loop {
            if body.len() > MAX_RESPONSE {
                return Err(size_err());
            }
            let n = match r.read(&mut chunk) {
                // TLS says when the server closed the connection itself; without that word, someone
                // else may have cut it, and the body with it.
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Err(cut_short()),
                n => n.map_err(io)?,
            };
            if n == 0 {
                break;
            }
            alloc::reserve(&mut body, n)?;
            body.extend_from_slice(&chunk[..n]);
        },
    }
    Ok(RawResponse {
        status,
        headers,
        body,
    })
}

fn cut_short() -> String {
    "<<ProtocolError>>Core.HttpClientModule: connection closed mid-body".into()
}

fn headers_err() -> String {
    "<<ProtocolError>>Core.HttpClientModule: response headers exceed 1 MB".into()
}

pub(super) fn size_err() -> String {
    "<<TooLargeError>>Core.HttpClientModule: response exceeds the 64 MB cap".into()
}

pub(super) fn classify_io(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    let kind = match e.kind() {
        K::TimedOut | K::WouldBlock => "TimeoutError",
        _ => "ConnectionFailedError",
    };
    format!("<<{kind}>>Core.HttpClientModule: {e}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<RawResponse, String> {
        read_response(&mut std::io::Cursor::new(text.as_bytes().to_vec()), "GET")
    }

    /// Each head leaves two readers free to disagree on where the answer ends or what it says.
    #[test]
    fn a_reply_that_can_be_read_two_ways_is_refused() {
        for head in [
            "Content-Length: 2\r\nContent-Length: 5",
            "Content-Length: 2, 5",
            "Content-Length: +2",
            "Content-Length: ",
            "Content-Length : 2",
            "Transfer-Encoding: xchunked",
            "Transfer-Encoding: gzip, chunked",
            "Transfer-Encoding: chunked, chunked",
            "X: a\nSet-Cookie: b",
            "X: a\rSet-Cookie: b",
            "X: a\0b",
            "no colon here",
            " starts with a blank",
            ": no name",
        ] {
            let got = read(&format!("HTTP/1.1 200 OK\r\n{head}\r\n\r\nabcde"));
            let err = got.expect_err(head);
            assert!(err.contains("<<ProtocolError>>"), "{head:?}: {err}");
            assert!(!err.contains(['\r', '\n', '\0']), "{head:?}: {err:?}");
        }
        for line in [
            "HTTP/2 200 OK",
            "HTTP/1.1 +20 OK",
            "HTTP/1.1 20 OK",
            "HTTP/1.1 2000 OK",
            "HTTP/1.1  200 OK",
            "HTTP/1.1 099 OK",
            "HTTP/1.10 200 OK",
            "FTP/1.1 200 OK",
            "HTTP/1.1 200 a\nX: b",
            "",
        ] {
            let got = read(&format!("{line}\r\nContent-Length: 0\r\n\r\n"));
            assert!(got.is_err(), "{line:?}");
        }
    }

    #[test]
    fn what_servers_do_write_is_read() {
        for (head, body) in [
            ("Content-Length: 2\r\nContent-Length: 2", "ab"),
            ("Content-Length: 2, 2", "ab"),
            ("Transfer-Encoding: identity\r\nContent-Length: 2", "ab"),
            ("X: 1", "abcde"),
        ] {
            let r = read(&format!("HTTP/1.1 200 OK\r\n{head}\r\n\r\nabcde")).unwrap();
            assert_eq!(r.body, body.as_bytes(), "{head:?}");
        }
        let r = read(
            "HTTP/1.0 404\r\nX: a\r\n  b\r\nTransfer-Encoding: Chunked\r\n\r\n1\r\nz\r\n0\r\n\r\n",
        );
        let r = r.unwrap();
        assert_eq!((r.status, r.body), (404, b"z".to_vec()));
        assert_eq!(r.headers[0], ("x".to_string(), "a b".to_string()));
    }

    /// The end of a body without a length is the server's own close, which TLS vouches for.
    #[test]
    fn a_body_cut_without_a_close_is_an_error() {
        struct Cut(std::io::Cursor<Vec<u8>>);
        impl Read for Cut {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                match self.0.read(buf)? {
                    0 => Err(std::io::ErrorKind::UnexpectedEof.into()),
                    n => Ok(n),
                }
            }
        }
        let text = b"HTTP/1.1 200 OK\r\n\r\npart".to_vec();
        let got = read_response(&mut Cut(std::io::Cursor::new(text)), "GET");
        assert!(got.unwrap_err().contains("closed mid-body"));
    }
}
