//! Map MATERIALIZATION helpers — the DEC-332 mapkeys/mapvalues/mapmerge flips. A sealed FLAT
//! map is IMMUTABLE and bump-pinned for the whole run, so `Map.keys` / `Map.values` / `Map.merge`
//! over it are pure functions of the handle word(s): each helper MEMOIZES its result in the
//! JIT-visible memo table (`UbCtx::memo_base`, probed INLINE by the emit arms — a steady-state
//! call never re-enters Rust). Results are builder RECORDS (`ACL[|ACLS]|SHARED`) or fresh sealed
//! flat maps, once per operand while a record is free for it. Where the operands are new in every round, the sealed maps take a share of the
//! arena, and then a list or a small map is made that its owner frees ([`UbCtx::small_list`],
//! [`UbCtx::small_merge`]). The `SHARED`
//! tag (bit 55) marks a record the MEMO owns: consumer releases no-op (`UbCtx::release` gate) and
//! the in-place append paths copy instead of extending (see `rt_u_list_acc_append`) — a memoized
//! record is immutable to everyone but the memo. Non-flat receivers (untagged boxed maps) take
//! the canonical boxed path un-memoized; a MUTABLE builder map (`AMB`) returns `-1` → code 5, the
//! byte-identical VM redo (disclosed: builder maps don't take these verticals).

use super::*;

/// Direct-mapped memo slot (entry index, 3 words each) for a flat-map handle — entries `0..8`
/// hold `{map, keys_h, values_h}`. FIBONACCI-mixed top-3-bits index (adjacent seal bases must
/// spread — a plain low-bit index made rotating pairs evict each other every iteration, the
/// rebuild-per-iteration arena cliff). Collisions only EVICT (the evicted SHARED record is left
/// pinned — never recycled, its live handles stay valid); correctness never depends on a hit.
/// MUST mirror the inline probe in `emit_unboxed/verticals_map.rs` bit-for-bit.
fn memo_slot(map: i64) -> usize {
    (map.wrapping_mul(UB_SET_HASH_MULT) as u64 >> 61) as usize
}

/// A table by the words of this run's maps: no input picks those, so one multiplication spreads them.
pub(super) type ByWord<V> =
    std::collections::HashMap<i64, V, std::hash::BuildHasherDefault<WordHasher>>;

#[derive(Default)]
pub(super) struct WordHasher(u64);

