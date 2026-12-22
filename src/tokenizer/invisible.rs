//! Characters a reader cannot see in the source text (DEC-684). A direction control changes what the
//! text shows and is refused; any other invisible character is a warning. The escape `\u{…}` is legal.

use crate::diagnostic::{Diagnostic, Stage};
use crate::format::printer::escape::is_invisible;

/// Refuse a raw direction control anywhere in the source, comments included: it makes the text on the
/// screen differ from the program that runs (CVE-2021-42574). The set is the one rustc denies.
pub(super) fn refuse_direction_controls(src: &str) -> Result<(), Diagnostic> {
    // Every control of the set is `E2 80 AA..AE` or `E2 81 A6..A9`.
    let Some(at) = src
        .as_bytes()
        .windows(3)
        .position(|w| matches!(w, [0xE2, 0x80, 0xAA..=0xAE] | [0xE2, 0x81, 0xA6..=0xA9]))
    else {
        return Ok(());
    };
    let before = &src[..at];
    let line = before.matches('\n').count() as u32 + 1;
    let col = (at - before.rfind('\n').map_or(0, |n| n + 1)) as u32 + 1;
    let c = src[at..].chars().next().map_or(0, |c| c as u32);
    Err(Diagnostic::new(
        Stage::Lex,
        format!("raw direction control U+{c:04X}: the text shown here can differ from what runs"),
        line,
        col,
    )
    .with_code("E-DIRECTION-CONTROL")
    .with_hint(escape_hint(c)))
}

fn escape_hint(c: u32) -> String {
    format!(
        "delete it, or write `\\u{{{c:04X}}}` in a string (`&#x{c:04X};` in an `html` template)"
    )
}

/// One warning per line that holds a raw invisible character, at the first of them. A joiner or a
/// variation selector right after a visible character outside ASCII is part of it (an emoji, an Indic
/// or Persian word) and is not reported.
pub fn invisible_warnings(src: &str) -> Vec<Diagnostic> {
    let hidden = |prev: Option<char>, c: char| {
        let joins = matches!(
            c,
            '\u{200C}' | '\u{200D}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}'
        );
        let joined = prev.is_some_and(|p| !p.is_ascii() && !p.is_whitespace() && !is_invisible(p));
        !matches!(c, '\t' | '\r') && is_invisible(c) && !(joins && joined)
    };
    let mut out = Vec::new();
    for (n, line) in src.split('\n').enumerate() {
        let mut prev = None;
        for (at, c) in line.char_indices() {
            if hidden(prev, c) {
                let cp = c as u32;
                out.push(
                    Diagnostic::new(
                        Stage::Lex,
                        format!("invisible character U+{cp:04X} in the source"),
                        n as u32 + 1,
                        at as u32 + 1,
                    )
                    .with_code("W-INVISIBLE-CHARACTER")
                    .with_hint(escape_hint(cp)),
                );
                break;
            }
            prev = Some(c);
        }
    }
    out
}
