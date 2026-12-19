//! A call's arguments on the operand stack (DEC-643, NAMED-ARG-EVAL-ORDER).
//!
//! A positional list compiles as it always has: each argument pushed in order. A list in WRITTEN order
//! (`ast::arg_slots`) is compiled in that order into scratch slots `h .. h+n`, then the `pre` values
//! the call op also consumes (a receiver, a closure, the dummy receiver of a static call), sitting at
//! `h-pre .. h`, and the arguments in slot order are pushed again as copies, so the call op sees its
//! usual operands. After the op, its one result is stored over the first scratch slot and the rest are
//! popped (`end_call_args`), the idiom `clone_with.rs` uses. Slots are addressed from `self.height`
//! (Invariant 8); no new `Op`.

use super::*;

/// What `end_call_args` emits after the call op: the first scratch slot and the scratch count, when
/// the arguments were compiled in written order.
pub(in crate::compiler) struct ArgTail(Option<(usize, usize)>);

impl Compiler<'_> {
    /// Push `args` for a call op that also consumes the `pre` values already on the stack.
    pub(in crate::compiler) fn call_args(
        &mut self,
        args: &[Expr],
        pre: usize,
        line: u32,
    ) -> Result<ArgTail, String> {
        let Some(slots) = crate::ast::arg_slots(args) else {
            for a in args {
                self.expr(a)?;
            }
            return Ok(ArgTail(None));
        };
        let h = self.height;
        for a in args {
            self.expr(crate::ast::arg_value(a))?;
        }
        for i in 0..pre {
            self.emit(Op::GetLocal(h - pre + i), line);
        }
        let mut written_at = vec![0; slots.len()];
        for (j, k) in slots.iter().enumerate() {
            written_at[*k] = j;
        }
        for j in written_at {
            self.emit(Op::GetLocal(h + j), line);
        }
        Ok(ArgTail(Some((h - pre, pre + args.len()))))
    }

    /// After the call op: collapse the scratch slots under its result.
    pub(in crate::compiler) fn end_call_args(&mut self, tail: ArgTail, line: u32) {
        if let Some((base, n)) = tail.0 {
            self.emit(Op::SetLocal(base), line);
            for _ in 1..n {
                self.emit(Op::Pop, line);
            }
        }
    }
}
