//! Unit tests of the collection, comparison and display kernels (moved out of `value/mod.rs`,
//! Invariant 13).

use super::*;

#[test]
fn build_map_dedups_first_position_last_value() {
    // PHP semantics: a duplicate key keeps its first position but takes the last value.
    let m = build_map(vec![
        (Value::Str("a".into()), Value::Int(1)),
        (Value::Str("b".into()), Value::Int(2)),
        (Value::Str("a".into()), Value::Int(9)),
    ])
    .unwrap();
    // `Value` isn't `PartialEq` (holds `f64`), so compare keys directly + values via `eq_val`.
    assert_eq!(m.len(), 2);
    assert_eq!(m[0].0, HKey::Str("a".into())); // first position kept
    assert!(m[0].1.eq_val(&Value::Int(9))); // last value taken
    assert_eq!(m[1].0, HKey::Str("b".into()));
    assert!(m[1].1.eq_val(&Value::Int(2)));
}

#[test]
fn build_map_rejects_non_hashable_key() {
    let e = build_map(vec![(Value::Float(1.0), Value::Int(1))]).unwrap_err();
    assert!(e.contains("invalid map key"), "{e}");
}

#[test]
fn map_index_found_and_missing() {
    let m: ValueMap<Value> = vec![
        (HKey::Str("x".into()), Value::Int(10)),
        (HKey::Int(2), Value::Str("two".into())),
    ]
    .into();
    assert!(map_index(&m, &Value::Str("x".into()))
        .unwrap()
        .eq_val(&Value::Int(10)));
    assert!(map_index(&m, &Value::Int(2))
        .unwrap()
        .eq_val(&Value::Str("two".into())));
    match map_index(&m, &Value::Str("missing".into())) {
        Err(e) => assert_eq!(e, "map key not found"),
        Ok(_) => panic!("expected missing-key fault"),
    }
}

#[test]
fn hkey_value_round_trip() {
    for v in [Value::Int(7), Value::Bool(true), Value::Str("k".into())] {
        assert!(HKey::from_value(&v).unwrap().to_value().eq_val(&v));
    }
    assert!(HKey::from_value(&Value::Float(1.0)).is_none());
}

#[test]
fn map_eq_is_order_independent() {
    let a = Value::Map(Rc::new(
        vec![
            (HKey::Str("a".into()), Value::Int(1)),
            (HKey::Str("b".into()), Value::Int(2)),
        ]
        .into(),
    ));
    let b = Value::Map(Rc::new(
        vec![
            (HKey::Str("b".into()), Value::Int(2)),
            (HKey::Str("a".into()), Value::Int(1)),
        ]
        .into(),
    ));
    let c = Value::Map(Rc::new(vec![(HKey::Str("a".into()), Value::Int(1))].into()));
    assert!(a.eq_val(&b)); // same entries, different order → equal
    assert!(!a.eq_val(&c)); // different key set → not equal
}

#[test]
fn int_kernels_fault_and_overflow() {
    assert_eq!(int_add(2, 3), Ok(5));
    assert_eq!(int_add(i64::MAX, 1), Err(FAULT_INT_OVERFLOW.to_string()));
    assert_eq!(int_sub(i64::MIN, 1), Err(FAULT_INT_OVERFLOW.to_string()));
    assert_eq!(int_mul(i64::MAX, 2), Err(FAULT_INT_OVERFLOW.to_string()));
    assert_eq!(int_div(7, 2), Ok(3));
    assert_eq!(int_div(1, 0), Err(FAULT_DIV_ZERO.to_string()));
    assert_eq!(int_div(i64::MIN, -1), Err(FAULT_INT_OVERFLOW.to_string()));
    assert_eq!(int_rem(7, 3), Ok(1));
    assert_eq!(int_rem(1, 0), Err(FAULT_MOD_ZERO.to_string()));
    assert_eq!(int_neg(5), Ok(-5));
    assert_eq!(int_neg(i64::MIN), Err(FAULT_INT_OVERFLOW.to_string()));
}

#[test]
fn compare_ord_matches_both_backends() {
    assert_eq!(
        compare_ord(&Value::Int(1), &Value::Int(2)),
        Ok(Some(Ordering::Less))
    );
    assert_eq!(
        compare_ord(&Value::Float(2.0), &Value::Float(2.0)),
        Ok(Some(Ordering::Equal))
    );
    // NaN: comparable type, but no ordering -> Ok(None) (callers project to `false`).
    assert_eq!(
        compare_ord(&Value::Float(f64::NAN), &Value::Float(1.0)),
        Ok(None)
    );
    // Mixed/non-numeric operands are a comparability fault.
    assert!(compare_ord(&Value::Int(1), &Value::Float(1.0)).is_err());
    assert!(compare_ord(&Value::Null, &Value::Null).is_err());
}