impl std::hash::Hasher for WordHasher {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_i64(i64::from(*b));
        }
    }
    fn write_i64(&mut self, word: i64) {
        let h = (self.0 as i64 ^ word).wrapping_mul(UB_SET_HASH_MULT) as u64;
        self.0 = h ^ (h >> 32); // the table reads the low bits too
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Decode a FLAT map handle into `(pair count, base slot)`.
pub(super) fn flat_map_parts(map: i64) -> (usize, usize) {
    (
        ((map >> UB_MAP_CNT_SHIFT) & 0xFFF) as usize,
        (map & UB_IDX_MASK) as usize,
    )
}

impl UbCtx {
    /// Read flat-map pair `i` as raw parts: key `(bytes, fnv hash, canon word)` + the value.
    /// Canon words are nonzero by seal construction and canon equality ⇔ byte equality (the
    /// interned-registry invariant) — merge matches keys by ONE canon compare.
    pub(super) fn flat_pair(&self, base: usize, i: usize) -> (Vec<u8>, u64, u64, i64) {
        let koff = (base + 2 * i) * UB_SLOT_SIZE;
        let len = self.buf_storage[koff] as usize;
        let bytes = self.buf_storage[koff + 1..koff + 1 + len].to_vec();
        let hash = self.word_at(koff + UB_SLOT_HASH_OFF) as u64;
        let canon = self.word_at(koff + UB_SLOT_CANON_OFF) as u64;
        (bytes, hash, canon, self.word_at(koff + UB_SLOT_SIZE))
    }

    /// The pairs of any NON-builder map handle as boxed values (flat decode / untagged clone),
    /// insertion order — the boxed fallback legs' input. `None` = AMB builder / bad handle.
    pub(super) fn boxed_map_pairs(&self, h: i64) -> Option<Vec<(crate::value::HKey, Value)>> {
        if h & UB_TAG_FLAT_MAP == UB_TAG_FLAT_MAP {
            let (n, base) = flat_map_parts(h);
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                let (bytes, _, _, val) = self.flat_pair(base, i);
                let s = std::str::from_utf8(&bytes).ok()?;
                out.push((
                    crate::value::HKey::Str(crate::phstr::PhStr::new(s)),
                    Value::Int(val),
                ));
            }
            return Some(out);
        }
        match self.handles.get(h as usize) {
            Some(Value::Map(m)) if ub_is_untagged(h) => {
                crate::value::alloc::collect(m.len(), 0, m.iter().cloned()).ok()
            }
            _ => self.small_values(h),
        }
    }

    /// `map[key] = value` for a boxed map, in place: a map that is written has one owner. `None`: another map, or one
    /// of the program's constants.
    pub(super) fn boxed_set(&mut self, map: i64, key: i64, value: i64) -> Option<i64> {
        let at = usize::try_from(map)
            .ok()
            .filter(|at| *at >= self.n_pinned)?;
        if !matches!(self.handles.get(at), Some(Value::Map(_))) {
            return None;
        }
        let key = crate::value::HKey::Str(self.string_value(key)?);
        let Some(Value::Map(m)) = self.handles.get_mut(at) else {
            return None;
        };
        let m = crate::value::alloc::own(m).ok()?;
        m.insert(key, Value::Int(value)).ok()?;
        Some(map)
    }

    /// A record for a memo to keep. The memos take half of the records at most: the rest are for lists in use.
    fn take_memo_record(&mut self, need: usize) -> Option<usize> {
        if self.memo_records == UB_ACC_CAP / 2 {
            return None;
        }
        let idx = self.acc_take_record(need)?;
        self.memo_records += 1;
        Some(idx)
    }

    /// The keys, or the values, of a map that no memo keeps a list for; `free` != 0 consumes it. -1: a builder.
    #[inline(never)]
    fn new_map_list(&mut self, map: i64, keys: bool, free: i64) -> i64 {
        #[cfg(test)]
        loop_ext::SLOW_CALLS.with(|n| n.set(n.get() + 1));
        let list = self.small_list(map, keys).or_else(|| {
            let pairs = self.boxed_map_pairs(map)?;
            let mut list = crate::value::alloc::vec(pairs.len()).ok()?;
            list.extend(pairs.into_iter().map(|(k, v)| match keys {
                true => k.to_value(),
                false => v,
            }));
            Some(self.alloc(Value::List(std::rc::Rc::new(list))))
        });
        if list.is_some() && free != 0 {
            self.release(map);
        }
        list.unwrap_or(-1)
    }
}

/// Write `owned` entries (`(key bytes ≤ 22, fnv hash, int value)`, already DEDUPED, insertion
/// order) as a fresh SEALED flat map: `2n` pair slots + the packed open-addressed bucket table
/// (the [`rt_u_map_seal`] layout, extracted so `Map.merge` shares the exact writer). `None` =
/// count/arena guard failed (caller falls back to a boxed map).
pub(in crate::jit) fn seal_flat_entries(
    ctx: &mut UbCtx,
    owned: &[(Vec<u8>, u64, i64)],
) -> Option<i64> {
    let n = owned.len() as i64;
    // Bucket-table sizing: load factor ≤ 1/2, minimum 4 buckets (an empty map still terminates
    // its probe on an empty bucket). The table lives in the slots right after the 2n pairs.
    // PACKED entries: each bucket is 16 bytes `{canon: u64, value: i64}` (canon 0 = empty).
    let tsize = usize::max(4, (2 * n as usize).next_power_of_two());
    let tslots = (tsize * 16).div_ceil(UB_SLOT_SIZE) as u64; // 16-byte entries / 64-byte slots
    if n >= 1 << 12 || ctx.bump + 2 * n as u64 + tslots > ctx.cap {
        return None;
    }
    let base = ctx.bump as i64;
    let mut table = vec![(0u64, 0i64); tsize];
    for (bytes, hash, val) in owned.iter() {
        // Key slot: len + bytes + ZERO tail (the inline probe's whole-word compares) + hash +
        // canon (adopt-or-register — a flat key slot is bump-pinned, registry-safe).
        let kslot = ctx.bump as usize;
        let koff = kslot * UB_SLOT_SIZE;
        ctx.buf_storage[koff] = bytes.len() as u8;
        ctx.buf_storage[koff + 1..koff + 1 + bytes.len()].copy_from_slice(bytes);
        ctx.buf_storage[koff + 1 + bytes.len()..koff + UB_SLOT_HASH_OFF].fill(0);
        ctx.buf_storage[koff + UB_SLOT_HASH_OFF..koff + UB_SLOT_HASH_OFF + 8]
            .copy_from_slice(&hash.to_le_bytes());
        let canon1 = ctx.canon_for(bytes, kslot);
        ctx.buf_storage[koff + UB_SLOT_CANON_OFF..koff + UB_SLOT_CANON_OFF + 8]
            .copy_from_slice(&canon1.to_le_bytes());
        // Value slot: the raw i64, LE, bytes 0..8 (the rest is never read).
        let voff = koff + UB_SLOT_SIZE;
        ctx.buf_storage[voff..voff + 8].copy_from_slice(&val.to_le_bytes());
        ctx.bump += 2;
        // Open-addressed insert (keys are already deduped — every insert finds a hole; canons
        // are distinct because canon equality ⇔ byte equality, and never 0).
        let mut t = (*hash as usize) & (tsize - 1);
        while table[t].0 != 0 {
            t = (t + 1) & (tsize - 1);
        }
        table[t] = (canon1, *val);
    }
    let toff = ctx.bump as usize * UB_SLOT_SIZE;
    for (i, (c, v)) in table.iter().enumerate() {
        ctx.buf_storage[toff + 16 * i..toff + 16 * i + 8].copy_from_slice(&c.to_le_bytes());
        ctx.buf_storage[toff + 16 * i + 8..toff + 16 * i + 16].copy_from_slice(&v.to_le_bytes());
    }
    ctx.bump += tslots;
    ctx.sealed_slots += 2 * n as u64 + tslots;
    let log2 = tsize.trailing_zeros() as i64;
    Some(UB_TAG_FLAT_MAP | (n << UB_MAP_CNT_SHIFT) | (log2 << UB_MAP_LOG_SHIFT) | base)
}

