//! `Set<int>` at run time: a table of `{occupied, key}` buckets, 16 bytes each, open addressing with a load of at
//! most 1/2 (so a probe always ends at an empty bucket). The word: [`UB_TAG_FLAT_SET`], the count of elements, the
//! log2 of the bucket count, the first slot of the block (`sets_region.rs`). Compiled code probes it inline
//! (`verticals_set.rs`), bit for bit as [`UbCtx::set_has`] does.
//!
//! The elements have no order here. No set leaves compiled code and every operation taken there gives the same
//! answer in any order.

use super::*;

/// The operation of [`rt_u_set_op`], in the low two bits of its last argument.
pub(in crate::jit) const SET_DIFFERENCE: i64 = 0;
pub(in crate::jit) const SET_UNION: i64 = 1;
pub(in crate::jit) const SET_INTERSECTION: i64 = 2;

/// The largest set, plus one: the count field has 12 bits.
const TOO_MANY: usize = 1 << 12;
/// The longest literal compiled code hands over in its own frame ([`rt_u_set_build`]).
pub(in crate::jit) const SET_LITERAL_MAX: usize = 64;

/// A set's table: where it starts in the arena, and the log2 of its bucket count.
#[derive(Clone, Copy)]
struct Table {
    off: usize,
    log2: u32,
}

impl Table {
    fn of(set: i64) -> Table {
        Table {
            off: (set & UB_IDX_MASK) as usize * UB_SLOT_SIZE,
            log2: ((set >> UB_MAP_LOG_SHIFT) & 0x1F) as u32,
        }
    }

    fn mask(self) -> usize {
        (1 << self.log2) - 1
    }

    /// Where the search for `key` starts.
    fn start(self, key: i64) -> usize {
        ((key as u64).wrapping_mul(UB_SET_HASH_MULT as u64) >> (64 - self.log2)) as usize
    }

    fn bucket(self, t: usize) -> usize {
        self.off + 16 * t
    }
}

impl UbCtx {
    #[inline(always)]
    pub(super) fn word_at(&self, off: usize) -> i64 {
        let mut w = [0u8; 8];
        w.copy_from_slice(&self.buf_storage[off..off + 8]);
        i64::from_le_bytes(w)
    }

    pub(super) fn set_word_at(&mut self, off: usize, w: i64) {
        self.buf_storage[off..off + 8].copy_from_slice(&w.to_le_bytes());
    }

    /// The bucket of `key`, or the empty one where the search for it ends; and whether it is there.
    // The build decides anew where this is called instead of written out: a call for each element cost a set
    // difference 27 % (2026-12-31).
    #[inline(always)]
    fn set_find(&self, t: Table, key: i64) -> (usize, bool) {
        let mut at = t.start(key);
        loop {
            let bucket = t.bucket(at);
            if self.word_at(bucket) == 0 {
                return (bucket, false);
            }
            if self.word_at(bucket + 8) == key {
                return (bucket, true);
            }
            at = (at + 1) & t.mask();
        }
    }

    #[inline(always)]
    fn set_has(&self, t: Table, key: i64) -> bool {
        self.set_find(t, key).1
    }

    /// Adds `key`; whether it is new.
    fn set_put(&mut self, t: Table, key: i64) -> bool {
        let (bucket, there) = self.set_find(t, key);
        if !there {
            self.set_word_at(bucket, 1);
            self.set_word_at(bucket + 8, key);
        }
        !there
    }

    /// The element in bucket `at`, if one is there.
    #[inline(always)]
    fn set_key(&self, t: Table, at: usize) -> Option<i64> {
        let bucket = t.bucket(at);
        (self.word_at(bucket) != 0).then(|| self.word_at(bucket + 8))
    }

    /// The element in bucket `at` of `from`, if there is one and it is in `other` as `wanted` says.
    #[inline(always)]
    fn set_taken(&self, from: Table, at: usize, other: Table, wanted: bool) -> Option<i64> {
        let key = self.set_key(from, at)?;
        (self.set_has(other, key) == wanted).then_some(key)
    }

    /// An empty table with room for `n` elements. `None`: too many, or no block left.
    fn new_table(&mut self, n: usize) -> Option<Table> {
        if n >= TOO_MANY {
            return None;
        }
        let log2 = usize::max(4, (2 * n).next_power_of_two()).trailing_zeros();
        let base = self.new_set_block(log2)?;
        let off = base as usize * UB_SLOT_SIZE;
        Some(Table { off, log2 })
    }

