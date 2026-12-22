//! Serve — the single-threaded transport (`--workers 1`): one listener, one connection at a time,
//! keep-alive when a timeout is set. Split out of `transport.rs` (Invariant 13) when the idle-wait
//! of SERVE-IDLE-KEEPALIVE-STARVATION (DEC-641) would have pushed it past the hard cap.

use super::deadline::read_request;
use super::framing::{finish_response, request_wants_keepalive, Framed};
use super::idle::{await_next_request, Next};
use super::wake::AcceptWaker;
use super::*;

/// Production transport: a single-threaded `TcpListener`, one request per accepted connection
/// (`Connection: close`). `recv` *frames* the request (reads up to `\r\n\r\n`, then `Content-Length`
/// bytes) — framing only; the program's `parse_request` does the semantic parse.
pub struct TcpTransport {
    listener: TcpListener,
    current: Option<super::tls::Conn>,
    /// Bytes read past the previous request on the kept-alive socket (a pipelined next request —
    /// round-4 safety F4); consumed by the next `recv`, cleared when the connection drops.
    carry: Vec<u8>,
    /// S3.5: the TLS server configuration, when the program's `ServeConfig` asked for HTTPS. `None`
    /// = plain HTTP. Set once before the loop starts, exactly like the timeout and shutdown flag.
    tls: Option<super::tls::TlsServer>,
    /// Per-connection read/write timeout (slowloris guard, GA blocker B4). `None` = no timeout.
    timeout: Option<Duration>,
    /// S4.1 keep-alive: whether the request just `recv`'d asked to keep the connection open (decided in
    /// `recv`, consumed in `send` together with the response's own `Connection` header).
    req_wants_keepalive: bool,
    /// Requests already served on the currently-kept-alive socket (capped at [`super::framing::MAX_REQUESTS_PER_CONN`]).
    served_on_current: usize,
    /// S4.2 graceful shutdown: when set (by the signal handler), `recv` stops accepting and returns
    /// `Ok(None)`, which the `serve` loop treats as clean exhaustion. `None` ⇒ never shuts down (the
    /// pre-S4.2 blocking-accept behaviour). A single-threaded server has ≤1 in-flight request (already
    /// sent before the next `recv`), so "drain" is automatic.
    shutdown: Option<Arc<AtomicBool>>,
    /// A connection accepted while a kept-alive one sat idle (DEC-641): the idle one yields and this
    /// one is served next, through the same setup as any accepted connection.
    parked: Option<TcpStream>,
    /// Wakes the blocking accept once the shutdown flag flips (SERVE-ACCEPT-POLL-LATENCY); started by
    /// the first `recv` that accepts, stopped when `recv` reports the shutdown.
    waker: Option<AcceptWaker>,
    /// The listener's port, read once at bind (DEC-655: what `req.localPort` reports).
    port: u16,
}

impl TcpTransport {
    /// Bind a listener (e.g. `"127.0.0.1:8080"`, or `":0"`-style `"127.0.0.1:0"` for an ephemeral port).
    pub fn bind(addr: &str) -> io::Result<Self> {
        let listener = TcpListener::bind(addr)?;
        let port = listener.local_addr()?.port();
        Ok(Self {
            listener,
            tls: None,
            current: None,
            carry: Vec::new(),
            timeout: None,
            req_wants_keepalive: false,
            served_on_current: 0,
            shutdown: None,
            parked: None,
            waker: None,
            port,
        })
    }
    /// Set the per-connection read/write timeout (GA blocker B4 — bounds a slow/idle client on the
    /// single-threaded server). `None` disables it (a slow client may then hold a connection
    /// indefinitely — only appropriate for trusted/loopback use).
    pub fn set_timeout(&mut self, timeout: Option<Duration>) {
        self.timeout = timeout;
    }
    /// Set the graceful-shutdown flag (S4.2). When it flips, `recv` stops accepting and returns
    /// `Ok(None)` (clean exhaustion). When `None` (the default), the server accepts forever.
    /// S3.5: terminate TLS on every accepted connection. Must be set before serving begins.
    pub fn set_tls(&mut self, tls: Option<super::tls::TlsServer>) {
        self.tls = tls;
    }

    pub fn set_shutdown(&mut self, shutdown: Arc<AtomicBool>) {
        self.shutdown = Some(shutdown);
    }
    /// Whether the shutdown flag has flipped.
    fn stopping(&self) -> bool {
        self.shutdown
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }
    /// The actually-bound address (useful when binding to port 0).
    pub fn local_addr(&self) -> io::Result<std::net::SocketAddr> {
        self.listener.local_addr()
    }
}