/// `Map.keys` — a FLAT receiver materializes as a SHARED `ACL|ACLS` record of BORROWED key-slot
/// handles (zero copies — the words point straight at the map's bump-pinned key slots), memoized
/// per map handle; a boxed receiver takes the canonical clone path (untagged list, un-memoized).
/// `-1` = AMB builder / bad handle (→ code 5, byte-identical VM redo).
pub(in crate::jit) extern "C" fn rt_u_map_keys(ctx: *mut UbCtx, map: i64, free_map: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    if map & UB_TAG_FLAT_MAP == UB_TAG_FLAT_MAP {
        let e = memo_slot(map) * 3;
        if ctx.memo_storage[e] == map && ctx.memo_storage[e + 1] != 0 {
            return ctx.memo_storage[e + 1];
        }
        // Inline-cache miss ≠ unbuilt: the FULL memo may already hold it (a direct-mapped
        // eviction) — re-install into the cache line, never rebuild.
        if let Some(&(kh, vh)) = ctx.memo_kv.get(&map) {
            if kh != 0 {
                ctx.memo_storage[e] = map;
                ctx.memo_storage[e + 1] = kh;
                ctx.memo_storage[e + 2] = vh;
                return kh;
            }
        }
        let (n, base) = flat_map_parts(map);
        if let Some(idx) = ctx.take_memo_record(n * 8) {
            ctx.acc_recs[idx].len = 0;
            for i in 0..n {
                let w = UB_TAG_SLOT | (base + 2 * i) as i64; // borrowed: bump-pinned key slot
                ctx.acc_push(idx, &w.to_le_bytes());
            }
            let h = UB_TAG_ACL | UB_TAG_ACLS | UB_TAG_SHARED | idx as i64;
            let vh = ctx.memo_kv.entry(map).or_insert((0, 0));
            vh.0 = h;
            let vh1 = vh.1;
            ctx.memo_storage[e] = map;
            ctx.memo_storage[e + 1] = h;
            ctx.memo_storage[e + 2] = vh1; // the twin's word, if already built
            return h;
        }
    }
    ctx.new_map_list(map, true, free_map)
}

