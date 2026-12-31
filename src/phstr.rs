//! `PhStr` — Phorj's string value representation (perf build P-1a, 2026-07-11).
//!
//! Two variants behind one 24-byte value (so `Value` stays 32 bytes):
//!
//! - [`PhStr::Inline`] — runtime-built strings of ≤ 22 bytes live *inside* the value: zero heap
//!   traffic. Concat of two short strings (the dominant dynamic-string workload) allocates nothing.
//! - [`PhStr::Heap`] — literals and long strings share an `Rc<HeapStr>`: cloning is a refcount
//!   bump, and the FNV-1a hash is cached in the handle (the zend_string trick), so a map lookup by
//!   a literal key never re-hashes.
//!
//! Invariant: every `PhStr` holds **valid UTF-8** — constructors only accept `&str`/`String`, and
//! concatenation of valid UTF-8 is valid UTF-8. `as_str` on the inline variant re-checks via
//! `from_utf8` (this crate forbids `unsafe` outside `src/jit/`); the check is O(len ≤ 22) and only
//! on the `&str` escape hatch — the hot kernels (concat, length, eq, ord, hash) are bytes-first
//! and never validate.
//!
//! Semantics guarantees relied on by the value kernels:
//! - equality / ordering are byte-wise, and for valid UTF-8 byte order ≡ code-point order, so
//!   `compare_ord` semantics are unchanged from the previous `String` representation;
//! - `String.length` counts codepoints (DEC-677; `char_count`, cached on a heap string);
//! - `Display`/`Debug` render exactly like the underlying `str`.

use std::borrow::Borrow;
use std::cell::Cell;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::rc::Rc;

mod bytes;

use bytes::{count_cps, short_copy};
pub use bytes::{fnv1a, same_bytes};

/// Max bytes stored inline. 22 + the 1-byte length + the enum tag = 24 bytes total,
/// which keeps `size_of::<Value>()` at 32 (asserted in the tests below).
pub const INLINE_CAP: usize = 22;

/// Shared heap string with a lazily-cached FNV-1a hash (0 = not yet computed; a computed hash of
/// literal 0 is stored as 1 — hash equality is only ever a pre-check confirmed by byte equality,
/// so the rare remap is harmless).
#[derive(Debug)]
pub struct HeapStr {
    hash: Cell<u64>,
    /// Codepoint count + 1, cached like `hash` (0 = not yet counted; DEC-677).
    cps: Cell<u64>,
    s: String,
}

#[derive(Clone)]
pub enum PhStr {
    Inline { len: u8, buf: [u8; INLINE_CAP] },
    Heap(Rc<HeapStr>),
}

impl PhStr {
    /// Empty string (inline, no allocation).
    pub fn empty() -> PhStr {
        PhStr::Inline {
            len: 0,
            buf: [0; INLINE_CAP],
        }
    }

    /// Construct from borrowed text: short → inline (zero alloc beyond the copy), long → heap.
    /// This is the default runtime constructor (`From<&str>`/`From<String>` route here).
    #[inline]
    pub fn new(s: &str) -> PhStr {
        if s.len() <= INLINE_CAP {
            PhStr::short(s)
        } else {
            PhStr::heap(s.to_string())
        }
    }

    /// [`PhStr::new`] of a text that is known to be short.
    #[inline(always)]
    pub(crate) fn short(s: &str) -> PhStr {
        PhStr::Inline {
            len: s.len() as u8,
            buf: short_copy(s.as_bytes()),
        }
    }

    /// Construct a **literal / interned** string: always heap-shared with the hash pre-computed,
    /// regardless of length. Used by the compiler's const pool (which dedups by content, so every
    /// occurrence of the same literal shares one `Rc` — cloning a literal is a refcount bump and a
    /// map lookup by it reuses the cached hash).
    pub fn literal(s: &str) -> PhStr {
        let h = match fnv1a(s.as_bytes()) {
            0 => 1,
            h => h,
        };
        PhStr::Heap(Rc::new(HeapStr {
            hash: Cell::new(h),
            cps: Cell::new(0),
            s: s.to_string(),
        }))
    }

    /// Wrap an owned `String` on the heap without re-copying (hash computed lazily).
    pub fn heap(s: String) -> PhStr {
        PhStr::Heap(Rc::new(HeapStr {
            hash: Cell::new(0),
            cps: Cell::new(0),
            s,
        }))
    }

