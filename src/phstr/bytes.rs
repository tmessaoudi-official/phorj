//! The kernels of the texts, over their bytes.

use super::INLINE_CAP;

/// The codepoints in valid UTF-8 `bytes`: every byte that is not a continuation byte.
pub(super) fn count_cps(bytes: &[u8]) -> usize {
    if bytes.is_ascii() {
        bytes.len()
    } else {
        bytes.iter().filter(|&&b| (b & 0xC0) != 0x80).count()
    }
}

/// FNV-1a over raw bytes — the one hash function both variants (and the map index) use.
#[inline]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// `text`, which is no longer than the buffer, as words with zeros behind it. A copy of a length known only at run time
/// is a call; this is a few loads, and no word has to be put together in memory.
#[inline(always)]
pub(crate) fn short_words(text: &[u8]) -> [u64; 3] {
    let n = text.len();
    let eight = |at: usize| text[at..at + 8].try_into().map_or(0, u64::from_le_bytes);
    let four = |at: usize| {
        text[at..at + 4]
            .try_into()
            .map_or(0, |b| u64::from(u32::from_le_bytes(b)))
    };
    match n {
        17.. => [eight(0), eight(8), eight(n - 8) >> (8 * (24 - n.min(24)))],
        9.. => [eight(0), eight(n - 8) >> (8 * (16 - n)), 0],
        8 => [eight(0), 0, 0],
        4.. => [four(0) | four(n - 4) << (8 * (n - 4)), 0, 0],
        1.. => {
            let one = |at: usize| u64::from(text[at]) << (8 * at);
            [one(0) | one(n / 2) | one(n - 1), 0, 0]
        }
        0 => [0; 3],
    }
}

#[inline(always)]
pub(super) fn short_copy(text: &[u8]) -> [u8; INLINE_CAP] {
    let [a, b, c] = short_words(text);
    let mut buf = [0; INLINE_CAP];
    buf[..8].copy_from_slice(&a.to_le_bytes());
    buf[8..16].copy_from_slice(&b.to_le_bytes());
    buf[16..].copy_from_slice(&c.to_le_bytes()[..INLINE_CAP - 16]);
    buf
}

/// Whether two texts are the same: up to 16 bytes without a call.
#[inline]
pub fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let eight = |x: &[u8], at: usize| x[at..at + 8].try_into().map_or(0, u64::from_le_bytes);
    let four = |x: &[u8], at: usize| x[at..at + 4].try_into().map_or(0, u32::from_le_bytes);
    match n {
        0 => true,
        1..4 => a[0] == b[0] && a[n / 2] == b[n / 2] && a[n - 1] == b[n - 1],
        4..8 => four(a, 0) == four(b, 0) && four(a, n - 4) == four(b, n - 4),
        8..=16 => eight(a, 0) == eight(b, 0) && eight(a, n - 8) == eight(b, n - 8),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of every length, with every byte in place.
    #[test]
    fn a_short_text_is_its_words() {
        let all: Vec<u8> = (1..=INLINE_CAP as u8).map(|i| i * 11).collect();
        for n in 0..=INLINE_CAP {
            let mut want = [0; 24];
            want[..n].copy_from_slice(&all[..n]);
            let got: Vec<u8> = short_words(&all[..n])
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect();
            assert_eq!(got, want, "{n}");
            assert_eq!(short_copy(&all[..n]), want[..INLINE_CAP], "{n}");
        }
    }

    #[test]
    fn one_other_byte_makes_another_text() {
        for n in 0..40 {
            let text: Vec<u8> = (0..n).collect();
            assert!(same_bytes(&text, &text.clone()), "{n}");
            assert!(!same_bytes(&text, &[&text[..], b"x"].concat()), "{n}");
            for at in 0..text.len() {
                let mut other = text.clone();
                other[at] ^= 1;
                assert!(!same_bytes(&text, &other), "{n} {at}");
            }
        }
    }
}
