//! `application/x-www-form-urlencoded` parsing (query strings AND form bodies) — the exact
//! semantics the PHP twin `__phorj_http_parse_query` mirrors byte-for-byte (never PHP's
//! `parse_str`, which mangles dots/spaces in keys and is last-wins):
//!   * pairs split on `&`; empty segments skipped;
//!   * key/value split at the FIRST `=` (values may contain `=`); no `=` → value `""`;
//!   * form-decode both key and value: `+` → space, `%XX` (exactly two hex digits) → byte,
//!     an invalid `%`-escape is kept literally;
//!   * a component whose DECODED bytes are not valid UTF-8 falls back to the UNDECODED original
//!     (parity-safe rule — phorj strings are UTF-8; PHP checks `preg_match('//u')` the same way);
//!   * duplicate keys: FIRST-occurrence key order, values appended (D8b first-wins + getAll).

use crate::phstr::{same_bytes, PhStr, INLINE_CAP};
use crate::scan::{first, is};
use crate::value::{alloc, place, HKey, Value, ValueMap};
use std::cell::RefCell;
use std::ops::ControlFlow;
use std::rc::Rc;

/// Ask for the memory of the text `s`.
#[inline]
pub(super) fn room_for(s: &str) -> Result<(), String> {
    match s.len() {
        0..=INLINE_CAP => Ok(()),
        n => alloc::admit::<u8>(n),
    }
}

/// `s`, whose room is asked for.
#[inline]
pub(super) fn text(s: &str) -> Result<PhStr, String> {
    room_for(s)?;
    Ok(PhStr::new(s))
}

/// Where `byte` first is in `s`.
pub(super) fn find(s: &str, byte: u8) -> Option<usize> {
    first(s.as_bytes(), |word| is(word, byte))
}

/// The bytes of `raw` with each `%XX` as the byte it stands for, and each `+` as a space with `plus_is_space`: so
/// in a form, while a path keeps its `+` (RFC 3986).
fn unescape(raw: &[u8], plus_is_space: bool, mut put: impl FnMut(u8)) {
    let mut i = 0;
    while let Some(byte) = raw.get(i) {
        i += 1;
        match byte {
            b'+' if plus_is_space => put(b' '),
            // Exactly two hex digits; `get` is `None` past the end (a truncated escape).
            b'%' => match raw.get(i..i + 2).and_then(|h| {
                let hi = (h[0] as char).to_digit(16)?;
                let lo = (h[1] as char).to_digit(16)?;
                u8::try_from(hi * 16 + lo).ok()
            }) {
                Some(byte) => {
                    put(byte);
                    i += 2;
                }
                None => put(b'%'),
            },
            other => put(*other),
        }
    }
}

/// `s` decoded, or as it is when that is no UTF-8 (the module's fourth rule).
fn decoded(s: &str, plus_is_space: bool) -> Result<PhStr, String> {
    let mut out = PhStr::empty();
    decode(s, plus_is_space, &mut out)?;
    Ok(out)
}

/// [`decoded`] in `out`, which is empty.
fn decode(s: &str, plus_is_space: bool, out: &mut PhStr) -> Result<(), String> {
    let raw = s.as_bytes();
    if let (0..=INLINE_CAP, PhStr::Inline { len, buf }) = (raw.len(), &mut *out) {
        let (mut n, mut bits) = (0, 0);
        unescape(raw, plus_is_space, |byte| {
            buf[n] = byte;
            n += 1;
            bits |= byte;
        });
        *len = n as u8;
        if !bits.is_ascii() && std::str::from_utf8(&buf[..n]).is_err() {
            *out = PhStr::new(s);
        }
        return Ok(());
    }
    let mut long = alloc::vec(raw.len())?;
    unescape(raw, plus_is_space, |byte| long.push(byte));
    *out = match String::from_utf8(long) {
        Ok(decoded) => decoded.into(),
        Err(_) => text(s)?,
    };
    Ok(())
}

/// Decode a request-target PATH (`%XX` only, `+` literal; same fallback rule).
pub(crate) fn decode_path(s: &str) -> Result<PhStr, String> {
    match find(s, b'%') {
        Some(_) => decoded(s, false),
        None => text(s),
    }
}

/// The `Map<string, List<string>>` of a bag: the keys in the order each FIRST appears (D8b first-wins), every
/// later value appended to its key. A client picks the keys, so finding one must not cost their number: that is
/// the map's own promise.
#[derive(Clone, Default)]
pub(super) struct Bag(Rc<ValueMap<Value>>);

/// The most empty maps kept: a request has a query, headers and cookies.
const MOST_EMPTY: usize = 3;

