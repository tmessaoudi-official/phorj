//! `PhStr` unit tests (split out of `phstr.rs`, Invariant 13).

use super::*;

#[test]
fn sizes_hold_the_32_byte_value_budget() {
    assert_eq!(std::mem::size_of::<PhStr>(), 24);
    assert_eq!(std::mem::size_of::<crate::value::Value>(), 32);
}

#[test]
fn inline_vs_heap_split_at_cap() {
    assert!(matches!(PhStr::new("x"), PhStr::Inline { .. }));
    assert!(matches!(
        PhStr::new(&"a".repeat(INLINE_CAP)),
        PhStr::Inline { .. }
    ));
    assert!(matches!(
        PhStr::new(&"a".repeat(INLINE_CAP + 1)),
        PhStr::Heap(_)
    ));
    // Literals are always heap (interned + hash-cached), even short ones.
    assert!(matches!(PhStr::literal("a"), PhStr::Heap(_)));
}

#[test]
fn equality_is_value_based_across_variants() {
    let i = PhStr::new("alpha");
    let h = PhStr::literal("alpha");
    assert_eq!(i, h);
    assert_eq!(h, i);
    assert_eq!(i, "alpha");
    assert_ne!(i, PhStr::new("beta"));
}

#[test]
fn concat_stays_inline_when_short_and_heaps_when_long() {
    let a = PhStr::literal("alpha");
    let b = PhStr::literal("beta");
    let s = PhStr::concat(&a, &b).unwrap();
    assert!(matches!(s, PhStr::Inline { .. }));
    assert_eq!(s.as_str(), "alphabeta");
    assert_eq!(s.len(), 9);

    let long = PhStr::new(&"x".repeat(20));
    let l = PhStr::concat(&long, &long).unwrap();
    assert!(matches!(l, PhStr::Heap(_)));
    assert_eq!(l.len(), 40);
}

#[test]
fn concat_multibyte_is_utf8_safe() {
    let a = PhStr::new("héllo");
    let b = PhStr::new("wörld");
    let s = PhStr::concat(&a, &b).unwrap();
    assert_eq!(s.as_str(), "héllowörld");
}

#[test]
fn hash_is_cached_and_consistent_across_variants() {
    let h = PhStr::literal("gamma");
    let i = PhStr::new("gamma");
    assert_eq!(h.cached_hash(), i.cached_hash());
    assert_ne!(h.cached_hash(), 0);
    // Second call returns the cached value (same result, exercised path).
    assert_eq!(h.cached_hash(), h.cached_hash());
}

#[test]
fn ordering_matches_str_ordering() {
    let mut v = [PhStr::new("b"), PhStr::literal("a"), PhStr::new("ab")];
    v.sort();
    let sorted: Vec<&str> = v.iter().map(|s| s.as_str()).collect();
    assert_eq!(sorted, vec!["a", "ab", "b"]);
}

#[test]
fn display_and_debug_match_string_rendering() {
    let s = PhStr::new("he\"y");
    assert_eq!(format!("{s}"), "he\"y");
    assert_eq!(format!("{s:?}"), format!("{:?}", "he\"y"));
}

#[test]
fn deref_gives_str_apis() {
    let s = PhStr::new("hello world");
    assert!(s.starts_with("hello"));
    assert_eq!(s.split(' ').count(), 2);
}

#[test]
fn into_string_round_trips() {
    let s: String = PhStr::literal("round trip").into();
    assert_eq!(s, "round trip");
    let long: String = PhStr::new(&"y".repeat(50)).into();
    assert_eq!(long.len(), 50);
}

#[test]
fn char_count_is_cached_and_kept_right_by_in_place_appends() {
    // DEC-677: `String.length` is the codepoint count, cached on a heap string. An in-place append
    // after the count was cached must add the appended text's own count.
    let mut s = PhStr::heap("x".repeat(30));
    assert_eq!(s.char_count(), 30);
    assert!(s.append_in_place("é😀".as_bytes()));
    assert_eq!(s.char_count(), 32);
    assert_eq!(s.len(), 30 + 2 + 4);
    assert!(s.append_in_place(b"ab"));
    assert_eq!(s.char_count(), 34);
    // Never counted before the append: counted fresh afterwards.
    let mut t = PhStr::heap("ü".repeat(12));
    assert!(t.append_in_place(b"z"));
    assert_eq!(t.char_count(), 13);
    assert_eq!(PhStr::new("café").char_count(), 4);
    assert_eq!(PhStr::literal(&"ñ".repeat(20)).char_count(), 20);
}

#[test]
fn a_refilled_text_is_the_new_one_and_nobody_else_sees_it() {
    let long = |c: &str| c.repeat(40);
    let same = |a: &PhStr, b: &str| {
        let b = PhStr::new(b);
        assert_eq!(a, &b);
        assert_eq!(a.cached_hash(), b.cached_hash());
        assert_eq!(a.char_count(), b.char_count());
    };
    let mut s = PhStr::heap(long("x"));
    let (_, _) = (s.cached_hash(), s.char_count());
    for next in [
        long("y"),
        "é".repeat(20),
        "z".repeat(23),
        "short".into(),
        long("w"),
    ] {
        s.refill(&next, next.is_ascii()).expect("room");
        same(&s, &next);
    }
    // Held twice: the other one keeps its text.
    let other = s.clone();
    s.refill(&long("v"), true).expect("room");
    same(&other, &long("w"));
    same(&s, &long("v"));
    // A buffer much larger than the text is not kept for it.
    let mut big = PhStr::heap("b".repeat(10_000));
    big.refill(&long("c"), true).expect("room");
    let PhStr::Heap(held) = &big else {
        panic!("a long text is on the heap");
    };
    assert!(held.s.capacity() < 200, "{}", held.s.capacity());
}
