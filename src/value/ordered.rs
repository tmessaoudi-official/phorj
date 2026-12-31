//! The insertion-ordered hash map and set behind [`Value::Map`] and [`Value::Set`].
//!
//! The order is part of the value (PHP arrays keep insertion order, risk R1), so the entries sit in a
//! `Vec` in that order; a removed entry leaves a hole, closed when the holes outnumber the entries. An
//! open-addressed table over the entry positions finds a key in O(1) (PERF-MAP-INSERT-QUADRATIC:
//! lookup and insert were linear scans). A map of a few entries has no table: comparing them is
//! faster. The table is built by the first lookup or insert that needs it, so a map that is only
//! walked never pays for one.
//!
//! The table's hash is fast and known to all, so whoever picks the keys can pick keys that all land in
//! one place, and each lookup would walk past every one of them. A walk longer than [`CROWDED`] moves
//! the map to a second table, whose hash is keyed with a secret of this process.

mod fill;

use super::{alloc, HKey, Value};
use crate::phstr::same_bytes;
use std::cell::OnceCell;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::OnceLock;

/// Up to this many entries a lookup compares them one by one.
const SCAN_LIMIT: usize = 8;

/// The longest walk in the plain table. At its load of 3/4, keys nobody picked for it stay under half of
/// this in a map of tens of millions.
const CROWDED: usize = 1024;

/// See the module docs. `V = ()` is the set's table ([`ValueSet`]).
#[derive(Clone)]
pub struct ValueMap<V> {
    /// The entries in insertion order; `None` is the hole a removal left.
    slots: Vec<Option<(HKey, V)>>,
    /// Entries that are not holes.
    live: usize,
    index: OnceCell<Index>,
    /// In use, once built, instead of `index`: see the module docs.
    keyed: OnceCell<Box<Index>>,
}

/// Open addressing with linear probing. A cell is `hash << 32 | position + 1`, 0 when empty. A removed
/// entry's cell stays: it leads to a hole, which matches no key.
#[derive(Clone)]
struct Index {
    cells: Vec<u64>,
    used: usize,
    /// The longest walk an entry took to its cell.
    longest: usize,
}

/// A walk went past [`CROWDED`] cells.
struct Crowded;

impl Index {
    /// A table with room for `n` entries at a load of at most 3/4.
    fn for_entries(n: usize) -> Index {
        Index {
            cells: vec![0; Self::cells_for(n)],
            used: 0,
            longest: 0,
        }
    }

    fn cells_for(n: usize) -> usize {
        (n * 2).next_power_of_two().max(4 * SCAN_LIMIT)
    }

    /// Whether one more entry makes it grow.
    fn is_full(&self) -> bool {
        (self.used + 1) * 4 > self.cells.len() * 3
    }

    fn add(&mut self, hash: u32, position: usize) {
        if self.is_full() {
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
        let mut walk = 0;
        while self.cells[i] != 0 {
            i = (i + 1) & mask;
            walk += 1;
        }
        self.longest = self.longest.max(walk);
        self.cells[i] = cell;
        self.used += 1;
    }

    /// The first position with this hash whose entry `is_it` accepts, if a walk of `limit` cells tells.
    #[inline]
    fn find(
        &self,
        hash: u32,
        limit: usize,
        is_it: impl Fn(usize) -> bool,
    ) -> Result<Option<usize>, Crowded> {
        let mask = self.cells.len() - 1;
        let mut i = hash as usize & mask;
        for _ in 0..limit {
            let cell = self.cells[i];
            if cell == 0 {
                return Ok(None);
            }
            let position = (cell as u32 - 1) as usize;
            if (cell >> 32) as u32 == hash && is_it(position) {
                return Ok(Some(position));
            }
            i = (i + 1) & mask;
        }
        Err(Crowded)
    }
}

/// There is no memory for the table a lookup needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoRoom;

impl From<NoRoom> for String {
    fn from(_: NoRoom) -> String {
        super::faults::FAULT_OUT_OF_MEMORY.to_string()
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

    /// 32 bits that nobody outside this process can foretell.
    fn keyed_hash32(&self) -> u32 {
        static SECRET: OnceLock<RandomState> = OnceLock::new();
        let mut h = SECRET.get_or_init(RandomState::new).build_hasher();
        match self {
            HKey::Int(n) => h.write_i64(*n),
            HKey::Bool(b) => h.write_u8(u8::from(*b)),
            HKey::Str(s) => h.write(s.as_str().as_bytes()),
        }
        (h.finish() >> 32) as u32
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
            keyed: OnceCell::new(),
        }
    }

