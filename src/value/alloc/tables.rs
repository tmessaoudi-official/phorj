//! Tables of the standard library with an entry for each thing the program made. They double, and no flat
//! charge for a round covers that step.

use super::{admit, growth, refused};
use std::collections::{HashMap, HashSet, VecDeque};

/// `VecDeque::push_back` with a refused growth as the fault.
#[inline]
pub fn push_back<T>(out: &mut VecDeque<T>, item: T) -> Result<(), String> {
    queue_room(out, 1)?;
    out.push_back(item);
    Ok(())
}

/// Room in `queue` for `more` items.
#[inline]
pub fn queue_room<T>(queue: &mut VecDeque<T>, more: usize) -> Result<(), String> {
    if queue.capacity() - queue.len() < more {
        if let Some(extra) = growth::<T>(queue.len(), queue.capacity(), more.max(4))? {
            queue.try_reserve_exact(extra).map_err(refused)?;
        }
    }
    Ok(())
}

/// Ask for the table of a hash map or set that has room for `capacity` and is to hold `count` entries of
/// `size` bytes. The old table is there until the new one is filled.
fn table(capacity: usize, count: usize, size: usize) -> Result<(), String> {
    if count <= capacity {
        return Ok(());
    }
    // An eighth stays empty; one more byte for each place, and a group of them at the end.
    let places = (count.max(capacity + 1).saturating_mul(8) / 7 + 1).checked_next_power_of_two();
    let places = places.ok_or_else(|| refused(()))?;
    admit::<u8>(places.saturating_mul(size + 1).saturating_add(64))
}

/// Room in `map` for `count` entries.
pub fn map_room<K, V>(map: &mut HashMap<K, V>, count: usize) -> Result<(), String>
where
    K: Eq + std::hash::Hash,
{
    table(map.capacity(), count, std::mem::size_of::<(K, V)>())?;
    map.try_reserve(count.saturating_sub(map.len()))
        .map_err(refused)
}

/// Room in `set` for `count` entries.
pub fn set_room<K: Eq + std::hash::Hash>(set: &mut HashSet<K>, count: usize) -> Result<(), String> {
    table(set.capacity(), count, std::mem::size_of::<K>())?;
    set.try_reserve(count.saturating_sub(set.len()))
        .map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::faults::FAULT_OUT_OF_MEMORY;

    #[test]
    fn a_table_grows_until_it_does_not_fit() {
        super::super::on_machine(|| 1_000_000);
        let full = Err(FAULT_OUT_OF_MEMORY.to_string());
        let mut queue = VecDeque::new();
        let pushed = (0..1 << 20).try_for_each(|i: u64| push_back(&mut queue, i));
        assert_eq!(pushed, full);
        assert!(queue.iter().copied().eq(0..queue.len() as u64) && queue.len() > 10_000);
        let mut map = HashMap::new();
        let filled = (0..1 << 20).try_for_each(|i: u64| {
            map_room(&mut map, i as usize + 1)?;
            map.insert(i, i);
            Ok(())
        });
        assert_eq!(filled, full);
        assert!(map.len() > 10_000);
        let mut set = HashSet::new();
        let filled = (0..1 << 20).try_for_each(|i: u64| {
            set_room(&mut set, i as usize + 1)?;
            set.insert(i);
            Ok(())
        });
        assert_eq!(filled, full);
        assert!(set.len() > 10_000);
    }
}
