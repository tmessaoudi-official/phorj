//! Reading a function's code as [`Part`]s.

use super::super::{is_length, order, small, tag_at, way_out, Sum, Table, CASES};
use super::{Glance, Part, Source, ROOM};
use crate::chunk::{BytecodeProgram, Op};
use crate::value::{JsonCase, Value};
use std::cell::Cell;
use std::collections::BTreeMap;

/// The longest function read: before it is known that it is none of these, reading it is for nothing.
const LONGEST: usize = 64;

/// The code, and what lies on the stack at the op that is read: where each value can be taken from.
pub(super) struct Lower<'c> {
    program: &'c BytecodeProgram,
    pub(super) code: &'c [Op],
    pub(super) consts: &'c [Value],
    /// The locals below this one are given.
    given: usize,
    pub(super) stack: Vec<Source>,
    pub(super) parts: Vec<Part>,
    tables: Vec<Table>,
}

impl<'c> Lower<'c> {
    pub(super) fn new(program: &'c BytecodeProgram, func: usize, given: usize) -> Lower<'c> {
        let chunk = &program.functions[func].chunk;
        Lower {
            program,
            code: &chunk.code,
            consts: &chunk.consts,
            given,
            stack: Vec::new(),
            parts: Vec::new(),
            tables: Vec::new(),
        }
    }

    fn local(&self, slot: usize) -> Option<Source> {
        match slot.checked_sub(self.given) {
            Some(made) => self.stack.get(made).copied(),
            None => small(slot).map(Source::Given),
        }
    }

    fn is_null(&self, source: Source) -> bool {
        matches!(source, Source::Const(c) if matches!(self.consts[c as usize], Value::Null))
    }

    /// `part` gives one more value on the stack.
    fn push(&mut self, part: impl FnOnce(u32) -> Part) -> Option<()> {
        let to = self.stack.len();
        if to >= ROOM {
            return None;
        }
        self.parts.push(part(to as u32));
        self.stack.push(Source::Made(to as u32));
        Some(())
    }

    fn two(&mut self) -> Option<(Source, Source)> {
        let b = self.stack.pop()?;
        Some((self.stack.pop()?, b))
    }

    /// The place `slot` of the stack gets the value of `from` there.
    fn put(&mut self, slot: usize, from: Source) -> Option<()> {
        let to = Source::Made(small(slot).filter(|s| (*s as usize) < ROOM)?);
        let others = self.stack.iter().enumerate();
        if others.filter(|(i, s)| *i != slot && **s == to).count() > 0 {
            return None;
        }
        self.parts.push(Part::Move(from, slot as u32));
        *self.stack.get_mut(slot)? = to;
        Some(())
    }

    /// The op at `ip` when it goes on behind it; how many ops it is.
    pub(super) fn op(&mut self, ip: usize) -> Option<usize> {
        match &self.code[ip..] {
            [Op::GetLocal(slot), ..] => {
                let source = self.local(*slot)?;
                self.stack.push(source);
            }
            [Op::Const(c), ..] => self.stack.push(Source::Const(small(*c)?)),
            [Op::MakeEnum(desc), ..]
                if self.program.enum_descs[*desc].json == Some(JsonCase::Null) =>
            {
                self.stack.push(Source::JsonNull);
            }
            [Op::Pop, ..] => {
                self.stack.pop()?;
            }
            [Op::SetLocal(slot), ..] => {
                let slot = slot.checked_sub(self.given)?;
                let v = self.stack.pop()?;
                if *self.stack.get(slot)? != v {
                    self.put(slot, v)?;
                }
            }
            [Op::GetEnumField(i), ..] => {
                let (from, i) = (self.stack.pop()?, small(*i)?);
                self.push(|to| Part::Payload(from, i, to))?;
            }
            [Op::GetField(_), ..] => {
                let (from, site) = (self.stack.pop()?, small(ip)?);
                self.push(|to| Part::Field(from, site, to))?;
            }
            [Op::CallNative(idx, 1), ..] if is_length(*idx) => {
                let from = self.stack.pop()?;
                self.push(|to| Part::Length(from, to))?;
            }
            [Op::CallNative(idx, 2), ..] => {
                let of = &crate::native::registry()[*idx];
                if (of.module, of.name) != ("Core.Map", "get") {
                    return None;
                }
                let (map, key) = self.two()?;
                self.push(|to| Part::Find(map, key, to))?;
            }
            [Op::Not, ..] => {
                let from = self.stack.pop()?;
                self.push(|to| Part::Not(from, to))?;
            }
            [op, ..] => {
                let (a, b) = self.two()?;
                let float = match op {
                    Op::AddF => Some(Sum::Add),
                    Op::SubF => Some(Sum::Sub),
                    Op::MulF => Some(Sum::Mul),
                    Op::DivF => Some(Sum::Div),
                    Op::RemF => Some(Sum::Rem),
                    _ => None,
                };
                if let Some(sum) = float {
                    self.push(|to| Part::SumF(sum, a, b, to))?;
                } else if let Some(sum) = Sum::of(op) {
                    self.push(|to| Part::Sum(sum, a, b, to))?;
                } else if let Some(kind) = order(op) {
                    self.push(|to| Part::Order(kind, a, b, to))?;
                } else {
                    let same = match op {
                        Op::Eq => true,
                        Op::Ne => false,
                        _ => return None,
                    };
                    self.push(|to| Part::Same(same, a, b, to))?;
                }
            }
            [] => return None,
        }
        Some(1)
    }

    /// The tests of `Json` cases on one local that begin at `ip`, when all are such: where each case goes on.
    fn cases(&self, ip: usize) -> Option<(Source, Table)> {
        let (slot, ..) = tag_at(self.code, ip)?;
        let (mut at, mut next) = ([None; CASES], ip);
        while let Some((_, desc, other)) = tag_at(self.code, next).filter(|(s, ..)| *s == slot) {
            let Some(case) = self.program.enum_descs[desc].json else {
                break;
            };
            let place = &mut at[case as usize];
            *place = place.or(small(next + 3));
            next = other;
        }
        let other = small(next).filter(|_| next != ip)?;
        let at = at.map(|a| a.unwrap_or(other));
        Some((self.local(slot)?, Table { at, other }))
    }

    /// All of the function, whose every jump goes ahead.
    fn function(mut self) -> Option<Glance> {
        // What lies on the stack where a jump goes to, and the part that begins there.
        let mut wants: BTreeMap<usize, Vec<Source>> = BTreeMap::new();
        let mut begins = vec![None; self.code.len()];
        let (mut ip, mut reached) = (0, true);
        while ip < self.code.len() {
            if let Some(want) = wants.remove(&ip) {
                if reached {
                    self.come_to(&want)?;
                } else {
                    (self.stack, reached) = (want, true);
                }
            }
            if !reached {
                ip += 1;
                continue;
            }
            begins[ip] = small(self.parts.len());
            let mut goes = |to: usize, stack: &[Source]| {
                let known = wants.entry(to).or_insert_with(|| stack.to_vec());
                (to > ip && *known == stack).then_some(())
            };
            if let Some((first, _)) = way_out(self.code, ip) {
                let top = self.given + self.stack.len();
                if first.is_none_or(|first| first + 2 == top) {
                    self.parts.push(Part::Give(self.stack.pop()?));
                    (ip, reached) = (ip + 1, false);
                    continue;
                }
            }
            if let Some((of, table)) = self.cases(ip) {
                for to in table.at {
                    goes(to as usize, &self.stack)?;
                }
                self.tables.push(table);
                self.parts
                    .push(Part::Cases(of, small(self.tables.len() - 1)?));
                (ip, reached) = (ip + 1, false);
                continue;
            }
            match &self.code[ip..] {
                [Op::MatchTag(desc), Op::JumpIfFalse(other), ..] => {
                    let from = self.stack.pop()?;
                    goes(*other, &self.stack)?;
                    self.parts
                        .push(Part::Tag(from, small(*desc)?, small(*other)?));
                    ip += 2;
                }
                [op @ (Op::Eq | Op::Ne), Op::JumpIfFalse(other), ..]
                    if self.stack.last().is_some_and(|s| self.is_null(*s)) =>
                {
                    let (from, _) = self.two()?;
                    goes(*other, &self.stack)?;
                    let null = matches!(op, Op::Eq);
                    self.parts.push(Part::Null(from, null, small(*other)?));
                    ip += 2;
                }
                [Op::JumpIfFalse(other), ..] => {
                    let from = self.stack.pop()?;
                    goes(*other, &self.stack)?;
                    self.parts.push(Part::Branch(from, small(*other)?));
                    ip += 1;
                }
                [Op::Jump(to), ..] => {
                    if let Some(want) = wants.get(to).cloned() {
                        self.come_to(&want)?;
                    } else if *to > ip {
                        wants.insert(*to, self.stack.clone());
                    } else {
                        return None;
                    }
                    self.parts.push(Part::Jump(small(*to)?));
                    (ip, reached) = (ip + 1, false);
                }
                [Op::GetField(_), Op::Return, ..] => {
                    self.parts
                        .push(Part::GiveField(self.stack.pop()?, small(ip)?));
                    (ip, reached) = (ip + 1, false);
                }
                [Op::SetField(_), Op::Const(unit), Op::Return, ..]
                    if matches!(self.consts[*unit], Value::Unit) =>
                {
                    let (object, v) = self.two()?;
                    self.parts.push(Part::Store(object, small(ip)?, v));
                    (ip, reached) = (ip + 1, false);
                }
                [Op::Fault(_), ..] => {
                    self.parts.push(Part::Leave);
                    (ip, reached) = (ip + 1, false);
                }
                _ => ip += self.op(ip)?,
            }
        }
        self.place(&begins)?;
        Some(Glance {
            parts: self.parts,
            tables: self.tables,
            missed: Cell::new(0),
        })
    }

    /// The stack becomes `want`, which another way to the same op left there.
    fn come_to(&mut self, want: &[Source]) -> Option<()> {
        if want.len() != self.stack.len() {
            return None;
        }
        for (slot, want) in want.iter().enumerate() {
            if self.stack[slot] != *want {
                if *want != Source::Made(small(slot)?) {
                    return None;
                }
                self.put(slot, self.stack[slot])?;
            }
        }
        Some(())
    }

    /// Jumps go to parts from here on, no longer to ops.
    fn place(&mut self, begins: &[Option<u32>]) -> Option<()> {
        let part = |ip: &mut u32| {
            *ip = (*begins.get(*ip as usize)?)?;
            Some(())
        };
        for p in &mut self.parts {
            if let Part::Tag(.., to) | Part::Null(.., to) | Part::Branch(_, to) | Part::Jump(to) = p
            {
                part(to)?;
            }
        }
        self.tables
            .iter_mut()
            .flat_map(|t| &mut t.at)
            .try_for_each(part)
    }
}

impl Glance {
    pub(in crate::vm::steps) fn of(program: &BytecodeProgram, func: usize) -> Option<Glance> {
        let of = &program.functions[func];
        // Its calculations wrap: only `exec_op` does that.
        if of.unchecked || of.chunk.code.len() > LONGEST * 2 {
            return None;
        }
        let glance = Lower::new(program, func, of.arity).function()?;
        (glance.parts.len() <= LONGEST).then_some(glance)
    }
}
