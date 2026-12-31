//! Small maps with a space of their own, given back like any other value.
//!
//! A sealed map (`maps_ext::seal_flat_entries`) is never freed before the native run ends, and neither is a key text it
//! registered, so a loop that makes a map in every round filled the arena and the whole call ran again on the VM.
//! Once the sealed maps of a run have taken [`UB_SEALED_SLOTS`], a map of a few pairs is built here instead:
//! the pairs in one record, looked up one after the other. It has one owner, as a boxed map has. A path that walks
//! a sealed map gets a sealed copy, made once and kept with the small map until a write; a map that is read again
//! and again gets one too, and the inline probes find it there. Every other inline path hands the word to a helper.

use super::*;

/// The word of a small map; the low bits are its place in [`SmallMaps`]. In the word of a sealed map or a set the
/// bit is one of the table's size: it means a small map only where [`UB_TAG_FLAT_MAP`] is clear.
pub(in crate::jit) const UB_TAG_SMALL_MAP: i64 = 1 << 54;
/// The most pairs of one: a walk over them is still short.
pub(in crate::jit) const SMALL_MAP_PAIRS: usize = 8;
/// The most at one time: locals and temporaries of the calls in progress.
const MOST_MAPS: usize = 1 << 14;
/// After so many lookups a sealed copy is worth its making.
const READS_TO_SEAL: u32 = 16;

/// A short text as a slot holds it: its length, its bytes, then zeros. Equal words are equal texts.
type Key = [u64; 3];
const _: () = assert!(crate::phstr::INLINE_CAP < 24 && UB_SLOT_HASH_OFF == 24);

/// Whether two keys are one, from registers: a key that was just made and is read back as a whole waits for its words
/// to reach the memory. For that reason the steps below that hand on a key are inlined, too.
#[inline(always)]
fn same(a: &Key, b: &Key) -> bool {
    (a[0] ^ b[0]) | (a[1] ^ b[1]) | (a[2] ^ b[2]) == 0
}

#[derive(Clone, Copy)]
struct SmallMap {
    /// [`FREE`] while nobody owns the record.
    len: usize,
    /// The lookups since the last write.
    reads: u32,
    pairs: [(Key, i64); SMALL_MAP_PAIRS],
}

const FREE: usize = usize::MAX;

impl SmallMap {
    const EMPTY: SmallMap = SmallMap {
        len: 0,
        reads: 0,
        pairs: [([0; 3], 0); SMALL_MAP_PAIRS],
    };

    fn pairs(&self) -> &[(Key, i64)] {
        &self.pairs[..self.len]
    }

    /// `m[key] = value`, or with `keep` only where the key is new. False: no room for one more pair.
    #[inline(always)]
    fn put(&mut self, key: Key, value: i64, keep: bool) -> bool {
        let pairs = &mut self.pairs[..self.len];
        if let Some(pair) = pairs.iter_mut().find(|p| same(&p.0, &key)) {
            if !keep {
                pair.1 = value;
            }
            return true;
        }
        if self.len == SMALL_MAP_PAIRS {
            return false;
        }
        self.pairs[self.len] = (key, value);
        self.len += 1;
        true
    }
}

/// The small maps of a run and the places free again.
pub(super) struct SmallMaps {
    maps: Vec<SmallMap>,
    /// By place: the sealed copy of the map as it is, 0 for none.
    sealed: Vec<i64>,
    free: Vec<u32>,
    /// Sealing one found no room, so the next is not tried.
    no_room: bool,
}

impl SmallMaps {
    pub(super) fn new() -> SmallMaps {
        SmallMaps {
            maps: Vec::new(),
            sealed: Vec::new(),
            free: Vec::new(),
            no_room: false,
        }
    }

    pub(super) fn reset(&mut self) {
        self.maps.clear();
        self.sealed.clear();
        self.free.clear();
        self.no_room = false;
    }

    #[cfg(test)]
    pub(super) fn held(&self) -> usize {
        self.maps.len() - self.free.len()
    }

    fn at(map: i64) -> Option<usize> {
        (map & UB_TAG_SMALL_MAP != 0 && ub_is_untagged(map & !UB_TAG_SMALL_MAP))
            .then_some((map & UB_IDX_MASK) as usize)
    }

    fn get(&self, map: i64) -> Option<&SmallMap> {
        self.maps.get(SmallMaps::at(map)?).filter(|m| m.len != FREE)
    }

    /// The place of a new, empty map.
    fn add(&mut self) -> Option<usize> {
        match self.free.pop() {
            Some(at) => {
                self.maps[at as usize].len = 0;
                self.written(at as usize);
                Some(at as usize)
            }
            None if self.maps.len() < MOST_MAPS => {
                self.maps.push(SmallMap::EMPTY);
                self.sealed.push(0);
                Some(self.maps.len() - 1)
            }
            None => None,
        }
    }

