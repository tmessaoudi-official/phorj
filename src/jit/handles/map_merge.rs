//! `Map.merge` and `Map.union`, for every form their two maps have. What is kept is in the memo table of
//! [`super::maps_ext`].

use super::*;

/// Merge-memo slot — entries `8..16` hold `{a, b, merged_h}` (same mixing discipline).
fn merge_slot(a: i64, b: i64) -> usize {
    8 + ((a ^ (b << 1)).wrapping_mul(UB_SET_HASH_MULT) as u64 >> 61) as usize
}

impl UbCtx {
    /// The merge of any two maps but builders, through the kernel's map. -1: one is a builder.
    fn boxed_merge(&mut self, a: i64, b: i64, union: bool) -> i64 {
        let (Some(ap), Some(bp)) = (self.boxed_map_pairs(a), self.boxed_map_pairs(b)) else {
            return -1;
        };
        let mut out = crate::value::ValueMap::from(ap);
        for (key, value) in bp {
            let kept = match union {
                true => out.contains_key(&key),
                false => Ok(false),
            };
            if kept != Ok(true) && (kept.is_err() || out.insert(key, value).is_err()) {
                return -1;
            }
        }
        self.alloc(Value::Map(std::rc::Rc::new(out)))
    }

    /// The merge of two sealed maps. A sealed one is kept for the next time the same two are merged, and made only
    /// while it leaves a quarter of the arena to the rest; past [`UB_SEALED_SLOTS`] a merge of few pairs is a small
    /// map, made each time. `None`: no room.
    fn sealed_merge(&mut self, a: i64, b: i64, union: bool) -> Option<i64> {
        let bkey = if union { -b } else { b };
        let e = merge_slot(a, bkey) * 3;
        let kept = &self.memo_storage[e..e + 3];
        if kept[..2] == [a, bkey] && kept[2] != 0 {
            return Some(kept[2]);
        }
        // Inline-cache miss ≠ unbuilt: colliding pairs would otherwise EVICT each other and
        // re-seal fresh bump slots every iteration (the arena-exhaustion cliff) — the FULL
        // memo makes an eviction cost one lookup, never a rebuild.
        let h = match self.memo_merge.get(&(a, bkey)) {
            Some(&h) => h,
            None => {
                if let Some(h) = self.small_merge_once_full(a, b, union) {
                    return Some(h);
                }
                if self.sealed_slots > self.cap / 4 * 3 {
                    return None;
                }
                let (an, abase) = flat_map_parts(a);
                let (bn, bbase) = flat_map_parts(b);
                // Merge on CANON words (canon equality ⇔ byte equality — both maps sealed in this ctx).
                let mut merged: Vec<(Vec<u8>, u64, u64, i64)> =
                    (0..an).map(|i| self.flat_pair(abase, i)).collect();
                for i in 0..bn {
                    let (bytes, hash, canon, val) = self.flat_pair(bbase, i);
                    match merged.iter_mut().find(|(_, _, c, _)| *c == canon) {
                        Some(_) if union => {}
                        Some(slot) => slot.3 = val,
                        None => merged.push((bytes, hash, canon, val)),
                    }
                }
                let owned: Vec<(Vec<u8>, u64, i64)> =
                    merged.into_iter().map(|(s, h, _, v)| (s, h, v)).collect();
                let h = seal_flat_entries(self, &owned)?;
                self.memo_merge.insert((a, bkey), h);
                h
            }
        };
        self.memo_storage[e..e + 3].copy_from_slice(&[a, bkey, h]);
        Some(h)
    }

    /// The merge as a sealed map, where both can be sealed and there is room for it.
    fn merge_as_sealed(&mut self, a: i64, b: i64, union: bool) -> Option<i64> {
        if self.sealed_slots > self.cap / 4 * 3 {
            return None;
        }
        let (a, b) = (self.sealed_form(a)?, self.sealed_form(b)?);
        self.sealed_merge(a, b, union)
    }
}

/// `Map.merge(a, b)` — `a`'s entries with `b`'s merged in (shared key keeps `a`'s position,
/// takes `b`'s value; new keys append — the canonical `map_merge` kernel order). Two sealed maps
/// make a sealed one, kept per `(a, b)` pair — a rotating-operand loop pays the build once per
/// distinct pair, then two loads. Of a small map, or once sealed maps took their slots: a small one, a
/// sealed one when it has too many pairs, and with no room for that a boxed `Value::Map`. `-1` = AMB / bad handle (→ code 5, VM redo).
/// Bit 2 of `free_mask` = `Map.union`: `a`'s value stays on a shared key (see the emit arm).
pub(in crate::jit) extern "C" fn rt_u_map_merge(
    ctx: *mut UbCtx,
    a: i64,
    b: i64,
    free_mask: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let union = free_mask & 4 != 0;
    let is_sealed = |m: i64| m & UB_TAG_FLAT_MAP == UB_TAG_FLAT_MAP;
    let small = match is_sealed(a) && is_sealed(b) {
        true => ctx.sealed_merge(a, b, union),
        false => ctx.small_merge(a, b, union),
    };
    let h = small
        .or_else(|| ctx.merge_as_sealed(a, b, union))
        .unwrap_or_else(|| ctx.boxed_merge(a, b, union));
    if h >= 0 && free_mask & 1 != 0 {
        ctx.release(a);
    }
    if h >= 0 && free_mask & 2 != 0 {
        ctx.release(b);
    }
    h
}
