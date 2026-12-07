//! `Core.List` ordering — the natural comparator and the sorts built on it (moved out of `list.rs`,
//! SORTWITH-PANIC 2026-12-06, so that grandfathered file shrinks rather than grows).
//!
//! Every sort here goes through [`stable_order`], never std's `sort_by`. Since Rust 1.81, std's sort
//! may PANIC when the comparator is not a total order ("user-provided comparison function does not
//! correctly implement a total order"), and a `List.sortWith` comparator is user code: `a <=> b` over
//! floats stops being total as soon as a NaN is in the list, and that program aborted both native legs
//! (rc=101). A user comparator, however wrong, must never abort `phg` (the no-crash contract,
//! `docs/INVARIANTS.md`). For a total comparator a stable sort has exactly one answer, so swapping the
//! algorithm changes no result; for a non-total one the order is the kernel's own, and how it relates to
//! PHP's `usort` is SORT-ALGORITHM-PARITY (pending a ruling).

use super::*;
use crate::value::Value;
use std::cmp::Ordering;

/// Natural total order over the scalar element types, matching the PHP `__phorj_sort` comparator
/// byte-for-byte: ints/floats/bools numerically (Rust `cmp`/`total_cmp` ≡ PHP `<=>`), strings
/// lexicographically by byte (Rust `String` Ord ≡ PHP `strcmp` — NOT PHP's numeric-string-juggling
/// `<=>`). A homogeneous typed list never mixes arms; a stray mix is treated as equal (total, no panic).
pub(super) fn natural_cmp(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => x.total_cmp(y),
        (Value::Str(x), Value::Str(y)) => x.cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => Ordering::Equal,
    }
}

/// The shortest run: a natural run shorter than this is extended by insertion before merging.
const RUN: usize = 16;

/// The stable ascending order of `xs` under `cmp`, as indices into `xs`: a natural merge sort. It splits
/// the input into runs (ascending, or STRICTLY descending and then reversed, so no tie is reordered),
/// extends each short run to [`RUN`] by insertion, and merges adjacent runs pairwise until one remains,
/// skipping a merge whose left tail is not greater than its right head. An already-ordered or reversed
/// list thus costs about one comparator call per element, as with std's adaptive sort.
///
/// It cannot panic or loop whatever `cmp` answers: every loop is bounded by an index, and `cmp` only
/// ever chooses which of two in-bounds indices moves first, so the result is always a permutation. The
/// comparator always receives the EARLIER element first, the argument order PHP's `usort` uses (which
/// pairs it sees still differs from `usort`: SORT-ALGORITHM-PARITY). Sorting indices moves `usize`s,
/// never `Value`s; the caller clones each element once.
pub(super) fn stable_order(
    xs: &[Value],
    mut cmp: impl FnMut(&Value, &Value) -> Ordering,
) -> Vec<usize> {
    let n = xs.len();
    let mut a: Vec<usize> = (0..n).collect();
    let mut gt = |a: &[usize], i: usize, j: usize| cmp(&xs[a[i]], &xs[a[j]]) == Ordering::Greater;
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    while start < n {
        let mut end = start + 1;
        if end < n && gt(&a, start, end) {
            while end + 1 < n && gt(&a, end, end + 1) {
                end += 1;
            }
            end += 1;
            a[start..end].reverse();
        } else if end < n {
            // The first pair is already known to be in order: never ask the comparator twice.
            end += 1;
            while end < n && !gt(&a, end - 1, end) {
                end += 1;
            }
        }
        // Extend a short run by insertion (stable: an element moves left only past a STRICTLY greater one).
        let target = (start + RUN).min(n);
        while end < target {
            let mut j = end;
            while j > start && gt(&a, j - 1, j) {
                a.swap(j - 1, j);
                j -= 1;
            }
            end += 1;
        }
        runs.push((start, end));
        start = end;
    }
    let mut b = vec![0usize; n];
    while runs.len() > 1 {
        let mut merged = Vec::with_capacity(runs.len().div_ceil(2));
        for pair in runs.chunks(2) {
            let (lo, mid) = pair[0];
            let hi = pair.get(1).map_or(mid, |r| r.1);
            // One run left over, or already in order: copy it across unchanged.
            if hi == mid || !gt(&a, mid - 1, mid) {
                b[lo..hi].copy_from_slice(&a[lo..hi]);
            } else {
                let (mut i, mut j) = (lo, mid);
                for slot in &mut b[lo..hi] {
                    // Take the right run's head only when the left one is STRICTLY greater: ties keep the
                    // earlier element first (stability).
                    let right = i == mid || (j < hi && gt(&a, i, j));
                    if right {
                        *slot = a[j];
                        j += 1;
                    } else {
                        *slot = a[i];
                        i += 1;
                    }
                }
            }
            merged.push((lo, hi));
        }
        std::mem::swap(&mut a, &mut b);
        runs = merged;
    }
    a
}

/// `xs` in the stable order of `cmp` (see [`stable_order`]).
fn sorted_by(xs: &[Value], cmp: impl FnMut(&Value, &Value) -> Ordering) -> Vec<Value> {
    stable_order(xs, cmp)
        .into_iter()
        .map(|i| xs[i].clone())
        .collect()
}

/// `List.sort(List<T>) -> List<T>` — a new list in natural ascending order, stable (≡ PHP 8.0+ `usort`
/// for this total comparator); returns a fresh list (Phorj lists are immutable).
pub(super) fn list_sort(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(xs)] => Ok(Value::List(std::rc::Rc::new(sorted_by(xs, natural_cmp)))),
        _ => Err("List.sort expects (List<T>)".into()),
    }
}
/// `List.sortDescending(List<T>) -> List<T>` — the descending companion to `sort`: natural/byte order,
/// reversed. Defined as SORT-then-REVERSE (not a reversed comparator) so it is byte-identical to the
/// PHP leg `array_reverse(__phorj_sort($xs))` — including how equal elements are ordered.
pub(super) fn list_sort_descending(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(xs)] => {
            let mut ys = sorted_by(xs, natural_cmp);
            ys.reverse();
            Ok(Value::List(std::rc::Rc::new(ys)))
        }
        _ => Err("List.sortDescending expects (List<T>)".into()),
    }
}

/// `List.sortWith(List<T>, (T, T) -> int) -> List<T>` — a new list ordered by the comparator (negative
/// ⇒ a before b, like PHP `usort`). The comparator runs on the calling backend via the re-entrant
/// invoker; a fault (or a non-int result) is captured and propagated, and the comparator is not called
/// again after it. A comparator that is not a total order cannot abort the sort ([`stable_order`]).
pub(super) fn list_sort_with(args: &[Value], call: &mut ClosureInvoker) -> Result<Value, String> {
    match args {
        [Value::List(xs), f] => {
            let mut err: Option<String> = None;
            let ys = sorted_by(xs, |a, b| {
                if err.is_some() {
                    return Ordering::Equal;
                }
                match call(f, &[a.clone(), b.clone()]) {
                    Ok(Value::Int(n)) => n.cmp(&0),
                    Ok(_) => {
                        err = Some("List.sortWith comparator must return int".into());
                        Ordering::Equal
                    }
                    Err(e) => {
                        err = Some(e);
                        Ordering::Equal
                    }
                }
            });
            match err {
                Some(e) => Err(e),
                None => Ok(Value::List(std::rc::Rc::new(ys))),
            }
        }
        _ => Err("List.sortWith expects (List<T>, (T, T) -> int)".into()),
    }
}

#[cfg(test)]
#[path = "list_order_tests.rs"]
mod tests;