impl Transport for TcpTransport {
    fn recv(&mut self) -> io::Result<Option<Vec<u8>>> {
        // DEC-655: the handler runs on this thread right after `recv` returns.
        crate::native::http::set_local_port(self.port);
        // S4.1: first try the kept-alive socket from the previous exchange (if `send` kept it). A
        // subsequent request reuses the connection; EOF/timeout on it just drops it and we accept a new
        // one. Keep-alive is only kept when a timeout is configured, and while the connection sits idle
        // it yields to a connection that arrives meanwhile (DEC-641), so idling cannot wedge the server.
        if let Some(mut stream) = self.current.take() {
            let next = match self.timeout {
                Some(t) => {
                    let (listener, parked) = (&self.listener, &mut self.parked);
                    let mut contended = || park_pending(listener, parked);
                    await_next_request(&mut stream, &self.carry, t, &mut contended)
                }
                None => Next::Request,
            };
            if next == Next::Close {
                self.carry.clear();
            } else {
                match read_request(&mut stream, &mut self.carry, self.timeout) {
                    // RFC 9112 §6.3 / §5.1 (panel C10/F4, round-4 F5): a request whose framing cannot be
                    // honoured gets the fixed reject and the connection is CLOSED — its boundary is
                    // unknowable, so it cannot be reused.
                    Ok(Framed::Reject(resp)) => {
                        if let Err(e) = stream.write_all(resp).and_then(|()| stream.flush()) {
                            eprintln!(
                            "serve: could not send the framing reject (connection dropped): {e}"
                        );
                        }
                        self.carry.clear();
                    }
                    Ok(Framed::Request(raw)) if !raw.is_empty() => {
                        self.req_wants_keepalive = request_wants_keepalive(&raw);
                        self.current = Some(stream);
                        return Ok(Some(raw));
                    }
                    // Empty (client closed) or a read error (idle timeout / reset) → this connection is
                    // done; fall through to accept a fresh one.
                    _ => self.carry.clear(),
                }
            }
        }
        // S4.2: the accept blocks; with a shutdown flag, an `AcceptWaker` connects to the listener once
        // the flag flips, and the loop returns `Ok(None)` (a clean shutdown) when it sees the flag, so no
        // new connection waits on a poll (SERVE-ACCEPT-POLL-LATENCY). `park_pending` leaves the listener
        // non-blocking; it is made blocking again here.
        if let (Some(flag), None) = (&self.shutdown, &self.waker) {
            self.waker = Some(AcceptWaker::spawn(&self.listener, Arc::clone(flag))?);
        }
        let _ = self.listener.set_nonblocking(false);
        // Accept connections until one yields a request. An `accept()` error propagates to the serve
        // loop's circuit breaker (it decides if the listener is unrecoverable). A per-connection read
        // error — a read timeout from a slow/idle client (B4), or a reset mid-headers — is logged and
        // the *next* connection is accepted, so one bad client cannot wedge the single-threaded
        // server (B3 + B4 together).
        loop {
            if self.stopping() {
                self.waker = None;
                return Ok(None); // graceful shutdown — the serve loop exits cleanly
            }
            let stream = match self.parked.take() {
                Some(stream) => stream,
                None => self.listener.accept()?.0,
            };
            if self.stopping() {
                self.waker = None; // the waker's own connection, or one racing the shutdown: dropped
                return Ok(None);
            }
            let _ = stream.set_nonblocking(false); // blocking reads (timeout-bounded) for this conn
            if let Some(t) = self.timeout {
                // Best-effort: a platform that rejects the timeout must not crash the server.
                let _ = stream.set_read_timeout(Some(t));
                let _ = stream.set_write_timeout(Some(t));
            }
            // S3.5: wrap AFTER blocking mode and the timeouts are set on the raw socket — rustls
            // fails outright on a non-blocking one, and running the handshake through these same
            // timeouts is what bounds a client that connects and then stalls mid-handshake.
            let mut stream = match super::tls::Conn::accept(stream, self.tls.as_ref()) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("serve: dropping connection (tls setup): {e}");
                    continue;
                }
            };
            self.carry.clear();
            match read_request(&mut stream, &mut self.carry, self.timeout) {
                // RFC 9112 §6.3 / §5.1: the fixed reject + close, then accept the next connection.
                Ok(Framed::Reject(resp)) => {
                    if let Err(e) = stream.write_all(resp).and_then(|()| stream.flush()) {
                        eprintln!(
                            "serve: could not send the framing reject (connection dropped): {e}"
                        );
                    }
                    self.carry.clear();
                }
                Ok(Framed::Request(raw)) => {
                    self.req_wants_keepalive = request_wants_keepalive(&raw);
                    self.served_on_current = 0;
                    self.current = Some(stream);
                    return Ok(Some(raw));
                }
                Err(e) => {
                    eprintln!("serve: dropping connection (read error): {e}");
                    // loop: accept the next connection
                }
            }
        }
    }
    fn send(&mut self, response: &[u8]) -> io::Result<()> {
        if let Some(mut stream) = self.current.take() {
            // S4.1 keep-alive needs a timeout, so an idle client never wedges the single-threaded server;
            // a closing response announces `Connection: close` (RFC 9112 §9.6), then the stream drops.
            self.served_on_current += 1;
            let (bytes, keep) = finish_response(
                response,
                self.timeout.is_some(),
                self.served_on_current,
                self.req_wants_keepalive,
            );
            stream.write_all(&bytes)?;
            stream.flush()?;
            if keep {
                self.current = Some(stream);
            } else {
                self.carry.clear(); // the socket is gone; so is anything pipelined on it
            }
        }
        Ok(())
    }
}

/// Whether a connection is waiting while a kept-alive one sits idle: accept it without blocking and
/// park it for the accept loop (`recv` sets the listener's blocking mode again before it accepts).
fn park_pending(listener: &TcpListener, parked: &mut Option<TcpStream>) -> bool {
    if parked.is_some() {
        return true;
    }
    if listener.set_nonblocking(true).is_err() {
        return false;
    }
    match listener.accept() {
        Ok((stream, _peer)) => {
            *parked = Some(stream);
            true
        }
        Err(_) => false,
    }
}