    /// The map at `at` has other pairs now: its sealed copy is not one of it any more.
    fn written(&mut self, at: usize) {
        self.maps[at].reads = 0;
        self.sealed[at] = 0;
    }

    fn word(at: usize) -> i64 {
        UB_TAG_SMALL_MAP | at as i64
    }

    /// Whether `map` was a small one; it is free now.
    pub(super) fn release(&mut self, map: i64) -> bool {
        let Some(at) = SmallMaps::at(map) else {
            return false;
        };
        if let Some(m) = self.maps.get_mut(at).filter(|m| m.len != FREE) {
            m.len = FREE;
            self.free.push(at as u32);
        } else {
            debug_assert!(false, "a small map is freed twice");
        }
        true
    }
}

/// Three words of a slot as a key: what lies behind the text is not always zero there.
#[inline(always)]
fn key_of_slot(words: Key) -> Option<Key> {
    let used = (words[0] & 0xFF) as usize + 1;
    if used > crate::phstr::INLINE_CAP + 1 {
        return None;
    }
    let mut key = words;
    for (i, word) in key.iter_mut().enumerate() {
        let bits = 8 * used.saturating_sub(8 * i);
        if bits < 64 {
            *word &= (1 << bits) - 1;
        }
    }
    Some(key)
}

fn key_of(bytes: &[u8]) -> Option<Key> {
    if bytes.len() > crate::phstr::INLINE_CAP {
        return None;
    }
    let mut raw = [0u8; 24];
    raw[0] = bytes.len() as u8;
    raw[1..=bytes.len()].copy_from_slice(bytes);
    let (words, _) = raw.as_chunks::<8>();
    Some([0, 1, 2].map(|i| u64::from_le_bytes(words[i])))
}

fn with_bytes<R>(key: &Key, f: impl FnOnce(&[u8]) -> R) -> R {
    let mut raw = [0u8; 24];
    for (to, word) in raw.as_chunks_mut::<8>().0.iter_mut().zip(key) {
        *to = word.to_le_bytes();
    }
    f(&raw[1..=raw[0] as usize])
}

impl UbCtx {
    /// The sealed maps of this run have taken their slots: a map of a few pairs is a small one now.
    fn seals_used_up(&self) -> bool {
        self.sealed_slots > UB_SEALED_SLOTS
    }

    /// How many pairs a sealed or a small map has; `None` for a builder and a boxed map.
    fn few_pairs(&self, map: i64) -> Option<usize> {
        if map & UB_TAG_FLAT_MAP == UB_TAG_FLAT_MAP {
            return Some(((map >> UB_MAP_CNT_SHIFT) & 0xFFF) as usize);
        }
        self.small_len(map)
    }

    /// The pair `i` of a map [`UbCtx::few_pairs`] counts.
    #[inline(always)]
    fn few_pair(&self, map: i64, i: usize) -> (Key, i64) {
        let at = (map & UB_IDX_MASK) as usize;
        if map & UB_TAG_FLAT_MAP != UB_TAG_FLAT_MAP {
            return self.small_maps.maps[at].pairs[i];
        }
        let at = (at + 2 * i) * UB_SLOT_SIZE;
        (self.slot_words(at), self.word_at(at + UB_SLOT_SIZE))
    }

    #[inline(always)]
    fn slot_words(&self, at: usize) -> Key {
        [0, 8, 16].map(|off| self.word_at(at + off) as u64)
    }

    /// The text of a string word as a key; `None` when it is too long for a slot, or no string.
    #[inline(always)]
    fn small_key(&self, text: i64) -> Option<Key> {
        let at = (text & UB_IDX_MASK) as usize;
        if text & UB_TAG_FLAT_MAP == UB_TAG_SLOT && at < self.cap as usize {
            return key_of_slot(self.slot_words(at * UB_SLOT_SIZE));
        }
        key_of(self.str_bytes(text)?)
    }

    /// A slot of its own for the text of a key. Its hash and its canon are not known: 0.
    fn key_slot(&mut self, key: &Key) -> Option<i64> {
        let slot = self.alloc_slot()?;
        let at = slot as usize * UB_SLOT_SIZE;
        for (i, word) in key.iter().chain(&[0, 0]).enumerate() {
            self.set_word_at(at + 8 * i, *word as i64);
        }
        Some(UB_TAG_SLOT | UB_TAG_OWNED | slot as i64)
    }

