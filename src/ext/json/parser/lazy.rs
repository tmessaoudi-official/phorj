//! Lazy JSON parsing (DEC-294): a document is checked and its outermost level built in one walk (`parse_level`),
//! and each level inside it is built when it is read (`read_level`). What is only checked goes through the
//! `skip_*` family, which builds nothing.

use super::{plain_run, JParser, UNREAD};
use crate::phstr::PhStr;
use crate::value::{alloc, faults::FAULT_OUT_OF_MEMORY, JsonNode, LazyJson};
use std::cell::OnceCell;
use std::rc::Rc;

impl JParser<'_> {
    // ---- lazy skip-scan (DEC-294) --------------------------------------------------------------
    // Advance the cursor past ONE complete value, validating it WITHOUT building — byte-identical
    // ACCEPTANCE with `value()` (mirrors its grammar exactly), but alloc-free. `parse_level`
    // passes over each container inside the outermost level with it, so a malformed text is refused as a whole.
    //
    // ⚠ INVARIANT (guarded by the `lazy_matches_eager_on_corpus` test): the `skip_*` family must
    // accept EXACTLY what the eager builders (`value`/`string`/`number`) accept. If they ever diverge,
    // `parse_level` accepts a doc whose child then fails the real builder in `read_level` →
    // its `.expect("re-parse cannot fail")` PANICS. Touch `value`/`string`/`number` ⇒ touch `skip_*`
    // (and vice versa) and re-run that corpus test.

    /// How many elements or members it holds.
    fn skip_value(&mut self) -> Option<usize> {
        self.ws();
        match self.peek()? {
            b'n' => self.skip_lit(b"null").map(|()| 0),
            b't' => self.skip_lit(b"true").map(|()| 0),
            b'f' => self.skip_lit(b"false").map(|()| 0),
            b'"' => self.skip_string().map(|()| 0),
            b'[' => self.nested(Self::skip_array),
            b'{' => self.nested(Self::skip_object),
            b'-' | b'0'..=b'9' => self.skip_number().map(|()| 0),
            _ => None,
        }
    }

    fn skip_lit(&mut self, kw: &[u8]) -> Option<()> {
        for &ch in kw {
            if self.bump()? != ch {
                return None;
            }
        }
        Some(())
    }

    /// Mirror of [`JParser::number`]'s SCAN (a syntactically-valid number always parses to some
    /// value there — `parse::<f64>` yields inf on overflow, never `Err` — so the scan IS the whole
    /// acceptance test; no build/parse needed).
    fn skip_number(&mut self) -> Option<()> {
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek()? {
            b'0' => self.i += 1,
            b'1'..=b'9' => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        Some(())
    }

    /// Mirror of [`JParser::string`]'s acceptance (same escape + control-char + `\u` surrogate-pair
    /// rules), but without building the `String`. The hot inner loop BULK-SKIPS the run of plain
    /// bytes (not `"`, not `\`, not a control byte — the same three classes the match below
    /// dispatches on, so acceptance is bit-identical) with a direct slice scan: the skip-scan runs
    /// once at `Json.parse` (whole-doc validation) and again per materialized level (child
    /// delimitation), so its per-byte cost is the lazy path's floor.
    fn skip_string(&mut self) -> Option<()> {
        if self.bump() != Some(b'"') {
            return None;
        }
        loop {
            self.i += plain_run(self.b.get(self.i..)?);
            match self.peek()? {
                b'"' => {
                    self.i += 1;
                    return Some(());
                }
                b'\\' => {
                    self.i += 1;
                    match self.bump()? {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {}
                        b'u' => {
                            self.skip_unicode_escape()?;
                        }
                        _ => return None,
                    }
                }
                b if b < 0x20 => return None,
                _ => self.i += 1,
            }
        }
    }

    /// Mirror of [`JParser::unicode_escape`]'s acceptance (the `\u` already consumed): validates a lone
    /// code unit or a hi+lo surrogate pair yields a real `char`, without returning it.
    fn skip_unicode_escape(&mut self) -> Option<()> {
        let u = self.hex4()?;
        if (0xD800..=0xDBFF).contains(&u) {
            if self.bump()? != b'\\' || self.bump()? != b'u' {
                return None;
            }
            let lo = self.hex4()?;
            if !(0xDC00..=0xDFFF).contains(&lo) {
                return None;
            }
            let cp = 0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00);
            char::from_u32(cp)?;
            Some(())
        } else if (0xDC00..=0xDFFF).contains(&u) {
            None
        } else {
            char::from_u32(u)?;
            Some(())
        }
    }

    fn skip_array(&mut self) -> Option<usize> {
        self.bump(); // '['
        self.ws();
        if self.peek() == Some(b']') {
            self.bump();
            return Some(0);
        }
        let mut held = 0;
        loop {
            self.skip_value()?;
            held += 1;
            self.ws();
            match self.bump()? {
                b',' => self.ws(),
                b']' => return Some(held),
                _ => return None,
            }
        }
    }

    fn skip_object(&mut self) -> Option<usize> {
        self.bump(); // '{'
        self.ws();
        if self.peek() == Some(b'}') {
            self.bump();
            return Some(0);
        }
        let mut held = 0;
        loop {
            self.ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            self.skip_string()?; // key (validated, not retained)
            self.ws();
            if self.bump()? != b':' {
                return None;
            }
            self.skip_value()?;
            held += 1;
            self.ws();
            match self.bump()? {
                b',' => {}
                b'}' => return Some(held),
                _ => return None,
            }
        }
    }

    // ---- one-level materialization (DEC-294) ----------------------------------------------------
    // Build exactly ONE level at the cursor: its scalars fully, its containers LAZY (each a
    // `JsonNode::Later` where the child begins), so unread subtrees never allocate. Byte-identical
    // to `value()` except that the containers inside are lazy until deconstructed.

    fn level(&mut self, src: &PhStr, held: Option<usize>) -> Option<JsonNode> {
        self.ws();
        match self.peek()? {
            b'[' => self.nested(|p| p.array(Some(src), held)),
            b'{' => self.nested(|p| p.object(Some(src), held)),
            _ => self.value(),
        }
    }

    /// The container at the cursor, checked and counted.
    pub(super) fn unread(&mut self, src: &PhStr) -> Option<JsonNode> {
        let start = self.i;
        let held = self.skip_value()?;
        self.room(alloc::admit::<u8>(UNREAD))?;
        Some(JsonNode::Later(Rc::new(LazyJson {
            src: src.clone(),
            start,
            held,
            cached: OnceCell::new(),
        })))
    }
}

