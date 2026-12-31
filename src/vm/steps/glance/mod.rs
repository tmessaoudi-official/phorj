//! A function that only looks: at its arguments, at what lies inside them, at numbers it calculates from them; and
//! gives back what it found, or stores it in one field as the last thing it does (`x => x * 2`, a getter, a `match`
//! over the cases of a `Json`). Such a call needs no frame, and no value is copied for it before the result. Until its
//! end it changes nothing, so whatever is unusual, a fault too, is left to an ordinary call.

mod lower;
mod record;

use super::{length, Sum, Table, Vm};
use crate::chunk::{BytecodeProgram, SeqOrd};
use crate::phstr::PhStr;
use crate::value::place::{copy, fill};
use crate::value::{self, JsonNode, Links, Value, ValueMap};
use crate::vm::{cmp_seq, FieldCache};
use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;

pub(super) use record::Record;

/// Where a part takes a value from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    /// An argument, or a local of the function a [`Record`] is in.
    Given(u32),
    Made(u32),
    Const(u32),
    /// The `null` of `Json`.
    JsonNull,
}

/// One step of looking. The last `u32` is the place in `made` for what it gives, or where it goes on when it is not so.
#[derive(Clone, Copy, Debug)]
enum Part {
    Move(Source, u32),
    Payload(Source, u32, u32),
    Tag(Source, u32, u32),
    Cases(Source, u32),
    /// Whether it is `null`, or is not.
    Null(Source, bool, u32),
    Branch(Source, u32),
    Jump(u32),
    /// `Map.get`.
    Find(Source, Source, u32),
    Length(Source, u32),
    /// The field that the op at the second reads.
    Field(Source, u32, u32),
    Sum(Sum, Source, Source, u32),
    SumF(Sum, Source, Source, u32),
    Order(SeqOrd, Source, Source, u32),
    /// Whether two are equal, or are not.
    Same(bool, Source, Source, u32),
    Not(Source, u32),
    Give(Source),
    GiveField(Source, u32),
    /// The field that the op at the second sets, and its value. The function itself then gives `Unit`.
    Store(Source, u32, Source),
    /// For an ordinary call.
    Leave,
}

#[derive(Debug)]
pub(in crate::vm) struct Glance {
    parts: Vec<Part>,
    tables: Vec<Table>,
    /// How often it did not come to its end.
    missed: Cell<u32>,
}

/// How many values are made at most before the first of them is of no use any more.
const ROOM: usize = 8;

/// After so many misses the function is only called.
const MISSES: u32 = 1000;