/// `Map.values` — the int twin of [`rt_u_map_keys`]: a SHARED `ACL` record of the raw `i64`
/// values (copied out of the value slots), memoized in the same entry's third word.
pub(in crate::jit) extern "C" fn rt_u_map_values(ctx: *mut UbCtx, map: i64, free_map: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    if map & UB_TAG_FLAT_MAP == UB_TAG_FLAT_MAP {
        let e = memo_slot(map) * 3;
        if ctx.memo_storage[e] == map && ctx.memo_storage[e + 2] != 0 {
            return ctx.memo_storage[e + 2];
        }
        if let Some(&(kh, vh)) = ctx.memo_kv.get(&map) {
            if vh != 0 {
                ctx.memo_storage[e] = map;
                ctx.memo_storage[e + 1] = kh;
                ctx.memo_storage[e + 2] = vh;
                return vh;
            }
        }
        let (n, base) = flat_map_parts(map);
        if let Some(idx) = ctx.take_memo_record(n * 8) {
            ctx.acc_recs[idx].len = 0;
            for i in 0..n {
                let voff = (base + 2 * i + 1) * UB_SLOT_SIZE;
                let v = &ctx.buf_storage[voff..voff + 8].to_vec();
                ctx.acc_push(idx, v);
            }
            let h = UB_TAG_ACL | UB_TAG_SHARED | idx as i64;
            let kv = ctx.memo_kv.entry(map).or_insert((0, 0));
            kv.1 = h;
            let kh = kv.0;
            ctx.memo_storage[e] = map;
            ctx.memo_storage[e + 1] = kh; // the twin's word, if already built
            ctx.memo_storage[e + 2] = h;
            return h;
        }
    }
    // AMB builder record (a `Map.map`/`Map.filter` result or a live mapinsert builder): walk the
    // RANKS (insertion order), probe the table per canon for the value. UN-memoized (the record
    // is mutable/recycled — memoizing it would alias a dead buffer); the output is a fresh
    // recycled ACL builder, so a per-iteration `Map.values(mapped)` costs no arena growth.
    if map & UB_TAG_AMB != 0 {
        let idx = (map & UB_IDX_MASK) as usize;
        if idx >= UB_ACC_CAP {
            return -1;
        }
        let mut w8 = [0u8; 8];
        w8.copy_from_slice(&ctx.acc_bufs[idx][0..8]);
        let tsize = 1usize << u64::from_le_bytes(w8);
        w8.copy_from_slice(&ctx.acc_bufs[idx][8..16]);
        let count = u64::from_le_bytes(w8) as usize;
        let mut vals = Vec::with_capacity(count);
        for i in 0..count {
            let roff = 16 + tsize * 16 + i * 8;
            w8.copy_from_slice(&ctx.acc_bufs[idx][roff..roff + 8]);
            let canon = u64::from_le_bytes(w8);
            let hoff = (canon as usize - 1) * UB_SLOT_SIZE + UB_SLOT_HASH_OFF;
            w8.copy_from_slice(&ctx.buf_storage[hoff..hoff + 8]);
            let hash = u64::from_le_bytes(w8);
            let mut t = (hash as usize) & (tsize - 1);
            loop {
                let eoff = 16 + t * 16;
                w8.copy_from_slice(&ctx.acc_bufs[idx][eoff..eoff + 8]);
                let ec = u64::from_le_bytes(w8);
                if ec == canon {
                    w8.copy_from_slice(&ctx.acc_bufs[idx][eoff + 8..eoff + 16]);
                    vals.push(i64::from_le_bytes(w8));
                    break;
                }
                if ec == 0 {
                    return -1; // defensive — a rank without a table entry
                }
                t = (t + 1) & (tsize - 1);
            }
        }
        if let Some(out_idx) = ctx.acc_take_record(count * 8) {
            ctx.acc_recs[out_idx].len = 0;
            for v in &vals {
                ctx.acc_push(out_idx, &v.to_le_bytes());
            }
            if free_map != 0 {
                ctx.release(map);
            }
            return UB_TAG_ACL | out_idx as i64;
        }
        let h = ctx.alloc(Value::List(std::rc::Rc::new(
            vals.into_iter().map(Value::Int).collect(),
        )));
        if free_map != 0 {
            ctx.release(map);
        }
        return h;
    }
    ctx.new_map_list(map, false, free_map)
}

/// `Map.map`/`Map.filter` output seed (the DEC-332 mapfilter/mapmap flips): take an AMB builder
/// record sized for `n` entries (the parent flat map's pair count — survivors never exceed it),
/// zero the table, count = 0. Table sizing mirrors [`rt_u_map_builder_set`]'s convert leg
/// (`max(16, (2(n+1)).next_pow2)` — load ≤ 1/2 with one-set headroom), so a later `m[k] = v`
/// onto the result extends it through the SAME layout. A fresh record per loop iteration is
/// RECYCLED by the consumer's release — never sealed, so it takes no arena slots
/// (the mapmerge bring-up cliff, avoided by construction here). `-1` = record pool exhausted
/// (→ code 5, byte-identical VM redo).
pub(in crate::jit) extern "C" fn rt_u_map_ext_new(ctx: *mut UbCtx, n: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    if !(0..1 << 12).contains(&n) {
        return -1;
    }
    let tsize = usize::max(16, (2 * (n as usize + 1)).next_power_of_two());
    let Some(idx) = ctx.acc_take_record(16 + tsize * 16 + n as usize * 8) else {
        return -1;
    };
    let lg = tsize.trailing_zeros() as u64;
    ctx.acc_bufs[idx][0..8].copy_from_slice(&lg.to_le_bytes());
    ctx.acc_bufs[idx][8..16].copy_from_slice(&0u64.to_le_bytes());
    ctx.acc_bufs[idx][16..16 + tsize * 16].fill(0);
    ctx.acc_recs[idx].len = (16 + tsize * 16) as u64;
    UB_TAG_AMB | idx as i64
}