/// Validate `s` as ONE complete JSON document without building the tree (alloc-free skip-scan), so
/// `Json.parse` keeps its null-on-malformed semantics while deferring node allocation. Returns the
/// byte offset of the whitespace-skipped root value if the whole input is one well-formed value, else
/// `None` (malformed / trailing junk) — byte-identical ACCEPTANCE with [`super::parse_json`] (DEC-294).
pub(in crate::ext::json) fn validate_json(s: &str) -> Option<usize> {
    let mut p = JParser::at(s, 0);
    p.ws();
    let root = p.i;
    p.skip_value()?;
    p.ws();
    if p.i != p.b.len() {
        return None; // trailing junk
    }
    Some(root)
}

/// Check the whole text `s` and build its outermost level in the same walk: the containers inside it are
/// checked now and built when they are read (DEC-294). `None`: the text is malformed, in exactly the
/// cases [`validate_json`] and [`super::parse_json`] refuse. `Err`: the level does not fit in the memory.
pub(in crate::ext::json) fn parse_level(s: &PhStr) -> Result<Option<JsonNode>, String> {
    let mut p = JParser::at(s, 0);
    let made = p.level(s, None);
    if p.full {
        // A malformed text is refused as one, however little memory there is.
        return match validate_json(s) {
            Some(_) => Err(FAULT_OUT_OF_MEMORY.to_string()),
            None => Ok(None),
        };
    }
    p.ws();
    let whole = p.i == p.b.len(); // else trailing junk
    Ok(made.filter(|_| whole))
}

/// One level of a node that was not read yet (DEC-294), read the first time it is asked for. `start` points at a
/// value that was accepted when the text was parsed (nothing else makes a `LazyJson`), so the walk cannot fail: a
/// `None` here would be an internal invariant break, not a user error. `Err`: the level does not fit in the memory.
pub fn read_level(lazy: &LazyJson) -> Result<&JsonNode, String> {
    if let Some(read) = lazy.cached.get() {
        return Ok(read);
    }
    let mut p = JParser::at(lazy.src.as_str(), lazy.start);
    let made = p.level(&lazy.src, Some(lazy.held));
    if p.full {
        return Err(FAULT_OUT_OF_MEMORY.to_string());
    }
    let made = made.expect("read_level: node was validated at parse, re-parse cannot fail");
    Ok(lazy.cached.get_or_init(|| made))
}
