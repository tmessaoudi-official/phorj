//! `String.trimAscii` (DEC-545, named DEC-549, scout row 4n) — PHP's `trim()` with the character list
//! `" \t\n\r\0\x0B\x0C"` stripped from both ends, nothing else. That is PHP 8.6's default list: 8.6
//! added `\f` (rfc/trim_form_feed) and DEC-588 (ruled 2026-11-23) moved this set with it. PHP 8.5's
//! default still lacks `\f`, so the emitted PHP passes the list EXPLICITLY and both minors agree — do
//! not "simplify" it back to a bare `trim($s)`. Lifted from PHP <= 8.5 code, a trimmed form feed now
//! differs from the original (disclosed: KNOWN_ISSUES TRIM-FORM-FEED-LIFT-85).
//!
//! `String.trim` strips Rust's Unicode White_Space set (UA-1.1), which is NOT PHP's: it also strips
//! U+00A0, U+3000, form feed (`\x0C`)…, and it keeps `\0`. In a byte-identity harness that difference
//! is a semantic change, so `trim($s)` could not lift to it and stayed unmapped. This native is the
//! PHP set, so `trim($s)` lifts here and transpiles back to `trim($s, " \t\n\r\0\x0B\x0C")` (ladder
//! case 1).
//!
//! Also NOT Rust's `str::trim_ascii`: that set is `u8::is_ascii_whitespace` — it keeps `\0` and
//! `\x0B`. The name says "ASCII"; the set is PHP's, and the unit tests pin the two characters on
//! which the two disagree.
//!
//! No UTF-8 hazard: every character in the set is ASCII, and an ASCII byte never occurs inside a
//! multi-byte UTF-8 sequence, so stripping by `char` strips exactly the bytes PHP strips.

use crate::native::*;
use crate::types::Ty;
use crate::value::Value;

/// PHP 8.6's default `trim()` character list (DEC-588): space, tab, LF, VT, FF, CR and NUL.
fn trimmed(c: &u8) -> bool {
    matches!(c, b' ' | 9..=13 | 0)
}

pub(crate) fn trim_ascii(s: &str) -> &str {
    let bytes = s.as_bytes();
    let Some(from) = bytes.iter().position(|c| !trimmed(c)) else {
        return "";
    };
    let to = bytes
        .iter()
        .rposition(|c| !trimmed(c))
        .map_or(0, |last| last + 1);
    &s[from..to]
}

fn text_trim_ascii(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => Ok(Value::Str(trim_ascii(s).into())),
        _ => Err("String.trimAscii expects (string)".into()),
    }
}

pub(super) fn trim_ascii_natives() -> Vec<NativeFn> {
    vec![NativeFn {
        module: "Core.String",
        name: "trimAscii",
        params: vec![Ty::String],
        ret: Ty::String,
        pure: true,
        eval: NativeEval::Pure(text_trim_ascii),
        // Only the ONE-argument form: `trim($s, $chars)` has a different arity, so the lifter's arity
        // check leaves it unmapped (DEC-545 rules the default set only).
        lift_from: &["trim"],
        // Explicit list, never the default: PHP 8.5's default lacks the `\f` that 8.6's has (DEC-588).
        php: |a| format!("trim({}, \" \\t\\n\\r\\0\\x0B\\x0C\")", parg(a, 0)),
    }]
}

#[cfg(test)]
mod tests {
    use super::trim_ascii;

    #[test]
    fn strips_php_default_set_from_both_ends() {
        assert_eq!(trim_ascii(" \t\n\r\0\x0B\x0Cx y \t\n\r\0\x0B\x0C"), "x y");
        assert_eq!(trim_ascii(""), "");
        assert_eq!(trim_ascii(" \t "), "");
    }

    /// The bytes looked at one by one, against the characters: each one below U+0180, alone and at both ends.
    #[test]
    fn strips_the_seven_characters_and_no_other() {
        const SET: [char; 7] = [' ', '\t', '\n', '\r', '\0', '\u{0B}', '\u{0C}'];
        for c in (0..0x180).filter_map(char::from_u32) {
            for text in [
                format!("{c}"),
                format!("{c}{c}é{c}x{c} "),
                format!(" {c}é{c}"),
            ] {
                assert_eq!(trim_ascii(&text), text.trim_matches(&SET[..]), "{text:?}");
            }
        }
    }

    /// DEC-588: PHP 8.6's default list strips the form feed (8.5's kept it), and so does this set.
    #[test]
    fn strips_a_form_feed_like_php_8_6() {
        assert_eq!(trim_ascii("\x0Cx\x0C"), "x");
    }

    /// The two characters on which PHP's set and Rust's `trim_ascii` disagree, and the Unicode
    /// spaces `String.trim` would strip.
    #[test]
    fn keeps_what_php_keeps() {
        assert_eq!(trim_ascii("\0x\x0B"), "x"); // NUL, VT: PHP strips, Rust keeps
        assert_eq!(trim_ascii("\u{A0}x\u{3000}"), "\u{A0}x\u{3000}");
        assert_eq!(trim_ascii(" é\u{0301} "), "é\u{0301}");
    }
}
