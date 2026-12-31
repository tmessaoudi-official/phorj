//! `String.trimAscii`, `trim`, `trimStart` and `trimEnd` for native code.

use super::*;

/// The four by the kernels of the natives (`which` 0 to 3). The result is a string of its own. `-1` = an operand that
/// is no string, or a full arena (code 5). `free != 0` releases the operand.
pub(in crate::jit) extern "C" fn rt_u_trim(ctx: *mut UbCtx, s: i64, which: i64, free: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    if which == 0 {
        if let Some(text) = ctx.slot_of(s).and_then(trimmed) {
            if let Some(fresh) = ctx.alloc_slot_text(text, 0, 0) {
                if free != 0 {
                    ctx.release_here(s);
                }
                return fresh;
            }
        }
    }
    trim(ctx, s, which, free)
}

/// [`rt_u_trim`] of every text.
#[inline(never)]
fn trim(ctx: &mut UbCtx, s: i64, which: i64, free: i64) -> i64 {
    let Some(text) = ctx.str_text(s) else {
        return -1;
    };
    let cut = match which {
        0 => crate::native::registry_modules::trim_ascii(text),
        1 => text.trim(),
        2 => text.trim_start(),
        3 => text.trim_end(),
        _ => return -1,
    };
    let r = if cut.len() <= crate::phstr::INLINE_CAP {
        let text = SlotText::new(cut.as_bytes());
        match ctx.alloc_slot_text(text, 0, 0) {
            Some(fresh) => fresh,
            None => return -1,
        }
    } else {
        match crate::value::alloc::text(cut) {
            Ok(v) => ctx.keep(v),
            Err(_) => return -1,
        }
    };
    if free != 0 {
        ctx.release(s);
    }
    r
}

impl UbCtx {
    /// The slot `word` names, where that is a string.
    #[inline(always)]
    fn slot_of(&self, word: i64) -> Option<&[u8; UB_SLOT_SIZE]> {
        let at = (word & UB_IDX_MASK) as usize;
        if word & UB_TAG_FLAT_MAP != UB_TAG_SLOT || at >= UB_SLOT_CAP {
            return None;
        }
        self.buf_storage[at * UB_SLOT_SIZE..].first_chunk()
    }
}

/// `trim_ascii` of the text in `slot`, all its bytes at once: one by one they took most of the time. It calls nothing,
/// see [`super::text_search::quick`].
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn trimmed(slot: &[u8; UB_SLOT_SIZE]) -> Option<SlotText> {
    use std::arch::x86_64::{
        __m128i, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_min_epu8, _mm_movemask_epi8, _mm_or_si128,
        _mm_set1_epi8, _mm_setzero_si128, _mm_sub_epi8,
    };
    let len = slot[0] as usize;
    if len > crate::phstr::INLINE_CAP {
        return None;
    }
    // One bit for each of 16 bytes from `at` on: 1 for a space, a zero and 9 to 13.
    let blank = |at: usize| {
        let bytes: &[u8; 16] = slot[at..].first_chunk()?;
        // SAFETY: SSE2 is part of x86_64, and the read is of these 16 bytes.
        Some(unsafe {
            let c = _mm_loadu_si128(bytes.as_ptr().cast::<__m128i>());
            let from_tab = _mm_sub_epi8(c, _mm_set1_epi8(9));
            let control = _mm_cmpeq_epi8(_mm_min_epu8(from_tab, _mm_set1_epi8(4)), from_tab);
            let space = _mm_cmpeq_epi8(c, _mm_set1_epi8(b' ' as i8));
            let zero = _mm_cmpeq_epi8(c, _mm_setzero_si128());
            _mm_movemask_epi8(_mm_or_si128(_mm_or_si128(space, zero), control)) as u32
        })
    };
    let stays = !(blank(1)? | blank(17)? << 16) & ((1 << len) - 1);
    if stays == 0 {
        return Some(SlotText {
            len: 0,
            pieces: [0; 3],
        });
    }
    let from = stays.trailing_zeros() as usize;
    let len = 32 - stays.leading_zeros() as usize - from;
    // 24 bytes from the first one that stays are inside the slot. Those behind the last one become 0.
    let text: &[u8; 24] = slot[1 + from..].first_chunk()?;
    let piece = |k: usize| {
        let word = text[8 * k..].first_chunk().map(|w| u64::from_le_bytes(*w));
        word.map(|w| w & KEPT[len][k])
    };
    Some(SlotText {
        len: len as u8,
        pieces: [piece(0)?, piece(1)?, piece(2)?],
    })
}

/// The bits of the first `len` bytes of three words.
#[cfg(target_arch = "x86_64")]
static KEPT: [[u64; 3]; crate::phstr::INLINE_CAP + 1] = {
    let mut kept = [[0; 3]; crate::phstr::INLINE_CAP + 1];
    let mut len = 0;
    while len < kept.len() {
        let mut at = 0;
        while at < len {
            kept[len][at / 8] |= 0xFF << (8 * (at % 8));
            at += 1;
        }
        len += 1;
    }
    kept
};

#[cfg(not(target_arch = "x86_64"))]
fn trimmed(_: &[u8; UB_SLOT_SIZE]) -> Option<SlotText> {
    None
}

#[cfg(all(test, target_arch = "x86_64"))]
mod tests {
    use super::*;

    /// Every character at both ends of texts of every length, with other bytes behind the text.
    #[test]
    fn answers_as_the_kernel_does() {
        let mut cut = 0;
        for c in (0..0x180).filter_map(char::from_u32) {
            for (before, after) in [(0, 0), (1, 0), (0, 1), (1, 1), (3, 2), (9, 0), (0, 9)] {
                for middle in [
                    "",
                    "x",
                    "x y",
                    " x\t",
                    "é",
                    "abcdefgh",
                    "a b c d e f g h",
                    "\u{85}x\u{A0}",
                ] {
                    let own = |n: usize| c.to_string().repeat(n);
                    let text = own(before) + middle + &own(after);
                    if text.len() > crate::phstr::INLINE_CAP {
                        continue;
                    }
                    for behind in [0, b' ', b'z', 0xFF] {
                        let mut slot = [behind; UB_SLOT_SIZE];
                        slot[0] = text.len() as u8;
                        slot[1..=text.len()].copy_from_slice(text.as_bytes());
                        let want = crate::native::registry_modules::trim_ascii(&text);
                        let got = trimmed(&slot).expect("a short text");
                        assert_eq!(usize::from(got.len), want.len(), "{text:?}");
                        assert_eq!(
                            got.pieces,
                            SlotText::new(want.as_bytes()).pieces,
                            "{text:?}"
                        );
                        cut += usize::from(want.len() < text.len());
                    }
                }
            }
        }
        assert!(cut > 1_000, "{cut}");
    }
}
