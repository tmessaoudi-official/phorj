//! Putting a value where it stays in the parts it is made of. One that is put together somewhere else and then moved
//! as a whole makes the processor wait until its parts are written: that was a quarter of the time of a small
//! callback.

use super::{JsonNode, Value};
use crate::phstr::{PhStr, INLINE_CAP};
use std::mem::{forget, replace};
use std::rc::Rc;

/// `to`, which holds nothing, becomes `v`.
#[inline(always)]
pub(crate) fn fill(to: &mut Value, v: Value) {
    debug_assert!(matches!(to, Value::Unit));
    forget(replace(to, v));
}

/// A copy of `from` in `to`, which holds nothing.
#[inline(always)]
pub(crate) fn copy(to: &mut Value, from: &Value) {
    match from {
        Value::Int(n) => fill(to, Value::Int(*n)),
        Value::Instance(x) => fill(to, Value::Instance(Rc::clone(x))),
        Value::List(x) => fill(to, Value::List(Rc::clone(x))),
        Value::Map(x) => fill(to, Value::Map(Rc::clone(x))),
        Value::Str(PhStr::Heap(x)) => fill(to, Value::Str(PhStr::Heap(Rc::clone(x)))),
        Value::Json(JsonNode::Int(n)) => fill(to, Value::Json(JsonNode::Int(*n))),
        Value::Json(JsonNode::Object(x)) => fill(to, Value::Json(JsonNode::Object(x.clone()))),
        other => *to = other.clone(),
    }
}

/// The text `s` in `to`, which holds nothing.
#[inline(always)]
pub(crate) fn text(to: &mut Value, s: &str) {
    match s.len() {
        0..=INLINE_CAP => fill(to, Value::Str(PhStr::short(s))),
        _ => fill(to, Value::Str(PhStr::new(s))),
    }
}

/// `v` in `to`, which holds nothing.
#[inline(always)]
pub(crate) fn give(to: &mut Value, v: Value) {
    match v {
        Value::Int(n) => fill(to, Value::Int(n)),
        Value::Instance(x) => fill(to, Value::Instance(x)),
        Value::List(x) => fill(to, Value::List(x)),
        Value::Map(x) => fill(to, Value::Map(x)),
        Value::Enum(x) => fill(to, Value::Enum(x)),
        Value::Str(PhStr::Heap(x)) => fill(to, Value::Str(PhStr::Heap(x))),
        Value::Json(JsonNode::Int(n)) => fill(to, Value::Json(JsonNode::Int(n))),
        Value::Json(JsonNode::Bool(b)) => fill(to, Value::Json(JsonNode::Bool(b))),
        Value::Json(JsonNode::Object(x)) => fill(to, Value::Json(JsonNode::Object(x))),
        Value::Json(JsonNode::Array(x)) => fill(to, Value::Json(JsonNode::Array(x))),
        #[cfg(feature = "json")]
        Value::Json(JsonNode::Later(x)) => fill(to, Value::Json(JsonNode::Later(x))),
        other => fill(to, other),
    }
}

/// [`give`] of what a function made. Taken apart where the function left it: a move of the whole comes too soon.
#[inline(always)]
pub(crate) fn give_made(to: &mut Value, made: Result<Value, String>) -> Result<(), String> {
    match made {
        Ok(Value::Int(n)) => fill(to, Value::Int(n)),
        Ok(Value::Bool(b)) => fill(to, Value::Bool(b)),
        Ok(Value::Instance(x)) => fill(to, Value::Instance(x)),
        Ok(Value::List(x)) => fill(to, Value::List(x)),
        Ok(Value::Map(x)) => fill(to, Value::Map(x)),
        Ok(Value::Enum(x)) => fill(to, Value::Enum(x)),
        Ok(Value::Str(PhStr::Heap(x))) => fill(to, Value::Str(PhStr::Heap(x))),
        Ok(other) => fill(to, other),
        Err(e) => return Err(e),
    }
    Ok(())
}

/// What `from` holds is in `to` afterwards. `from` holds nothing then, or a number or truth value still: nothing to free.
#[inline(always)]
pub(crate) fn shift(to: &mut Value, from: &mut Value) {
    *to = Value::Unit;
    match from {
        Value::Int(n) => fill(to, Value::Int(*n)),
        Value::Bool(b) => fill(to, Value::Bool(*b)),
        from => give(to, replace(from, Value::Unit)),
    }
}

/// What `change` makes of the value in `at` is there afterwards.
#[inline(always)]
pub(crate) fn changed(at: &mut Value, change: impl FnOnce(Value) -> Value) {
    let v = replace(at, Value::Unit);
    fill(at, change(v));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{HKey, ValueMap};

    fn some() -> Vec<Value> {
        let mut map = ValueMap::default();
        map.insert(HKey::Int(1), Value::Int(2)).expect("room");
        vec![
            Value::Unit,
            Value::Null,
            Value::Bool(true),
            Value::Int(-7),
            Value::Float(0.5),
            Value::Str("short".into()),
            Value::Str("a text that is too long to be inline".into()),
            Value::Bytes(Rc::new(vec![1, 2])),
            Value::List(Rc::new(vec![Value::Int(1)])),
            Value::Map(Rc::new(map)),
            Value::Json(JsonNode::Null),
            Value::Json(JsonNode::Bool(true)),
            Value::Json(JsonNode::Int(4)),
            Value::Json(JsonNode::Float(1.5)),
        ]
    }

    #[test]
    fn a_value_put_in_place_is_that_value() {
        for v in some() {
            let told = format!("{v:?}");
            let mut to = Value::Unit;
            copy(&mut to, &v);
            assert_eq!(format!("{to:?}"), told);
            let (mut to, mut from) = (Value::Str("something else held here before".into()), v);
            shift(&mut to, &mut from);
            assert_eq!(format!("{to:?}"), told);
            assert!(
                matches!(from, Value::Unit | Value::Int(_) | Value::Bool(_)),
                "{told} is moved"
            );
            changed(&mut to, |v| Value::List(Rc::new(vec![v])));
            assert_eq!(format!("{to:?}"), format!("List([{told}])"));
            let (v, mut made) = (to, Value::Unit);
            assert_eq!(give_made(&mut made, Err("no".into())), Err("no".into()));
            assert!(matches!(made, Value::Unit));
            assert_eq!(give_made(&mut made, Ok(v)), Ok(()));
            assert_eq!(format!("{made:?}"), format!("List([{told}])"));
        }
    }

    /// What is written over is given back, and a copy counts.
    #[test]
    fn nothing_is_lost_or_freed_twice() {
        let held = Rc::new(vec![Value::Int(1)]);
        let v = Value::List(Rc::clone(&held));
        let mut to = Value::Unit;
        copy(&mut to, &v);
        assert_eq!(Rc::strong_count(&held), 3);
        let mut from = v;
        shift(&mut to, &mut from);
        assert_eq!(Rc::strong_count(&held), 2);
        changed(&mut to, |_| Value::Unit);
        assert_eq!(Rc::strong_count(&held), 1);
    }
}
