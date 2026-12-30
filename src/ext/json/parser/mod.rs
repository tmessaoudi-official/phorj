//! Std-only recursive-descent JSON parser (eager builder): the `JParser` byte-cursor and the
//! eager `value`/`number`/`string`/`array`/`object` grammar. The lazy skip-scan + one-level
//! materialization halves live in the sibling `lazy` submodule.

use super::natives::jnode;
use crate::limits::MAX_JSON_DEPTH;
use crate::phstr::{PhStr, INLINE_CAP};
use crate::value::{alloc, faults::FAULT_OUT_OF_MEMORY, HKey, LazyJson, Payload, Value, ValueMap};
use std::rc::Rc;

mod fault;
mod lazy;
pub(super) use fault::json_fault;
pub use lazy::materialize_lazy;
pub(super) use lazy::validate_json;

/// Std-only recursive-descent JSON parser → a `Json` enum value, or `None` on any syntax error
/// (including trailing non-whitespace). Mirrors `json_decode`: `{}`≠`[]`, integers without a
/// `.`/`e` are `Int` (overflow falls back to `Float`), duplicate object keys keep first position /
/// last value (as PHP's array). `Err`: the document does not fit in the memory.
pub(super) fn parse_json(s: &str) -> Result<Option<Value>, String> {
    let mut p = JParser::at(s, 0);
    p.ws();
    let v = p.value();
    if p.full {
        return Err(FAULT_OUT_OF_MEMORY.to_string());
    }
    p.ws();
    let whole = p.i == p.b.len(); // else trailing junk
    Ok(v.filter(|_| whole))
}

/// What one value of a document takes: its place in the list or map, and a node of its own.
const NODE: usize = std::mem::size_of::<Value>() + 2 * std::mem::size_of::<LazyJson>();

/// Byte-cursor parser. JSON structure is ASCII, so we scan `&[u8]` and slice-borrow directly from
/// the source `&str` for number tokens and unescaped string runs; only `\`-escapes and `\u` build
/// owned text. This avoids the per-parse `Vec<char>` materialization (heap alloc + 4×-mem) the
/// prior char-slice version paid on every `Json.parse`. The parse RESULT is unchanged.
struct JParser<'a> {
    src: &'a str,
    b: &'a [u8],
    i: usize,
    /// Open arrays/objects around the cursor, bounded by [`MAX_JSON_DEPTH`] like `json_decode`.
    depth: usize,
    /// The memory is used up: the `None` that follows says nothing about the text.
    full: bool,
}

impl<'a> JParser<'a> {
    fn at(src: &'a str, i: usize) -> Self {
        JParser {
            src,
            b: src.as_bytes(),
            i,
            depth: 0,
            full: false,
        }
    }
}

