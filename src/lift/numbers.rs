//! PHP's number literals: decimal, hexadecimal, binary and octal integers, and floats with a fraction, an
//! exponent or both, `_` allowed between two digits.

use super::lexer::PTok;

/// The number `chars` starts with, and how many characters it takes.
pub(super) fn number(chars: &[char]) -> Result<(PTok, usize), String> {
    let radix = match (chars[0], chars.get(1)) {
        ('0', Some('x' | 'X')) => Some(16),
        ('0', Some('b' | 'B')) => Some(2),
        ('0', Some('o' | 'O')) => Some(8),
        _ => None,
    };
    if let Some(radix) = radix {
        let (digits, used) = run(&chars[2..], radix);
        if digits.is_empty() {
            let start: String = chars[..2].iter().collect();
            return Err(format!("`{start}` with no digits after it"));
        }
        return Ok((whole(&digits, radix)?, used + 2));
    }
    let (mut text, mut used) = run(chars, 10);
    let whole_part = text.clone();
    if chars.get(used) == Some(&'.') && chars.get(used + 1) != Some(&'.') {
        let (part, n) = run(&chars[used + 1..], 10);
        text = format!("{text}.{part}");
        used += 1 + n;
    }
    if let Some('e' | 'E') = chars.get(used) {
        let sign = chars.get(used + 1).filter(|c| matches!(c, '+' | '-'));
        let at = used + 1 + usize::from(sign.is_some());
        let (part, n) = run(chars.get(at..).unwrap_or(&[]), 10);
        if n > 0 {
            text = format!("{text}e{}{part}", sign.copied().unwrap_or('+'));
            used = at + n;
        }
    }
    if text != whole_part {
        return Ok((PTok::Float(float(&text)?), used));
    }
    // DEC-558: a leading `0` is PHP's old octal (`0755` = 493), and `089` is no number in PHP either.
    let radix = if text.len() > 1 && text.starts_with('0') {
        8
    } else {
        10
    };
    Ok((whole(&text, radix)?, used))
}

/// The digits `chars` starts with, without their `_`, and how many characters they take.
fn run(chars: &[char], radix: u32) -> (String, usize) {
    let digit = |i: usize| chars.get(i).is_some_and(|c| c.is_digit(radix));
    let mut n = 0;
    while digit(n) || (n > 0 && chars.get(n) == Some(&'_') && digit(n + 1)) {
        n += 1;
    }
    (chars[..n].iter().filter(|c| **c != '_').collect(), n)
}

/// An integer literal: an int, or a float when it is past PHP's largest int, as PHP reads it.
fn whole(digits: &str, radix: u32) -> Result<PTok, String> {
    if let Ok(v) = i64::from_str_radix(digits, radix) {
        return Ok(PTok::Int(v));
    }
    if radix == 10 {
        return Ok(PTok::Float(float(digits)?));
    }
    let mut v = 0f64;
    for c in digits.chars() {
        let d = c.to_digit(radix);
        let d = d.ok_or_else(|| format!("bad int `{digits}`"))?;
        v = v * f64::from(radix) + f64::from(d);
    }
    Ok(PTok::Float(finite(v, digits)?))
}

fn float(text: &str) -> Result<f64, String> {
    let v = text.parse::<f64>();
    finite(v.map_err(|_| format!("bad float `{text}`"))?, text)
}

fn finite(v: f64, text: &str) -> Result<f64, String> {
    if v.is_finite() {
        return Ok(v);
    }
    // The whole of a literal that long says nothing more.
    let start: String = text.chars().take(20).collect();
    let more = if start.len() < text.len() { "…" } else { "" };
    Err(format!(
        "`{start}{more}` is INF in PHP, which has no literal here"
    ))
}
