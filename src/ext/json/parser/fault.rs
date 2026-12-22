//! Where and why a JSON text is malformed (DEC-503): the cold half of `Json.parse`, run only once the
//! validator has refused a document. `super::lazy::validate_json` stays free of any error bookkeeping, so a
//! valid document pays nothing for it.
//!
//! The scan is iterative over an explicit stack of open brackets, so the PHP twin
//! (`transpile::json_fault_php`) is the same loop, statement for statement; the reasons below are the
//! text of both. It must refuse EXACTLY what the validator refuses (`tests_fault.rs` compares the two
//! over mutated documents).

use crate::limits::MAX_JSON_DEPTH;

type Fault = (usize, &'static str);

const END: &str = "unexpected end of input";

/// The first fault of `s` as (byte offset, reason), or `None` when `s` is one well-formed document.
pub(in crate::ext::json) fn json_fault(s: &str) -> Option<Fault> {
    scan(s.as_bytes()).err()
}

fn scan(b: &[u8]) -> Result<(), Fault> {
    let mut open: Vec<u8> = Vec::new();
    let mut i = 0;
    loop {
        // One value.
        i = ws(b, i);
        let c = *b.get(i).ok_or((i, END))?;
        match c {
            b'[' | b'{' => {
                if open.len() + 1 >= MAX_JSON_DEPTH {
                    return Err((i, "nested deeper than 511 levels"));
                }
                open.push(c);
                i = ws(b, i + 1);
                let close = if c == b'[' { b']' } else { b'}' };
                if b.get(i) != Some(&close) {
                    if c == b'{' {
                        i = key(b, i)?;
                    }
                    continue;
                }
                open.pop();
                i += 1;
            }
            b'"' => i = string(b, i)?,
            b'-' | b'0'..=b'9' => i = number(b, i)?,
            _ => i = literal(b, i)?,
        }
        // What follows it: a close, a comma, or the end.
        loop {
            i = ws(b, i);
            let next = b.get(i).copied();
            match (open.last(), next) {
                (None, None) => return Ok(()),
                (None, Some(_)) => return Err((i, "unexpected text after the value")),
                (Some(_), None) => return Err((i, END)),
                (Some(b'['), Some(b']')) | (Some(b'{'), Some(b'}')) => {
                    open.pop();
                    i += 1;
                }
                (Some(b'['), Some(b',')) => {
                    i += 1;
                    break;
                }
                (Some(b'{'), Some(b',')) => {
                    i = key(b, ws(b, i + 1))?;
                    break;
                }
                (Some(b'['), Some(_)) => return Err((i, "expected `,` or `]`")),
                (Some(_), Some(_)) => return Err((i, "expected `,` or `}`")),
            }
        }
    }
}

fn ws(b: &[u8], mut i: usize) -> usize {
    while matches!(b.get(i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        i += 1;
    }
    i
}

/// An object key and its `:`; `i` is past the white space before the key.
fn key(b: &[u8], i: usize) -> Result<usize, Fault> {
    match b.get(i) {
        Some(b'"') => {}
        Some(_) => return Err((i, "expected a string key")),
        None => return Err((i, END)),
    }
    let i = ws(b, string(b, i)?);
    match b.get(i) {
        Some(b':') => Ok(i + 1),
        Some(_) => Err((i, "expected `:`")),
        None => Err((i, END)),
    }
}

fn literal(b: &[u8], i: usize) -> Result<usize, Fault> {
    for word in [&b"null"[..], b"true", b"false"] {
        if b[i..].starts_with(word) {
            return Ok(i + word.len());
        }
    }
    Err((i, "expected a value"))
}

fn digits(b: &[u8], mut i: usize) -> Result<usize, Fault> {
    match b.get(i) {
        Some(b'0'..=b'9') => {}
        Some(_) => return Err((i, "expected a digit")),
        None => return Err((i, END)),
    }
    while matches!(b.get(i), Some(b'0'..=b'9')) {
        i += 1;
    }
    Ok(i)
}

fn number(b: &[u8], mut i: usize) -> Result<usize, Fault> {
    if b[i] == b'-' {
        i += 1;
    }
    // A leading 0 stands alone: `01` stops after the 0, and what follows the value is refused.
    i = if b.get(i) == Some(&b'0') {
        i + 1
    } else {
        digits(b, i)?
    };
    if b.get(i) == Some(&b'.') {
        i = digits(b, i + 1)?;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        i = digits(b, i)?;
    }
    Ok(i)
}

/// A string from its opening quote; a bad escape is reported at its backslash.
fn string(b: &[u8], i: usize) -> Result<usize, Fault> {
    let mut i = i + 1;
    loop {
        match b.get(i) {
            None => return Err((i, END)),
            Some(b'"') => return Ok(i + 1),
            Some(b'\\') => match b.get(i + 1) {
                None => return Err((i + 1, END)),
                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => i += 2,
                Some(b'u') => {
                    let unit = hex4(b, i + 2);
                    let next = match unit {
                        Some(0xD800..=0xDBFF) if b.get(i + 6..i + 8) == Some(b"\\u") => {
                            hex4(b, i + 8).filter(|lo| (0xDC00..=0xDFFF).contains(lo))
                        }
                        Some(0xD800..=0xDFFF) => None,
                        other => other,
                    };
                    let pair = matches!(unit, Some(0xD800..=0xDBFF));
                    if next.is_none() {
                        return Err((i, "invalid `\\u` escape"));
                    }
                    i += if pair { 12 } else { 6 };
                }
                Some(_) => return Err((i, "invalid escape")),
            },
            Some(0..=0x1F) => return Err((i, "control character in a string")),
            Some(_) => i += 1,
        }
    }
}

fn hex4(b: &[u8], i: usize) -> Option<u32> {
    b.get(i..i + 4)?
        .iter()
        .try_fold(0, |v, d| Some(v * 16 + char::from(*d).to_digit(16)?))
}
