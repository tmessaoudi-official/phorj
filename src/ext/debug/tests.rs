//! `Core.DebugModule` renderer unit tests (sibling file per Invariant 13): the v1 format is a versioned
//! contract (the PHP twin renders byte-identically), so these tests PIN it.

use super::natives::*;
use crate::value::Value;
use crate::value::{ClassLayout, EnumVal, Instance, JsonNode};
use std::rc::Rc;

fn r(v: &Value) -> String {
    render(v, 0, &mut Vec::new(), crate::limits::NativeStack::here()).unwrap()
}

#[test]
fn scalars_ride_the_canonical_kernel_and_strings_quote() {
    assert_eq!(r(&Value::Int(42)), "42");
    assert_eq!(r(&Value::Bool(true)), "true");
    assert_eq!(r(&Value::Null), "null");
    assert_eq!(r(&Value::Unit), "empty");
    assert_eq!(r(&Value::Str("a\"b\\c\nd".into())), "\"a\\\"b\\\\c\\nd\"");
}

#[test]
fn short_containers_inline_long_ones_wrap() {
    let short = Value::List(Rc::new(vec![Value::Int(1), Value::Int(2), Value::Int(3)]));
    assert_eq!(r(&short), "[1, 2, 3]");
    let long = Value::List(Rc::new(
        (0..12)
            .map(|i| Value::Str(format!("item-{i}").into()))
            .collect(),
    ));
    let out = r(&long);
    assert!(out.starts_with("[\n    \"item-0\""), "{out}");
    assert!(out.ends_with("\n]"), "{out}");
    let map = Value::Map(Rc::new(
        vec![(crate::value::HKey::Str("k".into()), Value::Int(1))].into(),
    ));
    assert_eq!(r(&map), "{ \"k\" => 1 }");
}

#[test]
fn instances_render_class_and_sorted_fields() {
    let layout = ClassLayout::new(vec!["age".into(), "name".into()]);
    let inst = Instance::new("User".into(), layout);
    inst.set_field("name", Value::Str("Ada".into()));
    inst.set_field("age", Value::Int(36));
    let out = r(&Value::Instance(Rc::new(inst)));
    assert_eq!(out, "User { age: 36, name: \"Ada\" }");
}

#[test]
fn secret_is_redacted_never_walks_its_value_field() {
    // DEC-263: a `Secret<T>` NEVER reveals its wrapped value through `Debug.dump` — the leak this
    // pins was that this renderer walked the private `value` field like any other instance.
    let layout = ClassLayout::new(vec!["value".into()]);
    let secret = Instance::new("Secret".into(), layout);
    secret.set_field("value", Value::Str("s3cr3t-token".into()));
    let out = r(&Value::Instance(Rc::new(secret)));
    assert_eq!(out, "Secret(<redacted>)");
    assert!(!out.contains("s3cr3t"), "plaintext leaked: {out}");

    // Transitive: a secret nested inside another instance is redacted in place, host fields intact.
    let host_layout = ClassLayout::new(vec!["apiKey".into(), "host".into()]);
    let host = Instance::new("Config".into(), host_layout);
    let inner_layout = ClassLayout::new(vec!["value".into()]);
    let inner = Instance::new("Secret".into(), inner_layout);
    inner.set_field("value", Value::Str("nested-secret".into()));
    host.set_field("apiKey", Value::Instance(Rc::new(inner)));
    host.set_field("host", Value::Str("api.example.com".into()));
    let out = r(&Value::Instance(Rc::new(host)));
    assert!(out.contains("apiKey: Secret(<redacted>)"), "{out}");
    assert!(out.contains("host: \"api.example.com\""), "{out}");
    assert!(!out.contains("nested-secret"), "transitive leak: {out}");
}

#[test]
fn enums_render_qualified_with_payload() {
    let bare = Value::Enum(Rc::new(EnumVal {
        ty: "Color".into(),
        variant: "Red".into(),
        payload: crate::value::Payload::Zero,
    }));
    assert_eq!(r(&bare), "Color.Red");
    let with = |payload| {
        Value::Enum(Rc::new(EnumVal {
            ty: "Shape".into(),
            variant: "Of".into(),
            payload,
        }))
    };
    let two = vec![Value::Int(7), Value::Bool(true)];
    assert_eq!(
        r(&with(crate::value::Payload::from_vec(two))),
        "Shape.Of(7, true)"
    );
    assert_eq!(r(&Value::Json(JsonNode::Null)), "Json.Null");
    let seven = Value::Json(JsonNode::Int(7));
    assert_eq!(r(&seven), "Json.Int(7)");
    let held = JsonNode::Array(crate::value::Links::new(vec![seven]));
    let of_enum = with(crate::value::Payload::One(Value::List(Rc::new(vec![
        Value::Int(7),
    ]))));
    // A node is written like the enum value it stands for.
    assert_eq!(
        r(&Value::Json(held)).replace("Json.Array", "Shape.Of"),
        r(&of_enum).replace("7", "Json.Int(7)")
    );
}

#[test]
fn cycles_cut_as_recursion_but_dags_render_twice() {
    // A true cycle is impossible to build from safe constructors here, so simulate the DAG half:
    // the same Rc list appearing twice renders twice (only genuine cycles cut).
    let shared = Rc::new(vec![Value::Int(1)]);
    let dag = Value::List(Rc::new(vec![
        Value::List(shared.clone()),
        Value::List(shared),
    ]));
    assert_eq!(r(&dag), "[[1], [1]]");
}

#[test]
fn bytes_hex_and_truncation() {
    assert_eq!(r(&Value::Bytes(Rc::new(vec![1, 2, 0xff]))), "b\"0102ff\"");
    let big = Value::Bytes(Rc::new(vec![0xab; 40]));
    let out = r(&big);
    assert!(out.ends_with("\" (+8 more)"), "{out}");
}

/// DEBUG-DUMP-DROPS-CLOSING-BRACE: a brace container whose last part ends in `}` (a nested map or an
/// instance) lost that `}`: the inline form trimmed EVERY trailing close, not one. The PHP twin builds
/// it directly and was right.
#[test]
fn a_brace_container_ending_in_a_brace_keeps_every_closing_brace() {
    use crate::value::HKey;
    let map = |k: &str, v: Value| Value::Map(Rc::new(vec![(HKey::Str(k.into()), v)].into()));
    assert_eq!(
        r(&map("a", map("b", Value::Int(1)))),
        "{ \"a\" => { \"b\" => 1 } }"
    );
    assert_eq!(
        r(&map("a", map("b", map("c", Value::Int(3))))),
        "{ \"a\" => { \"b\" => { \"c\" => 3 } } }"
    );
    // 61 bytes when right, 60 with the brace dropped: it must wrap, as on PHP.
    let s37 = Value::Str("s".repeat(37).into());
    assert_eq!(
        r(&map("k", map("j", s37))),
        format!("{{\n    \"k\" => {{ \"j\" => \"{}\" }}\n}}", "s".repeat(37))
    );
}
