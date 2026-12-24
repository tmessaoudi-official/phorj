//! The `Core.List` natives that change one list and hand it back: `append`, `concat`, `slice`, `take`,
//! `drop` ([`super::NativeEval::Update`]). The value is immutable for the program; when the caller
//! holds the only reference the storage is reused, so `xs = List.append(xs, v)` in a loop is
//! amortized O(1) per call, as PHP's `$xs[] = $v` is (PERF-LIST-APPEND-QUADRATIC). A shared list is
//! copied, the copy is changed, and every other binding keeps what it had.

use crate::value::{alloc, Value};
use std::rc::Rc;

/// Run `change` on the elements of `list`, on its own storage when nothing else holds it, else on a
/// copy with room for `extra` more, and hand the list over.
pub(super) fn update(
    list: &mut Value,
    extra: usize,
    change: impl FnOnce(&mut Vec<Value>),
) -> Result<Value, String> {
    if let Value::List(rc) = list {
        match Rc::get_mut(rc) {
            Some(items) => {
                alloc::reserve(items, extra)?;
                change(items);
            }
            None => {
                crate::value::note_copy(rc.len());
                let mut copy = alloc::vec(rc.len() + extra)?;
                copy.extend(rc.iter().cloned());
                change(&mut copy);
                *rc = Rc::new(copy);
            }
        }
    }
    Ok(std::mem::replace(list, Value::Unit))
}

/// `append(List<T>, T) -> List<T>`: the list with `v` added at the end. Erases to PHP
/// `array_merge($xs, [$v])`.
pub(super) fn list_append(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [xs @ Value::List(_), v] => {
            let v = std::mem::replace(v, Value::Unit);
            update(xs, 1, |items| items.push(v))
        }
        _ => Err("List.append expects (List<T>, T)".into()),
    }
}

/// `concat(List<T>, List<T>) -> List<T>`: the two lists joined (PHP `array_merge`, which re-indexes
/// sequential lists).
pub(super) fn list_concat(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [a @ Value::List(_), Value::List(b)] => update(a, b.len(), |items| {
            items.extend(b.iter().cloned());
        }),
        _ => Err("List.concat expects (List<T>, List<T>)".into()),
    }
}

/// The sub-list `xs[start..end]` (`start <= end <= len`). A unique list drops the ends where it is; a
/// shared one copies only what is kept, and so does a unique one of which little is left, so a short
/// result does not hold a long list's memory.
fn sub_list(list: &mut Value, start: usize, end: usize) -> Result<Value, String> {
    if let Value::List(rc) = list {
        if (end - start) * 4 < rc.len() || Rc::get_mut(rc).is_none() {
            crate::value::note_copy(end - start);
            let mut kept = alloc::vec(end - start)?;
            kept.extend(rc[start..end].iter().cloned());
            return Ok(Value::List(Rc::new(kept)));
        }
    }
    update(list, 0, |items| {
        items.truncate(end);
        items.drain(..start);
    })
}

/// How many elements `list` has (0 for anything else: the callers matched a list).
fn len(list: &Value) -> i64 {
    match list {
        Value::List(xs) => xs.len() as i64,
        _ => 0,
    }
}

/// `slice(List<T>, int, int) -> List<T>`: a sub-list, mirroring PHP `array_slice($xs, offset, len)`
/// EXACTLY (so the erasure is the bare builtin): a negative `offset`/`len` counts from the end, an
/// out-of-range slice clamps to empty.
pub(super) fn list_slice(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [xs @ Value::List(_), Value::Int(offset), Value::Int(length)] => {
            let n = len(xs);
            // PHP `array_slice` offset/length normalization, replicated for byte-identity.
            let start = if *offset < 0 {
                (n + *offset).max(0)
            } else {
                (*offset).min(n)
            };
            let end = if *length < 0 {
                (n + *length).max(start)
            } else {
                start.saturating_add(*length).min(n) // row 5z: PHP_INT_MAX means "to the end"
            };
            sub_list(xs, start as usize, end as usize)
        }
        _ => Err("List.slice expects (List<T>, int, int)".into()),
    }
}

/// `take(List<T>, int) -> List<T>`: the first `n` elements. `take`/`drop` clamp `n` to `[0, len]`, so
/// they never fault. PHP `array_slice` (which reindexes by default) reproduces both with `max(0, n)`
/// (a negative `n` must be clamped, else array_slice would count from the end).
pub(super) fn list_take(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [xs @ Value::List(_), Value::Int(n)] => {
            let k = (*n).clamp(0, len(xs)) as usize;
            sub_list(xs, 0, k)
        }
        _ => Err("List.take expects (List<T>, int)".into()),
    }
}

/// `drop(List<T>, int) -> List<T>`: all but the first `n` elements (see [`list_take`]).
pub(super) fn list_drop(args: &mut [Value]) -> Result<Value, String> {
    match args {
        [xs @ Value::List(_), Value::Int(n)] => {
            let end = len(xs);
            let k = (*n).clamp(0, end);
            sub_list(xs, k as usize, end as usize)
        }
        _ => Err("List.drop expects (List<T>, int)".into()),
    }
}
