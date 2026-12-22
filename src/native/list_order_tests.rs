//! `stable_order` (SORTWITH-PANIC): the same answer as std's stable sort for a total comparator, and no
//! panic, no hang and a permutation for a comparator that is not one.

use super::*;

/// A deterministic pseudo-random sequence (an LCG), so a failure reproduces.
fn lcg(seed: u64) -> impl FnMut() -> u64 {
    let mut s = seed;
    move || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        s >> 33
    }
}

#[test]
fn stable_order_matches_std_stable_sort_for_a_total_order() {
    let mut next = lcg(7);
    for n in 0..300 {
        // Few distinct keys, so most comparisons tie and stability decides the answer.
        let keys: Vec<i64> = (0..n).map(|_| (next() % 9) as i64).collect();
        let xs: Vec<Value> = keys.iter().map(|k| Value::Int(*k)).collect();
        let got = stable_order(&xs, natural_cmp);
        let mut want: Vec<usize> = (0..n).collect();
        want.sort_by_key(|&i| keys[i]);
        assert_eq!(got, want, "n={n}");
    }
}

/// Structured shapes (runs ascending and descending, with ties), where an adaptive sort takes its shortcuts.
fn shapes(n: usize) -> Vec<(&'static str, Vec<i64>)> {
    let n64 = n as i64;
    vec![
        ("sorted", (0..n64).collect()),
        ("reversed", (0..n64).rev().collect()),
        ("reversed-ties", (0..n64).rev().map(|k| k / 3).collect()),
        ("sawtooth", (0..n64).map(|k| k % 37).collect()),
        ("down-sawtooth", (0..n64).map(|k| 36 - k % 37).collect()),
        ("organ-pipe", (0..n64).map(|k| k.min(n64 - 1 - k)).collect()),
        ("constant", vec![5; n]),
    ]
}

#[test]
fn stable_order_matches_std_stable_sort_on_structured_shapes() {
    for n in [0, 1, 2, 3, 15, 16, 17, 31, 33, 100, 257, 1000] {
        for (shape, keys) in shapes(n) {
            let xs: Vec<Value> = keys.iter().map(|k| Value::Int(*k)).collect();
            let mut want: Vec<usize> = (0..n).collect();
            want.sort_by_key(|&i| keys[i]);
            assert_eq!(stable_order(&xs, natural_cmp), want, "{shape} n={n}");
        }
    }
}

/// SORTWITH-PANIC follow-up (6C, 2026-12-06): an already-ordered or reversed list costs about one comparator
/// call per element, as with std's adaptive sort; the first version ran every merge pass and was 5-10x slower
/// on such input (`sortWith` over 5 000 ints: 14 ms with std, 70 ms sorted and 140 ms reversed).
#[test]
fn stable_order_is_linear_on_sorted_and_reversed_input() {
    let n = 5000;
    // Blocks of 16, each reversed but ascending across blocks: every run is in order against the next, so
    // only the merge skip keeps this linear.
    let blocks: Vec<i64> = (0..n as i64).map(|k| 16 * (k / 16) + 15 - k % 16).collect();
    let cases = shapes(n)
        .into_iter()
        .take(2)
        .chain([("block-reversed", blocks)]);
    for (shape, keys) in cases {
        let xs: Vec<Value> = keys.iter().map(|k| Value::Int(*k)).collect();
        let mut calls = 0usize;
        stable_order(&xs, |a, b| {
            calls += 1;
            natural_cmp(a, b)
        });
        assert!(
            calls < 2 * n,
            "{shape}: {calls} comparator calls for {n} elements"
        );
    }
    // An ordered list asks about each adjacent pair exactly once (n - 1 calls).
    for n in [2, 3, 16, 17, 100] {
        let xs: Vec<Value> = (0..n as i64).map(Value::Int).collect();
        let mut calls = 0usize;
        stable_order(&xs, |a, b| {
            calls += 1;
            natural_cmp(a, b)
        });
        assert_eq!(calls, n - 1, "sorted n={n}");
    }
}

/// A boxed comparator, so one test can try several.
type Cmp = dyn FnMut(&Value, &Value) -> Ordering;

#[test]
fn stable_order_survives_a_comparator_that_is_not_a_total_order() {
    let mut next = lcg(11);
    let nan_cmp = |a: &Value, b: &Value| match (a, b) {
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y).unwrap_or(Ordering::Greater),
        _ => Ordering::Equal,
    };
    for n in 0..300 {
        let xs: Vec<Value> = (0..n)
            .map(|i| {
                Value::Float(if i % 7 == 0 {
                    f64::NAN
                } else {
                    (next() % 101) as f64
                })
            })
            .collect();
        let mut coin = lcg(n as u64);
        let comparators: Vec<Box<Cmp>> = vec![
            Box::new(nan_cmp),
            Box::new(|_: &Value, _: &Value| Ordering::Greater),
            Box::new(|_: &Value, _: &Value| Ordering::Less),
            Box::new(move |_: &Value, _: &Value| match coin() % 3 {
                0 => Ordering::Less,
                1 => Ordering::Equal,
                _ => Ordering::Greater,
            }),
        ];
        for (k, mut cmp) in comparators.into_iter().enumerate() {
            let mut got = stable_order(&xs, &mut *cmp);
            got.sort_unstable();
            assert_eq!(
                got,
                (0..n).collect::<Vec<_>>(),
                "n={n}, comparator {k}: not a permutation"
            );
        }
    }
}

/// The kinds DEC-826 orders beside numbers, in the sort's order and in the folds'.
#[test]
fn the_comparators_order_bytes_bools_and_tuples() {
    let b = |x: &[u8]| Value::Bytes(x.to_vec().into());
    let t = |xs: Vec<Value>| Value::List(xs.into());
    let nan = || Value::Float(f64::NAN);
    for (lo, hi) in [
        (b(b"10"), b(b"9")),
        (b(b""), b(b"\x00")),
        (b(b"~"), b(b"\xff")),
        (Value::Bool(false), Value::Bool(true)),
        (
            t(vec![Value::Int(1), b(b"z")]),
            t(vec![Value::Int(2), b(b"a")]),
        ),
        (
            t(vec![Value::Int(1), b(b"a")]),
            t(vec![Value::Int(1), b(b"b")]),
        ),
    ] {
        for cmp in [natural_cmp, fold_cmp] {
            assert_eq!(cmp(&lo, &hi), Ordering::Less, "{lo:?} {hi:?}");
            assert_eq!(cmp(&hi, &lo), Ordering::Greater, "{lo:?} {hi:?}");
            assert_eq!(cmp(&lo, &lo), Ordering::Equal, "{lo:?}");
        }
    }
    // The sort is total: a NaN of either sign after everything, and equal to another.
    let minus = Value::Float(-f64::NAN);
    assert_eq!(
        natural_cmp(&nan(), &Value::Float(f64::INFINITY)),
        Ordering::Greater
    );
    assert_eq!(
        natural_cmp(&Value::Float(f64::NEG_INFINITY), &minus),
        Ordering::Less
    );
    assert_eq!(natural_cmp(&minus, &nan()), Ordering::Equal);
    assert_eq!(
        natural_cmp(
            &t(vec![nan(), Value::Int(1)]),
            &t(vec![minus, Value::Int(2)])
        ),
        Ordering::Less
    );
}
