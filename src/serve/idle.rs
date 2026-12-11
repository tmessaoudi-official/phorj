//! Serve — the wait between two requests of a kept-alive connection (SERVE-IDLE-KEEPALIVE-STARVATION,
//! DEC-641).
//!
//! A `serve` worker owns a whole connection. Between two requests it used to block in `read` for the
//! whole `--timeout`, so as many idle clients as there are workers stalled every other client for that
//! long (7.93 s measured at `--timeout 8` with 2 workers). The wait now runs in slices of
//! [`IDLE_SLICE`], peeking (never consuming) the raw socket: the next request's first byte keeps the
//! connection; a connection waiting for a worker makes the idle one yield (RFC 9112 §9.6: a server may
//! close an idle connection at any time, and a client reopens); the whole timeout closes it as before.
//!
//! A request that has started but stalls (a partial request line or body) still holds its worker for
//! the read timeout: that is the thread-per-connection half, left to DEC-638's serving model.

use super::tls::Conn;
use std::io;
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// How long one slice of the wait lasts: the most an idle connection takes to yield once a waiting
/// connection is counted, and the period at which an idle worker wakes to check (100 wakeups a
/// second, one `peek` each). On the pool path a newcomer is counted only once the accept loop has
/// taken it, which can add up to `ACCEPT_POLL_INTERVAL` (SERVE-ACCEPT-POLL-LATENCY). ASSUMED (review)
/// in the bench plan's Decisions Log, measured there.
pub(super) const IDLE_SLICE: Duration = Duration::from_millis(10);

/// What the wait decided for a kept-alive connection.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// Bytes of the next request are here (on the socket, already read past the last request, or
    /// decrypted inside TLS): read and serve it.
    Request,
    /// Close it: the client closed, the socket failed, the timeout passed, or another connection
    /// is waiting for this worker.
    Close,
}

/// Wait for the next request on a kept-alive connection, for at most `timeout`, giving it up as soon
/// as `contended()` says another connection is waiting. The socket's read timeout is `timeout` again
/// whatever the outcome, so the request that follows is read exactly as before.
pub(super) fn await_next_request(
    stream: &mut Conn,
    carry: &[u8],
    timeout: Duration,
    contended: &mut dyn FnMut() -> bool,
) -> Next {
    // A pipelined request already read past the last one, or one rustls has decrypted, is not on the
    // socket: a peek would miss it and a contended wait would close a connection holding a request.
    if !carry.is_empty() || tls_buffered(stream) {
        return Next::Request;
    }
    let tcp = raw(stream);
    // A deadline past what `Instant` can hold is never reached, so it is no deadline: adding it
    // unchecked panicked the worker and the server (SERVE-TIMEOUT-INSTANT-OVERFLOW).
    let deadline = Instant::now().checked_add(timeout);
    let next = loop {
        let left = deadline.map_or(IDLE_SLICE, |d| d.saturating_duration_since(Instant::now()));
        if left.is_zero() || tcp.set_read_timeout(Some(left.min(IDLE_SLICE))).is_err() {
            break Next::Close;
        }
        match peek(tcp) {
            Some(next) => break next,
            // A slice passed with nothing: yield if someone waits, unless bytes landed just now (a
            // close with unread bytes would reset the connection instead of closing it).
            None if contended() => break peek_now(tcp).unwrap_or(Next::Close),
            None => {}
        }
    };
    let _ = tcp.set_read_timeout(Some(timeout));
    next
}

/// One `peek` under the socket's current read timeout: `Some` when it decides, `None` when the slice
/// passed with nothing to read.
fn peek(tcp: &TcpStream) -> Option<Next> {
    let mut byte = [0u8; 1];
    match tcp.peek(&mut byte) {
        Ok(0) => Some(Next::Close), // the client closed
        Ok(_) => Some(Next::Request),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            None
        }
        Err(e) if e.kind() == io::ErrorKind::Interrupted => None,
        Err(_) => Some(Next::Close),
    }
}

