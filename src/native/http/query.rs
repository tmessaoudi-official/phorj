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

use crate::value::alloc;
use std::collections::HashMap;

/// Form-decode one component per the module rules; `None` = decoded bytes are not valid UTF-8.
/// `plus_is_space` distinguishes form components (true) from path segments (false — a literal
/// `+` in a path stays `+`, per RFC 3986; only `%XX` decodes there).
fn pct_decode(s: &str, plus_is_space: bool) -> Result<Option<String>, String> {
    let raw = s.as_bytes();
    let mut out: Vec<u8> = alloc::vec(raw.len())?;
    let mut i = 0;
    while i < raw.len() {
        match raw[i] {
            b'+' if plus_is_space => {
                out.push(b' ');
                i += 1;
            }
            // `%XX` needs exactly two hex digits; `raw.get` is None past the end (truncated escape).
            b'%' => match raw.get(i + 1..i + 3).and_then(|h| {
                let hi = (h[0] as char).to_digit(16)?;
                let lo = (h[1] as char).to_digit(16)?;
                Some(u8::try_from(hi * 16 + lo).expect("two hex digits fit a byte"))
            }) {
                Some(byte) => {
                    out.push(byte);
                    i += 3;
                }
                None => {
                    out.push(b'%');
                    i += 1;
                }
            },
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    Ok(String::from_utf8(out).ok())
}

/// Decode with the undecoded-original fallback (module doc rule 4).
fn decode_component(s: &str) -> Result<String, String> {
    decoded(s, true)
}

fn decoded(s: &str, plus_is_space: bool) -> Result<String, String> {
    match pct_decode(s, plus_is_space)? {
        Some(text) => Ok(text),
        None => alloc::joined(&[s], ""),
    }
}

/// Decode a request-target PATH (`%XX` only, `+` literal; same fallback rule).
pub(crate) fn decode_path(s: &str) -> Result<String, String> {
    decoded(s, false)
}

/// `(key, values)` pairs in the order each key FIRST appears (D8b first-wins), every later value appended to
/// its key. `at` finds a key's place among more than [`FEW`]: a client picks the keys, and a search of the
/// list for each one would cost it the square of their number.
#[derive(Default)]
pub(super) struct FirstWins {
    pairs: Vec<(String, Vec<String>)>,
    at: HashMap<String, usize>,
}

/// So many keys are found sooner by looking at each than by a table.
const FEW: usize = 8;

impl FirstWins {
    pub(super) fn push(&mut self, key: String, val: String) -> Result<(), String> {
        let held = if self.pairs.len() > FEW {
            self.at.get(&key).copied()
        } else {
            self.pairs.iter().position(|(k, _)| *k == key)
        };
        if let Some(i) = held {
            return alloc::push(&mut self.pairs[i].1, val);
        }
        alloc::admit::<[String; 2]>(1)?; // the list of its values
        alloc::push(&mut self.pairs, (key, vec![val]))?;
        if self.pairs.len() > FEW {
            for (i, (k, _)) in self.pairs.iter().enumerate().skip(self.at.len()) {
                // The key once more, and a place in the table, which may have just doubled.
                alloc::admit::<u8>(k.len() + std::mem::size_of::<[String; 6]>())?;
                self.at.insert(k.clone(), i);
            }
        }
        Ok(())
    }

    pub(super) fn into_pairs(self) -> Vec<(String, Vec<String>)> {
        self.pairs
    }
}

/// Parse a query/form string into first-wins-ordered `(key, values)` pairs.
pub(crate) fn parse_query_pairs(s: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let mut pairs = FirstWins::default();
    for seg in s.split('&') {
        if seg.is_empty() {
            continue;
        }
        let (k, v) = match seg.find('=') {
            Some(eq) => (&seg[..eq], &seg[eq + 1..]),
            None => (seg, ""),
        };
        pairs.push(decode_component(k)?, decode_component(v)?)?;
    }
    Ok(pairs.into_pairs())
}

/// Whether `n` is a method or a header name (an RFC 9110 `token`): no blank, no control character, no
/// separator.
pub(crate) fn is_token(n: &str) -> bool {
    !n.is_empty()
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}
