//! Serve — a blocking accept that a shutdown flag can still stop (SERVE-ACCEPT-POLL-LATENCY).
//!
//! std's `TcpListener` has no accept timeout, so the accept loops used to run the listener
//! non-blocking and sleep [`ACCEPT_POLL_INTERVAL`] after every empty poll, only to notice the S4.2
//! shutdown flag: every new connection waited for the end of that sleep (median 100.3 ms measured, and
//! p99 37–66 ms against 1.2–1.6 ms at 1000 req/s with as many connections as workers). The accept is
//! blocking again and this watcher thread wakes it: once the flag flips it connects to the listener's
//! own address, and the accept loop, which checks the flag right after `accept` returns, drops that
//! connection and stops. Shutdown latency stays bounded by the same interval; nothing waits on it
//! while the server runs.

use super::ACCEPT_POLL_INTERVAL;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Wakes its listener's blocking `accept` when the shutdown flag flips. Dropping it (the accept loop
/// has ended) stops the watcher.
pub(super) struct AcceptWaker {
    done: Arc<AtomicBool>,
    watcher: Option<JoinHandle<()>>,
}

impl AcceptWaker {
    /// Watch `flag` for `listener`; fails only when the listener's own address cannot be read.
    pub(super) fn spawn(listener: &TcpListener, flag: Arc<AtomicBool>) -> io::Result<Self> {
        let target = wake_address(listener.local_addr()?);
        let done = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&done);
        let watcher = std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(ACCEPT_POLL_INTERVAL);
                // Keep knocking until the accept loop has ended: one knock can be taken by a
                // non-blocking park (`single.rs`) or race a connection that arrives at the same time.
                if flag.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                    let _ = TcpStream::connect_timeout(&target, ACCEPT_POLL_INTERVAL);
                }
            }
        });
        Ok(Self {
            done,
            watcher: Some(watcher),
        })
    }
}

impl Drop for AcceptWaker {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

/// Where to connect to reach a listener: its own address, or the loopback of the same family when it
/// is bound to every interface (`0.0.0.0`, `::`), which is not an address one can connect to.
fn wake_address(bound: SocketAddr) -> SocketAddr {
    let ip = match bound.ip() {
        IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(v6) if v6.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, bound.port())
}

#[cfg(test)]
mod tests {
    use super::wake_address;

    #[test]
    fn an_unspecified_bind_is_woken_through_the_loopback_of_its_family() {
        let at = |s: &str| s.parse::<std::net::SocketAddr>().unwrap();
        assert_eq!(wake_address(at("0.0.0.0:8080")), at("127.0.0.1:8080"));
        assert_eq!(wake_address(at("[::]:8080")), at("[::1]:8080"));
        assert_eq!(wake_address(at("192.0.2.7:8080")), at("192.0.2.7:8080"));
    }
}