    /// An empty map with room for `n` entries, or the fault.
    pub fn with_room(n: usize) -> Result<Self, String> {
        Ok(ValueMap {
            slots: alloc::vec(n)?,
            ..Self::default()
        })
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

    /// Where `key` is. A map without a table gets one here: the fault when there is no memory for it.
    fn position(&self, key: &HKey) -> Result<Option<usize>, NoRoom> {
        let is_it = |i: usize| self.slots[i].as_ref().is_some_and(|(k, _)| k == key);
        let ask = || match alloc::fits(8 * Index::cells_for(self.slots.len())) {
            true => Ok(()),
            false => Err(NoRoom),
        };
        if self.slots.len() <= SCAN_LIMIT {
            return Ok(match key {
                HKey::Str(s) => self.scan_text(s.as_bytes()),
                _ => (0..self.slots.len()).find(|i| is_it(*i)),
            });
        }
        if self.keyed.get().is_none() {
            if self.index.get().is_none() {
                ask()?;
            }
            let plain = self.index.get_or_init(|| self.table(HKey::hash32, CROWDED));
            if plain.longest <= CROWDED {
                if let Ok(found) = plain.find(key.hash32(), CROWDED, is_it) {
                    return Ok(found);
                }
            }
        }
        if self.keyed.get().is_none() {
            ask()?;
        }
        let keyed = || Box::new(self.table(HKey::keyed_hash32, usize::MAX));
        let keyed = self.keyed.get_or_init(keyed);
        let found = keyed.find(key.keyed_hash32(), usize::MAX, is_it);
        Ok(found.unwrap_or_default())
    }

    /// Where the text `key` is, in a map of a few entries.
    #[inline]
    fn scan_text(&self, key: &[u8]) -> Option<usize> {
        self.slots.iter().position(
            |slot| matches!(slot, Some((HKey::Str(k), _)) if same_bytes(k.as_bytes(), key)),
        )
    }

    /// The entry of the key `key`, without a copy of it where the map is small. `None`: no value of its
    /// type is a key.
    #[inline]
    pub fn find(&self, key: &Value) -> Option<Result<Option<&V>, NoRoom>> {
        if let (Value::Str(s), true) = (key, self.slots.len() <= SCAN_LIMIT) {
            let at = self.scan_text(s.as_bytes());
            return Some(Ok(at.and_then(|i| self.slots[i].as_ref().map(|(_, v)| v))));
        }
        HKey::from_value(key).map(|k| self.get(&k))
    }

    /// The table of the entries under `hash`, left half done when a walk in it goes past `limit`.
    fn table(&self, hash: fn(&HKey) -> u32, limit: usize) -> Index {
        let mut index = Index::for_entries(self.slots.len());
        for (i, slot) in self.slots.iter().enumerate() {
            if let Some((k, _)) = slot {
                index.add(hash(k), i);
            }
            if index.longest > limit {
                break;
            }
        }
        index
    }

    #[inline]
    pub fn get(&self, key: &HKey) -> Result<Option<&V>, NoRoom> {
        let at = self.position(key)?;
        Ok(at.and_then(|i| self.slots[i].as_ref().map(|(_, v)| v)))
    }

    pub fn get_mut(&mut self, key: &HKey) -> Result<Option<&mut V>, NoRoom> {
        let at = self.position(key)?;
        Ok(at.and_then(|i| self.slots[i].as_mut().map(|(_, v)| v)))
    }

    #[inline]
    pub fn contains_key(&self, key: &HKey) -> Result<bool, NoRoom> {
        Ok(self.position(key)?.is_some())
    }

    /// Map `key` to `v`: an existing key keeps its place and takes the new value (`false`), a new one
    /// goes last (`true`), as PHP's `$m[$k] = $v`. No room for it is the fault, and changes nothing.
    pub fn insert(&mut self, key: HKey, v: V) -> Result<bool, String> {
        if let Some(held) = self.get_mut(&key)? {
            *held = v;
            return Ok(false);
        }
        self.insert_new(key, v)?;
        Ok(true)
    }

    /// Put `key`, which is not there, last, or fail as [`Self::insert`].
    #[inline]
    pub fn insert_new(&mut self, key: HKey, v: V) -> Result<(), String> {
        if self.slots.len() == self.slots.capacity() {
            let more = if self.slots.is_empty() { 4 } else { 1 };
            alloc::reserve(&mut self.slots, more)?;
        }
        let table = self.keyed.get().map(Box::as_ref).or(self.index.get());
        if let Some(full) = table.filter(|t| t.is_full()) {
            alloc::admit::<u64>(full.cells.len() * 2)?;
        }
        self.push(key, v);
        Ok(())
    }

    /// Put `key`, which is not there, last.
    fn push(&mut self, key: HKey, v: V) {
        if let Some(keyed) = self.keyed.get_mut() {
            keyed.add(key.keyed_hash32(), self.slots.len());
        } else if let Some(index) = self.index.get_mut() {
            index.add(key.hash32(), self.slots.len());
        }
        self.slots.push(Some((key, v)));
        self.live += 1;
    }

    /// Remove `key`; the other entries keep their order. O(1) amortized: the hole it leaves is closed
    /// with all the others once they outnumber the entries.
    pub fn remove(&mut self, key: &HKey) -> Result<Option<V>, NoRoom> {
        let at = self.position(key)?;
        let Some((_, v)) = at.and_then(|i| self.slots[i].take()) else {
            return Ok(None);
        };
        self.live -= 1;
        if self.slots.len() - self.live > self.live + SCAN_LIMIT {
            self.slots.retain(Option::is_some);
            self.index.take(); // positions moved
            self.keyed.take();
        }
        Ok(Some(v))
    }
}

/// From entries whose keys are distinct (a query's columns, another map's entries).
impl<V> From<Vec<(HKey, V)>> for ValueMap<V> {
    fn from(entries: Vec<(HKey, V)>) -> Self {
        ValueMap {
            live: entries.len(),
            slots: entries.into_iter().map(Some).collect(),
            index: OnceCell::new(),
            keyed: OnceCell::new(),
        }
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

impl<V> ValueMap<V> {
    /// The values, to be freed one by one.
    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.slots.iter_mut().flatten().map(|(_, v)| v)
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

    /// An empty set with room for `n` elements, or the fault.
    pub fn with_room(n: usize) -> Result<Self, String> {
        ValueMap::with_room(n).map(ValueSet)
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

    #[inline]
    pub fn contains(&self, key: &HKey) -> Result<bool, NoRoom> {
        self.0.contains_key(key)
    }

    /// Add `key` last unless it is there; whether it was added.
    pub fn insert(&mut self, key: HKey) -> Result<bool, String> {
        Ok(!self.contains(&key)? && self.0.insert(key, ())?)
    }

    /// Remove `key`; whether it was there.
    pub fn remove(&mut self, key: &HKey) -> Result<bool, NoRoom> {
        Ok(self.0.remove(key)?.is_some())
    }
}

impl<V: Clone> alloc::Held for ValueMap<V> {
    fn held(&self) -> usize {
        let table = self.keyed.get().map(Box::as_ref).or(self.index.get());
        std::mem::size_of_val(self.slots.as_slice()) + table.map_or(0, |t| t.cells.len() * 8)
    }
}

impl alloc::Held for ValueSet {
    fn held(&self) -> usize {
        self.0.held()
    }
}

/// The `i`th element in insertion order.
impl std::ops::Index<usize> for ValueSet {
    type Output = HKey;

    fn index(&self, i: usize) -> &HKey {
        &self.0[i].0
    }
}

impl std::fmt::Debug for ValueSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

#[cfg(test)]
#[path = "ordered_tests.rs"]
mod tests;
