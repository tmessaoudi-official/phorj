//! `Transfer-Encoding: chunked` bodies, read as they arrive: each byte is looked at once, so the cost
//! follows the size of the body however the server cuts it up.

use super::protocol::{classify_io, size_err, trim_blanks, MAX_RESPONSE};
use crate::value::alloc;
use std::io::Read;

/// The longest chunk-size line (with its extensions) or trailer line accepted.
const MAX_LINE: usize = 16 * 1024;
/// The most trailer bytes accepted after the last chunk.
const MAX_TRAILERS: usize = 1024 * 1024;

fn malformed() -> String {
    "<<ProtocolError>>Core.HttpClientModule: malformed chunked body".to_string()
}

/// The bytes read from the server and not used yet are `buf[pos..]`.
struct Source<'r, R: Read> {
    r: &'r mut R,
    buf: Vec<u8>,
    pos: usize,
}

impl<R: Read> Source<'_, R> {
    /// Read some more; a connection closed here ends the body early.
    fn fill(&mut self) -> Result<(), String> {
        self.buf.drain(..self.pos);
        self.pos = 0;
        let mut chunk = [0u8; 16 * 1024];
        let n = self.r.read(&mut chunk).map_err(|e| classify_io(&e))?;
        if n == 0 {
            return Err(
                "<<ProtocolError>>Core.HttpClientModule: connection closed mid-chunked-body"
                    .to_string(),
            );
        }
        self.buf.extend_from_slice(&chunk[..n]);
        Ok(())
    }

    /// The next line, without its CRLF. One with a line break or a NUL inside is refused, as in the head:
    /// another reader could end it there.
    fn line(&mut self) -> Result<Vec<u8>, String> {
        let mut seen = 0; // bytes of the line already searched
        loop {
            let rest = &self.buf[self.pos..];
            if let Some(i) = rest[seen..].windows(2).position(|w| w == b"\r\n") {
                let line = rest[..seen + i].to_vec();
                self.pos += line.len() + 2;
                if line.iter().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
                    return Err(malformed());
                }
                return Ok(line);
            }
            if rest.len() > MAX_LINE {
                return Err(malformed());
            }
            seen = rest.len().saturating_sub(1); // the CR may be the last byte read
            self.fill()?;
        }
    }

    /// Move the next `n` bytes to `out`.
    fn take(&mut self, mut n: usize, out: &mut Vec<u8>) -> Result<(), String> {
        while n > 0 {
            if self.pos == self.buf.len() {
                self.fill()?;
            }
            let have = n.min(self.buf.len() - self.pos);
            alloc::reserve(out, have)?;
            out.extend_from_slice(&self.buf[self.pos..self.pos + have]);
            self.pos += have;
            n -= have;
        }
        Ok(())
    }
}

/// The size a chunk-size line states: hexadecimal digits, then optional extensions after a `;`.
fn chunk_size(line: &[u8]) -> Result<usize, String> {
    let digits = line.split(|b| *b == b';').next().unwrap_or_default();
    let digits = trim_blanks(std::str::from_utf8(digits).map_err(|_| malformed())?);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(malformed());
    }
    usize::from_str_radix(digits, 16).map_err(|_| size_err())
}

/// Read a chunked body from `r`, whose first bytes `start` were read with the headers. Trailers are
/// read and dropped.
pub(super) fn read_chunked(r: &mut impl Read, start: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut src = Source {
        r,
        buf: start,
        pos: 0,
    };
    let mut out = Vec::new();
    loop {
        let size = chunk_size(&src.line()?)?;
        if size == 0 {
            break;
        }
        if size > MAX_RESPONSE - out.len() {
            return Err(size_err());
        }
        src.take(size, &mut out)?;
        let mut end = Vec::with_capacity(2);
        src.take(2, &mut end)?;
        if end != b"\r\n" {
            return Err(malformed());
        }
    }
    let mut trailers = 0;
    loop {
        let line = src.line()?;
        if line.is_empty() {
            return Ok(out);
        }
        trailers += line.len();
        if trailers > MAX_TRAILERS {
            return Err(malformed());
        }
    }
}
