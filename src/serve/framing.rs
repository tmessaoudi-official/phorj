//! HTTP/1.1 wire FRAMING — reading one request off a stream and deciding whether the connection
//! survives it. Byte-level only: what a head may hold is `head.rs`, and what it means is the served
//! program's `parse_request`.
//!
//! Split out of `transport.rs` by S3.5 (Invariant 13, M-Decomp). That file is ratcheted at 635 lines
//! in `scripts/size-baseline.txt` and may only SHRINK, and threading TLS through the two accept paths
//! adds to it. Framing is the cohesive cut rather than merely the largest one: every function here is
//! generic over `Read` or pure over `&[u8]`, none of them touches a socket, a thread or a handler —
//! which is exactly why they were already the unit-testable part of the module. Behaviour is
//! unchanged by the move; the tests moved with them.
use super::head::framing_verdict;
use crate::value::alloc;
use std::io::{self, Read, Write};

/// The most bytes a request's head may take: a hostile or runaway client must not exhaust the memory
/// (EV-7). The body's cap is `ServeConfig.maxBodySize` ([`crate::native::http::body_cap`]).
const MAX_HEAD: usize = 1024 * 1024;

/// What the framing decided about one request off the stream.
pub(super) enum Framed {
    /// A complete request: the head plus exactly the declared body. Any bytes that arrived past it (a
    /// pipelined next request, RFC 9112 §9.3.2) were CARRIED OVER for the next read — before round 4
    /// (2026-09-02) they were handed to the handler as this request's body and never answered.
    Request(Vec<u8>),
    /// The request cannot be honoured (RFC 9112 §6.3 / §5.1): the fixed response to write, then close.
    Reject(&'static [u8]),
}

/// `400` + close: a malformed or self-contradicting framing (§6.3 ¶3/¶5, §5.1 whitespace before the
/// colon, a declared body cut short by FIN — §6.3 ¶6 "MUST NOT process").
pub(super) const REJECT_400: &[u8] =
    b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
/// `408` + close: the request was not whole at its deadline (DEC-642).
pub(super) const REJECT_408: &[u8] =
    b"HTTP/1.1 408 Request Timeout\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
/// `413` + close: a declared body over the cap in force (`maxBodySize`, default 8 MiB).
pub(super) const REJECT_413: &[u8] =
    b"HTTP/1.1 413 Content Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
/// `431` + close: a head over [`MAX_HEAD`], or with too many header lines.
pub(super) const REJECT_431: &[u8] =
    b"HTTP/1.1 431 Request Header Fields Too Large\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
/// `503` + close: there is no memory for the request.
pub(super) const REJECT_503: &[u8] =
    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
/// `505` + close: a major version other than 1.
pub(super) const REJECT_505: &[u8] =
    b"HTTP/1.1 505 HTTP Version Not Supported\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
/// `501` + close: a `Transfer-Encoding` alone — chunked (or any) transfer coding is not implemented
/// (§6.1: an unsupported transfer coding is `501`, a deliberate choice over `400`).
pub(super) const REJECT_501: &[u8] =
    b"HTTP/1.1 501 Not Implemented\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// Read one HTTP/1.1 request from `stream`: everything up to and including `\r\n\r\n`, then exactly
/// the `Content-Length` body. `carry` holds bytes read past the previous request on this connection
/// (a pipelined next request) and receives any bytes past THIS one — so every request is answered
/// (round-4 safety F4). Framing only — no semantic validation beyond the head's VERDICT
/// ([`framing_verdict`]). A client that closes without a word leaves an empty request. Generic over [`Read`] so the framing is unit-testable over a `Cursor` (P1-d).
pub(super) fn read_http_request<R: Read>(
    stream: &mut R,
    carry: &mut Vec<u8>,
) -> io::Result<Framed> {
    const SEP: &[u8] = b"\r\n\r\n";
    let mut buf = std::mem::take(carry);
    let mut chunk = [0u8; 4096];
    // Only re-scan newly-arrived bytes for the header terminator (with a `SEP.len()-1` overlap so a
    // terminator split across two reads is still found). Scanning the whole buffer every chunk is
    // O(n²) — a CPU-DoS on a large no-terminator request; this keeps it linear.
    let mut scanned = 0usize;
    let head_end = loop {
        let from = scanned.saturating_sub(SEP.len() - 1);
        if let Some(rel) = find_subslice(&buf[from..], SEP) {
            break from + rel + SEP.len();
        }
        scanned = buf.len();
        if buf.len() > MAX_HEAD {
            // Where the next request starts is unknown: the connection must not outlive this one.
            return Ok(Framed::Reject(REJECT_431));
        }
        let n = match stream.read(&mut chunk) {
            Err(e) if timed_out(&e) && !buf.is_empty() => return Ok(Framed::Reject(REJECT_408)),
            n => n?,
        };
        if n == 0 {
            return Ok(if buf.is_empty() {
                Framed::Request(buf)
            } else {
                Framed::Reject(REJECT_400) // the head was cut short
            });
        }
        if alloc::reserve(&mut buf, n).is_err() {
            return Ok(Framed::Reject(REJECT_503));
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    if head_end > MAX_HEAD {
        return Ok(Framed::Reject(REJECT_431));
    }
    let body_len = match framing_verdict(&buf[..head_end]) {
        Ok(n) => n,
        Err(resp) => return Ok(Framed::Reject(resp)),
    };
    // A cap near `usize::MAX` admits a length the head cannot be added to: past any memory, so 413.
    let Some(want) = head_end.checked_add(body_len) else {
        return Ok(Framed::Reject(REJECT_413));
    };
    while buf.len() < want {
        let n = match stream.read(&mut chunk) {
            Err(e) if timed_out(&e) => return Ok(Framed::Reject(REJECT_408)),
            n => n?,
        };
        if n == 0 {
            // A declared body cut short: §6.3 ¶6 — MUST NOT process it as complete.
            return Ok(Framed::Reject(REJECT_400));
        }
        // The cap is the program's, and may be more than the machine has.
        if alloc::reserve(&mut buf, n).is_err() {
            return Ok(Framed::Reject(REJECT_503));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    if buf.len() > want {
        *carry = buf.split_off(want);
    }
    Ok(Framed::Request(buf))
}

/// A read that ended at its time limit; the kind differs between systems.
fn timed_out(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// Max requests served on one kept-alive connection before it is closed (EV-7 — bounds a client that
/// pins a connection/worker forever). The client simply reconnects for more.
pub const MAX_REQUESTS_PER_CONN: usize = 100;

/// Whether the **request** asks to keep the connection open (HTTP/1.1 S4.1 keep-alive). HTTP/1.1
/// defaults to keep-alive unless `Connection: close`; HTTP/1.0 defaults to close unless
/// `Connection: keep-alive`. Header value matched case-insensitively (a comma-list like
/// `keep-alive, foo` counts). Framing-only parse over the raw bytes — mirrors `parse_content_length`.
pub(super) fn request_wants_keepalive(raw: &[u8]) -> bool {
    let head = head_of(raw);
    let head = &*head;
    let line = head.split("\r\n").next().unwrap_or("");
    if connection_has(head, "close") {
        return false;
    }
    // Without a word on it, HTTP/1.1 keeps the connection and HTTP/1.0 closes it.
    connection_has(head, "keep-alive") || line.rsplit(' ').next() == Some("HTTP/1.1")
}

/// Whether the **response** permits keep-alive — false when the server's own headers say
/// `Connection: close` (the `http_500`/error responses do, so a faulted exchange always closes). A
/// kept-alive response must be self-delimiting; every Phorj response carries `Content-Length` (set by
/// `serialize_response` / the error helpers), so reuse is safe.
pub(super) fn response_keeps_alive(resp: &[u8]) -> bool {
    !connection_has(&head_of(resp), "close")
}

/// What stands before the first empty line of `message`. The body after it may be large, and is not looked at.
fn head_of(message: &[u8]) -> std::borrow::Cow<'_, str> {
    let end = find_subslice(message, b"\r\n\r\n").unwrap_or(message.len());
    String::from_utf8_lossy(&message[..end])
}

/// The most of a response that is copied to send its parts in one write.
const ONE_WRITE: usize = 64 * 1024;

/// RFC 9112 §9.6: the response after which the server closes the connection says so, or a keep-alive
/// client writes its next request into a dead socket. Inserts `Connection: close` as the last header line
/// unless the response already carries one; a response with no head end is sent as it is. The parts are to
/// be written one after the other: a large body is not copied for one line.
pub(super) fn announce_close(resp: &[u8]) -> [std::borrow::Cow<'_, [u8]>; 2] {
    let end = find_subslice(resp, b"\r\n\r\n").filter(|_| response_keeps_alive(resp));
    let Some(end) = end else {
        return [resp.into(), (&[][..]).into()];
    };
    let first = resp.len().min(end + 4 + ONE_WRITE);
    let mut out = Vec::with_capacity(first + 19);
    out.extend_from_slice(&resp[..end + 2]);
    out.extend_from_slice(b"Connection: close\r\n");
    out.extend_from_slice(&resp[end + 2..first]);
    [out.into(), (&resp[first..]).into()]
}

/// S4.1: send `resp`; whether the connection stays open after it. It stays open only when keep-alive is on
/// (a timeout is configured, so an idle client is reaped), the request and the response both permit it, and
/// the per-connection cap is not reached; otherwise the response announces `Connection: close`
/// ([`announce_close`]) and the caller closes after this.
pub(super) fn send_response(
    to: &mut impl Write,
    resp: &[u8],
    keepalive: bool,
    served: usize,
    request_wants: bool,
) -> io::Result<bool> {
    let keep =
        keepalive && served < MAX_REQUESTS_PER_CONN && request_wants && response_keeps_alive(resp);
    if keep {
        to.write_all(resp)?;
    } else {
        for part in announce_close(resp) {
            to.write_all(&part)?;
        }
    }
    to.flush()?;
    Ok(keep)
}

/// Whether a `Connection` header of `head` lists `token`, as `Connection: keep-alive, Upgrade` lists
/// `keep-alive`. There may be several of them; letter case does not count.
fn connection_has(head: &str, token: &str) -> bool {
    head.split("\r\n")
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case("connection"))
        .flat_map(|(_, value)| value.split(','))
        .any(|t| t.trim().eq_ignore_ascii_case(token))
}

/// First index of `needle` in `hay`, or `None`. An empty needle matches at 0 (defensive; the only
/// caller passes the non-empty `\r\n\r\n`).
fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
#[path = "framing_tests.rs"]
mod tests;