impl Bag {
    /// An empty one, from a map that was used before if there is one.
    pub(super) fn again() -> Bag {
        let used = EMPTY.with(|maps| maps.borrow_mut().pop());
        used.map(Bag).unwrap_or_default()
    }

    /// Keep `map` for [`Bag::again`], unless somebody has it or it was large.
    pub(super) fn done_with(map: Value) {
        let Value::Map(mut map) = map else {
            return;
        };
        if Rc::get_mut(&mut map).is_some_and(ValueMap::emptied) {
            EMPTY.with(|maps| {
                let mut maps = maps.borrow_mut();
                if maps.len() < MOST_EMPTY {
                    maps.push(map);
                }
            });
        }
    }

    /// `key` has this value too.
    #[inline]
    pub(super) fn add(&mut self, key: Sent, value: Sent) -> Result<(), String> {
        let map = alloc::own(&mut self.0)?;
        let entry = match key.coded {
            true => map.entry(HKey::Str(decoded(key.text, true)?))?,
            false => {
                room_for(key.text)?;
                map.text_entry(key.text)?
            }
        };
        value.add_to(entry)
    }

    /// The same for a name whose case does not matter.
    pub(super) fn add_lower(&mut self, name: &str, value: Sent) -> Result<(), String> {
        let map = alloc::own(&mut self.0)?;
        let bytes = name.as_bytes();
        if let Some(lower) = [0; INLINE_CAP].get_mut(..bytes.len()) {
            lower.copy_from_slice(bytes);
            lower.make_ascii_lowercase();
            if let Ok(name) = std::str::from_utf8(lower) {
                return value.add_to(map.text_entry(name)?);
            }
        }
        alloc::admit::<u8>(name.len())?;
        value.add_to(map.entry(HKey::Str(name.to_ascii_lowercase().into()))?)
    }

    pub(super) fn into_value(self) -> Value {
        if self.0.is_empty() {
            return no_values();
        }
        Value::Map(self.0)
    }
}

thread_local! {
    static NO_VALUES: Value = Value::Map(Rc::default());
    static EMPTY: RefCell<Vec<Rc<ValueMap<Value>>>> = const { RefCell::new(Vec::new()) };
}

/// The empty bag, which all requests share: most have no form, no cookie and no attribute. Whoever adds to it
/// adds to a copy.
pub(super) fn no_values() -> Value {
    NO_VALUES.with(Value::clone)
}

/// A name or a value as it was sent, and whether it has something to decode.
#[derive(Clone, Copy)]
pub(super) struct Sent<'a> {
    text: &'a str,
    coded: bool,
}

impl<'a> Sent<'a> {
    pub(super) fn plain(text: &'a str) -> Self {
        Sent { text, coded: false }
    }

    /// The text it stands for, in `to`, which holds nothing.
    #[inline]
    fn put(self, to: &mut Value) -> Result<(), String> {
        if !self.coded {
            room_for(self.text)?;
            place::text(to, self.text);
            return Ok(());
        }
        place::fill(to, Value::Str(PhStr::empty()));
        match to {
            Value::Str(out) => decode(self.text, true, out),
            _ => unreachable!("a text was put there"),
        }
    }

    /// One more in the list of an entry; `new`: there is no list yet.
    #[inline]
    fn add_to(self, (held, new): (&mut Value, bool)) -> Result<(), String> {
        if new {
            place::fill(held, Value::List(Rc::default()));
        }
        let Value::List(list) = held else {
            unreachable!("each name has a list");
        };
        let values = alloc::own(list)?;
        if new {
            // Room for two: a name is often sent twice, and glibc before 2.42 keeps seven free blocks of a size at
            // hand, while the list of one value is as large as the block that points to it.
            alloc::reserve(values, 2)?;
        }
        alloc::push(values, Value::Unit)?;
        match values.last_mut() {
            Some(last) => self.put(last),
            None => unreachable!("a value was added"),
        }
    }
}

/// Give `take` each value that `s` has for `key`, decoded, until it breaks off.
pub(super) fn values_of(
    s: &str,
    key: &str,
    mut take: impl FnMut(PhStr) -> Result<ControlFlow<()>, String>,
) -> Result<(), String> {
    let mut rest = s;
    while !rest.is_empty() {
        let (mut end, mut key_is_coded) = (rest.len(), false);
        for (i, byte) in rest.bytes().enumerate() {
            match byte {
                b'=' | b'&' => {
                    end = i;
                    break;
                }
                b'%' | b'+' => key_is_coded = true,
                _ => {}
            }
        }
        let (name, behind) = rest.split_at(end);
        // `behind` is empty, or begins with the `=` before a value or the `&` before the next pair.
        let value = behind.strip_prefix('=');
        let end = value.map(|v| find(v, b'&').unwrap_or(v.len()));
        rest = match (value, end) {
            (Some(value), Some(end)) => value.get(end + 1..),
            _ => behind.get(1..),
        }
        .unwrap_or("");
        let is_it = match key_is_coded {
            true => decoded(name, true)?.as_str() == key,
            false => same_bytes(name.as_bytes(), key.as_bytes()),
        };
        if !is_it || (name.is_empty() && value.is_none()) {
            continue;
        }
        let value = value.zip(end).map_or("", |(v, end)| &v[..end]);
        let coded = first(value.as_bytes(), |word| is(word, b'%') | is(word, b'+')).is_some();
        let value = match coded {
            true => decoded(value, true)?,
            false => text(value)?,
        };
        if take(value)?.is_break() {
            break;
        }
    }
    Ok(())
}

