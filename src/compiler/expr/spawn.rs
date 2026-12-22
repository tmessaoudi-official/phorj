//! Expression compilation: `spawn <call>` (M6 W4, SPAWN-METHOD-RUNS-INLINE).
//!
//! `spawn` never runs the call: it pushes the operands' values and hands them to `Op::SpawnCall`, which
//! names the function the task runs. For a free function with one overload that is the function itself.
//! Every other form of call gets a small function of its own, [`SPAWN_CALL_NAME`], whose parameters are
//! the operands and whose body is the call over them (`ast::split_spawn`): the receiver's class, the
//! overload or the closure is then found in the task, by the ops an ordinary call uses.

use super::*;
use crate::ast::{spawn_operand, split_spawn};
use crate::chunk::SPAWN_CALL_NAME;

impl Compiler<'_> {
    pub(in crate::compiler) fn compile_spawn(
        &mut self,
        call: &Expr,
        line: u32,
    ) -> Result<(), String> {
        if let Expr::Call { callee, args, .. } = call {
            if let Expr::Ident(name, _) = &**callee {
                if let Some(index) = self
                    .fns
                    .get(name)
                    .filter(|m| m.overload.is_none())
                    .map(|m| m.index)
                {
                    let tail = self.call_args(args, 0, line)?;
                    self.emit(Op::SpawnCall(index, args.len()), line);
                    self.end_call_args(tail, line);
                    return Ok(());
                }
            }
        }
        let is_value =
            |n: &str| self.resolve_local(n).is_some() || self.resolve_binding(n).is_some();
        let Some(split) = split_spawn(call, &|n| self.fns.contains_key(n), &is_value) else {
            // The front end turned the call into a plain value: the task is finished as it starts.
            self.expr(call)?;
            self.emit(Op::Spawn, line);
            return Ok(());
        };
        let this_slot = if split.needs_this {
            Some(
                self.this_slot
                    .ok_or_else(|| "`parent` used outside a method".to_string())?,
            )
        } else {
            None
        };
        let types: Vec<CTy> = split
            .operands
            .iter()
            .map(|e| self.ctype(e).unwrap_or(CTy::Other))
            .collect();
        if let Some(slot) = this_slot {
            self.emit(Op::GetLocal(slot), line);
        }
        let mut operands = split.operands.iter();
        let mut skip = None;
        if split.null_skips {
            // `o?.m(args)`: on `null` the arguments do not run, and the task ends with `null` at once.
            self.expr(operands.next().expect("a `?.` call has a receiver"))?;
            let slot = self.height - 1;
            self.emit(Op::GetLocal(slot), line);
            self.emit_const(Value::Null, line);
            self.emit(Op::Eq, line);
            let some = self.emit_jump(Op::JumpIfFalse(0), line);
            self.emit(Op::Spawn, line);
            skip = Some(self.emit_jump(Op::Jump(0), line));
            self.patch_jump(some);
        }
        for e in operands {
            self.expr(e)?;
        }
        // The operands may have added lambdas of their own, so the index is taken after them.
        let index = self.base_fn_idx + self.extra_functions.len();
        let mut sub = self.sub_compiler(index + 1);
        if this_slot.is_some() {
            self.seed_this(&mut sub);
        }
        for (i, ty) in types.into_iter().enumerate() {
            sub.add_local(&spawn_operand(i), ty);
        }
        sub.height = sub.locals.len();
        let arity = sub.height;
        sub.expr(&split.call)?;
        sub.emit(Op::Return, line);
        self.add_function(
            Function {
                name: SPAWN_CALL_NAME.to_string(),
                arity,
                n_captures: 0,
                unchecked: false,
                dyn_params: Vec::new(),
                str_params: Vec::new(),
                param_scalars: Vec::new(),
                chunk: sub.chunk,
            },
            sub.extra_functions,
        );
        self.emit(Op::SpawnCall(index, arity), line);
        if let Some(skip) = skip {
            self.patch_jump(skip);
        }
        Ok(())
    }
}
