//! The one check for an allocation whose size the program chose (DEC-778).
//!
//! Rust's `Vec`, `String` and `vec![x; n]` abort the whole process when the machine refuses the memory,
//! so one request could end a `phg serve` process. A native that sizes its result from a number, or
//! multiplies its inputs, asks here first and returns [`FAULT_OUT_OF_MEMORY`] instead. There is no fixed
//! ceiling: a large value the machine can hold is built.
//!
//! `try_reserve` alone is not enough on Linux: the kernel grants more memory than it has and kills the
//! process once the pages are written. A request of [`LARGE`] or more is therefore compared with the
//! memory that is available now.

use super::faults::FAULT_OUT_OF_MEMORY;

/// Requests from this size on are compared with the available memory; below it the read of `/proc` would
/// cost more than the fill, and one such request cannot exhaust a machine.
const LARGE: usize = 64 << 20;

fn refused<E>(_: E) -> String {
    FAULT_OUT_OF_MEMORY.to_string()
}

/// Whether `bytes` more can be written: always so below [`LARGE`], else what the machine has available.
pub fn fits(bytes: usize) -> bool {
    bytes < LARGE || crate::mem::available_bytes().is_none_or(|free| bytes as u64 <= free)
}

/// Refuse `count` more elements of `T` when they cannot fit, or when no size can hold them.
fn admit<T>(count: usize) -> Result<(), String> {
    if fits(product(count, std::mem::size_of::<T>())?) {
        Ok(())
    } else {
        Err(refused(()))
    }
}

/// How much room to ask for so that `more` elements fit after `len`, given `cap`: `None` when they fit
/// already. It doubles while that fits, then grows by steps large enough to be compared with what is left.
fn growth<T>(len: usize, cap: usize, more: usize) -> Result<Option<usize>, String> {
    let need = len.checked_add(more).ok_or_else(|| refused(()))?;
    if need <= cap {
        return Ok(None);
    }
    let double = need.max(cap.saturating_mul(2)) - len;
    if admit::<T>(double).is_ok() {
        return Ok(Some(double));
    }
    let step = more.max(LARGE / std::mem::size_of::<T>().max(1));
    admit::<T>(step)?;
    Ok(Some(step))
}

/// An empty `Vec` with room for exactly `count` elements.
pub fn vec<T>(count: usize) -> Result<Vec<T>, String> {
    let mut v = Vec::new();
    admit::<T>(count)?;
    v.try_reserve_exact(count).map_err(refused)?;
    Ok(v)
}

/// An empty `String` with room for exactly `bytes` bytes.
pub fn string(bytes: usize) -> Result<String, String> {
    let mut s = String::new();
    admit::<u8>(bytes)?;
    s.try_reserve_exact(bytes).map_err(refused)?;
    Ok(s)
}

/// `count` copies of `value`.
pub fn filled<T: Clone>(value: &T, count: usize) -> Result<Vec<T>, String> {
    let mut v = vec(count)?;
    v.resize(count, value.clone());
    Ok(v)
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

/// `a * b`, or the fault when no size can hold it.
pub fn product(a: usize, b: usize) -> Result<usize, String> {
    a.checked_mul(b).ok_or_else(|| refused(()))
}

/// Room for `more` elements after what `out` holds: `Vec::reserve` with a refused growth as the fault.
pub fn reserve<T>(out: &mut Vec<T>, more: usize) -> Result<(), String> {
    match growth::<T>(out.len(), out.capacity(), more)? {
        Some(extra) => out.try_reserve_exact(extra).map_err(refused),
        None => Ok(()),
    }
}

/// [`reserve`] for the bytes of a text.
pub fn reserve_str(out: &mut String, more: usize) -> Result<(), String> {
    match growth::<u8>(out.len(), out.capacity(), more)? {
        Some(extra) => out.try_reserve_exact(extra).map_err(refused),
        None => Ok(()),
    }
}

/// Append `piece`: `String::push_str` with a refused growth as the fault.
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
    if fits(most) {
        return Ok(s.replace(from, to));
    }
    let mut out = String::new();
    let mut last = 0;
    for (at, hit) in s.match_indices(from) {
        push_str(&mut out, &s[last..at])?;
        push_str(&mut out, to)?;
        last = at + hit.len();
    }
    push_str(&mut out, &s[last..])?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// More than any machine's address space holds.
    const ABSURD: usize = 1 << 62;

    #[test]
    fn a_size_no_machine_holds_is_the_fault_not_an_abort() {
        let oom = Err(FAULT_OUT_OF_MEMORY.to_string());
        assert_eq!(string(ABSURD).map(|_| ()), oom);
        assert_eq!(vec::<u8>(ABSURD).map(|_| ()), oom);
        assert_eq!(vec::<[u8; 32]>(usize::MAX / 2).map(|_| ()), oom);
        assert_eq!(filled(&0u8, ABSURD).map(|_| ()), oom);
        assert_eq!(repeated("ab", ABSURD).map(|_| ()), oom);
        assert_eq!(product(ABSURD, 8), Err(FAULT_OUT_OF_MEMORY.to_string()));
    }

    #[test]
    fn a_request_above_the_available_memory_is_refused_before_it_is_written() {
        let Some(free) = crate::mem::available_bytes() else {
            return; // no `/proc`: only the allocator's own answer applies
        };
        assert!(admit::<u8>(free as usize * 2).is_err());
        assert!(admit::<u8>(LARGE / 2).is_ok());
    }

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

    #[test]
    fn joined_matches_the_std_one() {
        for parts in [&[][..], &["é"], &["a", "", "bc"]] {
            for sep in ["", ", "] {
                assert_eq!(joined(parts, sep).unwrap(), parts.join(sep));
            }
        }
    }
}
