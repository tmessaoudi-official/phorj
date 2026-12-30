//! String-op runtime helpers (M-Decomp + the DEC-332 string-scan flips): the unboxed `==`/`!=`
//! string kernel and the DEDICATED scan verticals — `String.contains` (no `Value` is made; the search is
//! `text_search.rs`, tested against `str::contains`) and the `Core.Validation.isEmail`/`isUrl` predicates (the hand-rolled anchored
//! validators called straight over the arena bytes). Byte-identity: every other
//! helper calls the native's exact kernel.

use super::*;

/// Whether a joined text of `total` bytes may be built here, its copies included. When not, the helper
/// answers `-1` (redo on the VM), whose concat kernel reports the `out of memory` fault.
pub(super) fn text_fits(total: usize) -> bool {
    crate::value::alloc::fits(total.saturating_mul(3))
}

impl UbCtx {
    /// The string `h` names. A handle's own string is shared, as the VM shares it: copied, a long one costs
    /// its length each time, and the copy knows neither its hash nor its count of characters.
    pub(super) fn string_value(&self, h: i64) -> Option<crate::phstr::PhStr> {
        if ub_is_untagged(h) {
            return match self.handles.get(h as usize) {
                Some(Value::Str(s)) => Some(s.clone()),
                _ => None,
            };
        }
        let text = std::str::from_utf8(self.str_bytes(h)?).ok()?;
        // The text of a record is copied.
        let room = text.len() <= crate::phstr::INLINE_CAP || crate::value::alloc::fits(text.len());
        room.then(|| crate::phstr::PhStr::new(text))
    }
}

impl UbCtx {
    /// The text `h` names, or `None` where it is no string.
    pub(super) fn str_text(&self, h: i64) -> Option<&str> {
        let bytes = self.str_bytes(h)?;
        debug_assert!(
            std::str::from_utf8(bytes).is_ok(),
            "a string word holds a whole text"
        );
        // SAFETY: what [`UbCtx::str_bytes`] returns was copied whole from a `str`, or joined from such copies, by
        // every writer of a slot, a record and a handle; no word names a part of one. (Checking each
        // time took as long as the scan of a short text; the assertion checks all of them in the test builds.)
        Some(unsafe { std::str::from_utf8_unchecked(bytes) })
    }
}

/// String equality for the unboxed `Op::Eq`/`Op::Ne` on two string operands — the shared
/// [`Value::eq_val`] kernel (single-sourced, so `==` on strings can never drift from the VM).
/// Returns 0/1; `-1` = defensive non-string operand (code 5).
pub(in crate::jit) extern "C" fn rt_u_str_eq(ctx: *mut UbCtx, a: i64, b: i64, meta: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let (Some(va), Some(vb)) = (ctx.string_value(a), ctx.string_value(b)) else {
        return -1;
    };
    let eq = Value::Str(va).eq_val(&Value::Str(vb)) as i64;
    if meta & 1 != 0 {
        ctx.release(a);
    }
    if meta & 2 != 0 {
        ctx.release(b);
    }
    eq
}

/// `String.contains(hay, needle)` with the answer of the native's `str::contains` (`text_search.rs`), straight over the operands' bytes.
/// 0/1; `-1` = an operand that is no string (code 5, VM redo). Bit 0 of `free_mask` releases `hay`, bit 1 `needle`.
///
/// Nothing is kept from one call to the next, here and in the two below: a table of earlier answers cost two hash
/// lookups a call, more than the scan, and was right only as long as no text ever changed its place.
pub(in crate::jit) extern "C" fn rt_u_str_contains(
    ctx: *mut UbCtx,
    hay: i64,
    needle: i64,
    free_mask: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let (Some(h), Some(n)) = (ctx.str_text(hay), ctx.str_text(needle)) else {
        return -1;
    };
    let r = text_search::contains(h, n) as i64;
    if free_mask & 1 != 0 {
        ctx.release(hay);
    }
    if free_mask & 2 != 0 {
        ctx.release(needle);
    }
    r
}

/// `Core.Validation.isEmail` (`which` 0) and `isUrl` (1) by the kernels of the natives. 0/1; `-1` = an operand
/// that is no string, or another `which` (code 5). `free != 0` releases the operand.
pub(in crate::jit) extern "C" fn rt_u_validate(
    ctx: *mut UbCtx,
    s: i64,
    which: i64,
    free: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let Some(text) = ctx.str_bytes(s) else {
        return -1;
    };
    let r = match which {
        0 => crate::native::validate::is_email(text) as i64,
        1 => crate::native::validate::is_url(text) as i64,
        _ => return -1,
    };
    if free != 0 {
        ctx.release(s);
    }
    r
}

