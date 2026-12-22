//! Serve — TCP transport, worker pool, HTTP request framing, keep-alive.

use super::*;
// Wire framing lives in the sibling `framing` module (Invariant 13 carve-out, S3.5): same functions,
// same behaviour, moved so this file could take TLS without growing past its ratchet.
use super::deadline::read_request;
use super::framing::{finish_response, request_wants_keepalive, Framed};
use super::idle::{await_next_request, Demand, Next};
use super::wake::AcceptWaker;

/// Bind `addr` and serve until killed — the blocking accept-loop `phg serve` calls (W4/W3). `timeout`
/// is the per-connection read/write timeout (GA blocker B4); `None` disables it. `workers` is the
/// request concurrency: `<= 1` keeps the single-threaded path (verbatim pre-W3 behaviour); `> 1`
/// runs an OS-thread pool, one request per worker thread, each with its own `Rc` `Value` heap
/// (`ast::Program` is `Send + Sync` and values never cross threads — M6 W3 design).
pub fn serve_tcp(
    factory: HandlerFactory,
    addr: &str,
    timeout: Option<Duration>,
    profile: crate::profile::Profile,
    workers: usize,
    tls: Option<super::tls::TlsServer>,
) -> io::Result<()> {
    // M-DX S0: the build profile is the source of truth; serve's fault pages are a Dev-only
    // side-channel (they leak traces/source). Derive the leaf `dev` bool here at the CLI boundary.
    let dev = profile.is_dev();
    // S4.2: SIGINT/SIGTERM → graceful shutdown (drain in-flight, exit 0). Installed once for either path.
    let shutdown = install_shutdown_handler();
    let scheme = scheme(tls.as_ref());
    if workers <= 1 {
        let mut t = TcpTransport::bind(addr)?;
        t.set_timeout(timeout);
        t.set_tls(tls);
        t.set_shutdown(Arc::clone(&shutdown));
        eprintln!("phg serve: listening on {scheme}://{}", t.local_addr()?);
        serve_banner(timeout, dev, 1);
        return serve(&factory, &mut t, dev);
    }
    serve_tcp_pool(factory, addr, timeout, dev, workers, shutdown, tls)
}

/// The startup banner (bind/timeout/workers + the untrusted-network note).
fn serve_banner(timeout: Option<Duration>, dev: bool, workers: usize) {
    if dev {
        eprintln!(
            "phg serve: --dev — rich HTML error pages on fault (DEV ONLY, leaks traces/source)"
        );
    }
    let conc = if workers <= 1 {
        "single-threaded".to_string()
    } else {
        format!("{workers} workers")
    };
    match timeout {
        Some(d) => eprintln!(
            "phg serve: per-connection timeout {}s; HTTP/1.1 keep-alive; {conc} — bind 127.0.0.1 on untrusted networks",
            d.as_secs()
        ),
        None => eprintln!(
            "phg serve: no connection timeout (pass --timeout to enable keep-alive); {conc} — bind 127.0.0.1 on untrusted networks"
        ),
    }
}

/// The W3 concurrent server: a fixed pool of `workers` threads, each handling one request at a time
/// with its own heap. The main thread `accept()`s and hands each `TcpStream` to the pool over a
/// **bounded** channel (capacity = `workers`) — when every worker is busy and the queue is full,
/// `accept` blocks, giving natural backpressure (no unbounded spawn, no dropped connection). The
/// immutable program is shared via `Arc` (`Program: Send + Sync`); a worker panic is caught so one bad
/// request never kills a worker.
fn serve_tcp_pool(
    factory: HandlerFactory,
    addr: &str,
    timeout: Option<Duration>,
    dev: bool,
    workers: usize,
    shutdown: Arc<AtomicBool>,
    tls: Option<super::tls::TlsServer>,
) -> io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    eprintln!(
        "phg serve: listening on {}://{}",
        scheme(tls.as_ref()),
        listener.local_addr()?
    );
    serve_banner(timeout, dev, workers);
    serve_pool_with(
        listener,
        factory,
        timeout,
        dev,
        workers,
        Some(shutdown),
        tls,
    )
}

/// The URL scheme the bind line announces. Derived from whether a TLS server was actually BUILT, not
/// from whether the config mentioned a certificate — so the banner cannot claim `https` for a server
/// that is about to answer in the clear.
fn scheme(tls: Option<&super::tls::TlsServer>) -> &'static str {
    if tls.is_some() {
        "https"
    } else {
        "http"
    }
}

/// The pool accept-loop over an already-bound `listener` — the testable seam (a test binds
/// `127.0.0.1:0`, reads `local_addr`, then drives this with real concurrent clients). `workers >= 1`.
/// Runs until killed (no shutdown flag); for the graceful-shutdown path use [`serve_pool_with`].
pub fn serve_pool(
    listener: TcpListener,
    factory: HandlerFactory,
    timeout: Option<Duration>,
    dev: bool,
    workers: usize,
) -> io::Result<()> {
    serve_pool_with(listener, factory, timeout, dev, workers, None, None)
}

