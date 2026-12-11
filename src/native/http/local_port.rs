//! The port the request being served arrived on (DEC-655, `req.localPort`): a per-thread value that
//! `phg serve` sets on the thread running the handler and the `parseRequest` native reads. Its own file
//! because `http.rs` sits past the 300-line soft cap (Invariant 13).

thread_local! {
    /// The local port of the connection this thread is serving (DEC-655): set by `phg serve` on the
    /// thread that runs the handler, before each request; 0 on any thread that serves none, so a
    /// `Request` built off a socket says 0. The PHP twin reads `$_SERVER['SERVER_PORT']` under a web
    /// SAPI and says 0 under the CLI, whose `$_SERVER` copies the environment (an ambient
    /// `SERVER_PORT=8080` made the PHP leg alone print 8080). Per thread, not process-wide: each pool
    /// worker serves on its own.
    static LOCAL_PORT: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
}

/// Record the port the connection being served arrived on (`phg serve`, see `LOCAL_PORT`).
pub fn set_local_port(port: u16) {
    LOCAL_PORT.with(|p| p.set(port));
}

/// The port `Request.localPort` reports on this thread (0 off any socket).
#[must_use]
pub fn local_port() -> u16 {
    LOCAL_PORT.with(std::cell::Cell::get)
}
