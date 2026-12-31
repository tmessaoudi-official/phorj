//! Bytecode VM — closure (M-Decomp W4). See mod.rs for the struct + core + entry points.

use super::*;
use crate::value::ClosureData;
use std::rc::Rc;

/// A closure that a native calls again and again.
pub(super) struct Kept<'a> {
    closure: Rc<ClosureData>,
    func: usize,
    params: usize,
    now: steps::Running<'a>,
}

impl<'a> Vm<'a> {
    /// Set the computed statics by running `func` as a root frame, if the program has it: `init_before_main` for a
    /// run of `main`, `static_init` for [`run_entry`](Vm::run_entry) and
    /// [`run_closure_entry`](Vm::run_closure_entry). A root frame's `Return` leaves
    /// the stack and frame stack empty, so the entry frame that follows starts from the same state
    /// as without it. A literal-only program has no such function and pays one `Option` check.
    /// A spawned call that nothing joined yet is not reported here: the entry may join it.
    pub(super) fn run_static_init(&mut self, func: Option<usize>) -> Result<(), Diagnostic> {
        if let Some(func) = func {
            self.frames.push(Frame {
                func,
                ip: 0,
                slot_base: 0,
            });
            self.run_frames()?;
        }
        Ok(())
    }

    /// Invoke a first-class closure VALUE re-entrantly and return its result. Unlike [`Op::CallValue`]
    /// (which pushes a frame and lets the main `run` loop drive it), this is called from *inside* a
    /// native that needs the closure's result synchronously: it pushes the closure's frame, runs a nested
    /// loop until exactly that frame (and any frames it spawns) returns, then pops and returns the value
    /// left on the stack. The slot math mirrors `Op::CallValue`; execution shares `exec_op` with the main
    /// loop — one execution core, no second interpreter. M-RT S7b-3.
    pub(super) fn call_closure_value(
        &mut self,
        callee: &Value,
        args: &[Value],
    ) -> Result<Value, String> {
        self.call_again(&mut None, callee, args)
    }

    /// [`Self::call_closure_value`] for a native that calls the same closure for each element, line or
    /// comparison: `kept` is what the call before found out about it.
    ///
    /// **Allocation-free per call, deliberately**: the captures and arguments are cloned straight onto the
    /// stack, and nothing is looked up again. This is most of what a higher-order native does.
    pub(super) fn call_again(
        &mut self,
        kept: &mut Option<Kept<'a>>,
        callee: &Value,
        args: &[Value],
    ) -> Result<Value, String> {
        let same = |k: &Kept| matches!(callee, Value::Closure(cd) if Rc::ptr_eq(cd, &k.closure));
        let kept = match kept {
            Some(k) if same(k) => k,
            _ => kept.insert(self.prepare(callee)?),
        };
        if args.len() != kept.params {
            return Err(format!(
                "wrong number of arguments: expected {}, got {}",
                kept.params,
                args.len()
            ));
        }
        if self.frames.len() >= self.max_frames {
            return Err(crate::value::faults::FAULT_STACK_OVERFLOW.to_string());
        }
        let captures: &[Value] = match &*kept.closure {
            ClosureData::Byte { captures, .. } => captures,
            _ => &[],
        };
        let local = |slot: usize| match slot.checked_sub(captures.len()) {
            Some(arg) => args.get(arg),
            None => captures.get(slot),
        };
        if let Some(glance) = kept.now.glance() {
            let mut v = Value::Unit;
            if self.glancer().glanced(kept.func, glance, local, &mut v) {
                return Ok(v);
            }
        } else if let Some(compare) = kept.now.only_compares() {
            if let Some(v) = self.compared(kept.func, compare, local) {
                return Ok(v);
            }
        }
        // Frame layout `[captures.., args..]` — identical to `Op::CallValue`.
        let slot_base = self.stack.len();
        for captured in captures {
            steps::put::copy_of(&mut self.stack, captured);
        }
        for arg in args {
            steps::put::copy_of(&mut self.stack, arg);
        }
        let target_depth = self.frames.len();
        self.frames.push(Frame {
            func: kept.func,
            ip: 0,
            slot_base,
        });
        self.run_on(&mut kept.now, target_depth)?;
        // The closure's `Return` (frames shrank back to `target_depth`, which is >= 1 so the caller
        // is non-empty) left its value on top of the stack via `do_return`.
        Ok(self.pop())
    }

