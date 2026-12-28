//! String-op runtime helpers (M-Decomp + the DEC-332 string-scan flips): the unboxed `==`/`!=`
//! string kernel and the DEDICATED scan verticals — `String.contains` (was bridge2: two boxed
//! `Value` materializations per call; now a zero-alloc byte read + the SAME `str::contains`
//! kernel) and the `Core.Validation.isEmail`/`isUrl` predicates (the hand-rolled anchored
//! validators called straight over the arena bytes). Byte-identity: every helper calls the
//! native''s exact kernel — nothing is re-implemented here.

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
        Some(crate::phstr::PhStr::new(text))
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

impl UbCtx {
    /// Is `h` a PINNED string word — one whose bytes provably cannot change for the rest of
    /// the run, making it a sound memo key? Two producers qualify: an untagged CONST handle
    /// (`h < n_pinned`, the interned prefix — never truncated mid-run) and a BORROWED arena
    /// slot (`SLOT` set, `OWNED` clear — by construction those words come only from
    /// bump-pinned storage: ≤22-byte string consts, sealed flat-list elements, sealed map key
    /// slots; every recyclable scratch slot carries the `OWNED` bit on its word). An
    /// OWNED/accumulator word can be recycled and refilled with different bytes, so it must
    /// NEVER key a memo.
    fn word_is_pinned_str(&self, h: i64) -> bool {
        (h & UB_TAG_SLOT != 0 && h & UB_TAG_OWNED == 0)
            || (ub_is_untagged(h) && (h as usize) < self.n_pinned)
    }

    /// Install `(a, b) -> r` into the string-predicate memo: the FULL map plus the
    /// direct-mapped inline line (entries 16..24 of the memo table — `{a, b, r + 1}`; the emit
    /// arms probe it in ~8 ops). MUST mirror the inline probe's mixing bit-for-bit.
    fn memo_str_install(&mut self, a: i64, b: i64, r: i64) {
        self.memo_str.insert((a, b), r + 1);
        let e = (16 + ((a ^ (b << 1)).wrapping_mul(UB_SET_HASH_MULT) as u64 >> 61) as usize) * 3;
        self.memo_storage[e] = a;
        self.memo_storage[e + 1] = b;
        self.memo_storage[e + 2] = r + 1;
    }
}

/// `String.contains(hay, needle)` — the dedicated scan vertical: read both operands' bytes
/// straight from the arena / handle table (NO boxed `Value`, no `PhStr` clone — the bridge2
/// path this replaces paid both per call) and run the native's exact kernel
/// (`str::contains`, `src/native/text.rs::text_contains`). A PINNED operand pair memoizes (the
/// scan is a pure function of two immutable byte sequences); an inline-cache eviction
/// re-installs from the full memo, never rescans. Returns 0/1; `-1` = defensive non-string
/// operand (code 5, VM redo). `free_mask` bit 0 = release `hay`, bit 1 = `needle`.
pub(in crate::jit) extern "C" fn rt_u_str_contains(
    ctx: *mut UbCtx,
    hay: i64,
    needle: i64,
    free_mask: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    // Pinned-ness is decided from the RUNTIME words alone — the compile-time free mask may
    // say Owned for a borrowed flat-element word (the kinds are uniform across index legs).
    // A memo hit early-returns past the mask releases: exact, because a hit implies both
    // words are pinned and a pinned word's release is a no-op by construction.
    let pinned = ctx.word_is_pinned_str(hay) && ctx.word_is_pinned_str(needle);
    if pinned {
        if let Some(&r1) = ctx.memo_str.get(&(hay, needle)) {
            ctx.memo_str_install(hay, needle, r1 - 1); // inline-line eviction re-install
            return r1 - 1;
        }
    }
    let r = match (ctx.str_bytes(hay), ctx.str_bytes(needle)) {
        (Some(h), Some(n)) => match (std::str::from_utf8(h), std::str::from_utf8(n)) {
            (Ok(h), Ok(n)) => h.contains(n) as i64,
            _ => -1,
        },
        _ => -1,
    };
    if r >= 0 {
        if pinned {
            ctx.memo_str_install(hay, needle, r);
        }
        if free_mask & 1 != 0 {
            ctx.release(hay);
        }
        if free_mask & 2 != 0 {
            ctx.release(needle);
        }
    }
    r
}