/// A value, or what is inside one, where it lies.
#[derive(Clone, Copy)]
enum Seen<'v> {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(&'v PhStr),
    List(&'v Links<Vec<Value>>),
    Map(&'v Links<ValueMap<Value>>),
    /// Any other.
    At(&'v Value),
}

impl<'v> Seen<'v> {
    #[inline(always)]
    fn of(v: &'v Value) -> Seen<'v> {
        match v {
            Value::Int(n) => Seen::Int(*n),
            Value::Float(x) => Seen::Float(*x),
            Value::Bool(b) => Seen::Bool(*b),
            other => Seen::At(other),
        }
    }

    /// A copy, read in the parts it was written in: to load it as a whole the processor would wait for them.
    #[inline(always)]
    fn again(&self) -> Seen<'v> {
        match self {
            Seen::Int(n) => Seen::Int(*n),
            Seen::Float(x) => Seen::Float(*x),
            Seen::Bool(b) => Seen::Bool(*b),
            Seen::Text(s) => Seen::Text(s),
            Seen::List(xs) => Seen::List(xs),
            Seen::Map(m) => Seen::Map(m),
            Seen::At(v) => Seen::At(v),
        }
    }

    #[inline(always)]
    fn put(self, to: &mut Value) {
        match self {
            Seen::Int(n) => fill(to, Value::Int(n)),
            Seen::Float(x) => fill(to, Value::Float(x)),
            Seen::Bool(b) => fill(to, Value::Bool(b)),
            Seen::At(v) => copy(to, v),
            seen => fill(to, seen.value()),
        }
    }

    #[inline(always)]
    fn value(self) -> Value {
        match self {
            Seen::Int(n) => Value::Int(n),
            Seen::Float(x) => Value::Float(x),
            Seen::Bool(b) => Value::Bool(b),
            Seen::Text(s) => Value::Str(s.clone()),
            Seen::List(xs) => Value::List(xs.shared()),
            Seen::Map(m) => Value::Map(m.shared()),
            Seen::At(v) => v.clone(),
        }
    }

    /// The field of a value: what a `RefCell` holds is not looked at where it lies.
    #[inline(always)]
    fn plain(v: &Value) -> Option<Seen<'v>> {
        Some(match v {
            Value::Int(n) => Seen::Int(*n),
            Value::Float(x) => Seen::Float(*x),
            Value::Bool(b) => Seen::Bool(*b),
            Value::Null => Seen::At(&Value::Null),
            _ => return None,
        })
    }

    #[inline(always)]
    fn payload(self, i: usize) -> Option<Seen<'v>> {
        match self {
            Seen::At(Value::Json(node)) if i == 0 => Some(match node.opened().ok()? {
                JsonNode::Int(n) => Seen::Int(*n),
                JsonNode::Float(x) => Seen::Float(*x),
                JsonNode::Bool(b) => Seen::Bool(*b),
                JsonNode::Str(s) => Seen::Text(s),
                JsonNode::Array(xs) => Seen::List(xs),
                JsonNode::Object(m) => Seen::Map(m),
                _ => return None,
            }),
            Seen::At(Value::Enum(ev)) => ev.payload.as_slice().get(i).map(Seen::of),
            _ => None,
        }
    }

    #[inline(always)]
    fn find(self, key: Seen) -> Option<Seen<'v>> {
        let map: &'v ValueMap<Value> = match self {
            Seen::Map(m) => m,
            Seen::At(Value::Map(m)) => m,
            _ => return None,
        };
        let found = match key {
            Seen::At(key) => map.find(key),
            Seen::Int(n) => map.find(&Value::Int(n)),
            _ => return None,
        };
        Some(found?.ok()?.map_or(Seen::At(&Value::Null), Seen::of))
    }

    /// Of two of a kind. `None` for others, and for NaN.
    #[inline(always)]
    fn order(self, other: Seen) -> Option<Ordering> {
        match (self, other) {
            (Seen::Int(a), Seen::Int(b)) => Some(a.cmp(&b)),
            (Seen::Float(a), Seen::Float(b)) => a.partial_cmp(&b),
            _ => None,
        }
    }

    #[inline(always)]
    fn same(self, other: Seen) -> Option<bool> {
        match (self, other) {
            (Seen::Bool(a), Seen::Bool(b)) => Some(a == b),
            (a, b) => Some(a.order(b)?.is_eq()),
        }
    }
}

/// What looking needs of the [`Vm`].
#[derive(Clone, Copy)]
pub(in crate::vm) struct Glancer<'v> {
    pub(in crate::vm) program: &'v BytecodeProgram,
    pub(in crate::vm) caches: &'v [Vec<FieldCache>],
}

impl Sum {
    /// `None`: a fault.
    #[inline(always)]
    fn of_floats(self, a: f64, b: f64) -> Option<f64> {
        Some(match self {
            Sum::Add => value::float_add(a, b),
            Sum::Sub => value::float_sub(a, b),
            Sum::Mul => value::float_mul(a, b),
            Sum::Div => value::float_div(a, b).ok()?,
            Sum::Rem => value::float_rem(a, b).ok()?,
        })
    }
}

impl<'a> Vm<'a> {
    pub(in crate::vm) fn glancer(&self) -> Glancer<'_> {
        Glancer {
            program: self.program,
            caches: &self.field_caches,
        }
    }
}

impl<'v> Glancer<'v> {
    /// What the call of `func`, which is all `glance`, gives is in `to` afterwards, which holds nothing. `false`: it
    /// has to be called, and nothing happened.
    #[inline]
    pub(in crate::vm) fn glanced(
        self,
        func: usize,
        glance: &Glance,
        given: impl Fn(usize) -> Option<&'v Value>,
        to: &mut Value,
    ) -> bool {
        let missed = glance.missed.get();
        if missed > MISSES {
            return false;
        }
        let mut made = [Seen::Bool(false); ROOM];
        let looked = self.look(func, &glance.parts, &glance.tables, given, &mut made, to);
        if looked.is_none() {
            glance.missed.set(missed + 1);
        }
        looked.is_some()
    }