/// Append pair `(parent key slot, val)` to an [`rt_u_map_ext_new`] record: canon + hash are READ
/// from the parent's bump-pinned key slot (the seal already adopt-or-registered them — no
/// interning, no hashing here), rank appended, table hole-inserted. Parent keys are unique, so
/// every probe finds a hole (canon match is defensively an overwrite, mirroring builder-set).
/// The emit loop pushes ≤ `n` survivors into an `n`-sized record — capacity is preflighted, the
/// grow below only ever extends the rank tail. `-1` = bad handle (→ code 5, VM redo).
pub(in crate::jit) extern "C" fn rt_u_map_ext_push(
    ctx: *mut UbCtx,
    amb: i64,
    kslot: i64,
    val: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let idx = (amb & UB_IDX_MASK) as usize;
    if amb & UB_TAG_AMB == 0 || idx >= UB_ACC_CAP {
        return -1;
    }
    let koff = kslot as usize * UB_SLOT_SIZE;
    let mut w8 = [0u8; 8];
    w8.copy_from_slice(&ctx.buf_storage[koff + UB_SLOT_HASH_OFF..koff + UB_SLOT_HASH_OFF + 8]);
    let hash = u64::from_le_bytes(w8);
    w8.copy_from_slice(&ctx.buf_storage[koff + UB_SLOT_CANON_OFF..koff + UB_SLOT_CANON_OFF + 8]);
    let canon1 = u64::from_le_bytes(w8);
    if canon1 == 0 {
        return -1; // seal always canonizes flat keys — defensive
    }
    w8.copy_from_slice(&ctx.acc_bufs[idx][0..8]);
    let tsize = 1usize << u64::from_le_bytes(w8);
    w8.copy_from_slice(&ctx.acc_bufs[idx][8..16]);
    let count = u64::from_le_bytes(w8) as usize;
    let mut t = (hash as usize) & (tsize - 1);
    loop {
        let eoff = 16 + t * 16;
        w8.copy_from_slice(&ctx.acc_bufs[idx][eoff..eoff + 8]);
        let ec = u64::from_le_bytes(w8);
        if ec == canon1 {
            ctx.acc_bufs[idx][eoff + 8..eoff + 16].copy_from_slice(&val.to_le_bytes());
            return 0;
        }
        if ec == 0 {
            ctx.acc_bufs[idx][eoff..eoff + 8].copy_from_slice(&canon1.to_le_bytes());
            ctx.acc_bufs[idx][eoff + 8..eoff + 16].copy_from_slice(&val.to_le_bytes());
            break;
        }
        t = (t + 1) & (tsize - 1);
    }
    if !ctx.acc_grow_to(idx, 16 + tsize * 16 + (count + 1) * 8) {
        return -1;
    }
    let roff = 16 + tsize * 16 + count * 8;
    ctx.acc_bufs[idx][roff..roff + 8].copy_from_slice(&canon1.to_le_bytes());
    ctx.acc_bufs[idx][8..16].copy_from_slice(&((count as u64) + 1).to_le_bytes());
    ctx.acc_recs[idx].len = (16 + tsize * 16 + (count + 1) * 8) as u64;
    0
}

/// `Map.size` slow leg — the emit arm inlines FLAT (count bits) and AMB (record count word);
/// this covers the untagged boxed map. `-1` = bad handle (→ code 5, VM redo).
pub(in crate::jit) extern "C" fn rt_u_map_size(ctx: *mut UbCtx, map: i64, free_map: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let n = match ctx.handles.get(map as usize) {
        Some(Value::Map(m)) if ub_is_untagged(map) => m.len(),
        _ => match ctx.small_len(map) {
            Some(n) => n,
            None => return -1,
        },
    } as i64;
    if free_map != 0 {
        ctx.release(map);
    }
    n
}
