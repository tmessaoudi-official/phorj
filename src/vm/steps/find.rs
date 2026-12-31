//! `Map.get` of a local, or of the map in a local `Json`, and `local["key"]`. Neither what is searched nor the key is
//! copied for it.

use super::{Steps, AHEAD};
use crate::chunk::Op;
use crate::value::{JsonNode, Value};

#[derive(Debug)]
enum Key {
    Local(usize),
    Const(usize),
}

#[derive(Debug)]
pub(super) struct Find {
    slot: usize,
    /// The map is what the `Json` in the local holds.
    inside: bool,
    /// `local["key"]`: when nothing is there it is a fault.
    index: bool,
    key: Key,
    /// How many ops it is.
    pub(super) ops: usize,
}

impl Find {
    /// The lookup that starts at the beginning of `code`.
    pub(super) fn at(code: &[Op]) -> Option<Find> {
        let [Op::GetLocal(slot), rest @ ..] = code else {
            return None;
        };
        let inside = matches!(rest.first(), Some(Op::GetEnumField(0)));
        let [key, op, ..] = &rest[usize::from(inside)..] else {
            return None;
        };
        let key = match key {
            Op::GetLocal(key) => Key::Local(*key),
            Op::Const(key) => Key::Const(*key),
            _ => return None,
        };
        let index = match op {
            // With a local as the key it is [`super::Step::Item`].
            Op::Index if !inside && matches!(key, Key::Const(_)) => true,
            Op::CallNative(idx, 2) => {
                let of = &crate::native::registry()[*idx];
                if (of.module, of.name) != ("Core.Map", "get") {
                    return None;
                }
                false
            }
            _ => return None,
        };
        Some(Find {
            slot: *slot,
            inside,
            index,
            key,
            ops: 3 + usize::from(inside),
        })
    }

    /// What it finds; `None`: it is not the usual one.
    #[inline(always)]
    pub(super) fn of<'v>(&self, locals: &'v [Value], consts: &'v [Value]) -> Option<&'v Value> {
        let key = match self.key {
            Key::Local(slot) => &locals[slot],
            Key::Const(c) => &consts[c],
        };
        let map = match (&locals[self.slot], self.inside) {
            (Value::Map(m), false) => &**m,
            (Value::Json(JsonNode::Object(m)), true) => &**m,
            (of, false) if self.index => return element(of, key),
            _ => return None,
        };
        match map.find(key)?.ok()? {
            None if self.index => None,
            found => Some(found.unwrap_or(&Value::Null)),
        }
    }
}

/// `of[key]`, if it is there.
#[inline(always)]
pub(super) fn element<'v>(of: &'v Value, key: &Value) -> Option<&'v Value> {
    match (of, key) {
        (Value::List(xs), Value::Int(i)) => xs.get(usize::try_from(*i).ok()?),
        (Value::Map(m), _) => m.find(key)?.ok()?,
        _ => None,
    }
}

/// Where a function is left from `ip` on when nothing happens before but that the value on top goes down local by
/// local: the first of them, if there is one, and the place behind the `Return`.
pub(super) fn way_out(code: &[Op], ip: usize) -> Option<(Option<usize>, usize)> {
    let (mut at, mut first, mut last) = (ip, None, None);
    for _ in 0..AHEAD {
        match code.get(at)? {
            Op::SetLocal(slot) if last.is_none_or(|l| l == slot + 1) => {
                first = first.or(Some(*slot));
                last = Some(*slot);
                at += 1;
            }
            Op::Jump(to) if *to > at => at = *to,
            Op::Return => return Some((first, at + 1)),
            _ => return None,
        }
    }
    None
}

impl Steps {
    pub(super) fn found(&self, find: u32) -> &Find {
        &self.finds[find as usize]
    }
}
