//! The join helpers behind an interpolation (`Op::Concat(n)`): into a new string
//! ([`rt_u_concat_mix`]) and onto an accumulator ([`rt_u_acc_append_mix`]). Split out of
//! `handles/mod.rs` (Invariant 13).

use super::*;

/// The decimal digits of `v` (the bytes of `Value::Int`'s `as_display`), written at the end of `buf`.
fn decimal_bytes(v: i64, buf: &mut [u8; 20]) -> &[u8] {
    let mut pos = buf.len();
    let mut u = v.unsigned_abs();
    loop {
        pos -= 1;
        buf[pos] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if v < 0 {
        pos -= 1;
        buf[pos] = b'-';
    }
    &buf[pos..]
}

/// FUSED mixed-interpolation concat (`Concat(n)`, n ≤ 6, any mix of string handles and raw
/// ints): ONE call renders every `Int` part (zero-alloc stack render — the exact `as_display`
/// bytes) and joins all parts in source order, with NO intermediate slots (the pairwise fold
/// this replaces allocated + copied + freed a slot per merge). `kmask` bit j = part j is a raw
/// `Int` (else a string handle); `fmask` bit j = consume part j's handle (`Int` parts ignore
/// it). Result: an inline-short slot or a heap handle; `-1` = bad handle / arena exhausted
/// (→ code 5, redo on VM).
#[allow(clippy::too_many_arguments)] // fixed extern "C" shape: 6 part registers + masks
pub(in crate::jit) extern "C" fn rt_u_concat_mix(
    ctx: *mut UbCtx,
    n: i64,
    kmask: i64,
    fmask: i64,
    p0: i64,
    p1: i64,
    p2: i64,
    p3: i64,
    p4: i64,
    p5: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let parts = [p0, p1, p2, p3, p4, p5];
    let n = n as usize;
    debug_assert!(n <= 6);
    // Render/collect every part into ONE stack buffer (source order — the VM's `as_display`
    // walk): 6 parts × (≤22B short string | ≤20B int digits) ≤ 132 < 160, so the hot path is
    // ZERO-alloc. Long (heap) string parts overflow to a heap join — the cold path.
    let mut small = [0u8; 160];
    let mut slen = 0usize;
    let mut overflow: Option<Vec<u8>> = None;
    for (j, &pv) in parts.iter().enumerate().take(n) {
        let mut ibuf = [0u8; 20];
        let piece: &[u8] = if kmask & (1 << j) != 0 {
            decimal_bytes(pv, &mut ibuf)
        } else {
            match ctx.str_bytes(pv) {
                Some(bytes) => bytes,
                None => return -1,
            }
        };
        if !text_fits(slen + overflow.as_ref().map_or(0, Vec::len) + piece.len()) {
            return -1;
        }
        match &mut overflow {
            Some(v) => v.extend_from_slice(piece),
            None if slen + piece.len() <= small.len() => {
                small[slen..slen + piece.len()].copy_from_slice(piece);
                slen += piece.len();
            }
            None => {
                let mut v = Vec::with_capacity(slen + piece.len() + 64);
                v.extend_from_slice(&small[..slen]);
                v.extend_from_slice(piece);
                overflow = Some(v);
            }
        }
    }
    let joined: &[u8] = match &overflow {
        Some(v) => v,
        None => &small[..slen],
    };
    let res = if joined.len() <= crate::phstr::INLINE_CAP {
        // hash 0 + canon 0 = "punt to the helper" — same marker as the INLINE concat result;
        // skipping the fnv1a + canon-registry probe is the hot-path win (a joined string used
        // as a map key takes the helper probe — correct, rare).
        match ctx.alloc_slot_bytes(joined, 0, 0) {
            Some(h) => h,
            None => return -1, // arena exhausted → redo on VM
        }
    } else {
        // Valid UTF-8 by construction (handle parts are valid, digit bytes are ASCII).
        let Ok(s) = std::str::from_utf8(joined) else {
            return -1;
        };
        let v = Value::Str(crate::phstr::PhStr::new(s));
        ctx.alloc(v)
    };
    for (j, &pv) in parts.iter().enumerate().take(n) {
        if kmask & (1 << j) == 0 && fmask & (1 << j) != 0 {
            ctx.release(pv);
        }
    }
    res
}

/// `s = s + "…{n}…"`: the parts of the interpolation go straight onto the accumulator `acc`
/// (PERF-LOSS-STRAPPEND: joining them first cost a heap string, its handle and a second copy per
/// append). The masks and parts are [`rt_u_concat_mix`]'s. `acc` is consumed; the result is the
/// accumulator. `-1` = bad handle or arena full (→ code 5, redo on VM).
#[allow(clippy::too_many_arguments)] // the C ABI of one call site
pub(in crate::jit) extern "C" fn rt_u_acc_append_mix(
    ctx_ptr: *mut UbCtx,
    acc: i64,
    n: i64,
    kmask: i64,
    fmask: i64,
    p0: i64,
    p1: i64,
    p2: i64,
    p3: i64,
    p4: i64,
    p5: i64,
) -> i64 {
    if acc & UB_TAG_ACC == 0 {
        // The first append: join, then let `rt_u_acc_append` turn `acc` into a record.
        let piece = rt_u_concat_mix(ctx_ptr, n, kmask, fmask, p0, p1, p2, p3, p4, p5);
        if piece < 0 {
            return -1;
        }
        return rt_u_acc_append(ctx_ptr, acc, piece, 0b11);
    }
    let ctx = unsafe { &mut *ctx_ptr };
    let idx = (acc & UB_IDX_MASK) as usize;
    if idx >= UB_ACC_CAP {
        return -1;
    }
    let parts = [p0, p1, p2, p3, p4, p5];
    let parts = &parts[..n as usize];
    if parts.contains(&acc) {
        return -1; // an accumulator site never reads its own accumulator
    }
    let is_int = |j: usize| kmask & (1 << j) != 0;
    // The buffer is out of the context while the parts are read from it.
    let mut buf = std::mem::take(&mut ctx.acc_bufs[idx]);
    let mut len = Some(ctx.acc_recs[idx].len as usize);
    for (j, &p) in parts.iter().enumerate() {
        let mut digits = [0u8; 20];
        let bytes = if is_int(j) {
            Some(decimal_bytes(p, &mut digits))
        } else {
            ctx.str_bytes(p)
        };
        len = len.zip(bytes).and_then(|(len, bytes)| {
            let end = len + bytes.len();
            if end + UB_ACC_SLACK > buf.len() {
                if !text_fits(end) {
                    return None;
                }
                buf.resize((end * 2).max(64) + UB_ACC_SLACK, 0);
            }
            buf[len..end].copy_from_slice(bytes);
            Some(end)
        });
    }
    let rec = &mut ctx.acc_recs[idx];
    rec.ptr = buf.as_mut_ptr();
    rec.cap = (buf.len() - UB_ACC_SLACK) as u64;
    ctx.acc_bufs[idx] = buf;
    let Some(len) = len else {
        return -1;
    };
    rec.len = len as u64;
    for (j, &p) in parts.iter().enumerate() {
        if !is_int(j) && fmask & (1 << j) != 0 {
            ctx.release(p);
        }
    }
    acc
}

/// What [`rt_u_acc_open`] gives back, in two registers (the ABI note is at [`UbMapGetRet`]).
#[repr(C)]
pub(in crate::jit) struct UbOpened {
    /// The string's word, `-1` = bad handle or no room (→ code 5, redo on VM).
    pub(in crate::jit) word: i64,
    /// Its length in bytes.
    pub(in crate::jit) len: i64,
}

/// The string `a` as one that can be appended to in place and cut back: a record or, with none free, a
/// heap string of its own. One that already is such a string is given back as it is: copying it again each
/// round would make a loop of appends quadratic. `keep` = 0 consumes `a`.
pub(in crate::jit) extern "C" fn rt_u_acc_open(ctx: *mut UbCtx, a: i64, keep: i64) -> UbOpened {
    let ctx = unsafe { &mut *ctx };
    let bad = UbOpened { word: -1, len: 0 };
    let Some(len) = ctx.str_bytes(a).map(<[u8]>::len) else {
        return bad;
    };
    let record = ctx.acc_take_record();
    // Appending nothing succeeds only on a heap string that nothing else holds.
    if record.is_none() && keep == 0 && ctx.try_append_in_place(a, &[]) {
        let len = len as i64;
        return UbOpened { word: a, len };
    }
    let copy = ctx.str_bytes(a).filter(|_| text_fits(len));
    let Some(Ok(text)) = copy.map(|bytes| String::from_utf8(bytes.to_vec())) else {
        ctx.acc_free.extend(record.map(|idx| idx as u32)); // put the record back
        return bad;
    };
    let word = match record {
        Some(idx) => {
            ctx.acc_grow_to(idx, len.max(64));
            ctx.acc_recs[idx].len = 0;
            ctx.acc_push(idx, text.as_bytes());
            UB_TAG_ACC | idx as i64
        }
        None => ctx.alloc(Value::Str(crate::phstr::PhStr::heap(text))),
    };
    if keep == 0 {
        ctx.release(a);
    }
    let len = len as i64;
    UbOpened { word, len }
}

/// A throw left a chain of appends to `word`, which [`rt_u_acc_open`] opened at `len` bytes: back to them.
pub(in crate::jit) extern "C" fn rt_u_acc_undo(ctx: *mut UbCtx, word: i64, len: i64) {
    let ctx = unsafe { &mut *ctx };
    let idx = (word & UB_IDX_MASK) as usize;
    if word & UB_TAG_ACC != 0 {
        if let Some(rec) = ctx.acc_recs.get_mut(idx) {
            rec.len = rec.len.min(len as u64);
        }
    } else if let Some(Value::Str(s)) = ctx.handles.get_mut(word as usize) {
        s.truncate_in_place(len as usize);
    }
}