    /// The elements of a list of integers, whatever its form (`list_values`); `None`: it is not one, or there
    /// is no memory for them.
    pub(super) fn int_elements(&self, list: i64) -> Option<Vec<i64>> {
        if list & UB_TAG_FLAT_SET == UB_TAG_FLAT {
            let (n, base) = ((list >> 40) & 0xF_FFFF, list & UB_IDX_MASK);
            let slots = base as usize..(base + n) as usize;
            let word = |slot| self.word_at(slot * UB_SLOT_SIZE);
            return alloc::collect(slots.len(), 0, slots.map(word)).ok();
        }
        if list & UB_TAG_ACL != 0 {
            let at = (list & UB_IDX_MASK) as usize;
            if at >= UB_ACC_CAP || list & UB_TAG_ACLS != 0 {
                return None;
            }
            let (words, _) = self.acc_bufs[at][..self.acc_recs[at].len as usize].as_chunks::<8>();
            let words = words.iter().map(|w| i64::from_le_bytes(*w));
            return alloc::collect(words.len(), 0, words).ok();
        }
        let Some(Value::List(xs)) = self.handles.get(list as usize) else {
            return None;
        };
        let mut ints = alloc::vec(xs.len()).ok()?;
        for x in xs.iter() {
            let Value::Int(n) = x else { return None };
            ints.push(*n);
        }
        Some(ints)
    }

    /// The set of `keys`, some of which may be equal.
    fn set_of(&mut self, keys: &[i64]) -> i64 {
        let Some(t) = self.new_table(keys.len()) else {
            return -1;
        };
        let n = keys.iter().filter(|&&key| self.set_put(t, key)).count();
        set_word(t, n)
    }
}

fn set_word(t: Table, n: usize) -> i64 {
    let base = (t.off / UB_SLOT_SIZE) as i64;
    UB_TAG_FLAT_SET
        | ((n as i64) << UB_MAP_CNT_SHIFT)
        | (i64::from(t.log2) << UB_MAP_LOG_SHIFT)
        | base
}

/// `Set.of([a, b, …])`: the set of the `n` integers at `keys`, which lie in the caller's frame. -1: no room.
pub(in crate::jit) extern "C" fn rt_u_set_build(ctx: *mut UbCtx, keys: *const i64, n: i64) -> i64 {
    // SAFETY: `ctx` as in every helper. `keys` points at `n` integers compiled code has just written to a stack
    // slot of exactly that size (`arm_set_literal`, which admits 1..=SET_LITERAL_MAX), alive for this call.
    let (ctx, keys) = unsafe { (&mut *ctx, std::slice::from_raw_parts(keys, n as usize)) };
    ctx.set_of(keys)
}

/// `Set.of(list)` for any list of integers; the list is freed. -1: something else in it, too many elements, or
/// no room.
pub(in crate::jit) extern "C" fn rt_u_set_seal(ctx: *mut UbCtx, list: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let Some(mut keys) = ctx.int_elements(list) else {
        return -1;
    };
    // The table is sized by the number of keys: of a long list, only the different ones count.
    if keys.len() > SET_LITERAL_MAX {
        if !alloc::fits(keys.len() * 24) {
            return -1;
        }
        let mut seen = std::collections::HashSet::with_capacity(keys.len());
        keys.retain(|key| seen.insert(*key));
    }
    let set = ctx.set_of(&keys);
    ctx.release(list);
    set
}

/// The union, the difference or the intersection of the sets `a` and `b`. `how`: the operation, plus 4 to give up
/// one owner of `a` afterwards, and 8 for `b`. -1: too many elements, or no room.
pub(in crate::jit) extern "C" fn rt_u_set_op(ctx: *mut UbCtx, a: i64, b: i64, how: i64) -> i64 {
    let c = unsafe { &mut *ctx };
    if a & b & UB_TAG_FLAT_SET != UB_TAG_FLAT_SET {
        return -1;
    }
    let (ta, tb) = (Table::of(a), Table::of(b));
    let op = how & 3;
    // The operand whose elements are looked up in the other one, and what must come out of it.
    let (from, other, wanted) = match op {
        SET_UNION => (tb, ta, false),
        SET_DIFFERENCE => (ta, tb, false),
        _ => (ta, tb, true),
    };
    let mut n = 0;
    // The first of them, so that a small set is searched once.
    let mut first = [0; 16];
    for at in 0..=from.mask() {
        if let Some(key) = c.set_taken(from, at, other, wanted) {
            if let Some(place) = first.get_mut(n) {
                *place = key;
            }
            n += 1;
        }
    }
    let taken = n;
    if op == SET_UNION {
        n += ((a >> UB_MAP_CNT_SHIFT) & 0xFFF) as usize;
    }
    let Some(result) = c.new_table(n) else {
        return -1;
    };
    if op == SET_UNION {
        for at in 0..=ta.mask() {
            if let Some(key) = c.set_key(ta, at) {
                c.set_put(result, key);
            }
        }
    }
    if let Some(keys) = first.get(..taken) {
        for key in keys {
            c.set_put(result, *key);
        }
    } else {
        for at in 0..=from.mask() {
            if let Some(key) = c.set_taken(from, at, other, wanted) {
                c.set_put(result, key);
            }
        }
    }
    if how & 4 != 0 {
        rt_u_set_release(c, a);
    }
    if how & 8 != 0 {
        rt_u_set_release(c, b);
    }
    set_word(result, n)
}