#[test]
fn as_display_renders_primitives() {
    assert_eq!(Value::Int(42).as_display().as_deref(), Some("42"));
    assert_eq!(Value::Float(12.0).as_display().as_deref(), Some("12"));
    assert_eq!(
        Value::Float(12.56636).as_display().as_deref(),
        Some("12.56636")
    );
    assert_eq!(Value::Bool(true).as_display().as_deref(), Some("true"));
    assert_eq!(Value::Str("hi".into()).as_display().as_deref(), Some("hi"));
}

#[test]
fn as_display_is_none_for_composite() {
    let inst = Value::Instance(Rc::new(Instance::new(
        "Greeter".into(),
        ClassLayout::new(vec![]),
    )));
    assert!(inst.as_display().is_none());
}

#[test]
fn eq_val_terminates_on_a_reference_cycle() {
    // M-mut.6 / F4: build `a.next = b; b.next = a` (a 2-node instance cycle) and assert `eq_val`
    // returns instead of overflowing the native stack. Without the `visited` guard this test
    // aborts the process via stack overflow; with it, it terminates deterministically.
    let layout = ClassLayout::new(vec!["next".into()]);
    let a = Rc::new(Instance::new("Node".into(), layout.clone()));
    let b = Rc::new(Instance::new("Node".into(), layout));
    a.set_field("next", Value::Instance(b.clone()));
    b.set_field("next", Value::Instance(a.clone()));
    let va = Value::Instance(a);
    let vb = Value::Instance(b);
    // The two cyclic nodes are structurally bisimilar ⇒ equal; the call must terminate.
    assert!(va.eq_val(&vb));
    assert!(va.eq_val(&va.clone()));
}

#[test]
fn eq_val_matches_by_value() {
    assert!(Value::Int(1).eq_val(&Value::Int(1)));
    assert!(!Value::Int(1).eq_val(&Value::Int(2)));
    assert!(!Value::Int(1).eq_val(&Value::Float(1.0))); // no cross-type eq
    assert!(Value::Null.eq_val(&Value::Null)); // null == null
    assert!(!Value::Null.eq_val(&Value::Int(0))); // null != a non-null value
    let a = Value::Enum(Rc::new(EnumVal {
        ty: "Shape".into(),
        variant: "Circle".into(),
        payload: crate::value::Payload::One(Value::Float(2.0)),
    }));
    let b = a.clone();
    assert!(a.eq_val(&b));
}

#[test]
fn type_name_is_stable() {
    assert_eq!(Value::Unit.type_name(), "unit");
    assert_eq!(Value::List(Rc::new(vec![])).type_name(), "list");
    assert_eq!(
        Value::Set(Rc::new(vec![].into_iter().collect())).type_name(),
        "set"
    );
}

#[test]
fn build_set_dedups_first_seen() {
    // First occurrence kept, later duplicates dropped, order preserved (M-RT S7b).
    let s = build_set(vec![
        Value::Int(3),
        Value::Int(1),
        Value::Int(3),
        Value::Int(2),
        Value::Int(1),
    ])
    .unwrap();
    assert!(s.iter().eq(&[HKey::Int(3), HKey::Int(1), HKey::Int(2)]));
    // a non-hashable element faults cleanly, never panics (EV-7).
    assert!(build_set(vec![Value::Float(1.0)]).is_err());
}

#[test]
fn eq_val_sets_are_order_independent() {
    let a = Value::Set(Rc::new(
        vec![HKey::Int(1), HKey::Int(2), HKey::Int(3)]
            .into_iter()
            .collect(),
    ));
    let b = Value::Set(Rc::new(
        vec![HKey::Int(3), HKey::Int(1), HKey::Int(2)]
            .into_iter()
            .collect(),
    ));
    let c = Value::Set(Rc::new(
        vec![HKey::Int(1), HKey::Int(2)].into_iter().collect(),
    ));
    assert!(a.eq_val(&b)); // same membership, different order
    assert!(!a.eq_val(&c)); // different cardinality
}

/// A chain far longer than the native stack could follow, compared in one pass.
#[test]
fn eq_val_follows_a_chain_of_any_length() {
    let layout = ClassLayout::new(vec!["next".into(), "v".into()]);
    let chain = |last: i64| {
        (0..200_000).fold(Value::Int(last), |next, v| {
            let node = Instance::new("Node".into(), layout.clone());
            node.set_field("next", next);
            node.set_field("v", Value::Int(v));
            Value::Instance(Rc::new(node))
        })
    };
    let nested = |last: i64| {
        (0..200_000).fold(Value::Int(last), |next, _| {
            Value::Enum(Rc::new(EnumVal {
                ty: "L".into(),
                variant: "Cons".into(),
                payload: crate::value::Payload::One(next),
            }))
        })
    };
    for (a, b, other) in [
        (chain(0), chain(0), chain(1)),
        (nested(0), nested(0), nested(1)),
    ] {
        assert!(a.eq_val(&b));
        assert!(!a.eq_val(&other));
        // Dropping one would need the stack this test does without.
        std::mem::forget((a, b, other));
    }
}
