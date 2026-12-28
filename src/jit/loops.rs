//! One hot loop compiled on its own (PERF-JIT-LEAVES).
//!
//! The JIT takes whole functions, so a loop in a function that also prints, throws or calls the file
//! system stayed on the VM (`main` always does: about 300 times slower). Here the loop alone becomes a
//! function: the locals it reads arrive as arguments, the ones it assigns are handed back through the
//! run context, and the VM goes on after the loop. The subset has no side effects, so a loop that
//! cannot finish natively (a fault, a full arena) is simply run by the VM from where it stood.

use super::analyze::{Kind, Own};
use super::{Compiled, JitError};
use crate::chunk::{BytecodeProgram, DeclScalar, Op};
use crate::value::{HKey, Value};
use std::time::Instant;

/// How many locals a loop may read or assign: the widest signature `Compiled` can enter.
pub(super) const MAX_LOCALS: usize = 8;

/// What the compile of a loop knows beyond its bytecode.
#[derive(Clone, Debug)]
pub(super) struct LoopSeed {
    /// The kind of each parameter, from the values the locals hold.
    pub(super) params: Vec<Kind>,
    /// The parameters the loop assigns: handed back at its end.
    pub(super) outs: Vec<usize>,
}

/// A compiled loop of one function.
pub(crate) struct LoopCode {
    code: Compiled,
    /// The frame slot behind each parameter.
    slots: Vec<usize>,
    kinds: Vec<Kind>,
    outs: Vec<usize>,
    /// The op after the loop.
    pub(crate) exit: usize,
}

impl LoopCode {
    /// [`compile`](Self::compile), reporting a decline when `PHORJ_JIT_EXPLAIN` is set.
    pub(crate) fn compile_or_explain(
        program: &BytecodeProgram,
        func: usize,
        head: usize,
        frame: &[Value],
    ) -> Option<LoopCode> {
        match Self::compile(program, func, head, frame) {
            Ok(code) => Some(code),
            Err(e) => {
                if std::env::var_os("PHORJ_JIT_EXPLAIN").is_some() {
                    eprintln!(
                        "phg: jit declined the loop at line {} of `{}` — {e:?}",
                        line(program, func, head),
                        program.functions[func].name
                    );
                }
                None
            }
        }
    }

    /// What an entry copies or looks at, in rounds of the VM.
    pub(crate) fn entry_cost(&self, frame: &[Value]) -> u32 {
        let size = |v: &Value| match v {
            Value::List(xs) => xs.len(),
            Value::Map(m) => m.len() * 32,
            Value::Str(s) => s.len() / 16,
            _ => 0,
        };
        let sum: usize = self.slots.iter().map(|&s| size(&frame[s])).sum();
        u32::try_from(sum / 16).unwrap_or(u32::MAX - 1)
    }

    /// Compile the loop of `func` that starts at `head`, for a frame that holds `frame`.
    pub(crate) fn compile(
        program: &BytecodeProgram,
        func: usize,
        head: usize,
        frame: &[Value],
    ) -> Result<LoopCode, JitError> {
        let unsupported = |why: &str| Err(JitError::Unsupported(format!("loop: {why}")));
        let code = &program.functions[func].chunk.code;
        let back = |ip: &usize| matches!(code[*ip], Op::Jump(t) if t == head);
        let Some(end) = (head..code.len()).rev().find(back) else {
            return unsupported("no back edge");
        };
        let exit = end + 1;
        // The frame slots the loop uses, in order; the slots it declares itself lie above the frame.
        let mut slots: Vec<usize> = Vec::new();
        let mut assigned: Vec<usize> = Vec::new();
        for op in &code[head..exit] {
            let slot = match *op {
                Op::GetLocal(s) => s,
                Op::SetLocal(s) => {
                    if s < frame.len() && !assigned.contains(&s) {
                        assigned.push(s);
                    }
                    s
                }
                Op::SetIndexLocal(s) | Op::SetPathLocal(s, _) if s < frame.len() => {
                    return unsupported("an outer collection is written");
                }
                Op::Return => return unsupported("a return inside"),
                _ => continue,
            };
            if slot < frame.len() && !slots.contains(&slot) {
                slots.push(slot);
            }
        }
        if slots.len() > MAX_LOCALS {
            return unsupported("too many locals");
        }
        let Some(kinds) = slots
            .iter()
            .map(|&s| entry_kind(&frame[s]))
            .collect::<Option<Vec<Kind>>>()
        else {
            return unsupported("a local of a kind the entry does not take");
        };
        let param = |slot: usize| slots.iter().position(|&s| s == slot);
        let outs: Vec<usize> = assigned.iter().filter_map(|&s| param(s)).collect();

        let mut synthetic = program.functions[func].clone();
        synthetic.name = format!(
            "{} (the loop at line {})",
            synthetic.name,
            line(program, func, head)
        );
        synthetic.arity = slots.len();
        synthetic.n_captures = 0;
        synthetic.dyn_params = Vec::new();
        synthetic.str_params = Vec::new();
        synthetic.param_scalars = kinds
            .iter()
            .map(|k| match k {
                Kind::Int => Some(DeclScalar::Int),
                Kind::Float => Some(DeclScalar::Float),
                Kind::Bool => Some(DeclScalar::Bool),
                _ => None,
            })
            .collect();
        let consts = &mut synthetic.chunk.consts;
        consts.push(Value::Str("".into()));
        consts.push(Value::Int(0));
        let (empty, zero) = (consts.len() - 2, consts.len() - 1);
        let mut ops: Vec<Op> = Vec::new();
        for &out in &outs {
            match kinds[out] {
                // An argument is borrowed; the loop needs a string of its own to grow or drop.
                Kind::Str(_) => ops.extend([
                    Op::Const(empty),
                    Op::GetLocal(out),
                    Op::Concat(2),
                    Op::SetLocal(out),
                ]),
                Kind::Int | Kind::Float | Kind::Bool => {}
                _ => return unsupported("an outer collection is assigned"),
            }
        }
        let start = ops.len();
        let target = |t: usize| (head..=exit).contains(&t).then(|| start + t - head);
        let local = |s: usize| match s.checked_sub(frame.len()) {
            Some(inner) => Some(slots.len() + inner),
            None => param(s),
        };
        for op in &code[head..exit] {
            let moved = match *op {
                Op::GetLocal(s) => local(s).map(Op::GetLocal),
                Op::SetLocal(s) => local(s).map(Op::SetLocal),
                Op::SetIndexLocal(s) => local(s).map(Op::SetIndexLocal),
                Op::SetPathLocal(s, depth) => local(s).map(|s| Op::SetPathLocal(s, depth)),
                Op::Jump(t) => target(t).map(Op::Jump),
                Op::JumpIfFalse(t) => target(t).map(Op::JumpIfFalse),
                Op::PushHandler(_) => return unsupported("a try inside"),
                ref other => Some(other.clone()),
            };
            match moved {
                Some(op) => ops.push(op),
                None => return unsupported("a jump out of the loop"),
            }
        }
        ops.extend([Op::Const(zero), Op::Return]);
        synthetic.chunk.lines = vec![line(program, func, head); ops.len()];
        synthetic.chunk.code = ops;

        let mut with_loop = program.clone();
        with_loop.functions.push(synthetic);
        let seed = LoopSeed {
            params: kinds.clone(),
            outs: outs.clone(),
        };
        let code = Compiled::compile_loop(&with_loop, with_loop.functions.len() - 1, &seed)?;
        Ok(LoopCode {
            code,
            outs: outs.iter().map(|&p| slots[p]).collect(),
            slots,
            kinds,
            exit,
        })
    }

