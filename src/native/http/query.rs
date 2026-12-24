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

use std::collections::HashMap;

/// Form-decode one component per the module rules; `None` = decoded bytes are not valid UTF-8.
/// `plus_is_space` distinguishes form components (true) from path segments (false — a literal
/// `+` in a path stays `+`, per RFC 3986; only `%XX` decodes there).
fn pct_decode(s: &str, plus_is_space: bool) -> Option<String> {
    let raw = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(raw.len());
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
    String::from_utf8(out).ok()
}

/// Decode with the undecoded-original fallback (module doc rule 4).
fn decode_component(s: &str) -> String {
    pct_decode(s, true).unwrap_or_else(|| s.to_string())
}

/// Decode a request-target PATH (`%XX` only, `+` literal; same fallback rule).
pub(crate) fn decode_path(s: &str) -> String {
    pct_decode(s, false).unwrap_or_else(|| s.to_string())
}

/// `(key, values)` pairs in the order each key FIRST appears (D8b first-wins), every later value appended to
/// its key. `at` finds a key's place: a client picks the keys, and a search of the list for each one would
/// cost it the square of their number.
#[derive(Default)]
pub(super) struct FirstWins {
    pairs: Vec<(String, Vec<String>)>,
    at: HashMap<String, usize>,
}

impl FirstWins {
    pub(super) fn push(&mut self, key: String, val: String) {
        if let Some(&i) = self.at.get(&key) {
            self.pairs[i].1.push(val);
        } else {
            self.at.insert(key.clone(), self.pairs.len());
            self.pairs.push((key, vec![val]));
        }
    }

    pub(super) fn into_pairs(self) -> Vec<(String, Vec<String>)> {
        self.pairs
    }
}

/// Parse a query/form string into first-wins-ordered `(key, values)` pairs.
pub(crate) fn parse_query_pairs(s: &str) -> Vec<(String, Vec<String>)> {
    let mut pairs = FirstWins::default();
    for seg in s.split('&') {
        if seg.is_empty() {
            continue;
        }
        let (k, v) = match seg.find('=') {
            Some(eq) => (&seg[..eq], &seg[eq + 1..]),
            None => (seg, ""),
        };
        pairs.push(decode_component(k), decode_component(v));
    }
    pairs.into_pairs()
}

/// Whether `n` is a method or a header name (an RFC 9110 `token`): no blank, no control character, no
/// separator.
pub(crate) fn is_token(n: &str) -> bool {
    !n.is_empty()
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}
