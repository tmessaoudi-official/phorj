//! One end for a whole request, from the first connection to the last byte. A socket's own timeout starts
//! again at each read, so a server that sends a byte now and then would hold the caller for as long as it
//! likes. Looking a name up is the system resolver's, with its own limits; its time counts, once it is over.

use std::io::{Error, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Deadline {
    /// `None` = further away than the clock counts.
    at: Option<Instant>,
}

impl Deadline {
    pub(super) fn after(ms: u64) -> Deadline {
        Deadline {
            at: Instant::now().checked_add(Duration::from_millis(ms.max(1))),
        }
    }

    /// What is left of it, never zero: a socket takes zero for "wait for ever", or refuses it.
    fn left(self) -> std::io::Result<Option<Duration>> {
        let Some(at) = self.at else {
            return Ok(None);
        };
        match at.checked_duration_since(Instant::now()) {
            Some(d) if !d.is_zero() => Ok(Some(d.max(Duration::from_millis(1)))),
            _ => Err(Error::new(
                ErrorKind::TimedOut,
                "the request ran past its timeout",
            )),
        }
    }

    pub(super) fn connect(self, to: &SocketAddr) -> std::io::Result<TimedStream> {
        let sock = match self.left()? {
            Some(d) => TcpStream::connect_timeout(to, d),
            None => TcpStream::connect(to),
        }?;
        Ok(TimedStream { sock, end: self })
    }
}

/// A connection every read and write of which ends at the deadline.
pub(super) struct TimedStream {
    sock: TcpStream,
    end: Deadline,
}

impl Read for TimedStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.sock.set_read_timeout(self.end.left()?)?;
        self.sock.read(buf)
    }
}

impl Write for TimedStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.sock.set_write_timeout(self.end.left()?)?;
        self.sock.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.sock.flush()
    }
}