/// A `peek` that does not wait: `Some(Request)` only when bytes are already there.
fn peek_now(tcp: &TcpStream) -> Option<Next> {
    tcp.set_nonblocking(true).ok()?;
    let next = peek(tcp);
    let _ = tcp.set_nonblocking(false);
    next.filter(|n| *n == Next::Request)
}

fn raw(stream: &Conn) -> &TcpStream {
    match stream {
        Conn::Plain(s) => s,
        #[cfg(feature = "http-server-tls")]
        Conn::Tls(s) => &s.sock,
    }
}

/// Whether TLS holds decrypted bytes the last read did not return (records already off the socket).
/// An error is left to the read that follows, which reports it on the path that drops the connection.
fn tls_buffered(stream: &mut Conn) -> bool {
    match stream {
        Conn::Plain(_) => false,
        #[cfg(feature = "http-server-tls")]
        Conn::Tls(s) => s
            .conn
            .process_new_packets()
            .map_or(true, |state| state.plaintext_bytes_to_read() > 0),
    }
}

/// The pool's view of contention: connections accepted and not yet taken by a worker (high half) and
/// workers free to take one (low half), in ONE atomic, so a worker taking a connection moves both
/// counts at once and no reader sees a connection waiting while its worker is mid-dequeue.
#[derive(Default)]
pub(super) struct Demand(std::sync::atomic::AtomicU64);

const QUEUED: u64 = 1 << 32;

impl Demand {
    /// The accept loop has a connection for the pool.
    pub(super) fn accepted(&self) {
        self.0
            .fetch_add(QUEUED, std::sync::atomic::Ordering::SeqCst);
    }
    /// A worker is about to take the next connection.
    pub(super) fn worker_free(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    /// A worker took a connection: one fewer waiting, one fewer free.
    pub(super) fn taken(&self) {
        self.0
            .fetch_sub(QUEUED + 1, std::sync::atomic::Ordering::SeqCst);
    }
    /// More connections wait than workers are free to take them.
    pub(super) fn contended(&self) -> bool {
        let v = self.0.load(std::sync::atomic::Ordering::SeqCst);
        (v >> 32) > (v & 0xFFFF_FFFF)
    }
}

#[cfg(test)]
mod tests {
    use super::{await_next_request, Conn, Demand, Next};
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::time::Duration;

    /// SERVE-TIMEOUT-INSTANT-OVERFLOW: `timeout: 9223372036854775807` answered the first request,
    /// then the wait for the next one panicked adding the timeout to the clock and took the whole
    /// server down. A deadline the clock cannot hold is never reached, so it is no deadline.
    #[test]
    fn a_timeout_too_large_for_the_clock_waits_without_a_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let mut client = TcpStream::connect(listener.local_addr().expect("addr")).expect("connect");
        let (server, _) = listener.accept().expect("accept");
        client.write_all(b"G").expect("write");
        let mut conn = Conn::Plain(server);
        for secs in [i64::MAX as u64, u64::MAX] {
            let next = await_next_request(&mut conn, &[], Duration::from_secs(secs), &mut || false);
            assert_eq!(next, Next::Request, "timeout {secs}s");
        }
    }

    #[test]
    fn a_connection_is_contended_for_only_when_more_wait_than_workers_are_free() {
        let d = Demand::default();
        assert!(!d.contended(), "nothing waits");
        d.worker_free();
        d.accepted();
        assert!(!d.contended(), "a free worker is about to take it");
        d.taken();
        assert!(!d.contended(), "taken");
        d.accepted();
        assert!(d.contended(), "no worker is free");
        d.worker_free();
        d.worker_free();
        assert!(!d.contended(), "two free workers, one waiting");
        d.accepted();
        d.accepted();
        assert!(d.contended(), "three waiting, two free");
    }
}
