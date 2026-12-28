//! Which fields a call may write: what [`super::borrows`] asks of a string read out of a field.

use super::*;
use std::collections::BTreeSet;

/// The functions an op may run.
enum Runs {
    None,
    These(Vec<usize>),
    /// A function value: any of the program's.
    Any,
}

/// Does this op run code of the program?
pub(super) fn runs_code(op: &Op) -> bool {
    match op {
        Op::Call(_)
        | Op::CallOverload(..)
        | Op::CallStaticOverload(..)
        | Op::CallMethod(..)
        | Op::CallParent(..)
        | Op::CallValue(_)
        | Op::SpawnCall(..)
        | Op::GetFieldOrHook(..)
        | Op::SetFieldOrHook(..) => true,
        Op::CallNative(n, _) => matches!(
            crate::native::registry()[*n].eval,
            crate::native::NativeEval::HigherOrder(_) | crate::native::NativeEval::Capturing(_)
        ),
        _ => false,
    }
}

/// Does code of the program run after `from` and before the value under way is stored into `slot`?
pub(in crate::jit) fn code_runs_before_store(code: &[Op], from: usize, slot: usize) -> bool {
    let rest = code[from + 1..].iter();
    rest.take_while(|op| !matches!(op, Op::SetLocal(s) if *s == slot))
        .any(runs_code)
}

fn runs(program: &BytecodeProgram, op: &Op) -> Runs {
    let named = |n: usize| {
        let (name, methods) = (&program.names[n], program.methods.iter());
        methods
            .filter(move |((_, m), _)| m == name)
            .map(|(_, f)| *f)
    };
    match op {
        _ if !runs_code(op) => Runs::None,
        Op::Call(f) | Op::CallParent(f, _) | Op::SpawnCall(f, _) => Runs::These(vec![*f]),
        Op::CallOverload(set, _) | Op::CallStaticOverload(set, _) => {
            Runs::These(program.overloads[*set].iter().map(|(_, f)| *f).collect())
        }
        // By name: the receiver's class may be a subclass's.
        Op::CallMethod(n, _) => {
            let name = &program.names[*n];
            let sets = program.method_overloads.iter();
            let sets = sets.filter(|((_, m), _)| m == name);
            let more = sets.flat_map(|(_, set)| program.overloads[*set].iter().map(|(_, f)| *f));
            Runs::These(named(*n).chain(more).collect())
        }
        Op::GetFieldOrHook(_, h) | Op::SetFieldOrHook(_, h) => Runs::These(named(*h).collect()),
        _ => Runs::Any,
    }
}

/// May running `op` set one of `fields`, by name, in whatever it calls in turn?
pub(super) fn may_write(program: &BytecodeProgram, op: &Op, fields: &BTreeSet<&str>) -> bool {
    if fields.is_empty() {
        return false;
    }
    let mut seen = BTreeSet::new();
    let mut todo = match runs(program, op) {
        Runs::None => return false,
        Runs::These(fs) => fs,
        Runs::Any => (0..program.functions.len()).collect(),
    };
    while let Some(f) = todo.pop() {
        if !seen.insert(f) {
            continue;
        }
        for op in &program.functions[f].chunk.code {
            if let Op::SetField(n) | Op::SetFieldOrHook(n, _) = op {
                if fields.contains(program.names[*n].as_str()) {
                    return true;
                }
            }
            match runs(program, op) {
                Runs::None => {}
                Runs::These(fs) => todo.extend(fs),
                Runs::Any => todo.extend(0..program.functions.len()),
            }
        }
    }
    false
}