    fn prepare(&mut self, callee: &Value) -> Result<Kept<'a>, String> {
        let Value::Closure(closure) = callee else {
            return Err(format!("cannot call {} as a function", callee.type_name()));
        };
        let ClosureData::Byte { func, .. } = **closure else {
            return Err("expected a bytecode closure".to_string());
        };
        let of = &self.program.functions[func];
        Ok(Kept {
            closure: Rc::clone(closure),
            func,
            params: of.arity - of.n_captures,
            now: self.running(func),
        })
    }

    /// Run a first-class closure VALUE as this VM's ROOT frame, returning its result plus captured
    /// stdout — the closure twin of [`run_entry`](Vm::run_entry), used once per request by the
    /// DEC-331 D5 web serve path.
    ///
    /// **This is deliberately NOT [`call_closure_value`](Vm::call_closure_value) with an empty frame
    /// stack, and the difference is not stylistic.** That method ends in `self.pop()`, which is
    /// correct only because a re-entrant call always has a caller frame beneath it: `do_return`
    /// pushes the return value `if !self.frames.is_empty()`, so at depth 0 the value is never pushed
    /// and the `pop` would take an unrelated stack slot (or underflow). The bottom-frame contract is
    /// `exit_value` instead — the same one [`run_entry`](Vm::run_entry) and the coop scheduler's
    /// `run_task_function` use. Verified by
    /// `a_closure_called_as_the_root_frame_returns_its_value`, which fails on the `call_closure_value`
    /// spelling.
    pub fn run_closure_entry(
        mut self,
        closure: &Value,
        args: &[Value],
    ) -> Result<(Value, String), Diagnostic> {
        self.program.validate().map_err(Diagnostic::runtime)?;
        self.run_static_init(self.program.static_init)?;
        let cd = match closure {
            Value::Closure(cd) => cd.clone(),
            v => {
                return Err(Diagnostic::runtime(format!(
                    "cannot call {} as a function",
                    v.type_name()
                )))
            }
        };
        let (func_idx, captures): (usize, &[Value]) = match cd.as_ref() {
            crate::value::ClosureData::Byte { func, captures } => (*func, captures),
            _ => return Err(Diagnostic::runtime("expected a bytecode closure")),
        };
        let func_arity = self.program.functions[func_idx].arity;
        let n_captures = self.program.functions[func_idx].n_captures;
        let n_params = func_arity - n_captures;
        if args.len() != n_params {
            return Err(Diagnostic::runtime(format!(
                "wrong number of arguments: expected {n_params}, got {}",
                args.len()
            )));
        }
        // Frame layout `[captures.., args..]` at `slot_base = 0` — identical to
        // [`call_closure_value`]'s layout, but as the BOTTOM frame (the `run_entry` window).
        self.stack.extend(captures.iter().cloned());
        self.stack.extend(args.iter().cloned());
        self.frames.push(Frame {
            func: func_idx,
            ip: 0,
            slot_base: 0,
        });
        self.run_to_completion()?;
        Ok((self.exit_value, self.out))
    }

    /// Invoke a plain (capture-less) function by its table index re-entrantly and return its result —
    /// the `Op::SpawnCall` analogue of [`call_closure_value`] (S4.3), for the eager `spawn` path. Pushes the
    /// function's frame `[args..]` and drives a nested `run_until` to exactly that frame's return.
    pub(super) fn call_function_value(
        &mut self,
        func_idx: usize,
        args: Vec<Value>,
    ) -> Result<Value, String> {
        let func_arity = self.program.functions[func_idx].arity;
        if args.len() != func_arity {
            return Err(format!(
                "wrong number of arguments: expected {func_arity}, got {}",
                args.len()
            ));
        }
        let limit = self.max_frames;
        self.uncount_spawn_frame(func_idx);
        if self.frames.len() >= self.max_frames {
            self.max_frames = limit;
            return Err(crate::value::faults::FAULT_STACK_OVERFLOW.to_string());
        }
        let slot_base = self.stack.len();
        self.stack.extend(args);
        let target_depth = self.frames.len();
        self.frames.push(Frame {
            func: func_idx,
            ip: 0,
            slot_base,
        });
        let ran = self.run_until(target_depth);
        self.max_frames = limit;
        ran?;
        Ok(self.pop())
    }

    /// `spawn` with no scheduler: run the function at `func_idx` now and register the finished task. An
    /// error it throws belongs to the task, as with a scheduler: `join` throws it again.
    pub(super) fn spawn_call_eager(
        &mut self,
        func_idx: usize,
        args: Vec<Value>,
    ) -> Result<crate::green::sched::TaskId, String> {
        let (frames, stack) = (self.frames.len(), self.stack.len());
        let ran = self.call_function_value(func_idx, args);
        let thrown = match &ran {
            Err(m) if m == crate::chunk::THROW_SENTINEL => self.pending_throw.clone(),
            _ => None,
        };
        let ended = match (ran, thrown) {
            (Ok(result), _) => Ok(result),
            (Err(msg), Some(error)) => Err((error, self.fault_body(msg))),
            (Err(msg), None) => return Err(msg),
        };
        self.cut_back(frames, stack);
        self.coop.borrow_mut().ended(ended)
    }

    /// Leave whatever of a callback still stands, down to this many frames and values. A callback that ended with a
    /// fault stands as it was then, for the trace; whoever takes the fault as an answer goes on in the caller.
    pub(super) fn cut_back(&mut self, frames: usize, stack: usize) {
        while self.frames.len() > frames {
            self.left();
        }
        self.stack.truncate(stack);
        self.drop_faults(stack);
    }

    /// Before a frame of `func_idx` is pushed: a `<spawn>` function's frame does not count against the
    /// call-depth limit, so the call it makes gets the depth a spawned function gets.
    pub(super) fn uncount_spawn_frame(&mut self, func_idx: usize) {
        if self.program.functions[func_idx].name == crate::chunk::SPAWN_CALL_NAME {
            self.max_frames += 1;
        }
    }

    /// Drive `exec_op` until the frame stack shrinks back to `target_depth` (the depth *before* the
    /// frame to run was pushed). Used only by [`Vm::call_closure_value`] for re-entrant native
    /// callbacks; the top-level `run` loop is the `target_depth == 0` analogue that additionally
    /// captures output and returns it. A fault propagates as a raw `String` — the outer `run` loop
    /// (still executing the `CallNative` op) attaches the source line, exactly as for any native fault.
    pub(super) fn run_until(&mut self, target_depth: usize) -> Result<(), String> {
        let entry = self.frames[self.frames.len() - 1].func;
        let mut now = self.running(entry);
        self.run_on(&mut now, target_depth)
    }

    /// [`Self::run_until`] with the code of the frame to run, or of any other: it is looked up when it is another.
    fn run_on(&mut self, now: &mut steps::Running<'a>, target_depth: usize) -> Result<(), String> {
        while self.frames.len() > target_depth {
            let ran = match self.run_steps(now, target_depth) {
                Ok(steps::Stop::Done) => return Ok(()),
                Ok(steps::Stop::Op(ip)) => match now.code.get(ip) {
                    Some(op) => self.exec_op(op, self.frames.len() - 1, now.func),
                    None => {
                        self.do_return(Value::Unit);
                        continue;
                    }
                },
                Err(msg) => Err(msg),
            };
            match ran {
                Ok(Flow::Next) => {}
                // `Flow::Done` is only ever returned by `main`'s `Return`; at `target_depth >= 1`
                // (always, since a native runs inside at least `main`) it is unreachable, but exit
                // cleanly rather than spin if a future caller passes `target_depth == 0`.
                Ok(Flow::Done) => return Ok(()),
                Err(msg) => {
                    // A throw or a fault raised inside this re-entrant call: unwind to a handler
                    // owned by *this* call (frame_depth above `target_depth`, i.e. a `try` inside the
                    // closure). If none exists, it escapes the closure: propagate `msg` (with the
                    // pending value or fault intact) so the native returns it and the outer `run`
                    // loop unwinds to the `try` surrounding the higher-order call (M-faults 2b).
                    if self.unwind(&msg, target_depth) {
                        continue;
                    }
                    return Err(msg);
                }
            }
        }
        Ok(())
    }
}
