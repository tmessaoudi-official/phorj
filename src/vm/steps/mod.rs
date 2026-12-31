//! What the VM does most is move locals, test, calculate and call. Each function's code is read once into [`Steps`],
//! one entry for each op; an entry whose op begins such a row does all of it at once, on the values where they lie
//! ([`Vm::run_steps`]). Everything else, and every surprise, is left to [`Vm::exec_op`], which does the same row op
//! by op: a step changes nothing before it knows that it can finish.

mod calls;
mod cases;
mod compare;
mod find;
mod glance;
pub(super) mod put;
mod run;

use super::Vm;
use crate::chunk::{BytecodeProgram, Op, SeqOrd};
use crate::native::NativeEval;
use crate::value::{self, JsonCase, Value};
use compare::Compare;
use find::{way_out, Find};
use glance::{Glance, Record};
use std::cell::OnceCell;

pub(super) use run::Stop;

type PureNative = fn(&[Value], &mut String) -> Result<Value, String>;

/// A calculation on two ints.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sum {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl Sum {
    fn of(op: &Op) -> Option<Sum> {
        match op {
            Op::AddI => Some(Sum::Add),
            Op::SubI => Some(Sum::Sub),
            Op::MulI => Some(Sum::Mul),
            Op::DivI => Some(Sum::Div),
            Op::RemI => Some(Sum::Rem),
            _ => None,
        }
    }

    /// `None`: a fault, which `exec_op` tells.
    #[inline]
    fn of_two(self, a: i64, b: i64) -> Option<i64> {
        match self {
            Sum::Add => value::int_add(a, b),
            Sum::Sub => value::int_sub(a, b),
            Sum::Mul => value::int_mul(a, b),
            Sum::Div => value::int_div(a, b),
            Sum::Rem => value::int_rem(a, b),
        }
        .ok()
    }
}

/// What starts at one op.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// The op itself, by `exec_op`.
    Op,
    Const(u32),
    Int(i32),
    Local(u32),
    SetLocal(u32),
    /// So many `Pop`s.
    Pops(u32),
    /// A jump ahead.
    Jump(u32),
    /// A jump back.
    Back(u32),
    Branch(u32),
    /// `GetLocal`, `GetEnumField`.
    Payload(u32, u32),
    /// `GetLocal`, `MatchTag`, `JumpIfFalse`: the slot, the descriptor, where it goes on when it is another.
    Tag(u32, u32, u32),
    /// A row of [`Step::Tag`] on one local, all of them cases of `Json`: the slot and the table.
    Cases(u32, u32),
    /// `GetLocal`, `Const null`, `Eq`, `JumpIfFalse`.
    IsNull(u32, u32),
    /// The same with `Ne`.
    NotNull(u32, u32),
    /// Two `GetLocal`, `Lt`, `JumpIfFalse`, of ints.
    Less(u32, u32, u32),
    /// `Eq`, `JumpIfFalse`.
    Same(u32),
    /// One of the four comparisons, of ints, and `JumpIfFalse`.
    Order(SeqOrd, u32),
    Sum(Sum),
    /// `Const int` and the calculation.
    SumInt(Sum, i32),
    /// `GetLocal` and the calculation.
    SumLocal(Sum, u32),
    /// `GetLocal`, `Const int`, `AddI`, `SetLocal` of one slot.
    Count(u32, i32),
    /// `GetLocal(i)`, `GetLocal(list)`, `Len`, `Lt`, `JumpIfFalse`: the round of a loop over a list.
    Within(u32, u32, u32),
    /// `GetLocal(list)`, `GetLocal(i)`, `Index`.
    Item(u32, u32),
    /// `GetLocal`, `GetField`, where the field's place is known by now.
    LocalField(u32),
    /// `GetField` and `SetField`, where the field's place is known by now.
    Field,
    SetField,
    /// `Index` of a list.
    Index,
    Instance(u32),
    /// `IterElems` of a list: the list itself, which nothing changes while the loop holds it.
    Elements,
    Len,
    Not,
    /// `CallMethod` with so many arguments, where the class is the one of the last time.
    Method(u32),
    Seq(u32, SeqOrd),
    /// `MakeEnum` of a case of `Json`.
    Json(JsonCase),
    Map(u32),
    /// The native of [`Steps::natives`] and how many arguments it takes.
    Native(u32, u32),
    /// A native whose arguments are locals that lie side by side: the first slot, the native and how many. They are
    /// read where they are.
    NativeOf(u32, u32, u32),
    /// A native that gives the [`length`] of a local, or of the value on top.
    LengthOf(u32),
    Length,
    /// The comparison of [`Steps::compares`].
    Compare(u32),
    Call(u32),
    /// The call of [`Steps::asks`].
    Ask(u32),
    /// The map of [`Steps::records`].
    Record(u32),
    Return,
    /// `GetLocal`, `Return`.
    ReturnLocal(u32),
    /// `Const`, `Return`.
    ReturnConst(u32),
    /// A way out ([`way_out`]) of more than its `Return`: the first local, or [`NO_LOCAL`], and the place behind it.
    Leave(u32, u32),
    /// The lookup of [`Steps::finds`].
    Find(u32),
}