impl JParser<'_> {
    /// `None`, and [`JParser::full`], when the memory was refused.
    fn room<T>(&mut self, asked: Result<T, String>) -> Option<T> {
        self.full |= asked.is_err();
        asked.ok()
    }

    /// Room for one more value of a list or an object that holds `held`: asked for 16 at a time.
    fn node(&mut self, held: usize) -> Option<()> {
        if held.is_multiple_of(16) {
            self.room(alloc::admit::<[u8; NODE]>(16))?;
        }
        Some(())
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn bump(&mut self) -> Option<u8> {
        let c = self.peek();
        if c.is_some() {
            self.i += 1;
        }
        c
    }
    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    /// Parse (or skip) one array/object one level deeper. Past [`MAX_JSON_DEPTH`] the whole document
    /// is rejected, as `json_decode` returns `null` — which also bounds the recursion on hostile input.
    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        self.depth += 1;
        if self.depth >= MAX_JSON_DEPTH {
            return None;
        }
        let out = parse(self);
        self.depth -= 1;
        out
    }

    fn value(&mut self) -> Option<Value> {
        self.ws();
        match self.peek()? {
            b'n' => self.lit(b"null", jnode("Null", Payload::Zero)),
            b't' => self.lit(b"true", jnode("Bool", Payload::One(Value::Bool(true)))),
            b'f' => self.lit(b"false", jnode("Bool", Payload::One(Value::Bool(false)))),
            b'"' => {
                let s = self.text()?;
                Some(jnode("String", Payload::One(Value::Str(s))))
            }
            b'[' => self.nested(Self::array),
            b'{' => self.nested(Self::object),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn lit(&mut self, kw: &[u8], v: Value) -> Option<Value> {
        for &ch in kw {
            if self.bump()? != ch {
                return None;
            }
        }
        Some(v)
    }

    fn number(&mut self) -> Option<Value> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek()? {
            b'0' => self.i += 1, // a leading 0 must stand alone (no `01`)
            b'1'..=b'9' => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return None,
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.i += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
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
        // The number token is pure ASCII, so the byte range is a valid str slice (no alloc).
        let tok = &self.src[start..self.i];
        if is_float {
            Some(jnode(
                "Float",
                Payload::One(Value::Float(tok.parse::<f64>().ok()?)),
            ))
        } else {
            // Integer; an i64 overflow falls back to Float, matching `json_decode`.
            match tok.parse::<i64>() {
                Ok(n) => Some(jnode("Int", Payload::One(Value::Int(n)))),
                Err(_) => Some(jnode(
                    "Float",
                    Payload::One(Value::Float(tok.parse::<f64>().ok()?)),
                )),
            }
        }
    }

    /// [`JParser::string`], cut out of the source as it is when it has no escape.
    fn text(&mut self) -> Option<PhStr> {
        let from = self.i + 1;
        let end = self.b.get(from..)?.iter();
        let end = from
            + end
                .take_while(|b| **b >= 0x20 && !matches!(b, b'"' | b'\\'))
                .count();
        if self.peek() != Some(b'"') || self.b.get(end) != Some(&b'"') {
            return self.string().map(PhStr::from);
        }
        self.i = end + 1;
        if end - from > INLINE_CAP {
            self.room(alloc::admit::<u8>(end - from))?;
        }
        Some(PhStr::new(&self.src[from..end]))
    }

    fn string(&mut self) -> Option<String> {
        if self.bump() != Some(b'"') {
            return None;
        }
        let mut s = String::new();
        let src = self.src;
        let mut run = self.i; // start of the current unescaped byte run
        loop {
            match self.peek()? {
                b'"' => {
                    self.room(alloc::push_str(&mut s, &src[run..self.i]))?;
                    self.i += 1;
                    return Some(s);
                }
                b'\\' => {
                    // Flush the run before the escape, with room for the character it stands for.
                    self.room(alloc::reserve_str(&mut s, self.i - run + 4))?;
                    s.push_str(&src[run..self.i]);
                    self.i += 1; // consume '\'
                    match self.bump()? {
                        b'"' => s.push('"'),
                        b'\\' => s.push('\\'),
                        b'/' => s.push('/'),
                        b'b' => s.push('\u{08}'),
                        b'f' => s.push('\u{0c}'),
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        b'u' => s.push(self.unicode_escape()?),
                        _ => return None,
                    }
                    run = self.i;
                }
                b if b < 0x20 => return None, // a raw control char is invalid in a JSON string
                _ => self.i += 1,             // ordinary byte (ASCII or UTF-8 lead/continuation)
            }
        }
    }

    /// Read 4 hex digits (ASCII).
    fn hex4(&mut self) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..4 {
            let d = match self.bump()? {
                b @ b'0'..=b'9' => u32::from(b - b'0'),
                b @ b'a'..=b'f' => u32::from(b - b'a' + 10),
                b @ b'A'..=b'F' => u32::from(b - b'A' + 10),
                _ => return None,
            };
            v = v * 16 + d;
        }
        Some(v)
    }

    /// A `\uXXXX` escape (the `\u` already consumed), combining a surrogate pair when present. A lone
    /// surrogate is invalid (`None`), matching `json_decode`'s strict default.
    fn unicode_escape(&mut self) -> Option<char> {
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
            char::from_u32(cp)
        } else if (0xDC00..=0xDFFF).contains(&u) {
            None
        } else {
            char::from_u32(u)
        }
    }

    fn array(&mut self) -> Option<Value> {
        self.bump(); // '['
        self.ws();
        let mut xs = Vec::new();
        if self.peek() == Some(b']') {
            self.bump();
            return Some(jnode("Array", Payload::One(Value::List(Rc::new(xs)))));
        }
        loop {
            self.node(xs.len())?;
            let x = self.value()?;
            self.room(alloc::push(&mut xs, x))?;
            self.ws();
            match self.bump()? {
                b',' => self.ws(),
                b']' => return Some(jnode("Array", Payload::One(Value::List(Rc::new(xs))))),
                _ => return None,
            }
        }
    }

    fn object(&mut self) -> Option<Value> {
        self.bump(); // '{'
        self.ws();
        let mut map = ValueMap::default();
        if self.peek() == Some(b'}') {
            self.bump();
            return Some(object_of(map));
        }
        loop {
            self.ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            let key = self.text()?;
            self.ws();
            if self.bump()? != b':' {
                return None;
            }
            self.node(map.len())?;
            let val = self.value()?;
            self.room(map.insert(HKey::Str(key), val))?;
            self.ws();
            match self.bump()? {
                b',' => {}
                b'}' => return Some(object_of(map)),
                _ => return None,
            }
        }
    }
}

fn object_of(entries: ValueMap<Value>) -> Value {
    jnode("Object", Payload::One(Value::Map(Rc::new(entries))))
}