/// [`serve_pool`] plus the S4.2 graceful-shutdown flag. When the flag flips, the accept loop stops,
/// the work channel is dropped (so each worker finishes its in-flight connection then exits as
/// `recv` errors), and every worker is **joined** before returning — a clean drain, no abrupt cut.
/// With `shutdown = None` the loop runs forever. The accept blocks either way; with a flag, an
/// [`AcceptWaker`] connects to the listener once it flips, so the loop notices within
/// [`ACCEPT_POLL_INTERVAL`] while no new connection waits on a poll (SERVE-ACCEPT-POLL-LATENCY).
pub fn serve_pool_with(
    listener: TcpListener,
    factory: HandlerFactory,
    timeout: Option<Duration>,
    dev: bool,
    workers: usize,
    shutdown: Option<Arc<AtomicBool>>,
    tls: Option<super::tls::TlsServer>,
) -> io::Result<()> {
    // The factory is `Send + Sync`; share it across workers, each of which calls it once to build its
    // own (non-`Send`) per-thread handler — the VM handler compiles its own `Rc`-bearing program there.
    let factory = Arc::new(factory);
    // S3.5: the rustls config is `Send + Sync` behind an `Arc`, so every worker terminates TLS with
    // the same certificate. The RAW `TcpStream` still crosses the channel — the handshake happens in
    // the worker, never in the accept loop, so a client that stalls mid-handshake cannot serialize
    // `accept()` and starve every other connection.
    let tls = tls.map(Arc::new);
    // DEC-655: every connection arrives on this listener, so its port is what `req.localPort` reports.
    let port = listener.local_addr()?.port();
    // S4.2: the accept blocks; the waker connects to the listener once the flag flips, and the loop
    // drops that connection when it sees the flag (SERVE-ACCEPT-POLL-LATENCY).
    let waker = match &shutdown {
        Some(flag) => Some(AcceptWaker::spawn(&listener, Arc::clone(flag))?),
        None => None,
    };
    let (tx, rx) = sync_channel::<TcpStream>(workers);
    let rx = Arc::new(Mutex::new(rx));
    let demand = Arc::new(Demand::default());
    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let factory = Arc::clone(&factory);
        let rx = Arc::clone(&rx);
        let tls = tls.clone();
        let demand = Arc::clone(&demand);
        // A handler that recurses to the call-depth limit answers a 500 only when the stack holds that
        // many frames; on the default stack it aborted the process, every other request with it.
        let worker = std::thread::Builder::new().stack_size(crate::limits::DEEP_STACK_BYTES);
        handles.push(worker.spawn(move || {
            crate::native::http::set_local_port(port);
            worker_loop(&factory, &rx, &demand, timeout, dev, tls.as_deref());
        })?);
    }

    let _ = listener.set_nonblocking(false);
    let stopping = || {
        shutdown
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    };
    let mut consecutive_errors = 0usize;
    let result = loop {
        if stopping() {
            break Ok(()); // graceful shutdown → drain + join below
        }
        match listener.accept() {
            // The waker's own connection, or one racing the shutdown: dropped, never served.
            Ok(_) if stopping() => break Ok(()),
            Ok((stream, _peer)) => {
                consecutive_errors = 0;
                let _ = stream.set_nonblocking(false); // workers do blocking, timeout-bounded reads
                                                       // Blocks when the bounded queue is full → backpressure. Errors only if every worker
                                                       // has gone (all receivers dropped) — then the pool is dead and we stop.
                demand.accepted();
                if tx.send(stream).is_err() {
                    break Ok(());
                }
            }
            Err(e) => {
                consecutive_errors += 1;
                eprintln!("serve: accept error (skipped): {e}");
                if consecutive_errors >= MAX_CONSECUTIVE_TRANSPORT_ERRORS {
                    eprintln!(
                        "serve: {consecutive_errors} consecutive accept errors — shutting down"
                    );
                    break Err(e);
                }
            }
        }
    };
    // Drain: dropping the sender closes the channel; each worker finishes the connection it is on, then
    // its next `recv` errors and it returns. Join them so in-flight requests complete before we exit.
    drop(waker);
    drop(tx);
    for h in handles {
        let _ = h.join();
    }
    result
}