    /// The place of a new, empty small map.
    fn new_small(&mut self) -> Option<usize> {
        let at = self.small_maps.add();
        self.small_sealed = self.small_maps.sealed.as_ptr();
        at
    }

    /// The sealed copy of a small map; `None`: not a small map, or no room.
    fn sealed_copy(&mut self, map: i64) -> Option<i64> {
        let m = *self.small_maps.get(map)?;
        let at = SmallMaps::at(map)?;
        if self.small_maps.sealed[at] == 0 {
            if self.small_maps.no_room {
                return None;
            }
            let entry = |(key, value): &(Key, i64)| {
                with_bytes(key, |b| {
                    let text = std::str::from_utf8(b).ok()?;
                    Some((
                        b.to_vec(),
                        crate::phstr::PhStr::new(text).cached_hash(),
                        *value,
                    ))
                })
            };
            let entries: Vec<_> = m.pairs().iter().map(entry).collect::<Option<_>>()?;
            let Some(sealed) = seal_flat_entries(self, &entries) else {
                self.small_maps.no_room = true;
                return None;
            };
            self.small_maps.sealed[at] = sealed;
        }
        Some(self.small_maps.sealed[at])
    }

    /// `map` itself when it is sealed, the sealed copy of a small one.
    pub(super) fn sealed_form(&mut self, map: i64) -> Option<i64> {
        match map & UB_TAG_FLAT_MAP == UB_TAG_FLAT_MAP {
            true => Some(map),
            false => self.sealed_copy(map),
        }
    }

    /// Counts a lookup in a small map. One that is read often is sealed too, unless sealed maps hold half of the
    /// arena: this copy is not needed, only faster.
    pub(super) fn small_read(&mut self, map: i64) {
        let Some(at) = SmallMaps::at(map).filter(|at| *at < self.small_maps.maps.len()) else {
            return;
        };
        let m = &mut self.small_maps.maps[at];
        m.reads = m.reads.saturating_add(1);
        if m.reads == READS_TO_SEAL && self.sealed_slots <= self.cap / 2 {
            self.sealed_copy(map);
        }
    }

    /// `[key => value]` as a small map when no more are to be sealed. With a known key a builder takes no space, and
    /// native code writes it inline; but the keys it is given later take a place each, so not once few are left.
    pub(super) fn small_seed(&mut self, key: i64, value: i64) -> Option<i64> {
        if !self.seals_used_up() {
            return None;
        }
        let known = self.canon_of(key).is_some()
            || (self.str_bytes(key)).is_some_and(|text| self.interned.contains_key(text));
        match known && self.bump <= self.cap / 4 * 3 {
            true => None,
            false => self.small_from(&[[key, value]]),
        }
    }

    fn small_from(&mut self, pairs: &[[i64; 2]]) -> Option<i64> {
        let at = self.new_small()?;
        for &[key, value] in pairs {
            let Some(key) = self.small_key(key) else {
                self.small_maps.release(SmallMaps::word(at));
                return None;
            };
            self.small_maps.maps[at].put(key, value, false);
        }
        Some(SmallMaps::word(at))
    }

    /// `Map.merge(a, b)`, or `Map.union(a, b)` with `union`; `None` when one of them, or the result, is not small.
    pub(super) fn small_merge(&mut self, a: i64, b: i64, union: bool) -> Option<i64> {
        let (of_a, of_b) = (self.few_pairs(a)?, self.few_pairs(b)?);
        if of_a.max(of_b) > SMALL_MAP_PAIRS {
            return None;
        }
        let at = self.new_small()?;
        for i in 0..of_a {
            self.small_maps.maps[at].pairs[i] = self.few_pair(a, i);
        }
        self.small_maps.maps[at].len = of_a;
        for i in 0..of_b {
            let (key, value) = self.few_pair(b, i);
            if !self.small_maps.maps[at].put(key, value, union) {
                self.small_maps.release(SmallMaps::word(at));
                return None;
            }
        }
        Some(SmallMaps::word(at))
    }

    /// The merge of two sealed maps when no more are to be sealed.
    pub(super) fn small_merge_once_full(&mut self, a: i64, b: i64, union: bool) -> Option<i64> {
        self.seals_used_up()
            .then(|| self.small_merge(a, b, union))
            .flatten()
    }

    /// `m[key]`: `None` when `map` is not a small one.
    #[inline(always)]
    pub(super) fn small_lookup(&self, map: i64, key: i64) -> Option<Option<i64>> {
        let m = self.small_maps.get(map)?;
        let found = self
            .small_key(key)
            .and_then(|key| m.pairs().iter().find(|p| same(&p.0, &key)));
        Some(found.map(|p| p.1))
    }