const NO_LOCAL: u32 = u32::MAX;

const CASES: usize = JsonCase::ALL.len();

/// Where each case of a `Json` goes on, and where one goes that no arm takes.
#[derive(Debug)]
struct Table {
    at: [u32; CASES],
    other: u32,
}

/// The [`Steps`] of a chunk that ran. A copy of the chunk has none: its code may be changed.
#[derive(Debug, Default)]
pub struct StepsOnce(OnceCell<Steps>);

impl Clone for StepsOnce {
    fn clone(&self) -> StepsOnce {
        StepsOnce::default()
    }
}

/// How far a step reads ahead for more of the same: arguments, locals, tests. Every place in the code is read as if a
/// step began there, so without an end a long literal or a long `match` would be read again from each of its places.
const AHEAD: usize = 32;

/// The call of a function whose arguments are all locals or constants.
#[derive(Debug)]
struct Ask {
    func: usize,
    /// Each a local, or a constant.
    args: Vec<Result<usize, usize>>,
}

impl Ask {
    fn at(program: &BytecodeProgram, code: &[Op], ip: usize) -> Option<Ask> {
        let arg = |op: &Op| match op {
            Op::GetLocal(slot) => Some(Ok(*slot)),
            Op::Const(c) => Some(Err(*c)),
            _ => None,
        };
        let args: Vec<_> = code[ip..].iter().take(AHEAD).map_while(arg).collect();
        match code.get(ip + args.len())? {
            Op::Call(func) if !args.is_empty() && program.functions[*func].arity == args.len() => {
                Some(Ask { func: *func, args })
            }
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Steps {
    steps: Vec<Step>,
    tables: Vec<Table>,
    natives: Vec<(usize, PureNative)>,
    compares: Vec<Compare>,
    finds: Vec<Find>,
    records: Vec<Record>,
    asks: Vec<Ask>,
    /// What the whole function is, if it only looks.
    glance: Option<Glance>,
}

impl<'a> Running<'a> {
    /// The comparison that is all this function does.
    pub(super) fn only_compares(&self) -> Option<&Compare> {
        let Some(Step::Compare(i)) = self.steps.steps.first() else {
            return None;
        };
        let compare = &self.steps.compares[*i as usize];
        matches!(self.code.get(compare.ops), Some(Op::Return)).then_some(compare)
    }

    pub(super) fn glance(&self) -> Option<&'a Glance> {
        self.steps.glance.as_ref()
    }
}

/// The function that runs, as the loops read it.
#[derive(Clone, Copy)]
pub(super) struct Running<'a> {
    pub(super) func: usize,
    pub(super) code: &'a [Op],
    steps: &'a Steps,
}

/// How the ops of one function are read: the calculation an op is, the small int that a constant is, the constants.
type Reads<'r> = (
    &'r dyn Fn(&Op) -> Option<Sum>,
    &'r dyn Fn(usize) -> Option<i32>,
    &'r [Value],
);

fn small(n: usize) -> Option<u32> {
    u32::try_from(n).ok()
}

/// `GetLocal(slot)`, `MatchTag(desc)`, `JumpIfFalse(other)` at `ip`.
fn tag_at(code: &[Op], ip: usize) -> Option<(usize, usize, usize)> {
    match code.get(ip..ip + 3)? {
        [Op::GetLocal(slot), Op::MatchTag(desc), Op::JumpIfFalse(other)] if *other > ip => {
            Some((*slot, *desc, *other))
        }
        _ => None,
    }
}

/// Whether a native gives the [`length`] of its argument.
fn is_length(native: usize) -> bool {
    let of = &crate::native::registry()[native];
    matches!(
        (of.module, of.name),
        ("Core.String" | "Core.List", "length") | ("Core.Map" | "Core.Set", "size")
    )
}

/// How many parts it has.
#[inline(always)]
fn length(of: &Value) -> Option<i64> {
    Some(match of {
        Value::Str(text) => text.char_count(),
        Value::List(xs) => xs.len(),
        Value::Map(m) => m.len(),
        Value::Set(s) => s.len(),
        _ => return None,
    } as i64)
}

fn order(op: &Op) -> Option<SeqOrd> {
    match op {
        Op::Lt => Some(SeqOrd::Lt),
        Op::Gt => Some(SeqOrd::Gt),
        Op::Le => Some(SeqOrd::Le),
        Op::Ge => Some(SeqOrd::Ge),
        _ => None,
    }
}

