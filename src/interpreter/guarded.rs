//! Tree-walking interpreter: blocks with something to do on the way out, `try` and `using`.

use super::*;
use crate::ast::{CatchClause, UsingGuard};

impl<'c> Interp<'c> {
    /// Run the statement `try` with these parts.
    pub(super) fn exec_try(
        &mut self,
        body: &[Stmt],
        catches: &[CatchClause],
        finally_block: Option<&[Stmt]>,
    ) -> R<()> {
        let live = self.trace_stack.len();
        let outcome = match self.exec_scoped(body) {
            Err(Signal::Throw(v)) => match self.match_catch(catches, &v) {
                Some(clause) => {
                    // The throw ends here: the frames it left are gone.
                    self.trace_stack.truncate(live);
                    self.frame.push_scope();
                    self.frame.declare(&clause.name, v);
                    let r = self.exec_stmts(&clause.body);
                    self.frame.pop_scope();
                    r
                }
                None => Err(Signal::Throw(v)), // no clause matched — re-propagate
            },
            // Ok, a fault, or a return/break/continue all flow to `finally` unchanged.
            other => other,
        };
        // `Runtime.exit` ends the program at once and runs no pending `finally`, as PHP's
        // `exit()` does (DEC-238; EXIT-RUNS-FINALLY). A fault is not an exit: cleanup
        // still runs on a fault (DEC-762).
        if let Err(Signal::Runtime(d)) = &outcome {
            if crate::chunk::exit_sentinel_code(&d.message).is_some() {
                return outcome;
            }
        }
        if let Some(fb) = finally_block {
            // A `finally` that itself diverges (return/throw/break/continue/fault) overrides
            // the body/catch outcome; a normal `finally` lets `outcome` propagate.
            if matches!(outcome, Err(Signal::Runtime(_) | Signal::Throw(_))) {
                self.exec_finally_over_fault(fb, live)?;
            } else {
                self.exec_scoped(fb)?;
            }
        }
        outcome
    }

    /// DEC-364 `using`: the parts of the shared lowering (`ast::lower_using`), never a second hand-written
    /// guard, so "released on every exit path" means the same on every leg. The body is run where it
    /// stands: a copy per run took a call's worth of tree at each level of a recursion.
    pub(super) fn exec_using(&mut self, guard: UsingGuard, body: &[Stmt]) -> R<()> {
        self.frame.push_scope();
        let r = match self.exec_stmt(&guard.acquire) {
            Ok(()) => self.exec_try(body, &[], Some(&guard.release)),
            failed => failed,
        };
        self.frame.pop_scope();
        r
    }

    /// Run a `finally` while a fault or an uncaught throw is on its way out. Its line and trace are
    /// read from the trace stack when it is reported, so the frames it left stay, and the `finally`
    /// runs in a copy of its own function's frame on top of them (TREEWALK-FAULT-LINE-AFTER-FINALLY):
    /// one frame per level, never the whole stack. `live` is the stack's length at the `try`. When
    /// the `finally` diverges, its outcome replaces the fault's and the frames below go away.
    fn exec_finally_over_fault(&mut self, fb: &[Stmt], live: usize) -> R<()> {
        let left = self.trace_stack.len();
        let own = live.saturating_sub(1);
        if live > 0 {
            self.trace_stack.push(self.trace_stack[own].clone());
        }
        let r = self.exec_scoped(fb);
        if r.is_ok() {
            self.trace_stack.truncate(left);
        } else {
            self.trace_stack.drain(own..left);
        }
        r
    }
}