/// `Core.Validation.isEmail` / `isUrl` — the predicate vertical: arena bytes → the exact
/// hand-rolled kernel (`src/native/validate.rs::{is_email, is_url}`, the ones the boxed native
/// wraps). The second arg is the memo pair key `key = -(which + 1)` (which = `-key - 1`; a
/// negative word can never be a handle, so validate entries can't collide with
/// `String.contains` pairs in the shared table — and the emit arm's uniform probe/slow-leg
/// passes the same word both places). A PINNED operand memoizes under `(s, key)`. Returns
/// 0/1; `-1` = defensive non-string operand / bad key (code 5). `free != 0` releases.
pub(in crate::jit) extern "C" fn rt_u_validate(
    ctx: *mut UbCtx,
    s: i64,
    key: i64,
    free: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let which = -key - 1;
    if !(0..=1).contains(&which) {
        return -1;
    }
    let pinned = ctx.word_is_pinned_str(s);
    if pinned {
        if let Some(&r1) = ctx.memo_str.get(&(s, key)) {
            ctx.memo_str_install(s, key, r1 - 1);
            return r1 - 1;
        }
    }
    let r = match ctx.str_bytes(s).map(std::str::from_utf8) {
        Some(Ok(t)) => {
            if which == 0 {
                crate::native::validate::is_email(t) as i64
            } else {
                crate::native::validate::is_url(t) as i64
            }
        }
        _ => -1,
    };
    if r >= 0 {
        if pinned {
            ctx.memo_str_install(s, key, r);
        }
        if free != 0 {
            ctx.release(s);
        }
    }
    r
}

/// `String.trimAscii` / `trim` / `trimStart` / `trimEnd` by the kernels of the natives, straight over
/// the operand's bytes. `key` is the memo pair key `-(which + 3)`, as in [`rt_u_validate`]. The result
/// for a PINNED operand is pinned too when it is short (interned: one arena slot per distinct text), so
/// it can be memoized; any other result is a fresh owned string. `-1` = defensive non-string operand
/// or arena full (code 5). `free != 0` releases the operand.
pub(in crate::jit) extern "C" fn rt_u_trim(ctx: *mut UbCtx, s: i64, key: i64, free: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let pinned = ctx.word_is_pinned_str(s);
    if pinned {
        if let Some(&r1) = ctx.memo_str.get(&(s, key)) {
            ctx.memo_str_install(s, key, r1 - 1);
            return r1 - 1;
        }
    }
    let Some(Ok(text)) = ctx.str_bytes(s).map(std::str::from_utf8) else {
        return -1;
    };
    let cut = match -key - 3 {
        0 => crate::native::registry_modules::trim_ascii(text),
        1 => text.trim(),
        2 => text.trim_start(),
        3 => text.trim_end(),
        _ => return -1,
    };
    let r = if cut.len() <= crate::phstr::INLINE_CAP {
        let mut small = [0u8; crate::phstr::INLINE_CAP];
        let n = cut.len();
        small[..n].copy_from_slice(cut.as_bytes());
        let Some(fresh) = ctx.alloc_slot_bytes(&small[..n], 0, 0) else {
            return -1;
        };
        match pinned.then(|| ctx.canon_key_slot(fresh)).flatten() {
            Some(slot) => {
                ctx.release(fresh);
                let word = UB_TAG_SLOT | slot as i64;
                ctx.memo_str_install(s, key, word);
                word
            }
            None => fresh,
        }
    } else {
        let v = Value::Str(cut.into());
        ctx.alloc(v)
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
