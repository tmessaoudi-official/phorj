//! Looking for the bytes that end a plain run of text, eight at a time.

const ONES: u64 = 0x0101_0101_0101_0101;
const HIGH: u64 = ONES << 7;

/// The high bit of each byte of `word` that is `byte`. A bit above the lowest one that is set may be wrong.
#[inline(always)]
pub(crate) const fn is(word: u64, byte: u8) -> u64 {
    let diff = word ^ (ONES * byte as u64);
    diff.wrapping_sub(ONES) & !diff & HIGH
}

/// As [`is`], for a quote, a backslash and the control characters: what no JSON string holds as it is.
#[inline(always)]
#[cfg(any(feature = "json", test))]
pub(crate) const fn special(word: u64) -> u64 {
    let control = word.wrapping_sub(ONES * 0x20) & !word & HIGH;
    is(word, b'"') | is(word, b'\\') | control
}

/// As [`is`], for the bytes of characters that are not ASCII; every bit is right.
#[inline(always)]
#[cfg(any(feature = "json", test))]
pub(crate) const fn high(word: u64) -> u64 {
    word & HIGH
}

/// Where `hits` first finds a byte in `text`. It must find no space.
#[inline(always)]
pub(crate) fn first(text: &[u8], hits: impl Fn(u64) -> u64) -> Option<usize> {
    let at = |hit: u64| hit.trailing_zeros() as usize / 8; // the lowest is always right
    let (words, rest) = text.as_chunks::<8>();
    for (i, word) in words.iter().enumerate() {
        let hit = hits(u64::from_le_bytes(*word));
        if hit != 0 {
            return Some(i * 8 + at(hit));
        }
    }
    if rest.is_empty() {
        return None;
    }
    // The last eight bytes again: those that were seen are no hits.
    if let Some(last) = text.last_chunk::<8>() {
        let hit = hits(u64::from_le_bytes(*last));
        return (hit != 0).then(|| text.len() - 8 + at(hit));
    }
    let mut word = [b' '; 8];
    if let (Some(from), Some(to)) = (text.first_chunk::<4>(), text.last_chunk::<4>()) {
        word[..4].copy_from_slice(from);
        word[4..].copy_from_slice(to);
        let hit = hits(u64::from_le_bytes(word));
        let i = at(hit);
        return (hit != 0).then(|| if i < 4 { i } else { text.len() + i - 8 });
    }
    for (to, from) in word.iter_mut().zip(text) {
        *to = *from;
    }
    let hit = hits(u64::from_le_bytes(word));
    (hit != 0).then(|| at(hit))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every length, every place of the byte that ends the run, every byte: the answer is that of a plain loop.
    #[test]
    fn the_first_byte_is_found_wherever_it_is() {
        let slow = |text: &[u8]| {
            text.iter()
                .position(|b| *b < 0x20 || matches!(b, b'"' | b'\\'))
        };
        for len in 0..40 {
            for place in 0..len {
                for byte in 0..=255 {
                    for around in [b'a', 0x21, 0x5D, 0x7F, 0x80, 0xFF] {
                        let mut text = vec![around; len];
                        text[place] = byte;
                        assert_eq!(first(&text, special), slow(&text), "{text:?}");
                        text[len - 1] = b'"'; // a second one behind it
                        assert_eq!(first(&text, special), slow(&text), "{text:?}");
                    }
                }
            }
            let mut text = vec![b'a'; len];
            assert_eq!(first(&text, |w| high(w) | is(w, b'/')), None);
            for (byte, place) in (0..len).flat_map(|p| [(b'/', p), (0x80, p), (0xE2, p)]) {
                text[place] = byte;
                assert_eq!(first(&text, |w| high(w) | is(w, b'/')), Some(place));
                text[place] = b'a';
            }
        }
    }
}
