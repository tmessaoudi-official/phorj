//! The loop that runs [`Steps`](super::Steps).

use super::calls::Called;
use super::find::element;
use super::{length, put, Running, Step, NO_LOCAL};
use crate::value::{alloc, ClassLayout, Fields, Value};
use crate::vm::{cmp_seq, Frame, Vm};
use std::cell::Ref;
use std::rc::Rc;

/// Why the steps ended.
pub(in crate::vm) enum Stop {
    /// `exec_op` does the op at this place, in the frame on top.
    Op(usize),
    /// The frame that the loop was started for has returned.
    Done,
}

impl<'a> Vm<'a> {
    /// Run the steps of the frame on top, and of those it calls, up to an op that `exec_op` does. `floor`: the
    /// frames below that return elsewhere. `Err`: as from `exec_op`, the frame on top stands behind the op.
    pub(in crate::vm) fn run_steps(
        &mut self,
        now: &mut Running<'a>,
        floor: usize,
    ) -> Result<Stop, String> {
        let program = self.program;
        'frame: loop {
            let fr = self.frames.len() - 1;
            let Frame {
                func,
                mut ip,
                slot_base: base,
            } = self.frames[fr];
            if now.func != func {
                *now = self.running(func);
            }
            let steps = now.steps;
            loop {
                // The op at `ip` is not for here, or not this time.
                macro_rules! leave {
                    () => {{
                        self.frames[fr].ip = ip + 1;
                        return Ok(Stop::Op(ip));
                    }};
                }
                macro_rules! local {
                    ($slot:expr) => {
                        self.stack[base + $slot as usize]
                    };
                }
                let Some(step) = steps.steps.get(ip) else {
                    leave!();
                };
                match *step {
                    Step::Op => leave!(),
                    Step::Const(c) => {
                        let constant = &program.functions[func].chunk.consts[c as usize];
                        put::copy_of(&mut self.stack, constant);
                        ip += 1;
                    }
                    Step::Int(n) => {
                        put::made(&mut self.stack, || Value::Int(i64::from(n)));
                        ip += 1;
                    }
                    Step::Local(slot) => {
                        let at = base + slot as usize;
                        put::found(&mut self.stack, &[], |below, _| below.get(at));
                        ip += 1;
                    }
                    Step::SetLocal(slot) => {
                        put::down(&mut self.stack, base + slot as usize);
                        ip += 1;
                    }
                    Step::Pops(n) => {
                        let to = self.pop_n_start(n as usize);
                        self.stack.truncate(to);
                        ip += n as usize;
                    }
                    Step::Jump(to) => ip = to as usize,
                    Step::Back(to) => {
                        self.frames[fr].ip = ip + 1;
                        self.jump(func, to as usize, fr)?;
                        ip = self.frames[fr].ip;
                    }
                    Step::Branch(to) => {
                        let Some(Value::Bool(yes)) = self.stack.last() else {
                            leave!();
                        };
                        ip = if *yes { ip + 1 } else { to as usize };
                        self.stack.pop();
                    }
                    Step::Payload(slot, i) => {
                        if !self.payload(base + slot as usize, i as usize) {
                            leave!();
                        }
                        ip += 2;
                    }
                    Step::Tag(slot, desc, other) => {
                        let d = &program.enum_descs[desc as usize];
                        let is = match &local!(slot) {
                            Value::Enum(ev) => ev.variant == d.variant && ev.ty == d.ty,
                            Value::Json(node) if d.json == Some(node.case()) => {
                                if node.opened().is_err() {
                                    leave!();
                                }
                                true
                            }
                            _ => false,
                        };
                        ip = if is { ip + 3 } else { other as usize };
                    }
                    Step::Cases(slot, table) => {
                        let Value::Json(node) = &local!(slot) else {
                            leave!();
                        };
                        let table = &steps.tables[table as usize];
                        let to = table.at[node.case() as usize];
                        if to != table.other && node.opened().is_err() {
                            leave!();
                        }
                        ip = to as usize;
                    }
                    Step::IsNull(slot, to) => {
                        let null = matches!(local!(slot), Value::Null);
                        ip = if null { ip + 4 } else { to as usize };
                    }
                    Step::NotNull(slot, to) => {
                        let null = matches!(local!(slot), Value::Null);
                        ip = if null { to as usize } else { ip + 4 };
                    }
                    Step::Less(a, b, to) => {
                        let (Value::Int(a), Value::Int(b)) = (&local!(a), &local!(b)) else {
                            leave!();
                        };
                        ip = if a < b { ip + 4 } else { to as usize };
                    }
                    Step::Same(to) => {
                        let same = match self.stack[..] {
                            [.., Value::Int(a), Value::Int(b)] => a == b,
                            [.., Value::Str(ref a), Value::Str(ref b)] => a == b,
                            [.., Value::Bool(a), Value::Bool(b)] => a == b,
                            _ => leave!(),
                        };
                        let to_pop = self.pop_n_start(2);
                        self.stack.truncate(to_pop);
                        ip = if same { ip + 2 } else { to as usize };
                    }
                    Step::Order(kind, to) => {
                        let [.., Value::Int(a), Value::Int(b)] = self.stack[..] else {
                            leave!();
                        };
                        let yes = cmp_seq::project_bool(Some(a.cmp(&b)), kind);
                        let to_pop = self.pop_n_start(2);
                        self.stack.truncate(to_pop);
                        ip = if yes { ip + 2 } else { to as usize };
                    }
                    Step::Sum(sum) => {
                        let [.., Value::Int(a), Value::Int(b)] = &mut self.stack[..] else {
                            leave!();
                        };
                        let Some(n) = sum.of_two(*a, *b) else {
                            leave!();
                        };
                        *a = n;
                        self.stack.pop();
                        ip += 1;
                    }
                    Step::SumInt(sum, b) => {
                        let Some(Value::Int(a)) = self.stack.last_mut() else {
                            // The constant is pushed for `exec_op`, which tells what is wrong.
                            leave!();
                        };
                        let Some(n) = sum.of_two(*a, i64::from(b)) else {
                            leave!();
                        };
                        *a = n;
                        ip += 2;
                    }
                    Step::SumLocal(sum, slot) => {
                        let Value::Int(b) = local!(slot) else {
                            leave!();
                        };
                        let Some(Value::Int(a)) = self.stack.last_mut() else {
                            leave!();
                        };
                        let Some(n) = sum.of_two(*a, b) else {
                            leave!();
                        };
                        *a = n;
                        ip += 2;
                    }
                    Step::Count(slot, by) => {
                        let Value::Int(n) = &mut local!(slot) else {
                            leave!();
                        };
                        let Some(sum) = super::Sum::Add.of_two(*n, i64::from(by)) else {
                            leave!();
                        };
                        *n = sum;
                        ip += 4;
                    }
                    Step::Within(i, list, to) => {
                        let (Value::Int(i), Value::List(xs)) = (&local!(i), &local!(list)) else {
                            leave!();
                        };
                        let within = *i < xs.len() as i64;
                        ip = if within { ip + 5 } else { to as usize };
                    }
                    Step::Item(list, i) => {
                        let (list, i) = (base + list as usize, base + i as usize);
                        let known = put::found(&mut self.stack, &[], |below, _| {
                            element(&below[list], &below[i])
                        });
                        if !known {
                            leave!();
                        }
                        ip += 3;
                    }
                    Step::LocalField(slot) => {
                        let site = self.field_caches[func][ip + 1].get();
                        let at = base + slot as usize;
                        if !put::found_field(&mut self.stack, at, |o| known_field(site, o)) {
                            self.frames[fr].ip = ip + 2;
                            if !made_field(site, &mut self.stack, at)? {
                                leave!();
                            }
                        }
                        ip += 2;
                    }
                    Step::Field => {
                        let top = self.stack.len() - 1;
                        let site = self.field_caches[func][ip].get();
                        if !put::found_field(&mut self.stack, top, |o| known_field(site, o)) {
                            self.frames[fr].ip = ip + 1;
                            if !made_field(site, &mut self.stack, top)? {
                                leave!();
                            }
                        }
                        put::down(&mut self.stack, top);
                        ip += 1;
                    }
                    Step::SetField => {
                        let [.., Value::Instance(inst), v] = &mut self.stack[..] else {
                            leave!();
                        };
                        let (layout, place) = self.field_caches[func][ip].get();
                        if !std::ptr::eq(layout, Rc::as_ptr(&inst.layout)) {
                            leave!();
                        }
                        let v = std::mem::replace(v, Value::Unit);
                        let old = inst.fields.borrow_mut()[place as usize].replace(v);
                        let to = self.pop_n_start(2);
                        self.stack.truncate(to);
                        drop(old);
                        ip += 1;
                    }
                    Step::Index => {
                        let [.., of, key] = &self.stack[..] else {
                            leave!();
                        };
                        let Some(v) = element(of, key).cloned() else {
                            leave!();
                        };
                        self.stack.pop();
                        if let Some(of) = self.stack.last_mut() {
                            *of = v;
                        }
                        ip += 1;
                    }
                    Step::Instance(class) => {
                        self.make_instance(class as usize);
                        ip += 1;
                    }
                    Step::Elements => {
                        if !matches!(self.stack.last(), Some(Value::List(_))) {
                            leave!();
                        }
                        ip += 1;
                    }
                    Step::Len => {
                        let Some(Value::List(xs)) = self.stack.last() else {
                            leave!();
                        };
                        let n = xs.len() as i64;
                        if let Some(top) = self.stack.last_mut() {
                            *top = Value::Int(n);
                        }
                        ip += 1;
                    }
                    Step::Not => {
                        let Some(Value::Bool(b)) = self.stack.last_mut() else {
                            leave!();
                        };
                        *b = !*b;
                        ip += 1;
                    }
                    Step::Method(argc) => {
                        let slot_base = self.pop_n_start(argc as usize + 1);
                        let Value::Instance(inst) = &self.stack[slot_base] else {
                            leave!();
                        };
                        let (class, method) = self.method_caches[func][ip].get();
                        if class != inst.class.as_ptr() || fr + 1 >= self.max_frames {
                            leave!();
                        }
                        match self.called(method as usize, ip, fr)? {
                            Called::Entered => continue 'frame,
                            Called::Looked(to) => ip = to,
                        }
                    }
                    Step::Seq(n, kind) => {
                        self.frames[fr].ip = ip + 1;
                        cmp_seq::exec(&mut self.stack, n as usize, kind)?;
                        ip += 1;
                    }
                    Step::Json(case) => {
                        self.frames[fr].ip = ip + 1;
                        self.make_json(case)?;
                        ip += 1;
                    }
                    Step::Map(n) => {
                        self.frames[fr].ip = ip + 1;
                        self.make_map(n as usize)?;
                        ip += 1;
                    }
                    Step::Native(native, argc) => {
                        self.frames[fr].ip = ip + 1;
                        let (idx, f) = steps.natives[native as usize];
                        let start = self.pop_n_start(argc as usize);
                        self.call_pure_live(idx, f, start..start + argc as usize, start)?;
                        ip += 1;
                    }
                    Step::NativeOf(slot, native, argc) => {
                        let argc = argc as usize;
                        self.frames[fr].ip = ip + argc + 1;
                        let (idx, f) = steps.natives[native as usize];
                        let at = base + slot as usize;
                        self.call_pure_live(idx, f, at..at + argc, self.stack.len())?;
                        ip += argc + 1;
                    }
                    Step::Length => {
                        let Some(top) = self.stack.last_mut() else {
                            leave!();
                        };
                        let Some(n) = length(top) else {
                            leave!();
                        };
                        *top = Value::Int(n);
                        ip += 1;
                    }
                    Step::LengthOf(slot) => {
                        let Some(n) = length(&local!(slot)) else {
                            leave!();
                        };
                        put::made(&mut self.stack, || Value::Int(n));
                        ip += 2;
                    }
                    Step::Compare(i) => {
                        let compare = &steps.compares[i as usize];
                        let local = |slot| self.stack.get(base + slot);
                        let Some(v) = self.compared(func, compare, local) else {
                            leave!();
                        };
                        put::moved(&mut self.stack, v);
                        ip += compare.ops;
                    }
                    Step::Call(callee) => {
                        if !self.stays_here(callee as usize) {
                            leave!();
                        }
                        match self.called(callee as usize, ip, fr)? {
                            Called::Entered => continue 'frame,
                            Called::Looked(to) => ip = to,
                        }
                    }
                    Step::Ask(i) => {
                        let ask = &steps.asks[i as usize];
                        match self.asked((func, base), ask, ip, fr)? {
                            Called::Entered => continue 'frame,
                            Called::Looked(to) => ip = to,
                        }
                    }
                    Step::Record(i) => {
                        let record = &steps.records[i as usize];
                        let Some(made) = self.recorded(func, base, record) else {
                            leave!();
                        };
                        self.frames[fr].ip = ip + record.made;
                        put::moved(&mut self.stack, made?);
                        ip += record.ops;
                    }
                    Step::Find(i) => {
                        let find = steps.found(i);
                        let consts = &program.functions[func].chunk.consts;
                        let known = put::found(&mut self.stack, consts, |below, consts| {
                            find.of(&below[base..], consts)
                        });
                        if !known {
                            leave!();
                        }
                        ip += find.ops;
                    }
                    Step::Return
                    | Step::Leave(..)
                    | Step::ReturnLocal(_)
                    | Step::ReturnConst(_)
                        if fr == 0 =>
                    {
                        leave!()
                    }
                    // The value has to be the one that lies on the first of them.
                    Step::Leave(first, _)
                        if first != NO_LOCAL && base + first as usize + 2 != self.stack.len() =>
                    {
                        leave!()
                    }
                    Step::Return | Step::Leave(..) => {
                        self.frames[fr].ip = match *step {
                            Step::Leave(_, behind) => behind as usize,
                            _ => ip + 1,
                        };
                        alloc::round()?;
                        let top = self.stack.len() - 1;
                        put::only(&mut self.stack, base, top);
                        self.left();
                        if fr == floor {
                            return Ok(Stop::Done);
                        }
                        continue 'frame;
                    }
                    Step::ReturnConst(c) => {
                        self.frames[fr].ip = ip + 2;
                        alloc::round()?;
                        self.stack.truncate(base);
                        let constant = &program.functions[func].chunk.consts[c as usize];
                        put::copy_of(&mut self.stack, constant);
                        self.left();
                        if fr == floor {
                            return Ok(Stop::Done);
                        }
                        continue 'frame;
                    }
                    Step::ReturnLocal(slot) => {
                        self.frames[fr].ip = ip + 2;
                        alloc::round()?;
                        put::only(&mut self.stack, base, base + slot as usize);
                        self.left();
                        if fr == floor {
                            return Ok(Stop::Done);
                        }
                        continue 'frame;
                    }
                }
            }
        }
    }
}

/// The field of a [`known_field`] of the object at `at` on top of `stack`, made now if the object makes it when it is
/// read. `false`: `exec_op` finds it.
#[cold]
#[inline(never)]
fn made_field(
    (layout, place): (*const ClassLayout, u32),
    stack: &mut Vec<Value>,
    at: usize,
) -> Result<bool, String> {
    let mut fault = Ok(());
    let made = put::put_by(stack, |below, to| match &below[at] {
        Value::Instance(inst) if std::ptr::eq(layout, Rc::as_ptr(&inst.layout)) => {
            let read = inst.read_to(place as usize, to);
            read.unwrap_or_else(|e| {
                fault = Err(e);
                false
            })
        }
        _ => false,
    });
    fault.map(|()| made)
}

/// Where the op that last read a field of this layout at this place finds it in `object`, if it is of the same class.
#[inline(always)]
fn known_field(
    (layout, place): (*const ClassLayout, u32),
    object: &Value,
) -> Option<(Ref<'_, Fields>, usize)> {
    let Value::Instance(inst) = object else {
        return None;
    };
    std::ptr::eq(layout, Rc::as_ptr(&inst.layout)).then(|| (inst.fields.borrow(), place as usize))
}
