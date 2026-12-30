//! The `Core.Set` natives that change one set and hand it back: `add`, `remove`, `union`
//! ([`super::NativeEval::Update`], as `list_update` is for lists). The set's storage is reused when the
//! caller holds the only reference and copied otherwise.

use crate::value::{alloc, HKey, NoRoom, Value, ValueSet};
use std::rc::Rc;

/// Run `change` on `set`, on its own storage when nothing else holds it, else on a copy, and hand the
/// set over.
fn update(
    set: &mut Value,
    change: impl FnOnce(&mut ValueSet) -> Result<(), String>,
) -> Result<Value, String> {
    if let Value::Set(rc) = set {
        if Rc::get_mut(rc).is_none() {
            crate::value::note_copy(rc.len());
        }
        change(alloc::own(rc)?)?;
    }
    Ok(std::mem::replace(set, Value::Unit))
}

/// Whether `set` holds `key` (false for anything but a set: the callers matched one).
fn has(set: &Value, key: &HKey) -> Result<bool, NoRoom> {
    Ok(matches!(set, Value::Set(s) if s.contains(key)?))
}

fn element(v: &Value) -> Result<HKey, String> {
    HKey::from_value(v).ok_or_else(|| format!("invalid set element: {}", v.type_name()))
}

/// `add(s, x) -> Set<T>`: the set with `x` added last (no-op if already present).
pub(super) fn set_add(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [s @ Value::Set(_), x] => {
            let x = element(x)?;
            if has(s, &x)? {
                return Ok(std::mem::replace(s, Value::Unit)); // nothing to change, nothing to copy
            }
            update(s, |keys| keys.insert(x).map(drop))
        }
        _ => Err("Set.add expects (Set<T>, T)".into()),
    }
}

/// `remove(s, x) -> Set<T>`: the set without `x` (no-op if absent), order preserved.
pub(super) fn set_remove(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [s @ Value::Set(_), x] => {
            let x = element(x)?;
            if !has(s, &x)? {
                return Ok(std::mem::replace(s, Value::Unit));
            }
            update(s, |keys| {
                keys.remove(&x)?;
                Ok(())
            })
        }
        _ => Err("Set.remove expects (Set<T>, T)".into()),
    }
}

/// `union(a, b) -> Set<T>`: every element of `a` then every element of `b` not already present
/// (first-occurrence order, like `build_set`). PHP `array_unique(array_merge(...))` keeps the same.
pub(super) fn set_union(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [a @ Value::Set(_), Value::Set(b)] => update(a, |keys| {
            for k in b.iter() {
                keys.insert(k.clone())?;
            }
            Ok(())
        }),
        _ => Err("Set.union expects (Set<T>, Set<T>)".into()),
    }
}
