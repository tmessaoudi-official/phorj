//! Reading the process's stdin so that a signal ends the wait (DEC-798).
//!
//! Once the shutdown handler is in (`crate::shutdown`), a signal no longer kills the process: it only
//! raises a flag, and the read of a silent terminal or pipe went on waiting, so the program never
//! returned and its `Runtime.onShutdown` handlers never ran. A read cannot be interrupted from safe
//! Rust, so from then on a helper thread does the reading, one buffer at a time and only when asked,
//! and the program waits for it in short slices, checking the flag as `Time.sleep` does.
//!
//! Without the handler a signal ends the process by itself, and stdin is read directly.

use std::io::{BufRead, Read};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Mutex;
use std::time::Duration;

/// How long a wait lasts before the flag is looked at again.
const SLICE: Duration = Duration::from_millis(50);

/// The helper thread and what it has read that the program has not taken yet.
struct Reader {
    ask: Sender<()>,
    chunks: Receiver<Vec<u8>>,
    /// The helper is reading: a wait a signal ended leaves it so, and what it reads is kept.
    asked: bool,
    buf: Vec<u8>,
    pos: usize,
}

/// What came of asking for more input.
enum More {
    Data,
    End,
    /// The process was signalled and nothing is at hand.
    Signalled,
}

/// Process-wide, as stdin is. `None` until the first read after the handler is in.
static READER: Mutex<Option<Reader>> = Mutex::new(None);

/// One line with its terminator; `None` at end of input, or when a signal ends the wait for it. The
/// start of a line that a signal cuts short stays for a later read: it is not a line.
pub(super) fn read_line() -> Option<Vec<u8>> {
    with_reader(Reader::line).unwrap_or_else(|| {
        // Bytes, not a `String`: `read_line` fails on invalid UTF-8, and that error used to
        // read as end of input, losing every later line.
        let mut line = Vec::new();
        match std::io::stdin().lock().read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line),
        }
    })
}

/// The rest of the input; when a signal ends the wait, what came before it.
pub(super) fn read_to_end() -> Vec<u8> {
    with_reader(Reader::rest).unwrap_or_else(|| {
        let mut buf = Vec::new();
        let _ = std::io::stdin().lock().read_to_end(&mut buf);
        buf
    })
}

/// Run `read` on the helper's side of stdin; `None` when stdin is read directly.
fn with_reader<R>(read: impl FnOnce(&mut Reader) -> R) -> Option<R> {
    let mut slot = READER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if slot.is_none() && crate::shutdown::catches_signals() {
        *slot = Reader::start();
    }
    slot.as_mut().map(read)
}

impl Reader {
    /// `None` when the system gives no thread: the read is then direct, as before the handler.
    fn start() -> Option<Reader> {
        let (ask, asks) = std::sync::mpsc::channel();
        let (send, chunks) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("stdin".into())
            .spawn(
                move || {
                    while asks.recv().is_ok() && send.send(next_chunk()).is_ok() {}
                },
            )
            .ok()?;
        Some(Reader {
            ask,
            chunks,
            asked: false,
            buf: Vec::new(),
            pos: 0,
        })
    }

    /// Wait for more input, until it comes, ends, or the process is signalled.
    fn more(&mut self) -> More {
        loop {
            if self.asked {
                match self.chunks.try_recv() {
                    Ok(chunk) => return self.take(&chunk),
                    Err(TryRecvError::Disconnected) => return More::End,
                    Err(TryRecvError::Empty) => {}
                }
            }
            if crate::shutdown::signalled() {
                return More::Signalled;
            }
            if !self.asked {
                if self.ask.send(()).is_err() {
                    return More::End;
                }
                self.asked = true;
            }
            match self.chunks.recv_timeout(SLICE) {
                Ok(chunk) => return self.take(&chunk),
                Err(RecvTimeoutError::Disconnected) => return More::End,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// The helper's answer: an empty chunk is the end of the input.
    fn take(&mut self, chunk: &[u8]) -> More {
        self.asked = false;
        if chunk.is_empty() {
            return More::End;
        }
        if self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        }
        self.buf.extend_from_slice(chunk);
        More::Data
    }

    fn line(&mut self) -> Option<Vec<u8>> {
        let mut seen = 0;
        loop {
            let unread = &self.buf[self.pos..];
            if let Some(i) = unread[seen..].iter().position(|&b| b == b'\n') {
                let line = unread[..=seen + i].to_vec();
                self.pos += line.len();
                return Some(line);
            }
            seen = unread.len();
            match self.more() {
                More::Data => {}
                More::End => return Some(self.unread()).filter(|l| !l.is_empty()),
                More::Signalled => return None,
            }
        }
    }

    fn rest(&mut self) -> Vec<u8> {
        while matches!(self.more(), More::Data) {}
        self.unread()
    }

    /// Everything read and not taken yet.
    fn unread(&mut self) -> Vec<u8> {
        let rest = self.buf.split_off(self.pos);
        self.buf.clear();
        self.pos = 0;
        rest
    }
}

/// The next bytes of stdin, through the standard library's own buffer: it may hold input that a
/// direct read took before the handler was in. Empty at end of input and on a read error, which the
/// direct read treats alike.
fn next_chunk() -> Vec<u8> {
    let mut stdin = std::io::stdin().lock();
    loop {
        match stdin.fill_buf() {
            Ok(bytes) => {
                let chunk = bytes.to_vec();
                stdin.consume(chunk.len());
                return chunk;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Vec::new(),
        }
    }
}
