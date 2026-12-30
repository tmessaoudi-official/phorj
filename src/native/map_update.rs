//! The `Core.Map` natives that change one map and hand it back: `set`, `remove`, `merge`
//! ([`super::NativeEval::Update`], as `list_update` is for lists). The map stays immutable for the program:
//! its storage is reused when the caller holds the only reference and copied otherwise, so
//! `m = Map.set(m, k, v)` in a loop is O(1) amortized (PERF-MAP-INSERT-QUADRATIC).

use crate::value::{alloc, HKey, Value, ValueMap};
use std::rc::Rc;

/// Run `change` on `map`, on its own storage when nothing else holds it, else on a copy, and hand the
/// map over.
pub(super) fn update(
    map: &mut Value,
    change: impl FnOnce(&mut ValueMap<Value>) -> Result<(), String>,
) -> Result<Value, String> {
    if let Value::Map(rc) = map {
        if Rc::get_mut(rc).is_none() {
            crate::value::note_copy(rc.len());
        }
        change(alloc::own(rc)?)?;
    }
    Ok(std::mem::replace(map, Value::Unit))
}

fn key_of(v: &Value) -> Result<HKey, String> {
    HKey::from_value(v).ok_or_else(|| format!("invalid map key: {}", v.type_name()))
}

/// `set(Map<K, V>, K, V) -> Map<K, V>`: the map with `key` mapped to `v`. Insertion-ordered like PHP
/// `$m[$k] = $v`: an existing key keeps its position and takes the new value, a fresh key goes last.
pub(super) fn map_set(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [m @ Value::Map(_), key, v] => {
            let key = key_of(key)?;
            let v = std::mem::replace(v, Value::Unit);
            update(m, |entries| entries.insert(key, v).map(drop))
        }
        _ => Err("Map.set expects (Map<K, V>, K, V)".into()),
    }
}

/// `remove(Map<K, V>, K) -> Map<K, V>`: the map without `key`. Removing an absent key is a no-op, as
/// PHP's `unset($m[$k])` is. Surviving keys keep their order.
pub(super) fn map_remove(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [m @ Value::Map(_), key] => {
            let key = key_of(key)?;
            if matches!(m, Value::Map(entries) if !entries.contains_key(&key)?) {
                return Ok(std::mem::replace(m, Value::Unit)); // nothing to change, nothing to copy
            }
            update(m, |entries| {
                entries.remove(&key)?;
                Ok(())
            })
        }
        _ => Err("Map.remove expects (Map<K, V>, K)".into()),
    }
}

/// `merge(a, b) -> Map<K,V>`: `a`'s entries with `b`'s merged in. A shared key keeps `a`'s position but
/// takes `b`'s value, `b`'s new keys go last (PHP `array_replace`, NOT `array_merge`, which renumbers
/// int keys).
pub(super) fn map_merge(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [a @ Value::Map(_), Value::Map(b)] => update(a, |entries| {
            for (k, v) in b.iter() {
                entries.insert(k.clone(), v.clone())?;
            }
            Ok(())
        }),
        _ => Err("Map.merge expects (Map<K, V>, Map<K, V>)".into()),
    }
}