/// One pool worker: pull a connection, frame+handle+write it with this thread's own heap, repeat.
/// `respond_once` already degrades a fault to a 500 (never panics, EV-7); the `catch_unwind` is a
/// belt-and-suspenders guard so an unexpected interpreter panic (e.g. a stack-depth edge) recovers
/// the worker instead of silently shrinking the pool.
fn worker_loop(
    factory: &HandlerFactory,
    rx: &Mutex<std::sync::mpsc::Receiver<TcpStream>>,
    demand: &Demand,
    timeout: Option<Duration>,
    dev: bool,
    tls: Option<&super::tls::TlsServer>,
) {
    // Build this worker's own handler once (its own compiled program for the VM backend), reused for
    // every connection + request this thread handles — the whole point of compiling per worker.
    let mut handler = factory();
    // SERVE-ACCEPT-TIMING-FLAKE: the worker counts itself free BEFORE it closes a connection (below),
    // never after. A client sees the close as EOF and may connect again at once; counted free only
    // afterwards, the worker left a window in which that newcomer looked contended and an idle
    // kept-alive connection on another worker was made to yield for nothing.
    demand.worker_free();
    loop {
        // Hold the lock only to dequeue; release it before handling so workers run concurrently.
        let stream = {
            let guard = rx.lock().unwrap_or_else(|e| e.into_inner());
            guard.recv()
        };
        let Ok(stream) = stream else {
            return; // channel closed → the server is shutting down
        };
        demand.taken();
        if let Some(t) = timeout {
            let _ = stream.set_read_timeout(Some(t));
            let _ = stream.set_write_timeout(Some(t));
        }
        // S3.5: wrap AFTER the timeouts land on the raw socket (see `Conn::accept`). A TLS setup
        // failure drops this connection only — the worker stays in the pool for the next one.
        let mut stream = match super::tls::Conn::accept(stream, tls) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("serve: dropping connection (tls setup): {e}");
                demand.worker_free();
                continue;
            }
        };
        // S4.1: serve multiple requests on this socket when keep-alive applies. Keep-alive is only
        // entered when a timeout is configured (with none this serves exactly one request, verbatim
        // pre-S4.1); between requests the connection yields its worker to a waiting one (DEC-641).
        let keepalive = timeout.is_some();
        let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut served = 0usize;
            // Bytes past the previous request on this socket (pipelining) — each loop turn sees
            // exactly ONE request, so the keep-alive and empty-buffer checks below stay per-request.
            let mut carry: Vec<u8> = Vec::new();
            loop {
                if let (true, Some(t)) = (served > 0, timeout) {
                    let mut contended = || demand.contended();
                    if await_next_request(&mut stream, &carry, t, &mut contended) == Next::Close {
                        break;
                    }
                }
                match read_request(&mut stream, &mut carry, timeout) {
                    // Empty buffer = the client closed (EOF before any bytes) — only meaningful on a
                    // kept-alive socket; on a fresh one it flows to `parse_request` → 400 (served == 0).
                    Ok(Framed::Request(raw)) if served > 0 && raw.is_empty() => break,
                    // RFC 9112 §6.3 / §5.1: the fixed reject + close, never a handler call.
                    Ok(Framed::Reject(resp)) => {
                        if let Err(e) = stream.write_all(resp).and_then(|()| stream.flush()) {
                            eprintln!("serve: could not send the framing reject (connection dropped): {e}");
                        }
                        break;
                    }
                    Ok(Framed::Request(raw)) => {
                        let response = respond_once(&mut handler, &raw, dev);
                        served += 1;
                        let wants = request_wants_keepalive(&raw);
                        let (bytes, keep) = finish_response(&response, keepalive, served, wants);
                        if let Err(e) = stream.write_all(&bytes).and_then(|()| stream.flush()) {
                            eprintln!("serve: send failed (connection dropped): {e}");
                            break;
                        }
                        if !keep {
                            break;
                        }
                    }
                    Err(e) => {
                        // A read error after ≥1 request is the expected idle keep-alive timeout (not
                        // worth logging); on the first read it is a genuine dropped/slow connection.
                        if served == 0 {
                            eprintln!("serve: dropping connection (read error): {e}");
                        }
                        break;
                    }
                }
            }
        }));
        if handled.is_err() {
            eprintln!("serve: worker recovered from a panic on one request");
        }
        demand.worker_free();
        drop(stream); // the connection closes only now, with this worker already counted free
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_error_page_escapes_and_includes_frames_and_request() {
        let diag =
            crate::diagnostic::Diagnostic::runtime_at_line("boom <script>", 3).with_frames(vec![
                crate::diagnostic::Frame {
                    function: "web".into(),
                    file: None,
                    line: 3,
                    col: 0,
                },
            ]);
        let page = dev_error_page(&diag, b"GET /x?<a> HTTP/1.1\r\nHost: a\r\n\r\nBODY");
        let s = String::from_utf8(page).unwrap();
        assert!(s.contains("500 Internal Server Error"), "{s}");
        assert!(s.contains("text/html"), "{s}");
        assert!(s.contains("&lt;script&gt;"), "message must be escaped: {s}");
        assert!(!s.contains("<script>"), "no raw script tag: {s}");
        assert!(s.contains("web"), "frame shown: {s}");
        assert!(
            s.contains("/x?&lt;a&gt;"),
            "request line shown + escaped: {s}"
        );
        assert!(
            !s.contains("BODY"),
            "request body is not included (head only): {s}"
        );
    }
}