    /// Take ownership of a `String`, choosing inline for short inputs (drops the heap buffer).
    pub fn from_string(s: String) -> PhStr {
        if s.len() <= INLINE_CAP {
            PhStr::new(&s)
        } else {
            PhStr::heap(s)
        }
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            PhStr::Inline { len, buf } => &buf[..*len as usize],
            PhStr::Heap(h) => h.s.as_bytes(),
        }
    }

    /// Borrow as `&str`. Heap: free. Inline: re-validates ≤ 22 bytes (safe-code escape hatch —
    /// unreachable failure by construction invariant).
    #[inline]
    pub fn as_str(&self) -> &str {
        match self {
            PhStr::Inline { len, buf } => std::str::from_utf8(&buf[..*len as usize])
                .expect("PhStr invariant: inline bytes are valid UTF-8"),
            PhStr::Heap(h) => &h.s,
        }
    }

    /// Byte length (Phorj `String.length` semantics, pre-W4-4).
    #[inline]
    pub fn len(&self) -> usize {
        match self {
            PhStr::Inline { len, .. } => *len as usize,
            PhStr::Heap(h) => h.s.len(),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// [`Self::cached_hash`] where no byte has to be looked at for it, else 0.
    #[inline]
    pub fn known_hash(&self) -> u64 {
        match self {
            PhStr::Inline { .. } => 0,
            PhStr::Heap(h) => h.hash.get(),
        }
    }

    /// The cached-or-computed FNV-1a hash of the bytes. Heap caches; inline computes (≤ 22 bytes).
    #[inline]
    pub fn cached_hash(&self) -> u64 {
        match self {
            PhStr::Inline { len, buf } => match fnv1a(&buf[..*len as usize]) {
                0 => 1,
                h => h,
            },
            PhStr::Heap(h) => {
                let cached = h.hash.get();
                if cached != 0 {
                    return cached;
                }
                let computed = match fnv1a(h.s.as_bytes()) {
                    0 => 1,
                    x => x,
                };
                h.hash.set(computed);
                computed
            }
        }
    }

    /// Take the bytes out (uniquely-owned heap strings move without copying).
    pub fn into_bytes(self) -> Vec<u8> {
        String::from(self).into_bytes()
    }

    /// Concatenate two strings with the representation-optimal path: short results stay inline
    /// (zero alloc), long results build one heap buffer. The single-sourced kernel both backends'
    /// `+`/interpolation route through (via `value::concat_display`).
    /// Append `bytes` IN PLACE when this is a UNIQUELY-owned heap string (`Rc::get_mut`
    /// succeeds): the amortized-O(1) accumulator path — compile-time ownership at the call
    /// site proves the value is a dying temp being rebuilt (`s = s + x`), so mutating it is
    /// unobservable. Resets the lazy hash (content changed). Returns `false` when not
    /// applicable (inline / shared / non-UTF-8 bytes) or when the machine refuses the growth — the
    /// caller falls back to `concat`, which reports a refusal.
    pub fn append_in_place(&mut self, bytes: &[u8]) -> bool {
        if let PhStr::Heap(rc) = self {
            if let Some(h) = Rc::get_mut(rc) {
                let Ok(s) = std::str::from_utf8(bytes) else {
                    return false;
                };
                if crate::value::alloc::push_str(&mut h.s, s).is_err() {
                    return false;
                }
                h.hash.set(0); // content changed — recompute lazily on next use
                if h.cps.get() != 0 {
                    h.cps.set(h.cps.get() + count_cps(bytes) as u64); // an append adds its own
                }
                return true;
            }
        }
        false
    }

    /// Make this the text `s`, in the buffer it has when that is its own and of about the size: for a value that is
    /// made anew each round of a loop, like the lines of a file. One that somebody else holds as well stays as it is
    /// there.
    /// `ascii`: whether it is known that `s` has no other characters, so that nobody has to count them.
    pub fn refill(&mut self, s: &str, ascii: bool) -> Result<(), String> {
        let cps = if ascii { s.len() as u64 + 1 } else { 0 };
        let fits = |cap: usize| s.len() <= cap && cap <= 2 * s.len() + 32;
        if let (true, PhStr::Heap(rc)) = (s.len() > INLINE_CAP, &mut *self) {
            if let Some(h) = Rc::get_mut(rc).filter(|h| fits(h.s.capacity())) {
                h.s.clear();
                h.s.push_str(s);
                h.hash.set(0);
                h.cps.set(cps);
                return Ok(());
            }
        }
        crate::value::alloc::text_room(s.len())?;
        *self = PhStr::new(s);
        if let PhStr::Heap(h) = self {
            h.cps.set(cps);
        }
        Ok(())
    }

    /// Undo [`PhStr::append_in_place`]: back to the first `len` bytes. A string held elsewhere stays.
    pub fn truncate_in_place(&mut self, len: usize) {
        if let PhStr::Heap(rc) = self {
            if let Some(h) = Rc::get_mut(rc) {
                h.s.truncate(len);
                h.hash.set(0);
                h.cps.set(0);
            }
        }
    }

    /// The codepoint count (DEC-677: `String.length`). A heap string counts once and caches it,
    /// so `char_count() == len()` is an O(1) "is ASCII" after the first call.
    pub fn char_count(&self) -> usize {
        match self {
            PhStr::Inline { len, buf } => count_cps(&buf[..*len as usize]),
            PhStr::Heap(h) => match h.cps.get() {
                0 => {
                    let n = count_cps(h.s.as_bytes());
                    h.cps.set(n as u64 + 1);
                    n
                }
                c => (c - 1) as usize,
            },
        }
    }

    /// `a` then `b`; a result the machine cannot hold is the shared `out of memory` fault.
    pub fn concat(a: &PhStr, b: &PhStr) -> Result<PhStr, String> {
        let ab = a.as_bytes();
        let bb = b.as_bytes();
        let total = ab.len() + bb.len();
        if total <= INLINE_CAP {
            let mut buf = [0u8; INLINE_CAP];
            buf[..ab.len()].copy_from_slice(ab);
            buf[ab.len()..total].copy_from_slice(bb);
            Ok(PhStr::Inline {
                len: total as u8,
                buf,
            })
        } else {
            crate::value::note_copy(ab.len());
            let mut s = crate::value::alloc::string(total)?;
            s.push_str(a.as_str());
            s.push_str(b.as_str());
            Ok(PhStr::heap(s))
        }
    }
}

impl Deref for PhStr {
    type Target = str;
    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for PhStr {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl Borrow<str> for PhStr {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<std::path::Path> for PhStr {
    fn as_ref(&self) -> &std::path::Path {
        self.as_str().as_ref()
    }
}

impl AsRef<std::ffi::OsStr> for PhStr {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.as_str().as_ref()
    }
}

impl AsRef<[u8]> for PhStr {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl FromIterator<char> for PhStr {
    fn from_iter<I: IntoIterator<Item = char>>(iter: I) -> PhStr {
        PhStr::from_string(iter.into_iter().collect::<String>())
    }
}

impl<'a> FromIterator<&'a str> for PhStr {
    fn from_iter<I: IntoIterator<Item = &'a str>>(iter: I) -> PhStr {
        PhStr::from_string(iter.into_iter().collect::<String>())
    }
}

impl PartialEq for PhStr {
    #[inline]
    fn eq(&self, other: &PhStr) -> bool {
        // Shared-literal fast path: same Rc ⇒ equal without touching bytes.
        if let (PhStr::Heap(a), PhStr::Heap(b)) = (self, other) {
            if Rc::ptr_eq(a, b) {
                return true;
            }
        }
        same_bytes(self.as_bytes(), other.as_bytes())
    }
}
impl Eq for PhStr {}

impl PartialEq<str> for PhStr {
    fn eq(&self, other: &str) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}
impl PartialEq<&str> for PhStr {
    fn eq(&self, other: &&str) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}
impl PartialEq<String> for PhStr {
    fn eq(&self, other: &String) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}
impl PartialEq<PhStr> for str {
    fn eq(&self, other: &PhStr) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}
impl PartialEq<PhStr> for &str {
    fn eq(&self, other: &PhStr) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}
impl PartialEq<PhStr> for String {
    fn eq(&self, other: &PhStr) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}

impl PartialOrd for PhStr {
    fn partial_cmp(&self, other: &PhStr) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for PhStr {
    #[inline]
    fn cmp(&self, other: &PhStr) -> Ordering {
        // Byte order ≡ code-point order for UTF-8 — identical to the previous `String` ordering.
        self.as_bytes().cmp(other.as_bytes())
    }
}

impl Hash for PhStr {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Delegate to `str`'s hash so `Borrow<str>` lookups in std maps stay coherent.
        self.as_str().hash(state);
    }
}

impl fmt::Display for PhStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

impl fmt::Debug for PhStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Render exactly like `String`'s Debug (quoted) so dumps/logs are unchanged.
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl From<&str> for PhStr {
    fn from(s: &str) -> PhStr {
        PhStr::new(s)
    }
}
impl From<String> for PhStr {
    fn from(s: String) -> PhStr {
        PhStr::from_string(s)
    }
}
impl From<&String> for PhStr {
    fn from(s: &String) -> PhStr {
        PhStr::new(s)
    }
}
impl From<PhStr> for String {
    fn from(s: PhStr) -> String {
        match s {
            PhStr::Heap(h) => match Rc::try_unwrap(h) {
                Ok(owned) => owned.s,
                Err(shared) => shared.s.clone(),
            },
            inline => inline.as_str().to_string(),
        }
    }
}

impl Default for PhStr {
    fn default() -> PhStr {
        PhStr::empty()
    }
}

#[cfg(test)]
#[path = "phstr_tests.rs"]
mod tests;