impl Steps {
    pub(super) fn read(program: &BytecodeProgram, func: usize) -> Steps {
        let code = &program.functions[func].chunk.code;
        let mut out = Steps {
            glance: Glance::of(program, func),
            ..Steps::default()
        };
        #[cfg(test)]
        if tests::OP_BY_OP.get() {
            let steps = vec![Step::Op; code.len()];
            return Steps {
                steps,
                ..Steps::default()
            };
        }
        for ip in 0..code.len() {
            let step = out.step(program, func, ip).unwrap_or(Step::Op);
            out.steps.push(step);
        }
        out
    }

    fn step(&mut self, program: &BytecodeProgram, func: usize, ip: usize) -> Option<Step> {
        let chunk = &program.functions[func].chunk;
        let code = &chunk.code;
        if let Some((slot, desc, other)) = tag_at(code, ip) {
            return match self.cases(program, code, ip) {
                Some(step) => Some(step),
                None => Some(Step::Tag(small(slot)?, small(desc)?, small(other)?)),
            };
        }
        // The kernels that wrap are `exec_op`'s alone.
        let sum = |op: &Op| Sum::of(op).filter(|_| !program.functions[func].unchecked);
        let int = |c: usize| match chunk.consts[c] {
            Value::Int(n) => i32::try_from(n).ok(),
            _ => None,
        };
        if let Some(ask) = Ask::at(program, code, ip) {
            self.asks.push(ask);
            return Some(Step::Ask(small(self.asks.len() - 1)?));
        }
        if let Some(record) = Record::at(program, func, ip) {
            self.records.push(record);
            return Some(Step::Record(small(self.records.len() - 1)?));
        }
        if let Some(compare) = Compare::at(code, ip) {
            self.compares.push(compare);
            return Some(Step::Compare(small(self.compares.len() - 1)?));
        }
        if let Some(find) = Find::at(&code[ip..]) {
            self.finds.push(find);
            return Some(Step::Find(small(self.finds.len() - 1)?));
        }
        if let (Op::Jump(_) | Op::SetLocal(_), Some((first, behind))) =
            (&code[ip], way_out(code, ip))
        {
            let first = first.map_or(Some(NO_LOCAL), small)?;
            return Some(Step::Leave(first, small(behind)?));
        }
        if let [Op::GetLocal(slot), rest @ ..] = &code[ip..] {
            let slot = small(*slot)?;
            return self.of_local(slot, rest, ip, (&sum, &int, &chunk.consts));
        }
        match code[ip..] {
            [Op::SetLocal(slot), ..] => Some(Step::SetLocal(small(slot)?)),
            [Op::Const(c), Op::Return, ..] => Some(Step::ReturnConst(small(c)?)),
            [Op::Const(c), ref next, ..] => Some(match (int(c), sum(next)) {
                (Some(n), Some(sum)) => Step::SumInt(sum, n),
                (Some(n), None) => Step::Int(n),
                (None, _) => Step::Const(small(c)?),
            }),
            [Op::Pop, ..] => {
                let ahead = code[ip..].iter().take(AHEAD);
                let pops = ahead.take_while(|op| matches!(op, Op::Pop));
                Some(Step::Pops(small(pops.count())?))
            }
            [Op::Jump(to), ..] => Some(match small(to)? {
                to if to as usize > ip => Step::Jump(to),
                to => Step::Back(to),
            }),
            [Op::JumpIfFalse(to), ..] if to > ip => Some(Step::Branch(small(to)?)),
            [Op::Eq, Op::JumpIfFalse(to), ..] if to > ip => Some(Step::Same(small(to)?)),
            [ref op, Op::JumpIfFalse(to), ..] if to > ip && order(op).is_some() => {
                Some(Step::Order(order(op)?, small(to)?))
            }
            [Op::CmpSeq(n, kind), ..] => Some(Step::Seq(small(n)?, kind)),
            [Op::MakeEnum(desc), ..] => program.enum_descs[desc].json.map(Step::Json),
            [Op::MakeMap(n), ..] => Some(Step::Map(small(n)?)),
            [Op::CallNative(idx, 1), ..] if is_length(idx) => Some(Step::Length),
            [Op::CallNative(idx, argc), ..] => Some(Step::Native(self.native(idx)?, small(argc)?)),
            [Op::Call(idx), ..] => Some(Step::Call(small(idx)?)),
            [Op::Return, ..] => Some(Step::Return),
            [Op::GetField(_), ..] => Some(Step::Field),
            [Op::SetField(_), ..] => Some(Step::SetField),
            [Op::Index, ..] => Some(Step::Index),
            [Op::MakeInstance(class), ..] => Some(Step::Instance(small(class)?)),
            [Op::IterElems, ..] => Some(Step::Elements),
            [Op::Len, ..] => Some(Step::Len),
            [Op::Not, ..] => Some(Step::Not),
            [Op::CallMethod(_, argc), ..] => Some(Step::Method(small(argc)?)),
            [ref op, ..] => sum(op).map(Step::Sum),
            [] => None,
        }
    }

