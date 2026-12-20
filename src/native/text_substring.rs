//! `String.substring` and the codepoint count `String.length`/`indexOf`/`lastIndexOf` share (split out of
//! `text.rs`, Invariant 13: that file is grandfathered and may not grow). DEC-677: one index space,
//! codepoints, on every leg; a slice can no longer split a character, so nothing here faults.

use super::*;

/// The codepoint count of `s` (DEC-677), with an ASCII fast path: an ASCII string's byte length.
pub(super) fn cp_len(s: &str) -> i64 {
    if s.is_ascii() {
        s.len() as i64
    } else {
        s.chars().count() as i64
    }
}

/// `substring(string, int, int) -> string` — a codepoint slice mirroring PHP `substr($s, start, len)`'s
/// rules over codepoints (negative start/len count from the end; out-of-range clamps to empty).
pub(super) fn text_substring(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s), Value::Int(start), Value::Int(length)] => {
            let n = s.char_count() as i64;
            let ascii = n as usize == s.len(); // O(1) once counted: a char walk stays linear
            let begin = if *start < 0 {
                (n + *start).max(0)
            } else {
                (*start).min(n)
            };
            let end = if *length < 0 {
                (n + *length).max(begin)
            } else {
                begin.saturating_add(*length).min(n) // row 5z: PHP_INT_MAX means "to the end"
            };
            // The byte offset of codepoint `k` (`n` is the end); ASCII indexes bytes directly.
            let at = |k: i64| -> usize {
                if ascii {
                    k as usize
                } else {
                    s.char_indices().nth(k as usize).map_or(s.len(), |(i, _)| i)
                }
            };
            Ok(Value::Str(s[at(begin)..at(end)].into()))
        }
        _ => Err("String.substring expects (string, int, int)".into()),
    }
}

/// The PHP emission: `__phorj_substring` — a codepoint slice through PCRE `/u` (DEC-677; no mbstring).
pub(super) fn php_substring(a: &[String]) -> String {
    format!(
        "__phorj_substring({}, {}, {})",
        parg(a, 0),
        parg(a, 1),
        parg(a, 2)
    )
}

/// DEC-677: the four text natives share one CODEPOINT index space (PHP's byte `strpos`/`strrpos` give
/// 2 bytes for every `é`/`ñ`, so these rows would differ under the old byte rule).
#[cfg(test)]
mod codepoint_tests {
    use super::super::text::{text_index_of, text_last_index_of, text_len};
    use super::text_substring;
    use crate::value::Value;

    fn s(x: &str) -> Value {
        Value::Str(x.into())
    }

    fn int(v: Value) -> i64 {
        match v {
            Value::Int(n) => n,
            other => panic!("expected an int, got {other:?}"),
        }
    }

    #[test]
    fn indices_and_slices_count_codepoints() {
        let o = &mut String::new();
        assert_eq!(int(text_len(&[s("café")], o).unwrap()), 4);
        assert_eq!(int(text_index_of(&[s("añb"), s("b")], o).unwrap()), 2);
        assert_eq!(
            int(text_last_index_of(&[s("café-é"), s("é")], o).unwrap()),
            5
        );
        assert_eq!(int(text_last_index_of(&[s("añb"), s("")], o).unwrap()), 3);
        let sub = |a: Value, i: i64, n: i64, o: &mut String| match text_substring(
            &[a, Value::Int(i), Value::Int(n)],
            o,
        ) {
            Ok(Value::Str(r)) => r.to_string(),
            other => panic!("substring returned {other:?}"),
        };
        assert_eq!(sub(s("été"), 1, 2, o), "té"); // bytes 1..3 would split the `é`
        assert_eq!(sub(s("été"), -1, 9, o), "é");
    }
}
