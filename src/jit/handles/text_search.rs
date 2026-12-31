//! `String.contains` for native code: the answer of `str::contains`, without what that prepares for a long search.
//!
//! The library's search first builds its state, which takes longer than reading a line of text. This one compares
//! two bytes of the needle at 16 places at once and looks closer only where both are right. A text where that is
//! often in vain is left to the library.

/// Whether `needle` is somewhere in `hay`.
pub(super) fn contains(hay: &str, needle: &str) -> bool {
    quick(hay.as_bytes(), needle.as_bytes()).unwrap_or_else(|| {
        let (h, n) = (hay.as_bytes(), needle.as_bytes());
        let Some((&first, rest)) = n.split_first() else {
            return true;
        };
        if h.len() < n.len() {
            return false;
        }
        let places = h.len() - rest.len();
        if places > SHORT {
            return hay.contains(needle);
        }
        (0..places).any(|at| h[at] == first && h[at + 1..].starts_with(rest))
    })
}

/// Up to here every place is looked at on its own, where no block is.
const SHORT: usize = 24;
/// The places looked at together.
#[cfg(target_arch = "x86_64")]
const BLOCK: usize = 16;
/// With more places than this the library's search is used: such a text pays for its preparation.
#[cfg(target_arch = "x86_64")]
const LONG: usize = 1024;
/// A longer needle is left to the library's search as well. Two words that may overlap compare this many bytes.
#[cfg(target_arch = "x86_64")]
const LONG_NEEDLE: usize = 16;
/// After this many places where both bytes were right and the text was not, the library's search has to decide.
#[cfg(target_arch = "x86_64")]
const IN_VAIN: usize = 16;

/// The answer of [`contains`] for a needle of 1 to 16 bytes that can start at 16 to 1024 places, most often. It calls
/// nothing, so a function that is no more than this has nothing to save and to restore: that took a fifth of its time.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub(super) fn quick(h: &[u8], n: &[u8]) -> Option<bool> {
    use std::arch::x86_64::{
        __m128i, _mm_and_si128, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_set1_epi8,
    };
    let places = (h.len() + 1).wrapping_sub(n.len());
    if !(1..=LONG_NEEDLE).contains(&n.len()) || !(BLOCK..=LONG).contains(&places) {
        return None;
    }
    // The first byte and the last one unlike it: in a run of spaces or zeros the ends of the needle say nothing.
    let mut other = n.len() - 1;
    while other > 0 && n[other] == n[0] {
        other -= 1;
    }
    if other == 0 {
        other = n.len() - 1;
    }
    let mut in_vain = 0;
    let mut from = 0;
    loop {
        // SAFETY: SSE2 is part of x86_64. `from + BLOCK <= places` holds on entry and after each step below, so the
        // two reads end at `places` and at `places + other`. `other` is below the needle's length, and `places` and
        // that length make one more than the length of `h`: neither read goes past its end.
        let mut found = unsafe {
            let at = h.as_ptr().add(from);
            let starts = _mm_loadu_si128(at.cast::<__m128i>());
            let others = _mm_loadu_si128(at.add(other).cast::<__m128i>());
            _mm_movemask_epi8(_mm_and_si128(
                _mm_cmpeq_epi8(starts, _mm_set1_epi8(n[0] as i8)),
                _mm_cmpeq_epi8(others, _mm_set1_epi8(n[other] as i8)),
            ))
        };
        while found != 0 {
            let at = from + found.trailing_zeros() as usize;
            if same(&h[at..at + n.len()], n) {
                return Some(true);
            }
            in_vain += 1;
            if in_vain == IN_VAIN {
                return None;
            }
            found &= found - 1;
        }
        if from + BLOCK == places {
            return Some(false);
        }
        from = (from + BLOCK).min(places - BLOCK);
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub(super) fn quick(_: &[u8], _: &[u8]) -> Option<bool> {
    None
}

/// Whether two texts of one length, 1 to 16 bytes, are equal.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn same(a: &[u8], b: &[u8]) -> bool {
    let four = |t: &[u8], at: usize| t[at..].first_chunk::<4>().map(|w| u32::from_ne_bytes(*w));
    let eight = |t: &[u8], at: usize| t[at..].first_chunk::<8>().map(|w| u64::from_ne_bytes(*w));
    let len = b.len();
    match len {
        0..=3 => a[0] == b[0] && a[len / 2] == b[len / 2] && a[len - 1] == b[len - 1],
        4..=7 => four(a, 0) == four(b, 0) && four(a, len - 4) == four(b, len - 4),
        _ => eight(a, 0) == eight(b, 0) && eight(a, len - 8) == eight(b, len - 8),
    }
}

#[cfg(test)]
mod tests {
    use super::contains;

    /// Needles of many sizes, made up and cut out, in texts of every length around the block and the limits.
    #[test]
    fn answers_as_the_library_does() {
        let mut seed = 7u64;
        let mut next = |below: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % below
        };
        let (mut hits, mut misses) = (0, 0);
        let lengths = (0..80).chain([1000, 1023, 1024, 1025, 1040, 1500]);
        for len in lengths {
            for letters in [1, 2, 3, 20] {
                let hay: String = (0..len)
                    .map(|_| (b'a' + next(letters) as u8) as char)
                    .collect();
                let mut needles = vec![String::new()];
                for size in [1, 2, 3, 4, 7, 15, 16, 17, 33, 63, 64, 65, 200] {
                    needles.push(
                        (0..size)
                            .map(|_| (b'a' + next(letters) as u8) as char)
                            .collect(),
                    );
                    if size <= len {
                        for at in [0, next((len - size + 1) as u64) as usize, len - size] {
                            needles.push(hay[at..at + size].to_string());
                            // From three bytes on right at both ends and wrong between them.
                            let mut near = hay.as_bytes()[at..at + size].to_vec();
                            near[size / 2] = b'z';
                            needles.push(String::from_utf8(near).unwrap());
                        }
                    }
                }
                for needle in &needles {
                    let want = hay.contains(needle.as_str());
                    assert_eq!(contains(&hay, needle), want, "{hay:?} {needle:?}");
                    *(if want { &mut hits } else { &mut misses }) += 1;
                }
            }
        }
        // Many places where the two bytes are right and the text is not, before one where it is or without one.
        for (part, needle) in [
            ("aab", "aabab"),
            ("éàb", "éàbéb"),
            ("  y  ", "  y y "),
            ("0010", "00100100000"),
        ] {
            for times in [1, 5, 15, 16, 17, 40, 200] {
                // So that a block starts at each byte of the part once, also inside a character.
                for shift in 0..part.len() {
                    let hay = "-".repeat(shift) + &part.repeat(times);
                    assert!(!contains(&hay, needle), "{hay:?} {needle:?}");
                    assert!(contains(&(hay + needle), needle), "{part:?} {times}");
                }
            }
        }
        assert!(hits > 5_000 && misses > 2_000, "{hits} {misses}");
        assert!(contains("aé𝄞b", "é𝄞") && !contains("aé𝄞b", "è"));
    }
}
