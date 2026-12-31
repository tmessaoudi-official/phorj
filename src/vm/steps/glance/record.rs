//! A map whose keys the program names (`["id" => id, "total" => n * price]`), alone or as the object of a `Json`: made
//! where it stays, without its keys and values going over the stack, and without comparing the keys.

use super::lower::Lower;
use super::{Part, Seen, Source, ROOM};
use crate::chunk::{BytecodeProgram, Op};
use crate::value::place::fill;
use crate::value::{HKey, JsonCase, JsonNode, Links, Value, ValueMap};
use crate::vm::Vm;
use std::rc::Rc;

/// The most entries: each place in the code of a longer one would be read as if it began there.
const MOST: usize = 32;

#[derive(Debug)]
pub(in crate::vm::steps) struct Record {
    /// What is calculated first.
    parts: Vec<Part>,
    /// Each key, its value, and the case of `Json` it is wrapped in.
    entries: Vec<(HKey, Source, Option<JsonCase>)>,
    /// The map is the object of a `Json`.
    object: bool,
    /// How many ops it is up to its `MakeMap`, and in all.
    pub(in crate::vm::steps) made: usize,
    pub(in crate::vm::steps) ops: usize,
}

impl Record {
    /// The one that starts at `ip`.
    pub(in crate::vm::steps) fn at(
        program: &BytecodeProgram,
        func: usize,
        ip: usize,
    ) -> Option<Record> {
        if program.functions[func].unchecked {
            return None;
        }
        let mut lower = Lower::new(program, func, usize::MAX);
        let (code, consts) = (lower.code, lower.consts);
        let key = |at: usize| match code.get(at) {
            Some(Op::Const(c)) => match &consts[*c] {
                Value::Str(text) => Some(HKey::Str(text.clone())),
                _ => None,
            },
            _ => None,
        };
        let case = |at: usize| match code.get(at) {
            Some(Op::MakeEnum(desc)) => program.enum_descs[*desc].json,
            _ => None,
        };
        let mut entries: Vec<(HKey, Source, Option<JsonCase>)> = Vec::new();
        let mut at = ip;
        loop {
            let name = key(at)?;
            if entries.iter().any(|(k, ..)| *k == name) {
                return None;
            }
            at += 1;
            let wrap = loop {
                at += lower.op(at)?;
                // None left: the text was no key, the op behind it took it.
                match lower.stack.len().checked_sub(entries.len())? {
                    0 => return None,
                    1 => {}
                    // The values of another literal, which are not calculated with.
                    n if n > ROOM => return None,
                    _ => continue,
                }
                let wrap = case(at).filter(|c| c.arity() == 1);
                at += usize::from(wrap.is_some());
                let ends = key(at).is_some() || matches!(code.get(at), Some(Op::MakeMap(_)));
                if wrap.is_some() || ends {
                    break wrap;
                }
            };
            entries.push((name, *lower.stack.last()?, wrap));
            if entries.len() > MOST {
                return None;
            }
            if let Some(Op::MakeMap(n)) = code.get(at) {
                if *n != entries.len() {
                    return None;
                }
                break;
            }
        }
        let made = at + 1 - ip;
        let object = case(at + 1) == Some(JsonCase::Object);
        Some(Record {
            parts: lower.parts,
            entries,
            object,
            made,
            ops: made + usize::from(object),
        })
    }
}

impl<'a> Vm<'a> {
    /// The map of `record` in the function whose locals begin at `base`. `None`: it is not the usual one, and nothing
    /// happened.
    #[inline]
    pub(in crate::vm::steps) fn recorded(
        &self,
        func: usize,
        base: usize,
        record: &Record,
    ) -> Option<Result<Value, String>> {
        let given = |slot: usize| self.stack.get(base + slot);
        let mut made = [Seen::Bool(false); ROOM];
        if !record.parts.is_empty() {
            let nothing = &mut Value::Unit;
            self.glancer()
                .look(func, &record.parts, &[], given, &mut made, nothing)?;
        }
        let consts = &self.program.functions[func].chunk.consts;
        let mut map = match ValueMap::with_room(record.entries.len()) {
            Ok(map) => map,
            Err(fault) => return Some(Err(fault)),
        };
        for (name, source, wrap) in &record.entries {
            let seen = match *source {
                Source::Given(slot) => Seen::of(given(slot as usize)?),
                Source::Made(i) => made[i as usize],
                Source::Const(c) => Seen::of(&consts[c as usize]),
                Source::JsonNull => Seen::At(&Value::Json(JsonNode::Null)),
            };
            let (key, to) = map.new_entry();
            *key = name.clone();
            match (wrap, seen) {
                (None, seen) => seen.put(to),
                (Some(JsonCase::Int), Seen::Int(n)) => fill(to, Value::Json(JsonNode::Int(n))),
                (Some(JsonCase::Bool), Seen::Bool(b)) => fill(to, Value::Json(JsonNode::Bool(b))),
                (Some(case), seen) => match JsonNode::made(*case, Some(seen.value())) {
                    Ok(node) => fill(to, Value::Json(node)),
                    Err(_) => return None,
                },
            }
        }
        Some(Ok(match record.object {
            true => Value::Json(JsonNode::Object(Links::new(map))),
            false => Value::Map(Rc::new(map)),
        }))
    }
}
