//! String-literal escaping for every printer that writes Phorj source: `phg format` and the
//! `phg lift` draft printer share this one function, so the two cannot drift.
//!
//! **Invisible characters are written as `\u{HEX}`, never raw** (FORMAT-UNESCAPES-STRING-ESCAPES,
//! 2026-12-10). The parser decodes `\u{…}` at lex time, so a printer that works from the AST cannot
//! know how the source spelled a character. It used to write every character raw, which turned a
//! visible `\u{202E}` into an invisible bidi control in the reformatted file: source that displays
//! differently from what runs (the Trojan Source class, CVE-2021-42574). The rule is context-free:
//! a character is escaped when it is in [`INVISIBLE`], whatever surrounds it, so a zero-width joiner
//! inside an emoji sequence is escaped too (as Python's `repr` and Rust's `{:?}` do). Visible
//! characters are written raw, so a visible `\u{1F44A}` in the source becomes the emoji; keeping
//! the source spelling is a separate question (DEC-683).
//!
//! Tagged-template literals (`html"…"`) accept no `\u{…}` escape, so their parts go through
//! [`escape_tagged`], which writes these characters raw as before (queue row
//! TAGGED-TEMPLATE-NO-UNICODE-ESCAPE).

/// Code-point ranges written as `\u{HEX}`: General_Category Cc, Cf, Zl and Zp, plus
/// Default_Ignorable_Code_Point. Generated from Python's `unicodedata` (Unicode 15.1) and checked
/// against the `regex` crate's Unicode tables by `tests::table_matches_unicode_properties`.
/// Not included: unassigned code points, private use, and space separators other than U+0020
/// (NBSP, U+202F and the like stay raw, being common in French and other text).
const INVISIBLE: &[(u32, u32)] = &[
    (0x0, 0x1F),
    (0x7F, 0x9F),
    (0xAD, 0xAD),
    (0x34F, 0x34F),
    (0x600, 0x605),
    (0x61C, 0x61C),
    (0x6DD, 0x6DD),
    (0x70F, 0x70F),
    (0x890, 0x891),
    (0x8E2, 0x8E2),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x206F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
];

/// Whether `c` is written as `\u{HEX}` in a string literal (see [`INVISIBLE`]).
pub(crate) fn is_invisible(c: char) -> bool {
    let cp = c as u32;
    // The table is sorted and disjoint: find the last range starting at or before `cp`.
    let i = INVISIBLE.partition_point(|&(lo, _)| lo <= cp);
    i > 0 && cp <= INVISIBLE[i - 1].1
}

/// Escape a string literal's contents for a Phorj double-quoted string. `{`/`}` become `\{`/`\}`
/// because a bare `{` opens an interpolation; `\n`, `\t`, `\r` keep their named escapes; every
/// other invisible character becomes `\u{HEX}`.
pub(crate) fn escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            c if is_invisible(c) => out.push_str(&format!("\\u{{{:X}}}", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

/// Escape a tagged-template literal part (`html"…"`): the escapes that literal's scanner accepts
/// (`\\ \" \n \t \r`) and nothing else. It has no `\u{…}` escape, so an invisible character can only
/// have come from raw source and is written back raw. (The brace arms match [`escape_str`]; a
/// parsed part never holds `{`/`}`, which the parser takes as an interpolation hole.)
pub(crate) fn escape_tagged(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invisible_characters_are_escaped_and_visible_ones_are_not() {
        assert_eq!(escape_str("a\u{202E}b"), "a\\u{202E}b");
        assert_eq!(escape_str("z\u{200B}w"), "z\\u{200B}w");
        assert_eq!(escape_str("c\u{1}d\u{7F}"), "c\\u{1}d\\u{7F}");
        assert_eq!(escape_str("l\u{2028}p\u{2029}"), "l\\u{2028}p\\u{2029}");
        assert_eq!(escape_str("\u{FEFF}x\u{E0041}"), "\\u{FEFF}x\\u{E0041}");
        assert_eq!(escape_str("t\tn\nr\r"), "t\\tn\\nr\\r");
        // Visible text, NBSP included, is written raw.
        assert_eq!(escape_str("é 👊 ⭐ →\u{A0}"), "é 👊 ⭐ →\u{A0}");
        // Context-free: a joiner inside an emoji sequence is escaped too.
        assert_eq!(escape_str("👨\u{200D}👩"), "👨\\u{200D}👩");
    }

    #[test]
    fn tagged_parts_keep_invisible_characters_raw() {
        assert_eq!(escape_tagged("a\u{202E}b\n"), "a\u{202E}b\\n");
    }

    #[test]
    fn table_is_sorted_and_disjoint() {
        for w in INVISIBLE.windows(2) {
            assert!(w[0].0 <= w[0].1 && w[0].1 + 1 < w[1].0, "{:X?}", w);
        }
    }

    /// The table against an independent source: the `regex` crate's Unicode property tables, over
    /// every scalar value. A Unicode-version difference between the two shows up here by name.
    #[cfg(feature = "regex")]
    #[test]
    fn table_matches_unicode_properties() {
        let re = regex::Regex::new(r"^[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]$")
            .expect("valid property class");
        let mut diff = Vec::new();
        for cp in 0..=0x10FFFFu32 {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            let mut buf = [0u8; 4];
            if re.is_match(c.encode_utf8(&mut buf)) != is_invisible(c) {
                diff.push(format!("{cp:X}"));
            }
        }
        assert!(
            diff.is_empty(),
            "table and Unicode properties differ at {diff:?}"
        );
    }
}
