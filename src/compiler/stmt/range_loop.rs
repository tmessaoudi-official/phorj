//! Statement compilation: `for (int i in a..b)` as a counting loop.

use super::*;

impl Compiler<'_> {
    /// A range written in the loop header counts instead of building its list, so the loop holds two
    /// integers whatever its width (RANGE-FOR-BUILDS-LIST). Both bounds are evaluated once, the start
    /// first. The hidden `$for_idx` drives the loop and `name` is a copy of it, so the body cannot move
    /// the count. An inclusive loop leaves at the bottom once the end was visited, before the step: `..=`
    /// the largest integer must not overflow.
    pub(in crate::compiler) fn compile_for_range(
        &mut self,
        name: &str,
        (start, end, inclusive): (&Expr, &Expr, bool),
        body: &[Stmt],
        line: u32,
    ) -> Result<(), String> {
        self.begin_scope();
        self.expr(start)?;
        let s_idx = self.add_local("$for_idx", CTy::Int);
        self.expr(end)?;
        let s_end = self.add_local("$for_end", CTy::Int);

        // break/continue pop down to here, as in `compile_for`: only the two hidden locals stay live.
        let body_base = self.locals.len();
        let loop_start = self.here();
        self.emit(Op::GetLocal(s_idx), line);
        self.emit(Op::GetLocal(s_end), line);
        self.emit(if inclusive { Op::Le } else { Op::Lt }, line);
        let mut exits = vec![self.emit_jump(Op::JumpIfFalse(0), line)];

        let enter = self.here();
        self.emit(Op::GetLocal(s_idx), line);
        self.add_local(name, CTy::Int);
        self.loop_frames.push(LoopFrame {
            break_jumps: Vec::new(),
            continue_jumps: Vec::new(),
            body_base,
        });
        self.begin_scope();
        for s in body {
            self.stmt(s)?;
        }
        self.end_scope(line);
        let frame = self.loop_frames.pop().expect("for range loop frame");
        self.emit(Op::Pop, line); // drop the loop variable
        self.locals.pop();

        let cont_target = self.here();
        for j in &frame.continue_jumps {
            self.patch_jump_to(*j, cont_target);
        }
        if inclusive {
            self.emit(Op::GetLocal(s_idx), line);
            self.emit(Op::GetLocal(s_end), line);
            self.emit(Op::Lt, line);
            exits.push(self.emit_jump(Op::JumpIfFalse(0), line));
        }
        self.emit(Op::GetLocal(s_idx), line);
        self.emit_const(Value::Int(1), line);
        self.emit(Op::AddI, line);
        self.emit(Op::SetLocal(s_idx), line);
        // The bottom test already proved the next value is in range.
        self.emit(Op::Jump(if inclusive { enter } else { loop_start }), line);

        for j in exits.iter().chain(&frame.break_jumps) {
            self.patch_jump(*j);
        }
        self.end_scope(line); // pops $for_end, $for_idx
        Ok(())
    }
}
