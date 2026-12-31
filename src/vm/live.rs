//! The VM's side of the live stdout drain (`crate::live_out`, DEC-673): a pure native call
//! wrapped by the drain, and `Output.capture`'s diversion, which holds the drain while it runs.

use super::steps::put;
use super::Vm;
use crate::value::{alloc, Value};

impl Vm<'_> {
    /// Whether the output buffer is not (yet) the program's stdout: inside `Output.capture`, or in
    /// a cooperative green task whose fragments the scheduler merges.
    fn output_held(&self) -> bool {
        !self.capturing.is_empty() || self.coop_suspend.is_some()
    }

    /// Run pure native `idx` on the args at `stack[args]`, draining finished output around it. What it made is on top
    /// of the `left` lowest values of the stack afterwards; the fault leaves those.
    pub(super) fn call_pure_live(
        &mut self,
        idx: usize,
        f: fn(&[Value], &mut String) -> Result<Value, String>,
        args: std::ops::Range<usize>,
        left: usize,
    ) -> Result<(), String> {
        loop {
            let held = self.output_held();
            crate::live_out::before_native(idx, held, &mut self.out);
            let from = self.out.len();
            let r = f(&self.stack[args.clone()], &mut self.out);
            crate::live_out::after_native(held, &mut self.out, from);
            // The native waits for another task (`green::wait`): suspend, then call it again.
            match (&r, self.coop_suspend) {
                (Err(m), Some(s)) if m == crate::green::wait::WAIT_SENTINEL => {
                    let frag = self.take_fragment();
                    s.suspend(crate::green::sched::Trap::Wait, frag);
                }
                _ => {
                    self.stack.truncate(left);
                    if let Ok(made) = &r {
                        alloc::note_made(made);
                    }
                    return put::result(&mut self.stack, r);
                }
            }
        }
    }

    /// `Output.capture`: run the zero-arg closure and return the output it appended, diverted.
    pub(super) fn capture_out(&mut self, fv: &Value) -> Result<String, String> {
        self.capturing.push(std::mem::take(&mut self.out));
        let r = self.call_closure_value(fv, &[]);
        let captured = self.end_capture();
        match r {
            Ok(_) => Ok(captured),
            Err(e) => {
                crate::live_out::give_back(&mut self.out, captured);
                Err(e)
            }
        }
    }

    /// Close the innermost `Output.capture`: its text comes back and the buffer it set aside is the
    /// output again.
    fn end_capture(&mut self) -> String {
        let outer = self.capturing.pop().expect("capture_out opened it");
        std::mem::replace(&mut self.out, outer)
    }

    /// The program output this green task has produced since its last suspension, handed to the
    /// scheduler when it suspends. Inside `Output.capture` that is what the outermost capture set
    /// aside: the captured text stays here, the capture still has to return it.
    pub(super) fn take_fragment(&mut self) -> String {
        std::mem::take(self.capturing.first_mut().unwrap_or(&mut self.out))
    }
}