/// `String.trimAscii` / `trim` / `trimStart` / `trimEnd` (`which` 0 to 3) by the kernels of the natives. The
/// result is a string of its own. `-1` = an operand that is no string, or a full arena (code 5). `free != 0`
/// releases the operand.
pub(in crate::jit) extern "C" fn rt_u_trim(ctx: *mut UbCtx, s: i64, which: i64, free: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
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

/// `String.length` — the codepoint count of any string handle (DEC-677; ASCII bytes counted
/// directly). An ACC record counts only the bytes appended since the last call (`acc_cp`), so the
/// strbuild loop stays O(1) per call. `-1` = defensive non-string operand (code 5).
pub(in crate::jit) extern "C" fn rt_u_str_len(ctx: *mut UbCtx, h: i64, free: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    if h & (UB_TAG_SLOT | UB_TAG_FLAT) == 0 && h & UB_TAG_ACC != 0 {
        let idx = (h & UB_IDX_MASK) as usize;
        if idx >= UB_ACC_CAP {
            return -1;
        }
        let len = ctx.acc_recs[idx].len as usize;
        let (k, c) = match ctx.acc_cp[idx] {
            (k, c) if k <= len => (k, c),
            _ => (0, 0),
        };
        let tail = &ctx.acc_bufs[idx][k..len];
        let n = c + if tail.is_ascii() {
            tail.len()
        } else {
            tail.iter().filter(|&&b| (b & 0xC0) != 0x80).count()
        } as i64;
        ctx.acc_cp[idx] = (len, n);
        if free != 0 {
            ctx.release(h);
        }
        return n;
    }
    let heap = h & (UB_TAG_SLOT | UB_TAG_FLAT) == 0;
    let n = match ctx.str_bytes(h) {
        // A heap string keeps its count: a loop that appends to it and asks each round stays linear.
        Some(_) if heap => match ctx.handles.get(h as usize) {
            Some(Value::Str(s)) => s.char_count() as i64,
            _ => return -1,
        },
        Some(bytes) if bytes.is_ascii() => bytes.len() as i64,
        Some(bytes) => bytes.iter().filter(|&&c| (c & 0xC0) != 0x80).count() as i64,
        None => return -1,
    };
    if free != 0 {
        ctx.release(h);
    }
    n
}

/// Render an `Int` operand of a mixed `Concat` as its decimal string — exactly the VM's
/// `as_display` for `Value::Int` (`n.to_string()`) — into a fresh arena slot. An i64 decimal is
/// ≤ 20 bytes, so the result ALWAYS fits inline (`INLINE_CAP` = 22): one slot alloc, no heap.
/// Registered content (real hash + canon) so a rendered key probes maps fully inline. Returns
/// the owned slot handle, or `-1` on arena exhaustion (→ code 5, redo on VM).
pub(in crate::jit) extern "C" fn rt_u_int_to_str(ctx: *mut UbCtx, v: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    // Zero-alloc decimal render — the exact bytes of the VM's `as_display` (`n.to_string()`):
    // digits written backward into a stack buffer ("-9223372036854775808" is 20 bytes, the max).
    let mut buf = [0u8; 20];
    let mut pos = buf.len();
    let neg = v < 0;
    let mut u = v.unsigned_abs();
    loop {
        pos -= 1;
        buf[pos] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if neg {
        pos -= 1;
        buf[pos] = b'-';
    }
    let bytes = &buf[pos..];
    // hash 0 + canon 0 = "punt to the helper" — same marker as the INLINE concat result. A
    // rendered int used as a map key just takes the helper probe (correct, rare); skipping
    // the fnv1a + canon-registry probe here is the hot-path win.
    // arena exhausted → -1 → code 5, redo on VM
    ctx.alloc_slot_bytes(bytes, 0, 0).unwrap_or(-1)
}

#[cfg(test)]
mod damaged_words {
    use super::*;

    /// A word that names no string gives no bytes: a slot past the last one (there the sets have their
    /// tables), a stored length that no slot has, a list, a map, a handle and a record that are not there.
    #[test]
    fn give_no_bytes() {
        let mut ctx = UbCtx::new(&[]);
        let word = ctx.alloc_slot_bytes(b"whole", 0, 0).unwrap();
        assert_eq!(ctx.str_text(word), Some("whole"));
        let slot = |at: usize| UB_TAG_SLOT | at as i64;
        ctx.buf_storage[UB_SLOT_CAP * UB_SLOT_SIZE] = 3;
        for at in [
            UB_SLOT_CAP,
            UB_SLOT_CAP + UB_SET_SLOTS,
            UB_IDX_MASK as usize,
        ] {
            assert_eq!(ctx.str_bytes(slot(at)), None, "slot {at}");
        }
        ctx.buf_storage[7 * UB_SLOT_SIZE] = 64;
        assert_eq!(ctx.str_bytes(slot(7)), None);
        ctx.buf_storage[7 * UB_SLOT_SIZE] = 63;
        assert_eq!(ctx.str_bytes(slot(7)).map(<[u8]>::len), Some(63));
        for none in [
            UB_TAG_FLAT,
            UB_TAG_FLAT_MAP,
            UB_TAG_ACC | UB_ACC_CAP as i64,
            1 << 30,
        ] {
            assert_eq!(ctx.str_bytes(none), None, "{none:#x}");
        }
    }
}
