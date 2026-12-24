//! The insertion-ordered hash map and set behind [`Value::Map`] and [`Value::Set`].
//!
//! The order is part of the value (PHP arrays keep insertion order, risk R1), so the entries sit in a
//! `Vec` in that order; a removed entry leaves a hole, closed when the holes outnumber the entries. An
//! open-addressed table over the entry positions finds a key in O(1) (PERF-MAP-INSERT-QUADRATIC:
//! lookup and insert were linear scans). A map of a few entries has no table: comparing them is
//! faster. The table is built by the first lookup or insert that needs it, so a map that is only
//! walked never pays for one.

use super::HKey;
use std::cell::OnceCell;

/// Up to this many entries a lookup compares them one by one.
const SCAN_LIMIT: usize = 8;

/// See the module docs. `V = ()` is the set's table ([`ValueSet`]).
#[derive(Clone)]
pub struct ValueMap<V> {
    /// The entries in insertion order; `None` is the hole a removal left.
    slots: Vec<Option<(HKey, V)>>,
    /// Entries that are not holes.
    live: usize,
    index: OnceCell<Index>,
}

/// Open addressing with linear probing. A cell is `hash << 32 | position + 1`, 0 when empty. A removed
/// entry's cell stays: it leads to a hole, which matches no key.
#[derive(Clone)]
struct Index {
    cells: Vec<u64>,
    used: usize,
}

impl Index {
    /// A table with room for `n` entries at a load of at most 3/4.
    fn for_entries(n: usize) -> Index {
        Index {
            cells: vec![0; (n * 2).next_power_of_two().max(4 * SCAN_LIMIT)],
            used: 0,
        }
    }

    fn add(&mut self, hash: u32, position: usize) {
        if (self.used + 1) * 4 > self.cells.len() * 3 {
            let mut grown = Index::for_entries(self.cells.len());
            for cell in self.cells.iter().filter(|c| **c != 0) {
                grown.place(*cell);
            }
            *self = grown;
        }
        self.place(u64::from(hash) << 32 | (position as u64 + 1));
    }

    fn place(&mut self, cell: u64) {
        let mask = self.cells.len() - 1;
        let mut i = (cell >> 32) as usize & mask;
        while self.cells[i] != 0 {
            i = (i + 1) & mask;
        }
        self.cells[i] = cell;
        self.used += 1;
    }

    /// The first position with this hash whose entry `is_it` accepts.
    fn find(&self, hash: u32, is_it: impl Fn(usize) -> bool) -> Option<usize> {
        let mask = self.cells.len() - 1;
        let mut i = hash as usize & mask;
        loop {
            let cell = self.cells[i];
            if cell == 0 {
                return None;
            }
            let position = (cell as u32 - 1) as usize;
            if (cell >> 32) as u32 == hash && is_it(position) {
                return Some(position);
            }
            i = (i + 1) & mask;
        }
    }
}

impl HKey {
    /// 32 well-spread bits. Neighbouring ints must land far apart: the table probes linearly.
    fn hash32(&self) -> u32 {
        const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15; // 2^64 / the golden ratio
        let h = match self {
            HKey::Int(n) => (*n as u64).wrapping_mul(GOLDEN),
            HKey::Bool(b) => (u64::from(*b) + 1).wrapping_mul(GOLDEN),
            HKey::Str(s) => s.cached_hash().wrapping_mul(GOLDEN),
        };
        (h >> 32) as u32
    }
}

impl<V> Default for ValueMap<V> {
    fn default() -> Self {
        ValueMap::with_capacity(0)
    }
}

impl<V> ValueMap<V> {
    pub fn with_capacity(n: usize) -> Self {
        ValueMap {
            slots: Vec::with_capacity(n),
            live: 0,
            index: OnceCell::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// The entries in insertion order.
    pub fn iter(&self) -> Iter<'_, V> {
        Iter {
            slots: self.slots.iter(),
            left: self.live,
        }
    }

    /// The entries themselves, in insertion order.
    pub fn into_entries(self) -> impl Iterator<Item = (HKey, V)> {
        self.slots.into_iter().flatten()
    }

    fn position(&self, key: &HKey) -> Option<usize> {
        let is_it = |i: usize| self.slots[i].as_ref().is_some_and(|(k, _)| k == key);
        if self.slots.len() <= SCAN_LIMIT {
            return (0..self.slots.len()).find(|i| is_it(*i));
        }
        self.index().find(key.hash32(), is_it)
    }

    fn index(&self) -> &Index {
        self.index.get_or_init(|| {
            let mut index = Index::for_entries(self.slots.len());
            for (i, slot) in self.slots.iter().enumerate() {
                if let Some((k, _)) = slot {
                    index.add(k.hash32(), i);
                }
            }
            index
        })
    }

    pub fn get(&self, key: &HKey) -> Option<&V> {
        let i = self.position(key)?;
        self.slots[i].as_ref().map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &HKey) -> Option<&mut V> {
        let i = self.position(key)?;
        self.slots[i].as_mut().map(|(_, v)| v)
    }

    pub fn contains_key(&self, key: &HKey) -> bool {
        self.position(key).is_some()
    }

    /// Map `key` to `v`: an existing key keeps its place and takes the new value (`false`), a new one
    /// goes last (`true`), as PHP's `$m[$k] = $v`.
    pub fn insert(&mut self, key: HKey, v: V) -> bool {
        if let Some(held) = self.get_mut(&key) {
            *held = v;
            return false;
        }
        if let Some(index) = self.index.get_mut() {
            index.add(key.hash32(), self.slots.len());
        }
        self.slots.push(Some((key, v)));
        self.live += 1;
        true
    }

    /// Remove `key`; the other entries keep their order. O(1) amortized: the hole it leaves is closed
    /// with all the others once they outnumber the entries.
    pub fn remove(&mut self, key: &HKey) -> Option<V> {
        let i = self.position(key)?;
        let (_, v) = self.slots[i].take()?;
        self.live -= 1;
        if self.slots.len() - self.live > self.live + SCAN_LIMIT {
            self.slots.retain(Option::is_some);
            self.index.take(); // positions moved
        }
        Some(v)
    }
}

/// From entries whose keys are distinct (a query's columns, another map's entries).
impl<V> From<Vec<(HKey, V)>> for ValueMap<V> {
    fn from(entries: Vec<(HKey, V)>) -> Self {
        ValueMap {
            live: entries.len(),
            slots: entries.into_iter().map(Some).collect(),
            index: OnceCell::new(),
        }
    }
}

/// A later entry replaces the value of an equal key.
impl<V> FromIterator<(HKey, V)> for ValueMap<V> {
    fn from_iter<I: IntoIterator<Item = (HKey, V)>>(entries: I) -> Self {
        let mut out = ValueMap::default();
        for (k, v) in entries {
            out.insert(k, v);
        }
        out
    }
}

impl<V: std::fmt::Debug> std::fmt::Debug for ValueMap<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// The `i`th entry in insertion order.
impl<V> std::ops::Index<usize> for ValueMap<V> {
    type Output = (HKey, V);