    /// The step of `GetLocal(slot)` with `rest` behind it.
    fn of_local(
        &mut self,
        slot: u32,
        rest: &[Op],
        ip: usize,
        (sum, int, consts): Reads<'_>,
    ) -> Option<Step> {
        let beside =
            |(i, op): &(usize, &Op)| matches!(op, Op::GetLocal(s) if *s == slot as usize + i);
        let args = 1 + (1..AHEAD).zip(rest).take_while(beside).count();
        if let Some(Op::CallNative(idx, argc)) = rest.get(args - 1) {
            // Of the local right before the call: with a row of them it is the last one's, not this one's.
            if args == 1 && *argc == 1 && is_length(*idx) {
                return Some(Step::LengthOf(slot));
            }
            if let (true, Some(native)) = (*argc == args, self.native(*idx)) {
                return Some(Step::NativeOf(slot, native, small(args)?));
            }
        }
        Some(match *rest {
            [Op::GetEnumField(i), ..] => Step::Payload(slot, small(i)?),
            [Op::GetField(_), ..] => Step::LocalField(slot),
            [Op::Return, ..] => Step::ReturnLocal(slot),
            [Op::Const(c), Op::Eq, Op::JumpIfFalse(to), ..]
                if to > ip && matches!(consts[c], Value::Null) =>
            {
                Step::IsNull(slot, small(to)?)
            }
            [Op::Const(c), Op::Ne, Op::JumpIfFalse(to), ..]
                if to > ip && matches!(consts[c], Value::Null) =>
            {
                Step::NotNull(slot, small(to)?)
            }
            [Op::Const(c), ref add, Op::SetLocal(same), ..]
                if small(same) == Some(slot) && sum(add) == Some(Sum::Add) && int(c).is_some() =>
            {
                Step::Count(slot, int(c)?)
            }
            [Op::GetLocal(b), Op::Lt, Op::JumpIfFalse(to), ..] if to > ip => {
                Step::Less(slot, small(b)?, small(to)?)
            }
            [Op::GetLocal(list), Op::Len, Op::Lt, Op::JumpIfFalse(to), ..] if to > ip => {
                Step::Within(slot, small(list)?, small(to)?)
            }
            [Op::GetLocal(i), Op::Index, ..] => Step::Item(slot, small(i)?),
            [ref op, ..] => match sum(op) {
                Some(sum) => Step::SumLocal(sum, slot),
                None => Step::Local(slot),
            },
            [] => Step::Local(slot),
        })
    }

    /// The place of a native that only reads its arguments.
    fn native(&mut self, idx: usize) -> Option<u32> {
        let NativeEval::Pure(f) = crate::native::registry()[idx].eval else {
            return None;
        };
        let known = self.natives.iter().position(|(i, _)| *i == idx);
        small(known.unwrap_or_else(|| {
            self.natives.push((idx, f));
            self.natives.len() - 1
        }))
    }

    /// The row of tests on one local that starts at `ip`, when it has two or more and all are `Json`'s.
    fn cases(&mut self, program: &BytecodeProgram, code: &[Op], ip: usize) -> Option<Step> {
        let (slot, ..) = tag_at(code, ip)?;
        let (mut at, mut next, mut tests) = ([None; CASES], ip, 0);
        while let Some((_, desc, other)) =
            tag_at(code, next).filter(|(s, ..)| *s == slot && tests < AHEAD)
        {
            let Some(case) = program.enum_descs[desc].json else {
                break;
            };
            let place = &mut at[case as usize];
            *place = place.or(small(next + 3));
            (next, tests) = (other, tests + 1);
        }
        if tests < 2 {
            return None;
        }
        let other = small(next)?;
        self.tables.push(Table {
            at: at.map(|a| a.unwrap_or(other)),
            other,
        });
        Some(Step::Cases(small(slot)?, small(self.tables.len() - 1)?))
    }
}

impl<'a> Vm<'a> {
    /// `func` as the loops read it, which happens at its first run.
    #[inline]
    pub(super) fn running(&self, func: usize) -> Running<'a> {
        let program = self.program;
        let chunk = &program.functions[func].chunk;
        Running {
            func,
            code: &chunk.code,
            steps: chunk.steps.0.get_or_init(|| Steps::read(program, func)),
        }
    }
}

#[cfg(test)]
mod tests;