    /// Run the loop to its end on `frame`: the values of the slots it assigned, or `None` when the VM
    /// must run it (the frame holds other kinds now, or the native run stopped). Beside them, whether the
    /// entry was worth it: native code ran long enough to win back what going in and out took.
    pub(crate) fn run(&self, frame: &[Value], depth: usize) -> Option<(Vec<(usize, Value)>, bool)> {
        let start = Instant::now();
        if !self.takes(frame) {
            return None;
        }
        let args: Vec<Value> = self.slots.iter().map(|&s| frame[s].clone()).collect();
        let (outs, native) = self.code.run_loop(&args, depth)?;
        let outs = self.outs.iter().copied().zip(outs).collect();
        let worth = native * VM_TIMES >= start.elapsed().saturating_sub(native);
        Some((outs, worth))
    }

    /// Whether the locals still hold values of the kinds the loop was compiled for.
    fn takes(&self, frame: &[Value]) -> bool {
        let mut locals = self.slots.iter().zip(&self.kinds);
        locals.all(|(&s, k)| entry_kind(&frame[s]) == Some(*k))
    }

    /// Why the last [`run`](Self::run) on `frame` gave the loop back.
    pub(crate) fn stop_cause(&self, frame: &[Value]) -> &'static str {
        match self.takes(frame) {
            true => self.code.stop_cause(),
            false => "entered with other types",
        }
    }
}

/// How many times longer the VM takes for a round than native code, at least, in a loop that reads a
/// collection (20 to 80 measured, 2026-12-28).
const VM_TIMES: u32 = 16;

/// The kind of a loop argument, or `None` when the entry cannot carry the value. An empty collection
/// does not show its element kind.
fn entry_kind(v: &Value) -> Option<Kind> {
    let is_int = |v: &Value| matches!(v, Value::Int(_));
    match v {
        Value::Int(_) => Some(Kind::Int),
        Value::Float(_) => Some(Kind::Float),
        Value::Bool(_) => Some(Kind::Bool),
        Value::Str(_) => Some(Kind::Str(Own::Borrowed)),
        Value::List(xs) if xs.is_empty() => None,
        Value::List(xs) if xs.iter().all(is_int) => Some(Kind::IntList(Own::Borrowed)),
        Value::List(xs) if xs.iter().all(|v| matches!(v, Value::Str(_))) => {
            Some(Kind::StrList(Own::Borrowed))
        }
        Value::Map(m) if m.is_empty() => None,
        Value::Map(m)
            if m.iter()
                .all(|(k, v)| matches!(k, HKey::Str(_)) && is_int(v)) =>
        {
            Some(Kind::StrIntMap(Own::Borrowed))
        }
        _ => None,
    }
}

fn line(program: &BytecodeProgram, func: usize, ip: usize) -> u32 {
    program.functions[func].chunk.lines[ip]
}
