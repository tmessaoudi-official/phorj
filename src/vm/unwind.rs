//! VM — unwinding: how a throw or a fault leaves the frames it happened in.
//!
//! A `throw` lands on the nearest handler's catch pad with the thrown value. A FAULT is not
//! catchable, but the `finally` blocks and `using` cleanups it passes still run (DEC-762), as on the
//! tree-walker and in PHP. The compiler's pads already do that for a throw no clause matches: they
//! test every clause, run the `finally`, then `Op::Throw` the value again. So a fault walks the same
//! pads with `Value::Unit` in the value's place: it is no `Error`, so no clause matches it, and
//! `Op::Throw` of it raises the pending fault again ([`FAULT_SENTINEL`]) for the next handler out.
//! The fault keeps the message and the stack trace of the place where it happened.
//!
//! `Runtime.exit` is not a fault: it ends the program at once and passes every handler (DEC-238).

use super::*;
use crate::chunk::THROW_SENTINEL;

/// The error text of a pending fault that goes on after a `finally` ran; the fault itself waits in
/// [`Vm::pending_fault`]. Never shown: [`Vm::fault_body`] puts the real message back.
const FAULT_SENTINEL: &str = "__phorj_fault__";

/// A fault on its way out: what it said, and the call stack at the point it happened.
pub(super) struct PendingFault {
    msg: String,
    frames: Vec<crate::diagnostic::Frame>,
}

impl Vm<'_> {
    /// Unwind the error `msg` to the topmost handler owned by the current run loop (one whose
    /// `frame_depth` is above `floor`: `0` for the main loop, `target_depth` for a re-entrant
    /// `run_until`). On success, truncate frames and stack to the handler's marks, push the thrown
    /// value (`Unit` for a fault), jump the landed frame to the landing pad, and return `true` (ready
    /// to resume). With no such handler, or for `Runtime.exit`, leave everything untouched and return
    /// `false`: the caller propagates `msg` or reports it.
    pub(super) fn unwind(&mut self, msg: &str, floor: usize) -> bool {
        if self.handlers.last().is_none_or(|h| h.frame_depth <= floor) {
            return false;
        }
        let landed = if msg == THROW_SENTINEL {
            self.pending_throw
                .take()
                .expect("the throw sentinel implies a pending value")
        } else if crate::chunk::exit_sentinel_code(msg).is_some() {
            return false;
        } else {
            if msg != FAULT_SENTINEL {
                self.pending_fault = Some(Box::new(PendingFault {
                    msg: msg.to_string(),
                    frames: self.live_frames(),
                }));
            }
            Value::Unit
        };
        let h = self.handlers.pop().expect("checked above");
        self.frames.truncate(h.frame_depth);
        self.stack.truncate(h.stack_height);
        self.stack.push(landed);
        let top = self.frames.len() - 1;
        self.frames[top].ip = h.catch_ip;
        true
    }

    /// `Op::Throw` of `v`: raise it as a throw, or, when it is the `Unit` a fault landed with, raise
    /// the pending fault again.
    pub(super) fn raise(&mut self, v: Value) -> String {
        if matches!(v, Value::Unit) {
            return FAULT_SENTINEL.to_string();
        }
        self.pending_throw = Some(v);
        THROW_SENTINEL.to_string()
    }

    /// The live call stack, innermost first. Each frame's line is the source line of the op it is
    /// paused on: the faulting op for the top frame, the pending `Call` for the rest. `Frame.ip` was
    /// incremented before `exec_op`, so `ip - 1` is that op. `file` is filled later by the loader's
    /// source map. A `<spawn>` frame is no call of the program's and is left out.
    fn live_frames(&self) -> Vec<crate::diagnostic::Frame> {
        self.frames
            .iter()
            .rev()
            .filter_map(|fr| {
                let f = &self.program.functions[fr.func];
                (f.name != crate::chunk::SPAWN_CALL_NAME).then(|| crate::diagnostic::Frame {
                    function: f.name.clone(),
                    file: None,
                    line: f
                        .chunk
                        .lines
                        .get(fr.ip.saturating_sub(1))
                        .copied()
                        .unwrap_or(0),
                    col: 0,
                })
            })
            .collect()
    }

    /// What an escaped error says: an uncaught throw names the thrown type (the checker's
    /// `E-UNCAUGHT-THROW` makes it unreachable for a checked program), a fault that ran a `finally`
    /// gives its own message back, anything else is `msg` itself.
    pub(super) fn fault_body(&mut self, msg: String) -> String {
        if msg == THROW_SENTINEL {
            return match self.pending_throw.take() {
                Some(v) => self.uncaught(&v),
                None => "uncaught exception".into(),
            };
        }
        match self.pending_fault.take() {
            Some(f) if msg == FAULT_SENTINEL => f.msg,
            _ => msg,
        }
    }

    /// What an error nobody caught says ([`crate::value::faults::uncaught`]), a `message` hook included.
    fn uncaught(&mut self, thrown: &Value) -> String {
        if let Value::Instance(inst) = thrown {
            let hook = self
                .program
                .methods
                .get(&(inst.class.to_string(), "message$get".to_string()));
            if let Some(&func) = hook {
                if let Ok(Value::Str(text)) = self.call_function_value(func, vec![thrown.clone()]) {
                    return crate::value::faults::uncaught_as(&inst.class, &text);
                }
            }
        }
        crate::value::faults::uncaught(thrown)
    }

    /// The positioned diagnostic of an error no handler took, with the trace of where it happened.
    pub(super) fn escaped_diagnostic(&mut self, msg: String) -> Diagnostic {
        let frames = match &mut self.pending_fault {
            Some(f) if msg == FAULT_SENTINEL => std::mem::take(&mut f.frames),
            _ => self.live_frames(),
        };
        let line = frames.first().map_or(0, |f| f.line);
        Diagnostic::runtime_at_line(self.fault_body(msg), line).with_frames(frames)
    }
}
