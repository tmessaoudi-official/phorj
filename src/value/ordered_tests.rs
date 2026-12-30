//! [`super::ValueMap`] against the plain list it replaced, and under keys picked to collide.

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
            assert_eq!(map.get(&key), Ok(at.map(|i| &model[i].1)));
            if next(5) < 3 {
                assert_eq!(map.insert(key.clone(), step), Ok(at.is_none()));
                match at {
                    Some(i) => model[i].1 = step,
                    None => model.push((key, step)),
                }
            } else {
                assert_eq!(map.remove(&key), Ok(at.map(|i| model.remove(i).1)));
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
        map.insert(HKey::Int(i), i).expect("room");
        if i >= 20 {
            assert_eq!(map.remove(&HKey::Int(i - 20)), Ok(Some(i - 20)));
        }
        assert!(
            map.slots.len() <= 2 * 21 + SCAN_LIMIT,
            "{}",
            map.slots.len()
        );
    }
    assert_eq!(map.iter().next().map(|(_, v)| *v), Some(9_980));
}

/// Keys picked to land in one place cost no more than any others, however the map got them. Without
/// the second table this test runs for minutes.
#[test]
fn keys_picked_to_collide_are_told_apart_quickly() {
    // `k * INVERSE` has the plain hash `k >> 32`, which is 0 for all of them.
    const INVERSE: u64 = 0xF1DE_83E1_9937_733D;
    let picked = |k: u64| HKey::Int((k + 1).wrapping_mul(INVERSE) as i64);
    assert!((0..1000).all(|k| picked(k).hash32() == 0));
    let n = 200_000;
    let mut one_by_one: ValueMap<u64> = ValueMap::default();
    for k in 0..n {
        assert_eq!(one_by_one.insert(picked(k), k), Ok(true));
    }
    assert!(one_by_one.keyed.get().is_some());
    let at_once = ValueMap::from((0..n).map(|k| (picked(k), k)).collect::<Vec<_>>());
    // The plain table is given up on, not filled.
    assert_eq!(at_once.contains_key(&picked(0)), Ok(true));
    let plain = at_once.index.get().map(|i| i.used);
    assert!(plain.is_some_and(|used| used < 3 * CROWDED), "{plain:?}");
    for mut map in [one_by_one.clone(), one_by_one, at_once] {
        for k in (0..n).rev() {
            assert_eq!(map.get(&picked(k)), Ok(Some(&k)));
        }
        assert_eq!(map.get(&picked(n)), Ok(None));
        for k in 0..n {
            assert_eq!(map.remove(&picked(k)), Ok(Some(k)));
        }
        assert!(map.is_empty());
        assert_eq!(map.contains_key(&picked(0)), Ok(false));
    }
}

/// Keys nobody picked stay in the plain table.
#[test]
fn ordinary_keys_never_crowd_the_plain_table() {
    let text = |k: i64| HKey::Str(crate::phstr::PhStr::new(&format!("user:{k}")));
    let kinds: [&dyn Fn(i64) -> HKey; 3] = [&HKey::Int, &|k| HKey::Int(k * 4096), &text];
    for key in kinds {
        let map = ValueMap::from((0..300_000).map(|k| (key(k), ())).collect::<Vec<_>>());
        assert_eq!(map.contains_key(&key(7)), Ok(true));
        assert!(map.keyed.get().is_none());
        assert!(map.index.get().is_some_and(|i| i.longest < CROWDED / 2));
    }
}

/// A lookup makes the table of a map that came without one. With no memory for it the lookup is refused: a walk
/// through the entries at each lookup took a program from 0.3 s to minutes.
#[test]
fn a_lookup_without_room_for_the_table_is_refused() {
    let map = |n: i64| ValueMap::from((0..n).map(|k| (HKey::Int(k), k)).collect::<Vec<_>>());
    let (large, mut other, few) = (map(50_000), map(50_000), map(5));
    alloc::on_machine(|| 100_000);
    assert_eq!(large.get(&HKey::Int(49_000)), Err(NoRoom));
    assert_eq!(large.contains_key(&HKey::Int(1)), Err(NoRoom));
    assert_eq!(other.remove(&HKey::Int(1)), Err(NoRoom));
    assert!(other.insert(HKey::Int(1), 0).is_err());
    assert_eq!(few.get(&HKey::Int(4)), Ok(Some(&4)), "no table");
    alloc::on_machine(|| 10_000_000);
    assert_eq!(large.get(&HKey::Int(49_000)), Ok(Some(&49_000)));
    alloc::on_machine(|| 0);
    assert_eq!(large.get(&HKey::Int(7)), Ok(Some(&7)), "it is there");
}