    #[inline(always)]
    fn look(
        self,
        func: usize,
        parts: &[Part],
        tables: &[Table],
        given: impl Fn(usize) -> Option<&'v Value>,
        made: &mut [Seen<'v>; ROOM],
        result: &mut Value,
    ) -> Option<()> {
        let consts: &'v [Value] = &self.program.functions[func].chunk.consts;
        let place = |object: Seen<'v>, site: u32| {
            let Seen::At(Value::Instance(inst)) = object else {
                return None;
            };
            let (layout, at) = self.caches[func][site as usize].get();
            std::ptr::eq(layout, Rc::as_ptr(&inst.layout)).then_some((inst, at as usize))
        };
        let mut at = 0;
        while let Some(part) = parts.get(at) {
            at += 1;
            macro_rules! see {
                ($source:expr) => {
                    match $source {
                        Source::Given(i) => Seen::of(given(i as usize)?),
                        Source::Made(i) => made[i as usize].again(),
                        Source::Const(c) => Seen::of(&consts[c as usize]),
                        Source::JsonNull => Seen::At(&Value::Json(JsonNode::Null)),
                    }
                };
            }
            let (gives, to) = match *part {
                Part::Move(from, to) => (see!(from), to),
                Part::Payload(from, i, to) => (see!(from).payload(i as usize)?, to),
                Part::Cases(from, table) => {
                    let Seen::At(Value::Json(node)) = see!(from) else {
                        return None;
                    };
                    at = tables[table as usize].at[node.case() as usize] as usize;
                    continue;
                }
                Part::Tag(from, desc, other) => {
                    let d = &self.program.enum_descs[desc as usize];
                    let is = match see!(from) {
                        Seen::At(Value::Enum(ev)) => ev.variant == d.variant && ev.ty == d.ty,
                        Seen::At(Value::Json(node)) => d.json == Some(node.case()),
                        _ => return None,
                    };
                    if !is {
                        at = other as usize;
                    }
                    continue;
                }
                Part::Null(from, null, other) => {
                    if matches!(see!(from), Seen::At(Value::Null)) != null {
                        at = other as usize;
                    }
                    continue;
                }
                Part::Branch(from, other) => {
                    let Seen::Bool(yes) = see!(from) else {
                        return None;
                    };
                    if !yes {
                        at = other as usize;
                    }
                    continue;
                }
                Part::Jump(to) => {
                    at = to as usize;
                    continue;
                }
                Part::Find(map, key, to) => (see!(map).find(see!(key))?, to),
                Part::Length(from, to) => {
                    let n = match see!(from) {
                        Seen::Text(text) => text.char_count() as i64,
                        Seen::List(xs) => xs.len() as i64,
                        Seen::Map(m) => m.len() as i64,
                        Seen::At(v) => length(v)?,
                        _ => return None,
                    };
                    (Seen::Int(n), to)
                }
                Part::Field(from, site, to) => {
                    let (inst, at) = place(see!(from), site)?;
                    let fields = inst.fields.borrow();
                    (Seen::plain(fields[at].as_ref()?)?, to)
                }
                Part::Sum(sum, a, b, to) => {
                    let (Seen::Int(a), Seen::Int(b)) = (see!(a), see!(b)) else {
                        return None;
                    };
                    (Seen::Int(sum.of_two(a, b)?), to)
                }
                Part::SumF(sum, a, b, to) => {
                    let (Seen::Float(a), Seen::Float(b)) = (see!(a), see!(b)) else {
                        return None;
                    };
                    (Seen::Float(sum.of_floats(a, b)?), to)
                }
                Part::Order(kind, a, b, to) => {
                    let order = Some(see!(a).order(see!(b))?);
                    (Seen::Bool(cmp_seq::project_bool(order, kind)), to)
                }
                Part::Same(same, a, b, to) => (Seen::Bool(see!(a).same(see!(b))? == same), to),
                Part::Not(from, to) => {
                    let Seen::Bool(b) = see!(from) else {
                        return None;
                    };
                    (Seen::Bool(!b), to)
                }
                Part::Give(from) => {
                    see!(from).put(result);
                    return Some(());
                }
                Part::GiveField(from, site) => {
                    let (inst, at) = place(see!(from), site)?;
                    if let Some(v) = &inst.fields.borrow()[at] {
                        copy(result, v);
                        return Some(());
                    }
                    // Made when it is read, perhaps. Whether it is changes nothing that anybody sees.
                    return inst.read_to(at, result).ok()?.then_some(());
                }
                Part::Store(object, site, from) => {
                    let (inst, at) = place(see!(object), site)?;
                    let from = see!(from);
                    let fields = &mut inst.fields.borrow_mut();
                    let field = fields[at].as_mut()?;
                    *field = Value::Unit;
                    from.put(field);
                    return Some(());
                }
                Part::Leave => return None,
            };
            made[to as usize] = gives;
        }
        Some(())
    }
}
