//! Texts of a size the program chose: each builder asks once for all of it.

use super::super::Value;
use super::{admit, collect_of, fits, give_back, growth, product, push, refused, HEADERS, LEFT};
use crate::phstr::INLINE_CAP;

/// Refuse a text of `len` bytes that does not fit; a short one takes nothing outside its place.
#[inline]
pub fn text_room(len: usize) -> Result<(), String> {
    if len > INLINE_CAP && !fits(len.saturating_add(HEADERS)) {
        return Err(refused(()));
    }
    Ok(())
}

/// `s` as a text of its own.
#[inline]
pub fn text(s: &str) -> Result<Value, String> {
    text_room(s.len())?;
    Ok(Value::Str(s.into()))
}

/// The `n` texts `parts`, cut out of a text of `len` bytes: one request for all of them.
pub fn texts_of<'a>(
    n: usize,
    len: usize,
    parts: impl Iterator<Item = &'a str>,
) -> Result<Vec<Value>, String> {
    let long = n.min(len / (INLINE_CAP + 1)); // the others take nothing outside their places
    let inner = product(long, HEADERS)?.saturating_add(len);
    collect_of(n, inner, parts.map(|part| Value::Str(part.into())))
}

/// An empty text with room for a message that quotes `s` with `{:?}`.
pub fn quoting(s: &str) -> Result<String, String> {
    let quoted = |c: char| c.escape_debug().map(char::len_utf8).sum::<usize>();
    let size: usize = s.chars().map(quoted).sum();
    string(size.saturating_add(256)) // what the message says around it
}

/// The texts `parts`, cut out of one text, as a list.
pub fn texts<'a>(parts: impl Iterator<Item = &'a str>) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for part in parts {
        push(&mut out, text(part)?)?;
    }
    Ok(out)
}

/// An empty `String` with room for exactly `bytes` bytes.
pub fn string(bytes: usize) -> Result<String, String> {
    let mut s = String::new();
    admit::<u8>(bytes)?;
    s.try_reserve_exact(bytes).map_err(refused)?;
    Ok(s)
}

/// `unit` written `count` times.
pub fn repeated(unit: &str, count: usize) -> Result<String, String> {
    let total = product(unit.len(), count)?;
    let mut s = string(total)?;
    if total > 0 {
        s.push_str(unit);
        while s.len() <= total / 2 {
            s.extend_from_within(..);
        }
        let rest = total - s.len(); // a whole number of units
        s.extend_from_within(..rest);
    }
    Ok(s)
}

/// [`reserve`] for the bytes of a text.
#[inline]
pub fn reserve_str(out: &mut String, more: usize) -> Result<(), String> {
    if out.capacity() - out.len() >= more {
        return Ok(());
    }
    grow_str(out, more)
}

fn grow_str(out: &mut String, more: usize) -> Result<(), String> {
    match growth::<u8>(out.len(), out.capacity(), more)? {
        Some(extra) => out.try_reserve_exact(extra).map_err(refused),
        None => Ok(()),
    }
}

/// Append `piece`: `String::push_str` with a refused growth as the fault.
#[inline(always)] // a piece of known length is a store then, not a call that copies
pub fn push_str(out: &mut String, piece: &str) -> Result<(), String> {
    reserve_str(out, piece.len())?;
    out.push_str(piece);
    Ok(())
}

/// `parts` with `sep` between them.
pub fn joined(parts: &[&str], sep: &str) -> Result<String, String> {
    let seps = product(sep.len(), parts.len().saturating_sub(1))?;
    let total = parts
        .iter()
        .try_fold(seps, |sum, p| sum.checked_add(p.len()))
        .ok_or_else(|| refused(()))?;
    let mut out = string(total)?;
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            out.push_str(sep);
        }
        out.push_str(part);
    }
    Ok(out)
}

/// `s` with `to` in place of each `from`, which is not empty.
pub fn replaced(s: &str, from: &str, to: &str) -> Result<String, String> {
    // The largest result: every byte of `s` belongs to a match, or none does.
    let most = product(s.len() / from.len() + 1, to.len())?.saturating_add(s.len());
    let before = LEFT.get();
    if fits(most) {
        let made = s.replace(from, to);
        give_back(before, most.saturating_sub(made.capacity()));
        return Ok(made);
    }
    let hits = s.matches(from).count();
    let kept = s.len() - hits * from.len();
    let mut out = string(product(hits, to.len())?.saturating_add(kept))?;
    let mut last = 0;
    for (at, hit) in s.match_indices(from) {
        out.push_str(&s[last..at]);
        out.push_str(to);
        last = at + hit.len();
    }
    out.push_str(&s[last..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_is_exact_at_every_count() {
        for unit in ["", "a", "é", "abc"] {
            for n in 0..40 {
                assert_eq!(repeated(unit, n).unwrap(), unit.repeat(n), "{unit:?} x {n}");
            }
        }
    }

    #[test]
    fn push_str_appends_like_the_std_one() {
        let (mut a, mut b) = (String::new(), String::new());
        for i in 0..500 {
            let piece = "é".repeat(i % 7);
            push_str(&mut a, &piece).unwrap();
            b.push_str(&piece);
        }
        assert_eq!(a, b);
    }

    /// What a replacement did not need does not make the thread look later than it would have.
    #[test]
    fn a_replacement_leaves_the_thread_its_share() {
        super::super::on_machine(|| 160 << 20);
        let text = "a".repeat(5 << 20);
        assert_eq!(replaced(&text, "%body%", &"b".repeat(80)), Ok(text));
        assert!(LEFT.get() <= 10 << 20, "{}", LEFT.get());
        let left = LEFT.get();
        assert_eq!(replaced("a b", "b", "c"), Ok("a c".into()));
        assert!((left - 100..=left).contains(&LEFT.get()), "{}", LEFT.get());
    }

    #[test]
    fn joined_matches_the_std_one() {
        for parts in [&[][..], &["é"], &["a", "", "bc"]] {
            for sep in ["", ", "] {
                assert_eq!(joined(parts, sep).unwrap(), parts.join(sep));
            }
        }
    }
}