    pub(super) fn has_sealed_copy(&self, map: i64) -> bool {
        SmallMaps::at(map).is_some_and(|at| self.small_maps.sealed.get(at).is_some_and(|s| *s != 0))
    }

    pub(super) fn small_len(&self, map: i64) -> Option<usize> {
        self.small_maps.get(map).map(|m| m.len)
    }

    /// The pairs as values, for the paths that build a boxed map.
    pub(super) fn small_values(&self, map: i64) -> Option<Vec<(crate::value::HKey, Value)>> {
        let pair = |(key, value): &(Key, i64)| {
            let text = with_bytes(key, |b| {
                std::str::from_utf8(b).map(crate::phstr::PhStr::new)
            });
            Some((crate::value::HKey::Str(text.ok()?), Value::Int(*value)))
        };
        self.small_maps.get(map)?.pairs().iter().map(pair).collect()
    }

    /// The keys, or the values, of a map as a new list that its owner frees. `None`: not a map of a few pairs, or no
    /// room for the list.
    pub(super) fn small_list(&mut self, map: i64, keys: bool) -> Option<i64> {
        let n = self.few_pairs(map).filter(|n| *n <= SMALL_MAP_PAIRS)?;
        let idx = self.acc_take_record(SMALL_MAP_PAIRS * 8)?;
        self.acc_recs[idx].len = 0;
        let list = UB_TAG_ACL | if keys { UB_TAG_ACLS } else { 0 } | idx as i64;
        for i in 0..n {
            let (key, value) = self.few_pair(map, i);
            let word = match keys {
                true => self.key_slot(&key),
                false => Some(value),
            };
            let Some(word) = word else {
                self.release(list);
                return None;
            };
            self.acc_push(idx, &word.to_le_bytes());
        }
        Some(list)
    }

    /// `map[key] = value` for a small map: the map it is now, a builder once it is no longer small. `None`: not a
    /// small map. -1: the VM does it.
    pub(super) fn small_set(&mut self, map: i64, key: i64, value: i64) -> Option<i64> {
        let at = SmallMaps::at(map)?;
        self.small_maps.get(map)?;
        let Some(k) = self.small_key(key) else {
            return Some(-1);
        };
        if self.small_maps.maps[at].put(k, value, false) {
            self.small_maps.written(at);
            return Some(map);
        }
        let mut builder = rt_u_map_ext_new(self, 2 * SMALL_MAP_PAIRS as i64);
        for i in 0..SMALL_MAP_PAIRS {
            let (key, value) = self.small_maps.maps[at].pairs[i];
            let Some(slot) = self.key_slot(&key).filter(|_| builder >= 0) else {
                return Some(-1);
            };
            builder = rt_u_map_builder_set(self, builder, slot, value);
            self.release(slot);
        }
        self.small_maps.release(map);
        Some(match builder {
            -1 => -1,
            _ => rt_u_map_builder_set(self, builder, key, value),
        })
    }
}

/// A map literal of at most [`SMALL_MAP_PAIRS`] pairs, `k1, v1, k2, v2, …` at `words`; bit `i` of `free` consumes the
/// key of pair `i`. Sealed while the arena has room for more sealed maps, then a small one. -1: the VM does it.
///
/// SAFETY: `words` points at `2 * n` words in the frame of the compiled function.
pub(in crate::jit) extern "C" fn rt_u_map_build(
    ctx: *mut UbCtx,
    words: *const i64,
    n: i64,
    free: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let words = unsafe { std::slice::from_raw_parts(words, 2 * n as usize) };
    let (pairs, _) = words.as_chunks::<2>();
    let small = match ctx.seals_used_up() {
        true => ctx.small_from(pairs),
        false => None,
    };
    if let Some(map) = small {
        for (i, [key, _]) in pairs.iter().enumerate() {
            if free >> i & 1 != 0 {
                ctx.release(*key);
            }
        }
        return map;
    }
    let scratch = rt_u_list_new(ctx, 2 * n);
    for (i, &[key, value]) in pairs.iter().enumerate() {
        if rt_u_map_push_pair(ctx, scratch, key, value, free >> i & 1) != 0 {
            return -1;
        }
    }
    rt_u_map_seal(ctx, scratch)
}

/// A small map as a sealed one, for the paths that walk one or keep one in a list; `free` != 0 consumes it. With no
/// room for it the word 0, which is no sealed map: a path that reads it gives the call to the VM.
pub(in crate::jit) extern "C" fn rt_u_map_flat(ctx: *mut UbCtx, map: i64, free: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let sealed = ctx.sealed_copy(map).unwrap_or(0);
    if free != 0 {
        ctx.release(map);
    }
    sealed
}
