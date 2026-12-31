//! A comparison of locals and of fields of locals, one after the other: what most comparators of a sort are
//! (`(a.tier, a.position) <=> (b.tier, b.position)`, `a.price <=> b.price`). Nothing is copied for it.

use super::{small, Vm, AHEAD};
use crate::chunk::{Op, SeqOrd};
use crate::value::{self, Value};
use crate::vm::cmp_seq;
use std::cell::Ref;
use std::cmp::Ordering;
use std::ops::Deref;
use std::rc::Rc;

/// A local, or the field that the op at `site` reads from it.
#[derive(Debug)]
struct Part {
    slot: usize,
    site: Option<usize>,
}

#[derive(Debug)]
pub(in crate::vm) struct Compare {
    /// The left ones, then as many right ones.
    parts: Vec<Part>,
    kind: SeqOrd,
    /// How many ops it is.
    pub(super) ops: usize,
}

/// A value where it is.
enum Place<'a> {
    Local(&'a Value),
    Field(Ref<'a, Value>),
}

impl Deref for Place<'_> {
    type Target = Value;
    #[inline]
    fn deref(&self) -> &Value {
        match self {
            Place::Local(v) => v,
            Place::Field(v) => v,
        }
    }
}

impl Compare {
    /// The comparison that starts at `ip`.
    pub(super) fn at(code: &[Op], ip: usize) -> Option<Compare> {
        let (mut parts, mut at) = (Vec::new(), ip);
        while let Some(Op::GetLocal(slot)) = code.get(at) {
            if parts.len() == AHEAD {
                return None;
            }
            let field = matches!(code.get(at + 1), Some(Op::GetField(_)));
            parts.push(Part {
                slot: *slot,
                site: field.then_some(at + 1),
            });
            at += 1 + usize::from(field);
        }
        let (n, kind) = match code.get(at)? {
            Op::CmpSeq(n, kind) => (*n, *kind),
            Op::Cmp => (1, SeqOrd::Spaceship),
            _ => return None,
        };
        small(at)?;
        (parts.len() == 2 * n).then_some(Compare {
            parts,
            kind,
            ops: at + 1 - ip,
        })
    }
}

impl Vm<'_> {
    /// What `compare` in `func` gives, with the locals that `local` has. `None`: it is not one of the usual ones,
    /// and nothing happened.
    #[inline]
    pub(in crate::vm) fn compared<'v>(
        &self,
        func: usize,
        compare: &Compare,
        local: impl Fn(usize) -> Option<&'v Value>,
    ) -> Option<Value> {
        let sites = &self.field_caches[func];
        let place = |part: &Part| {
            let v = local(part.slot)?;
            let Some(site) = part.site else {
                return Some(Place::Local(v));
            };
            let Value::Instance(inst) = v else {
                return None;
            };
            let (layout, at) = sites[site].get();
            if !std::ptr::eq(layout, Rc::as_ptr(&inst.layout)) {
                return None;
            }
            let field = Ref::filter_map(inst.fields.borrow(), |f| f[at as usize].as_ref());
            Some(Place::Field(field.ok()?))
        };
        let (left, right) = compare.parts.split_at(compare.parts.len() / 2);
        let mut order = Ordering::Equal;
        for (l, r) in left.iter().zip(right) {
            // Also behind the pair that decides: a field that has no value yet is a fault.
            let (l, r) = (place(l)?, place(r)?);
            let of_pair = match (&*l, &*r) {
                (Value::Int(l), Value::Int(r)) => l.cmp(r),
                (l, r) => value::compare_ord(l, r).ok()??,
            };
            order = order.then(of_pair);
        }
        Some(match compare.kind {
            SeqOrd::Spaceship => Value::Int(value::project_three_way(Some(order))),
            kind => Value::Bool(cmp_seq::project_bool(Some(order), kind)),
        })
    }
}
