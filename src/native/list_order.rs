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

/// Insertion-sorted run length before the merge passes.
const RUN: usize = 16;

/// The stable ascending order of `xs` under `cmp`, as indices into `xs` — a bottom-up merge sort over
/// insertion-sorted runs. It cannot panic or loop whatever `cmp` answers: every loop is bounded by an
/// index, and `cmp` only ever chooses which of two in-bounds indices moves first. The comparator always
/// receives the EARLIER element first (`cmp(earlier, later) == Greater` ⇒ they swap), the argument order
/// PHP's `usort` uses. Sorting indices moves `usize`s, never `Value`s; the caller clones each element
/// once, as the old `(**xs).clone()` did.
pub(super) fn stable_order(
    xs: &[Value],
    mut cmp: impl FnMut(&Value, &Value) -> Ordering,
) -> Vec<usize> {
    let n = xs.len();
    let mut a: Vec<usize> = (0..n).collect();
    for start in (0..n).step_by(RUN) {
        let end = (start + RUN).min(n);
        for i in start + 1..end {
            let mut j = i;
            while j > start && cmp(&xs[a[j - 1]], &xs[a[j]]) == Ordering::Greater {
                a.swap(j - 1, j);
                j -= 1;
            }
        }
    }
    let mut b = vec![0usize; n];
    let mut width = RUN;
    while width < n {
        for lo in (0..n).step_by(2 * width) {
            let mid = (lo + width).min(n);
            let hi = (lo + 2 * width).min(n);
            let (mut i, mut j) = (lo, mid);
            for slot in &mut b[lo..hi] {
                // Take the right run's head only when the left one is STRICTLY greater: ties keep the
                // earlier element first (stability).
                let right = i == mid || (j < hi && cmp(&xs[a[i]], &xs[a[j]]) == Ordering::Greater);
                if right {
                    *slot = a[j];
                    j += 1;
                } else {
                    *slot = a[i];
                    i += 1;
                }
            }
        }
        std::mem::swap(&mut a, &mut b);
        width *= 2;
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
