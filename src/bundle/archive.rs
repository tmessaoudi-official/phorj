//! The archive payload of a binary built from a project (container `payload_kind` 1, DEC-746 (1a)):
//! what the loader learned from the disk while `phg build` loaded the program, so the binary loads
//! the same program with no disk. Paths are relative to the app root, `/`-separated; the loader
//! serves them under a fixed root (`loader::vfs`). std-only, like the rest of `bundle`.

use std::collections::{BTreeMap, BTreeSet};

/// The format version inside a kind-1 payload. A newer one is refused, so the binary falls through
/// to the CLI rather than guess.
const ARCHIVE_VERSION: u8 = 1;

/// Which directory question a recorded listing answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Listing {
    /// Every ordinary `*.phg` under a directory, recursively (`collect_phg`).
    Sources = 0,
    /// Every `*.d.phg` under a directory, recursively (`collect_decl_phg`).
    Decls = 1,
    /// The `*.d.phg` files directly in a directory (the entry directory's ambient declarations).
    LocalDecls = 2,
}

impl Listing {
    fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Sources),
            1 => Some(Self::Decls),
            2 => Some(Self::LocalDecls),
            _ => None,
        }
    }
}

/// The recorded answers. Every map is sorted, so two builds of one tree encode byte for byte alike.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Archive {
    /// The entry file.
    pub entry: String,
    /// The files the loader read for the program, with their text.
    pub files: BTreeMap<String, String>,
    /// The directories that exist (the app root's `src/` and `vendor/`).
    pub dirs: BTreeSet<String>,
    /// Directory listings: (question, directory) -> the files it answered.
    pub listings: BTreeMap<(Listing, String), Vec<String>>,
    /// `canonicalize` answers that differ from the path asked (a symbolic link inside the app root).
    pub canonical: BTreeMap<String, String>,
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u64).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn put_len(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as u64).to_le_bytes());
}

impl Archive {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![ARCHIVE_VERSION];
        put_str(&mut out, &self.entry);
        put_len(&mut out, self.files.len());
        for (path, text) in &self.files {
            put_str(&mut out, path);
            put_str(&mut out, text);
        }
        put_len(&mut out, self.dirs.len());
        for d in &self.dirs {
            put_str(&mut out, d);
        }
        put_len(&mut out, self.listings.len());
        for ((kind, dir), files) in &self.listings {
            out.push(*kind as u8);
            put_str(&mut out, dir);
            put_len(&mut out, files.len());
            for f in files {
                put_str(&mut out, f);
            }
        }
        put_len(&mut out, self.canonical.len());
        for (from, to) in &self.canonical {
            put_str(&mut out, from);
            put_str(&mut out, to);
        }
        out
    }

    /// `None` on any truncated, oversized, non-UTF-8 or trailing-garbage input. Never panics.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut r = Reader { bytes, at: 0 };
        if r.byte()? != ARCHIVE_VERSION {
            return None;
        }
        let mut a = Archive {
            entry: r.string()?,
            ..Archive::default()
        };
        for _ in 0..r.count()? {
            let path = r.string()?;
            let text = r.string()?;
            a.files.insert(path, text);
        }
        for _ in 0..r.count()? {
            a.dirs.insert(r.string()?);
        }
        for _ in 0..r.count()? {
            let kind = Listing::from_byte(r.byte()?)?;
            let dir = r.string()?;
            let mut files = Vec::new();
            for _ in 0..r.count()? {
                files.push(r.string()?);
            }
            a.listings.insert((kind, dir), files);
        }
        for _ in 0..r.count()? {
            let from = r.string()?;
            let to = r.string()?;
            a.canonical.insert(from, to);
        }
        (r.at == bytes.len()).then_some(a)
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(n)?;
        let s = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(s)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    fn len(&mut self) -> Option<usize> {
        let raw = u64::from_le_bytes(self.take(8)?.try_into().ok()?);
        usize::try_from(raw).ok()
    }
    /// A count of items, each at least 8 bytes long: a count the remaining bytes cannot hold is
    /// refused before any loop runs, so a tampered count cannot spin.
    fn count(&mut self) -> Option<usize> {
        let n = self.len()?;
        (n <= (self.bytes.len() - self.at) / 8).then_some(n)
    }
    fn string(&mut self) -> Option<String> {
        let n = self.len()?;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Archive {
        let mut a = Archive {
            entry: "src/main.phg".into(),
            ..Archive::default()
        };
        a.files
            .insert("src/main.phg".into(), "package Main;\n".into());
        a.files
            .insert("src/Greet/hello.phg".into(), "package Greet;\n".into());
        a.dirs.insert("src".into());
        a.listings.insert(
            (Listing::Sources, "src".into()),
            vec!["src/Greet/hello.phg".into(), "src/main.phg".into()],
        );
        a.listings
            .insert((Listing::LocalDecls, "src".into()), Vec::new());
        a.canonical.insert("vendor".into(), "lib".into());
        a
    }

    #[test]
    fn an_archive_round_trips() {
        let a = sample();
        assert_eq!(Archive::decode(&a.encode()), Some(a));
    }

    /// Two builds of one tree must give the same bytes: the encoding follows the sorted maps, never
    /// the order the loader asked in.
    #[test]
    fn encoding_does_not_depend_on_insertion_order() {
        let a = sample();
        let mut b = Archive {
            entry: a.entry.clone(),
            ..Archive::default()
        };
        for (k, v) in a.files.iter().rev() {
            b.files.insert(k.clone(), v.clone());
        }
        for d in a.dirs.iter().rev() {
            b.dirs.insert(d.clone());
        }
        for (k, v) in a.listings.iter().rev() {
            b.listings.insert(k.clone(), v.clone());
        }
        b.canonical = a.canonical.clone();
        assert_eq!(a.encode(), b.encode());
    }

    /// Every truncation, a trailing byte, a bad version, a bad listing kind and invalid UTF-8 are all
    /// refused, and none panics.
    #[test]
    fn a_malformed_archive_is_refused() {
        let bytes = sample().encode();
        for n in 0..bytes.len() {
            assert_eq!(Archive::decode(&bytes[..n]), None, "truncated at {n}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(Archive::decode(&longer), None);
        let mut version = bytes.clone();
        version[0] = ARCHIVE_VERSION + 1;
        assert_eq!(Archive::decode(&version), None);
        // A count no input could hold is refused before any loop runs.
        let mut count = bytes.clone();
        let files_at = 1 + 8 + "src/main.phg".len();
        count[files_at..files_at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(Archive::decode(&count), None);
        let mut utf8 = bytes.clone();
        utf8[9] = 0xFF; // the first byte of the entry path
        assert_eq!(Archive::decode(&utf8), None);
        let mut kind = sample();
        kind.listings.clear();
        kind.canonical.clear();
        kind.listings
            .insert((Listing::Decls, "d".into()), Vec::new());
        let mut kb = kind.encode();
        // The tail is: kind byte, dir length (8) and "d" (1), file count (8), canonical count (8).
        let at = kb.len() - 8 - 8 - 1 - 8 - 1;
        assert_eq!(kb[at], Listing::Decls as u8);
        kb[at] = 9;
        assert_eq!(Archive::decode(&kb), None);
    }
}
