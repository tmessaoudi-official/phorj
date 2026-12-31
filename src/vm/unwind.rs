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
//! A throw keeps its place too: the pads' own `Op::Throw` has the line [`THROWN_ON`], which says that
//! the error goes on from where it was thrown, and [`Landed`] remembers that place.
//!
//! `Runtime.exit` is not a fault: it ends the program at once and passes every handler (DEC-238).

use super::*;
use crate::chunk::THROW_SENTINEL;

/// The error text of a pending fault that goes on after a `finally` ran; the fault itself waits in
/// [`Vm::pending_faults`]. Never shown: [`Vm::fault_body`] puts the real message back.
const FAULT_SENTINEL: &str = "__phorj_fault__";

/// The line of the `Op::Throw` that ends a catch pad: the error it raises was thrown elsewhere.
pub(crate) const THROWN_ON: u32 = 0;

/// Where the error a pad landed at stack slot `slot` was thrown: `(function, ip)` of the frames that
/// were live then, innermost first, down to the one it landed in (frame number `frame`). The frames
/// below that one have not moved.
pub(super) struct Landed {
    slot: usize,
    frame: usize,
    at: Vec<(usize, usize)>,
}

/// A fault on its way out: the stack slot of the pad it landed on, what it said, and the call stack at the point it
/// happened. The `finally` that runs there may have faults of its own; those land above it.
pub(super) struct PendingFault {
    slot: usize,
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
        let slot = self.handlers.last().map_or(0, |h| h.stack_height);
        let landed = if msg == THROW_SENTINEL {
            self.keep_place();
            self.drop_faults(slot);
            self.pending_throw
                .take()
                .expect("the throw sentinel implies a pending value")
        } else if crate::chunk::exit_sentinel_code(msg).is_some() {
            return false;
        } else {
            let goes_on = (msg == FAULT_SENTINEL).then(|| self.pending_faults.pop());
            let fault = goes_on.flatten().unwrap_or_else(|| PendingFault {
                slot,
                msg: msg.to_string(),
                frames: self.live_frames(),
            });
            self.drop_faults(slot);
            self.pending_faults.push(PendingFault { slot, ..fault });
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
            // It lies in the slot `v` came from; what is above was settled in the `finally`.
            self.drop_faults(self.stack.len() + 1);
            return FAULT_SENTINEL.to_string();
        }
        self.pending_throw = Some(v);
        THROW_SENTINEL.to_string()
    }

    /// Forget the faults that landed at stack slot `slot` or above: what is there now is something else.
    pub(super) fn drop_faults(&mut self, slot: usize) {
        while self.pending_faults.last().is_some_and(|f| f.slot >= slot) {
            self.pending_faults.pop();
        }
    }

    /// A throw is about to land on the topmost handler: remember where it was thrown.
    fn keep_place(&mut self) {
        let h = self.handlers.last().expect("checked by the caller");
        let (slot, frame) = (h.stack_height, h.frame_depth - 1);
        let (mut at, below) = match self.thrown_on() {
            Some(l) => (l.at, l.frame),
            None => (Vec::new(), self.frames.len()),
        };
        at.extend(
            self.frames[frame..below]
                .iter()
                .rev()
                .map(|f| (f.func, f.ip)),
        );
        while self.landed.last().is_some_and(|l| l.slot >= slot) {
            self.landed.pop();
        }
        self.landed.push(Landed { slot, frame, at });
    }

    /// The place of the error a pad has just thrown on, when that is what is being thrown.
    fn thrown_on(&mut self) -> Option<Landed> {
        let top = self.frames.last()?;
        let lines = &self.program.functions[top.func].chunk.lines;
        if lines.get(top.ip.checked_sub(1)?) != Some(&THROWN_ON) {
            return None;
        }
        // The pad popped the error off its slot.
        let slot = self.stack.len();
        while self.landed.last().is_some_and(|l| l.slot > slot) {
            self.landed.pop();
        }
        match self.landed.last() {
            Some(l) if l.slot == slot => self.landed.pop(),
            _ => None,
        }
    }

    /// The live call stack, innermost first. Each frame's line is the source line of the op it is
    /// paused on: the faulting op for the top frame, the pending `Call` for the rest. `Frame.ip` was
    /// incremented before `exec_op`, so `ip - 1` is that op. `file` is filled later by the loader's
    /// source map. A `<spawn>` frame is no call of the program's and is left out.
    fn live_frames(&self) -> Vec<crate::diagnostic::Frame> {
        let live = self.frames.iter().rev().map(|f| (f.func, f.ip));
        self.shown_frames(live)
    }

    fn shown_frames(
        &self,
        at: impl Iterator<Item = (usize, usize)>,
    ) -> Vec<crate::diagnostic::Frame> {
        at.filter_map(|(func, ip)| {
            let f = &self.program.functions[func];
            (f.name != crate::chunk::SPAWN_CALL_NAME).then(|| crate::diagnostic::Frame {
                function: f.name.clone(),
                file: None,
                line: f
                    .chunk
                    .lines
                    .get(ip.saturating_sub(1))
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
        if msg != FAULT_SENTINEL {
            return msg;
        }
        self.pending_faults.pop().map_or(msg, |f| f.msg)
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
        let frames = match self.pending_faults.last_mut() {
            Some(f) if msg == FAULT_SENTINEL => std::mem::take(&mut f.frames),
            _ if msg == THROW_SENTINEL => match self.thrown_on() {
                Some(l) => {
                    let below = self.frames[..l.frame].iter().rev();
                    self.shown_frames(l.at.into_iter().chain(below.map(|f| (f.func, f.ip))))
                }
                None => self.live_frames(),
            },
            _ => self.live_frames(),
        };
        let line = frames.first().map_or(0, |f| f.line);
        Diagnostic::runtime_at_line(self.fault_body(msg), line).with_frames(frames)
    }
}
