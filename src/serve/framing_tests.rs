//! Tests of the wire framing (`framing.rs`).

use super::super::head::verdict_at;
use super::*;
use std::io::Cursor;

#[test]
fn find_subslice_basics() {
    assert_eq!(find_subslice(b"abc\r\n\r\nxyz", b"\r\n\r\n"), Some(3));
    assert_eq!(find_subslice(b"no terminator here", b"\r\n\r\n"), None);
    assert_eq!(find_subslice(b"", b"\r\n\r\n"), None);
    assert_eq!(find_subslice(b"anything", b""), Some(0)); // empty needle → 0
}

// --- parse_content_length ---------------------------------------------

/// SERVE-MAX-BODY-SIZE-INERT: the cap is the one given, both ways, at its edge.
#[test]
fn the_body_cap_is_the_one_in_force() {
    let h = |n: usize| format!("POST / HTTP/1.1\r\nHost: x\r\nContent-Length: {n}\r\n\r\n");
    assert_eq!(verdict_at(h(64).as_bytes(), 64), Ok(64));
    assert_eq!(verdict_at(h(65).as_bytes(), 64), Err(REJECT_413));
    assert_eq!(verdict_at(h(9_000_000).as_bytes(), 16 << 20), Ok(9_000_000));
}

#[test]
fn content_length_absent_is_zero() {
    assert_eq!(framing_verdict(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"), Ok(0));
}

#[test]
fn content_length_present_is_parsed() {
    assert_eq!(
        framing_verdict(b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 42\r\n\r\n"),
        Ok(42)
    );
}

#[test]
fn content_length_is_case_insensitive_and_trims() {
    assert_eq!(
        framing_verdict(b"POST / HTTP/1.1\r\nHost: x\r\ncOnTeNt-LeNgTh:   7  \r\n\r\n"),
        Ok(7)
    );
}

/// Exactly the declared body, or the fixed reject; the carry-over is asserted by the callers below.
fn request_bytes<R: Read>(r: &mut R) -> Vec<u8> {
    let mut carry = Vec::new();
    match read_http_request(r, &mut carry).unwrap() {
        Framed::Request(b) => b,
        Framed::Reject(resp) => panic!("unexpected reject: {}", String::from_utf8_lossy(resp)),
    }
}

#[test]
fn a_pipelined_request_is_carried_over_not_swallowed() {
    let two = b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nAAAAAGET /b HTTP/1.1\r\nHost: x\r\n\r\n".to_vec();
    let mut carry = Vec::new();
    let first = match read_http_request(&mut Cursor::new(two), &mut carry).unwrap() {
        Framed::Request(b) => b,
        Framed::Reject(_) => panic!("first must frame"),
    };
    assert_eq!(
        first,
        b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nAAAAA".to_vec()
    );
    assert_eq!(
        carry,
        b"GET /b HTTP/1.1\r\nHost: x\r\n\r\n".to_vec(),
        "the second request is carried over"
    );
    // The carry is consumed by the next read on the same connection, even with nothing new arriving.
    let second =
        request_bytes(&mut Cursor::new(Vec::new()).chain(Cursor::new(std::mem::take(&mut carry))));
    assert!(
        second.starts_with(b"GET /b"),
        "{}",
        String::from_utf8_lossy(&second)
    );
}

#[test]
fn framing_verdicts_follow_rfc_9112() {
    let head = |h: &str| format!("POST / HTTP/1.1\r\nHost: x\r\n{h}\r\n\r\n");
    assert_eq!(framing_verdict(head("Content-Length: 7").as_bytes()), Ok(7));
    assert_eq!(framing_verdict(head("A: x").as_bytes()), Ok(0));
    assert_eq!(
        framing_verdict(head("Content-Length: 5\r\nContent-Length: 5").as_bytes()),
        Ok(5)
    );
    assert_eq!(
        framing_verdict(head("Content-Length: 5\r\nContent-Length: 44").as_bytes()),
        Err(REJECT_400)
    );
    assert_eq!(
        framing_verdict(head("Transfer-Encoding: chunked\r\nContent-Length: 5").as_bytes()),
        Err(REJECT_400)
    );
    assert_eq!(
        framing_verdict(head("Transfer-Encoding: chunked").as_bytes()),
        Err(REJECT_501)
    );
    assert_eq!(
        framing_verdict(head("Content-Length : 5").as_bytes()),
        Err(REJECT_400)
    );
    assert_eq!(
        framing_verdict(head("Content-Length: 9000000").as_bytes()),
        Err(REJECT_413)
    );
    assert_eq!(
        framing_verdict(head("Content-Length: 123456789012345678901234").as_bytes()),
        Err(REJECT_400)
    );
}

#[test]
fn content_length_malformed_is_rejected() {
    // RFC 9112 §6.3: a Content-Length that is not a valid non-negative integer is a 400 + close,
    // never "read no body and serve it" (panel C10/F4: `abc`, `-1` and a 24-digit value all
    // served `200`). Absent stays `Ok(0)`.
    for bad in [
        "not-a-number",
        "-1",
        "123456789012345678901234",
        "1 2",
        "0x10",
        // `1*DIGIT` admits no sign: Rust's `usize::from_str` would accept this one.
        "+5",
        "",
    ] {
        let head = format!("POST / HTTP/1.1\r\nHost: x\r\nContent-Length: {bad}\r\n\r\n");
        assert!(
            framing_verdict(head.as_bytes()).is_err(),
            "`Content-Length: {bad}` must be rejected"
        );
    }
    assert_eq!(framing_verdict(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"), Ok(0));
}

// --- read_http_request (over a Cursor, no socket) ----------------------

#[test]
fn reads_headers_only_request() {
    let req = b"GET / HTTP/1.1\r\nHost: x\r\n\r\n".to_vec();
    let got = request_bytes(&mut Cursor::new(req.clone()));
    assert_eq!(got, req);
}

#[test]
fn reads_request_with_body() {
    let req = b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhello".to_vec();
    let got = request_bytes(&mut Cursor::new(req.clone()));
    assert_eq!(got, req, "head + the declared 5 body bytes");
}

/// What a stream that ends after `bytes` is refused with, or the request.
fn refused(bytes: &[u8]) -> Result<Vec<u8>, &'static [u8]> {
    match read_http_request(&mut Cursor::new(bytes.to_vec()), &mut Vec::new()).unwrap() {
        Framed::Request(b) => Ok(b),
        Framed::Reject(resp) => Err(resp),
    }
}

#[test]
fn a_head_cut_short_is_refused_and_silence_is_empty() {
    assert_eq!(refused(b"GET / HTTP/1.1 no terminator"), Err(REJECT_400));
    assert_eq!(refused(b"GET / HTTP/1.1\r\nHost: x\r\n"), Err(REJECT_400));
    assert_eq!(refused(b""), Ok(Vec::new()));
}

/// A reader that yields its data in fixed-size pieces — exercises the accumulation loop with the
/// `\r\n\r\n` terminator split across multiple `read` calls.
struct ChunkedReader {
    data: Vec<u8>,
    pos: usize,
    chunk: usize,
}
impl Read for ChunkedReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let remaining = &self.data[self.pos..];
        let n = remaining.len().min(self.chunk).min(buf.len());
        buf[..n].copy_from_slice(&remaining[..n]);
        self.pos += n;
        Ok(n)
    }
}

#[test]
fn terminator_and_body_split_across_chunks() {
    let req = b"POST /x HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\n\r\nabc".to_vec();
    let mut r = ChunkedReader {
        data: req.clone(),
        pos: 0,
        chunk: 1, // one byte per read → terminator and body span many reads
    };
    let got = request_bytes(&mut r);
    assert_eq!(got, req);
}

/// Whether its end is in sight or not, a head over the cap is refused: what follows it cannot be told
/// from another request.
#[test]
fn a_head_over_the_cap_is_refused() {
    let with = |n: usize| format!("GET / HTTP/1.1\r\nHost: x\r\nA: {}\r\n\r\n", "a".repeat(n));
    let fixed = with(0).len();
    assert!(refused(with(MAX_HEAD - fixed).as_bytes()).is_ok());
    assert_eq!(
        refused(with(MAX_HEAD - fixed + 1).as_bytes()),
        Err(REJECT_431)
    );
    let mut endless = std::io::repeat(b'a').take(4 * MAX_HEAD as u64);
    let got = read_http_request(&mut endless, &mut Vec::new()).unwrap();
    assert!(matches!(got, Framed::Reject(REJECT_431)));
    let read = 4 * MAX_HEAD - endless.limit() as usize;
    assert!(read <= MAX_HEAD + 4096, "{read}");
}

/// The version is the last word of the request line, and every `Connection` header counts.
#[test]
fn the_request_says_whether_the_connection_stays() {
    for (head, want) in [
        ("GET / HTTP/1.1", true),
        ("GET / HTTP/1.0", false),
        ("GET /HTTP/1.1 HTTP/1.0", false),
        ("GET / HTTP/1.0\r\nConnection: Keep-Alive", true),
        ("GET / HTTP/1.1\r\nConnection: upgrade, close", false),
        (
            "GET / HTTP/1.1\r\nConnection: keep-alive\r\nConnection: close",
            false,
        ),
    ] {
        let raw = format!("{head}\r\n\r\nConnection: close");
        assert_eq!(request_wants_keepalive(raw.as_bytes()), want, "{head:?}");
    }
}

/// Keeps what is written, and how often.
#[derive(Default)]
struct Sent {
    bytes: Vec<u8>,
    writes: usize,
}

impl Write for Sent {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(buf);
        self.writes += 1;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A response with `body` bytes that are not UTF-8.
fn answer(extra: &str, body: usize) -> Vec<u8> {
    let head = format!("HTTP/1.1 200 OK\r\n{extra}Content-Length: {body}\r\n\r\n");
    [head.into_bytes(), vec![0xff; body]].concat()
}

#[test]
fn the_last_response_says_that_it_is_the_last() {
    for body in [0, 5, ONE_WRITE, ONE_WRITE + 1, 3 << 20] {
        let resp = answer("", body);
        let mut open = Sent::default();
        assert!(send_response(&mut open, &resp, true, 1, true).unwrap());
        assert_eq!((open.bytes == resp, open.writes), (true, 1), "{body}");

        let mut last = Sent::default();
        assert!(!send_response(&mut last, &resp, true, 1, false).unwrap());
        let end = resp.len() - body - 2;
        let said = [&resp[..end], b"Connection: close\r\n", &resp[end..]].concat();
        assert!(last.bytes == said, "{body}");

        let given = answer("Connection: Close\r\n", body);
        let mut closed = Sent::default();
        assert!(!send_response(&mut closed, &given, true, 1, true).unwrap());
        assert!(closed.bytes == given, "{body}");
    }
    let mut broken = Sent::default();
    assert!(!send_response(&mut broken, b"no head", false, 1, true).unwrap());
    assert_eq!(broken.bytes, b"no head");
}

/// The cap on a body may be more than the machine has: the client is told, and the server goes on.
#[test]
fn a_body_past_the_memory_is_refused() {
    crate::native::http::set_body_cap(usize::MAX);
    crate::value::alloc::on_machine(|| 100_000);
    let head = |n: usize| format!("POST / HTTP/1.1\r\nHost: x\r\nContent-Length: {n}\r\n\r\n");
    let mut long = Cursor::new(head(1 << 20)).chain(std::io::repeat(b'a'));
    let got = read_http_request(&mut long, &mut Vec::new()).unwrap();
    assert!(matches!(got, Framed::Reject(REJECT_503)));
    let mut endless =
        Cursor::new("GET / HTTP/1.1\r\nA: ").chain(std::io::repeat(b'a').take(900_000));
    let got = read_http_request(&mut endless, &mut Vec::new()).unwrap();
    assert!(matches!(got, Framed::Reject(REJECT_503)));
    let mut short = Cursor::new(head(50_000)).chain(std::io::repeat(b'a'));
    let got = read_http_request(&mut short, &mut Vec::new()).unwrap();
    assert!(matches!(got, Framed::Request(r) if r.len() == head(50_000).len() + 50_000));
}

/// A body may be most of what the memory holds: no copy of it is made to look at the head or to add a line.
#[test]
fn a_large_body_is_not_copied() {
    let resp = answer("", 3 << 20);
    assert!(matches!(head_of(&resp), std::borrow::Cow::Borrowed(_)));
    let [first, rest] = announce_close(&resp);
    assert!(first.len() < ONE_WRITE + 200);
    assert!(matches!(rest, std::borrow::Cow::Borrowed(_)));
}
