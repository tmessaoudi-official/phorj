//! The deadline of one request (DEC-642): its head and body must arrive within `--timeout` as a whole. A
//! timeout per read is no bound: a client that sends a byte inside each one held its worker for ever.

use super::framing::{read_http_request, Framed};
use super::tls::Conn;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// A socket whose reads end at `until`. It sits under TLS, where one read of the plain text may take
/// many reads of the socket, the handshake's among them.
pub(super) struct Socket {
    pub(super) tcp: TcpStream,
    until: Option<Instant>,
}

impl Socket {
    pub(super) fn new(tcp: TcpStream) -> Socket {
        Socket { tcp, until: None }
    }
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(until) = self.until {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.tcp.set_read_timeout(Some(left))?;
        }
        self.tcp.read(buf)
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tcp.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

/// [`read_http_request`] within `timeout`; a request that has started and is not whole by then is
/// answered 408.
pub(super) fn read_request(
    stream: &mut Conn,
    carry: &mut Vec<u8>,
    timeout: Option<Duration>,
) -> io::Result<Framed> {
    // A deadline past what `Instant` can hold is never reached.
    stream.socket_mut().until = timeout.and_then(|t| Instant::now().checked_add(t));
    let framed = read_http_request(stream, carry);
    let socket = stream.socket_mut();
    socket.until = None;
    let _ = socket.tcp.set_read_timeout(timeout);
    framed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// What the server makes of a client that sends `parts`, one every 100 ms, against a timeout of
    /// 500 ms, and how long it took.
    fn drip(parts: Vec<&'static [u8]>) -> (io::Result<Framed>, Duration) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let to = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            let mut c = TcpStream::connect(to).unwrap();
            for part in parts {
                std::thread::sleep(Duration::from_millis(100));
                if c.write_all(part).is_err() {
                    return;
                }
            }
            // Hold the connection open until the server closes it.
            let _ = c.read(&mut [0; 64]);
        });
        let tcp = listener.accept().unwrap().0;
        let timeout = Duration::from_millis(500);
        tcp.set_read_timeout(Some(timeout)).unwrap();
        let mut conn = Conn::accept(tcp, None).unwrap();
        let start = Instant::now();
        let framed = read_request(&mut conn, &mut Vec::new(), Some(timeout));
        let took = start.elapsed();
        drop(conn);
        client.join().unwrap();
        (framed, took)
    }

    #[test]
    fn a_request_that_drips_in_is_answered_408_at_the_deadline() {
        let head = vec![b"G".as_slice(); 30];
        let mut body = vec![b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 30\r\n\r\n".as_slice()];
        body.extend(vec![b"x".as_slice(); 29]);
        for (name, parts) in [("head", head), ("body", body)] {
            let (framed, took) = drip(parts);
            let Ok(Framed::Reject(answer)) = framed else {
                panic!("{name}: no reject after {took:?}");
            };
            assert!(answer.starts_with(b"HTTP/1.1 408 "), "{name}");
            assert!(took < Duration::from_millis(1500), "{name}: {took:?}");
        }
    }

    #[test]
    fn a_whole_request_inside_the_deadline_is_read_and_silence_is_an_error() {
        let (framed, _) = drip(vec![b"GET / HT", b"TP/1.0\r\n", b"\r\n"]);
        assert!(matches!(framed, Ok(Framed::Request(raw)) if raw == b"GET / HTTP/1.0\r\n\r\n"));
        assert!(
            drip(vec![]).0.is_err(),
            "nothing arrived: closed in silence"
        );
    }
}