/// Parse a query/form string.
pub(super) fn parse_query(s: &str) -> Result<Bag, String> {
    let mut bag = Bag::again();
    let mut rest = s;
    while !rest.is_empty() {
        // One pass over the pair: where its `=` is, where it ends, and what there is to decode.
        let (mut equals, mut end, mut coded, mut key_is_coded) = (None, rest.len(), false, false);
        for (i, byte) in rest.bytes().enumerate() {
            match byte {
                b'&' => {
                    end = i;
                    break;
                }
                b'=' if equals.is_none() => {
                    equals = Some(i);
                    key_is_coded = std::mem::take(&mut coded);
                }
                b'%' | b'+' => coded = true,
                _ => {}
            }
        }
        let pair = &rest[..end];
        rest = rest.get(end + 1..).unwrap_or("");
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match equals {
            Some(at) => {
                let (text, value) = (&pair[..at], &pair[at + 1..]);
                let key = Sent {
                    text,
                    coded: key_is_coded,
                };
                (key, Sent { text: value, coded })
            }
            None => (Sent { text: pair, coded }, Sent::plain("")),
        };
        bag.add(key, value)?;
    }
    Ok(bag)
}

/// Whether `n` is a method or a header name (an RFC 9110 `token`): no blank, no control character, no
/// separator.
pub(crate) fn is_token(n: &str) -> bool {
    !n.is_empty()
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(s: &str, key: &str) -> Vec<String> {
        let mut found = Vec::new();
        values_of(s, key, |v| {
            found.push(v.as_str().to_string());
            Ok(ControlFlow::Continue(()))
        })
        .expect("room");
        found
    }

    fn held(s: &str, key: &str) -> Vec<String> {
        let bag = parse_query(s).expect("room");
        match bag.0.get(&HKey::Str(key.into())).expect("room") {
            Some(Value::List(xs)) => xs
                .iter()
                .map(|v| match v {
                    Value::Str(text) => text.as_str().to_string(),
                    other => panic!("no text: {other:?}"),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// A name asked of the text has the values that the map of all names has.
    #[test]
    fn a_search_finds_what_the_map_holds() {
        let parts = [
            "",
            "a",
            "a=",
            "a=1",
            "=",
            "=x",
            "%61=2",
            "a+b=c+d",
            "a%20b=%C3%A9",
            "%FF=1",
            "a=%FF",
            "a=%",
            "a=%4",
            "a==",
            "a=1=2",
            "%41",
            "a=a value that is longer than twenty-two bytes",
            "a=%c3%a9 and more than twenty-two bytes",
        ];
        let keys = ["a", "", "A", "a b", "%FF", "b", "\u{e9}"];
        let mut found = 0;
        for one in parts {
            for two in parts {
                for three in ["", "a=3", "&&"] {
                    let s = format!("{one}&{two}&{three}");
                    for key in keys {
                        let values = asked(&s, key);
                        assert_eq!(values, held(&s, key), "{key:?} in {s:?}");
                        found += values.len();
                    }
                }
            }
        }
        assert!(found > 1000, "{found}");
    }

    /// A text made in place is the text that is made from a slice: `==`, the hash and the length read all of it.
    #[test]
    fn a_decoded_text_is_any_other() {
        for (coded, plain) in [
            ("%61", "a"),
            ("a+b", "a b"),
            ("%C3%A9", "\u{e9}"),
            ("%C3", "%C3"),
            ("%zz", "%zz"),
            ("1234567890123456789%3D", "1234567890123456789="),
            ("12345678901234567890%3D", "12345678901234567890="),
        ] {
            let got = decoded(coded, true).expect("room");
            let want = PhStr::new(plain);
            assert_eq!(got, want);
            assert_eq!(got.cached_hash(), want.cached_hash());
            assert_eq!(got.char_count(), want.char_count());
            assert_eq!(got.as_bytes(), want.as_bytes());
        }
    }
}
