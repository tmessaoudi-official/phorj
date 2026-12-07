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
