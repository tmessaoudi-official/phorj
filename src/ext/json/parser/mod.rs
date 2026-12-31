//! Std-only recursive-descent JSON parser (eager builder): the `JParser` byte-cursor and the
//! eager `value`/`number`/`string`/`array`/`object` grammar. The lazy skip-scan + one-level
//! materialization halves live in the sibling `lazy` submodule.

use crate::limits::MAX_JSON_DEPTH;
use crate::phstr::{PhStr, INLINE_CAP};
use crate::scan::{first, special};
use crate::value::place::{fill, give};
use crate::value::{
    alloc, faults::FAULT_OUT_OF_MEMORY, HKey, JsonNode, LazyJson, Links, Value, ValueMap,
};

mod fault;
mod lazy;
pub(super) use fault::json_fault;
pub(super) use lazy::parse_level;
pub use lazy::read_level;
#[cfg(test)]
pub(super) use lazy::validate_json;

/// Std-only recursive-descent JSON parser → a `Json` value, or `None` on any syntax error
/// (including trailing non-whitespace). Mirrors `json_decode`: `{}`≠`[]`, integers without a
/// `.`/`e` are `Int` (overflow falls back to `Float`), duplicate object keys keep first position /
/// last value (as PHP's array). `Err`: the document does not fit in the memory.
pub(super) fn parse_json(s: &str) -> Result<Option<JsonNode>, String> {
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

/// What an unread container keeps for itself.
const UNREAD: usize = 2 * std::mem::size_of::<LazyJson>();

/// The members or elements to make room for in the outermost container, whose number is not known: a member takes about
/// eight bytes of the text. The others were counted when they were checked.
const FIRST: usize = 8;

/// The bytes before the first quote, backslash or control character.
#[inline]
fn plain_run(text: &[u8]) -> usize {
    first(text, special).unwrap_or(text.len())
}

/// The powers of ten that a `float` holds exactly, as far as [`JParser::number`] needs them.
const POWERS: [f64; 16] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
];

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

    #[inline]
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    #[inline]
    fn bump(&mut self) -> Option<u8> {
        let c = self.peek();
        if c.is_some() {
            self.i += 1;
        }
        c
    }
    #[inline]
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

    fn value(&mut self) -> Option<JsonNode> {
        self.ws();
        match self.peek()? {
            b'n' => self.lit(b"null", JsonNode::Null),
            b't' => self.lit(b"true", JsonNode::Bool(true)),
            b'f' => self.lit(b"false", JsonNode::Bool(false)),
            b'"' => self.text().map(JsonNode::Str),
            b'[' => self.nested(|p| p.array(None, None)),
            b'{' => self.nested(|p| p.object(None, None)),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn lit(&mut self, kw: &[u8], v: JsonNode) -> Option<JsonNode> {
        for &ch in kw {
            if self.bump()? != ch {
                return None;
            }
        }
        Some(v)
    }

    #[inline(always)]
    fn number(&mut self) -> Option<JsonNode> {
        let start = self.i;
        let minus = self.peek() == Some(b'-');
        self.i += usize::from(minus);
        let first = self.i;
        let mut n = 0;
        if self.peek()? == b'0' {
            self.i += 1; // a leading 0 must stand alone (no `01`)
        } else {
            self.digits(&mut n)?;
        }
        // Up to 18 digits need no second look: they fit an `int` whatever they are.
        let whole = self.i - first;
        let mut fraction = 0;
        if self.peek() == Some(b'.') {
            self.i += 1;
            fraction = self.digits(&mut n)?;
        }
        let exponent = matches!(self.peek(), Some(b'e' | b'E'));
        if exponent {
            self.i += 1;
            self.i += usize::from(matches!(self.peek(), Some(b'+' | b'-')));
            self.digits(&mut 0)?;
        }
        if fraction == 0 && !exponent && whole <= 18 {
            return Some(JsonNode::Int(if minus { -n } else { n }));
        }
        // Both numbers are exact as `float`s, so their quotient is the nearest one to the text's number.
        if !exponent && whole + fraction <= 15 {
            let f = n as f64 / POWERS[fraction];
            return Some(JsonNode::Float(if minus { -f } else { f }));
        }
        // The number token is pure ASCII, so the byte range is a valid str slice (no alloc).
        let tok = &self.src[start..self.i];
        // An integer over 64 bits falls back to Float, matching `json_decode`.
        match tok.parse::<i64>() {
            Ok(n) if fraction == 0 && !exponent => Some(JsonNode::Int(n)),
            _ => tok.parse::<f64>().ok().map(JsonNode::Float),
        }
    }

    /// One digit or more, put after those of `n`; how many. Past 18 digits `n` is no number any more.
    #[inline]
    fn digits(&mut self, n: &mut i64) -> Option<usize> {
        let from = self.i;
        while let Some(d @ b'0'..=b'9') = self.peek() {
            *n = n.wrapping_mul(10).wrapping_add(i64::from(d - b'0'));
            self.i += 1;
        }
        (self.i > from).then_some(self.i - from)
    }

    /// Past the text at the cursor, when it is short and has no escape: from where to where it goes.
    #[inline(always)]
    fn plain_text(&mut self) -> Option<(usize, usize)> {
        let from = self.i + 1;
        let end = from + plain_run(self.b.get(from..)?);
        if self.b.get(end) != Some(&b'"') || end - from > INLINE_CAP {
            return None;
        }
        self.i = end + 1;
        Some((from, end))
    }

    /// [`JParser::string`], cut out of the source as it is when it has no escape.
    #[inline(always)]
    fn text(&mut self) -> Option<PhStr> {
        let from = self.i + 1;
        let end = from + plain_run(self.b.get(from..)?);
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

    /// How many entries to make room for in the container that begins here, `held` when they were counted.
    fn entries(&self, held: Option<usize>) -> usize {
        held.unwrap_or(FIRST.min((self.b.len() - self.i) / 8 + 1))
    }

    /// The array at the cursor. With `whole`, the text itself, the containers inside it are checked and stay unread.
    fn array(&mut self, whole: Option<&PhStr>, held: Option<usize>) -> Option<JsonNode> {
        self.bump(); // '['
        self.room(alloc::admit::<u8>(alloc::HEADERS))?;
        self.ws();
        if self.peek() == Some(b']') {
            self.bump();
            return Some(JsonNode::Array(Links::new(Vec::new())));
        }
        let mut xs = self.room(alloc::vec(self.entries(held)))?;
        loop {
            self.room(alloc::push(&mut xs, Value::Unit))?;
            self.child_to(whole, xs.last_mut()?)?;
            self.ws();
            match self.bump()? {
                b',' => {}
                b']' => return Some(JsonNode::Array(Links::new(xs))),
                _ => return None,
            }
        }
    }

    /// The object at the cursor, as [`Self::array`].
    fn object(&mut self, whole: Option<&PhStr>, held: Option<usize>) -> Option<JsonNode> {
        self.bump(); // '{'
        self.room(alloc::admit::<u8>(alloc::MAP))?;
        self.ws();
        if self.peek() == Some(b'}') {
            self.bump();
            return Some(JsonNode::Object(Links::new(ValueMap::default())));
        }
        let mut map = self.room(ValueMap::with_room(self.entries(held)))?;
        loop {
            self.ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            // A short key without an escape is cut out of the source when its entry is made.
            let plain = self.plain_text();
            let key = match plain {
                Some(_) => None,
                None => Some(self.text()?),
            };
            self.ws();
            if self.bump()? != b':' {
                return None;
            }
            let (from, end) = plain.unwrap_or_default();
            if plain.is_some() {
                if let Some(to) = map.new_text(&self.src[from..end]) {
                    self.child_to(whole, to)?;
                    self.ws();
                    match self.bump()? {
                        b',' => continue,
                        b'}' => return Some(JsonNode::Object(Links::new(map))),
                        _ => return None,
                    }
                }
            }
            let val = self.child(whole)?;
            let added = match key {
                None => map.insert_text(&self.src[from..end], Value::Json(val)),
                Some(key) => map.insert(HKey::Str(key), Value::Json(val)).map(|_| ()),
            };
            self.room(added)?;
            self.ws();
            match self.bump()? {
                b',' => {}
                b'}' => return Some(JsonNode::Object(Links::new(map))),
                _ => return None,
            }
        }
    }

    /// [`Self::child`] in `to`, which holds nothing.
    #[inline]
    fn child_to(&mut self, whole: Option<&PhStr>, to: &mut Value) -> Option<()> {
        self.ws();
        match self.peek()? {
            b'-' | b'0'..=b'9' => match self.number()? {
                JsonNode::Int(n) => fill(to, Value::Json(JsonNode::Int(n))),
                JsonNode::Float(x) => fill(to, Value::Json(JsonNode::Float(x))),
                other => fill(to, Value::Json(other)),
            },
            b'"' => match self.plain_text() {
                Some((from, end)) => {
                    let text = PhStr::new(&self.src[from..end]);
                    fill(to, Value::Json(JsonNode::Str(text)));
                }
                None => fill(to, Value::Json(JsonNode::Str(self.text()?))),
            },
            _ => give(to, Value::Json(self.child(whole)?)),
        }
        Some(())
    }

    /// One element or member. With `whole` a container stays unread; anything else costs less to read than to
    /// remember.
    #[inline]
    fn child(&mut self, whole: Option<&PhStr>) -> Option<JsonNode> {
        self.ws();
        match (whole, self.peek()?) {
            (Some(src), b'[' | b'{') => self.unread(src),
            _ => self.value(),
        }
    }
}
