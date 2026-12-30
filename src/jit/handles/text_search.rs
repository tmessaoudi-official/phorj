//! `String.contains` for native code: the answer of `str::contains`, without what that prepares for a long search.
//!
//! The library's search first builds its state, which takes longer than reading a line of text. This one compares
//! two bytes of the needle at 16 places at once and looks closer only where both are right. A text where that is
//! often in vain is left to the library.

/// Whether `needle` is somewhere in `hay`.
#[inline]
pub(super) fn contains(hay: &str, needle: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    let Some((&first, rest)) = n.split_first() else {
        return true;
    };
    if h.len() < n.len() {
        return false;
    }
    if n.len() > LONG_NEEDLE {
        return hay.contains(needle);
    }
    let places = h.len() - rest.len();
    #[cfg(target_arch = "x86_64")]
    if (BLOCK..=LONG).contains(&places) {
        return in_blocks(hay, needle, places);
    }
    if places > SHORT {
        return hay.contains(needle);
    }
    (0..places).any(|at| h[at] == first && h[at + 1..].starts_with(rest))
}

/// The places looked at together.
#[cfg(target_arch = "x86_64")]
const BLOCK: usize = 16;
/// Up to here every place is looked at on its own, where no block is.
const SHORT: usize = 24;
/// A longer needle is left to the library's search, whose time does not grow with it: here each place could cost
/// its whole length.
const LONG_NEEDLE: usize = 64;
/// With more places than this the library's search is used as well: such a text pays for its preparation.
#[cfg(target_arch = "x86_64")]
const LONG: usize = 1024;

/// After this many places where both bytes were right and the text was not, the library's search does the rest.
#[cfg(target_arch = "x86_64")]
const IN_VAIN: usize = 16;

/// `contains` where the needle can start at `places` places, 16 or more, and is not empty.
#[cfg(target_arch = "x86_64")]
#[inline(always)] // its one caller
fn in_blocks(hay: &str, needle: &str, places: usize) -> bool {
    use std::arch::x86_64::{
        __m128i, _mm_and_si128, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_set1_epi8,
    };
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    // The first byte and the last one unlike it: in a run of spaces or zeros the ends of the needle say nothing.
    let other = n.iter().rposition(|c| *c != n[0]).unwrap_or(n.len() - 1);
    assert!(places >= BLOCK && places + n.len() - 1 == h.len());
    let mut in_vain = 0;
    let mut from = 0;
    loop {
        // SAFETY: SSE2 is part of x86_64. `from + BLOCK <= places` holds on entry and after each step below, so the
        // two reads end at `places` and at `places + other`, which is not past the end of `h`.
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
            if h[at..].starts_with(n) {
                return true;
            }
            in_vain += 1;
            if in_vain == IN_VAIN {
                // A character starts at `at`, as one does at the start of the needle.
                return hay[at..].contains(needle);
            }
            found &= found - 1;
        }
        if from + BLOCK == places {
            return false;
        }
        from = (from + BLOCK).min(places - BLOCK);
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