    fn index(&self, i: usize) -> &(HKey, V) {
        let entry = if self.live == self.slots.len() {
            self.slots[i].as_ref()
        } else {
            self.iter().nth(i)
        };
        entry.expect("entry index within the map's length")
    }
}

/// [`ValueMap::iter`]. Knows its length, so a `collect` allocates once.
pub struct Iter<'a, V> {
    slots: std::slice::Iter<'a, Option<(HKey, V)>>,
    left: usize,
}

impl<'a, V> Iterator for Iter<'a, V> {
    type Item = &'a (HKey, V);

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(entry) = self.slots.next()? {
                self.left -= 1;
                return Some(entry);
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl<V> ExactSizeIterator for Iter<'_, V> {}

/// An insertion-ordered set of keys, on the same table.
#[derive(Clone, Default)]
pub struct ValueSet(ValueMap<()>);

impl ValueSet {
    pub fn with_capacity(n: usize) -> Self {
        ValueSet(ValueMap::with_capacity(n))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The elements in insertion order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &HKey> {
        self.0.iter().map(|(k, ())| k)
    }

    pub fn contains(&self, key: &HKey) -> bool {
        self.0.contains_key(key)
    }

    /// Add `key` last unless it is there; whether it was added.
    pub fn insert(&mut self, key: HKey) -> bool {
        !self.contains(&key) && self.0.insert(key, ())
    }

    /// Remove `key`; whether it was there.
    pub fn remove(&mut self, key: &HKey) -> bool {
        self.0.remove(key).is_some()
    }
}

/// The `i`th element in insertion order.
impl std::ops::Index<usize> for ValueSet {
    type Output = HKey;

    fn index(&self, i: usize) -> &HKey {
        &self.0[i].0
    }
}

/// Keeps the first of equal keys.
impl FromIterator<HKey> for ValueSet {
    fn from_iter<I: IntoIterator<Item = HKey>>(keys: I) -> Self {
        let mut out = ValueSet::default();
        for k in keys {
            out.insert(k);
        }
        out
    }
}

impl std::fmt::Debug for ValueSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(m: &ValueMap<i64>) -> Vec<(HKey, i64)> {
        m.iter().cloned().collect()
    }

    /// Random inserts, overwrites and removals against the linear model this table replaced: the
    /// same answers, the same order, through growth, holes and compaction.
    #[test]
    fn agrees_with_a_plain_ordered_list() {
        let mut seed = 0x5EED_u64;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for range in [3, 12, 90, 700] {
            let mut map: ValueMap<i64> = ValueMap::default();
            let mut model: Vec<(HKey, i64)> = Vec::new();
            for step in 0..4000 {
                let n = next(range) as i64;
                let key = match next(3) {
                    0 => HKey::Str(crate::phstr::PhStr::new(&format!("key {n}"))),
                    1 => HKey::Int(n * 1024 - 5),
                    _ => HKey::Int(-n),
                };
                let at = model.iter().position(|(k, _)| *k == key);
                assert_eq!(map.get(&key), at.map(|i| &model[i].1));
                if next(5) < 3 {
                    assert_eq!(map.insert(key.clone(), step), at.is_none());
                    match at {
                        Some(i) => model[i].1 = step,
                        None => model.push((key, step)),
                    }
                } else {
                    assert_eq!(map.remove(&key), at.map(|i| model.remove(i).1));
                }
                assert_eq!(map.len(), model.len());
                if step % 50 == 0 {
                    assert_eq!(keys(&map), model);
                    assert_eq!(keys(&map.clone()), model);
                    assert_eq!(keys(&ValueMap::from(model.clone())), model);
                }
            }
        }
    }

    /// A queue keyed by a counter (insert at the end, remove from the front) stays the size of what it
    /// holds: the holes in front are reclaimed.
    #[test]
    fn holes_are_reclaimed() {
        let mut map: ValueMap<i64> = ValueMap::default();
        for i in 0..10_000 {
            map.insert(HKey::Int(i), i);
            if i >= 20 {
                assert_eq!(map.remove(&HKey::Int(i - 20)), Some(i - 20));
            }
            assert!(
                map.slots.len() <= 2 * 21 + SCAN_LIMIT,
                "{}",
                map.slots.len()
            );
        }
        assert_eq!(map.iter().next().map(|(_, v)| *v), Some(9_980));
    }
}
