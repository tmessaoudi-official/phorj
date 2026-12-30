//! The body spill store (D8c/§7 P1 — bodies above [`super::SPILL_THRESHOLD`] leave the heap).
//! Phorj only ever sees DETERMINISTIC integer handles (0, 1, 2… per execution) — no temp-file
//! path enters a phorj value (Invariant 10: a generated path in a value would break
//! byte-identity; the PHP twin `__phorj_http_stash_body` keeps an index-addressed array the same way).
//!
//! **A spilled body never outlives its request on the disk.** A client chooses how much it uploads, so
//! a body left behind lets it fill the server's disk. Each thread keeps its bodies in ONE file whose
//! name is removed as soon as it is open: the system takes the space back when the file is cut or
//! closed, however the process ends. [`release`] cuts it when a request ends.
//!
//! Thread-local: one request = one worker thread = one heap (the D8a soundness note), so handles
//! never cross threads. A handle is never given twice on a thread, so a `Request` a handler kept from
//! an earlier request faults when its body is read; it can never read another request's.
use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

struct Span {
    handle: i64,
    at: u64,
    len: u64,
}

#[derive(Default)]
struct Store {
    file: Option<File>,
    /// Where the next body goes.
    end: u64,
    /// How far the file may reach: past `end` once a write failed midway.
    top: u64,
    next: i64,
    held: Vec<Span>,
    /// How many of `held` the web entry made: they live as long as its handler does.
    kept: usize,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::default());
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("request body spill failed: {e}")
}

/// An open file that has no name. It is made with `create_new` in a fresh owner-only directory
/// (`crate::tempdir`), so a link planted in the shared temp dir is never followed; both names are gone
/// before a byte of a body is written.
fn nameless_file() -> Result<File, String> {
    let dir = crate::tempdir::private_temp_dir("phorj-spill").map_err(failed)?;
    let path = dir.join("bodies");
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|f| std::fs::remove_file(&path).map(|()| f));
    std::fs::remove_dir(&dir).map_err(failed)?;
    opened.map_err(failed)
}

impl Store {
    /// Drop the bodies from the `n`th on, and their bytes on the disk.
    fn truncate(&mut self, n: usize) -> std::io::Result<()> {
        self.held.truncate(n);
        self.end = self.held.last().map_or(0, |s| s.at + s.len);
        if let (Some(f), true) = (&self.file, self.top > self.end) {
            f.set_len(self.end)?;
            self.top = self.end;
        }
        Ok(())
    }
}

/// Write `bytes` to this thread's file; return their handle. Failures are runtime faults (an
/// unusable temp dir is an ambient-environment error, not a program bug).
pub(super) fn store(bytes: &[u8]) -> Result<i64, String> {
    STORE.with(|s| {
        let s = &mut *s.borrow_mut();
        let file = match &mut s.file {
            Some(f) => f,
            none => none.insert(nameless_file()?),
        };
        let len = bytes.len() as u64;
        s.top = s.top.max(s.end + len);
        file.seek(SeekFrom::Start(s.end))
            .and_then(|_| file.write_all(bytes))
            .map_err(failed)?;
        let handle = s.next;
        s.next += 1;
        s.held.push(Span {
            handle,
            at: s.end,
            len,
        });
        s.end += len;
        Ok(handle)
    })
}

/// Read a spilled body back by handle.
pub(super) fn read(handle: i64) -> Result<Vec<u8>, String> {
    STORE.with(|s| {
        let s = &mut *s.borrow_mut();
        let span = s.held.iter().find(|x| x.handle == handle);
        let (Some(span), Some(file)) = (span, &mut s.file) else {
            return Err(
                "this request body is gone: a large body can only be read while its request is served"
                    .to_string(),
            );
        };
        let size = usize::try_from(span.len).map_err(|e| e.to_string());
        let mut out = crate::value::alloc::filled(&0, size?)?;
        file.seek(SeekFrom::Start(span.at))
            .and_then(|_| file.read_exact(&mut out))
            .map_err(|e| format!("request body spill read failed: {e}"))?;
        Ok(out)
    })
}

/// The program or the request that ran on this thread has ended: its bodies go.
pub(crate) fn release() {
    STORE.with(|s| {
        let s = &mut *s.borrow_mut();
        if s.truncate(s.kept).is_err() {
            // The file could not be cut. Closing it frees the space whatever happened.
            *s = Store {
                next: s.next,
                ..Store::default()
            };
        }
    });
}

/// The web entry has run: the bodies it made stay for the handler it registered.
pub(crate) fn keep() {
    STORE.with(|s| {
        let s = &mut *s.borrow_mut();
        s.kept = s.held.len();
    });
}

/// A web entry is about to run on this thread: nothing of an earlier one stays.
pub(crate) fn reset() {
    STORE.with(|s| s.borrow_mut().kept = 0);
    release();
}

#[cfg(test)]
#[path = "spill_tests.rs"]
mod tests;
