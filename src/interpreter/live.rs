//! The tree-walker's side of the live stdout drain (`crate::live_out`, DEC-673), the twin of
//! `vm::live`: a pure native call wrapped by the drain, and `Output.capture`'s diversion.

use super::*;

impl Interp<'_> {
    /// Whether the output buffer is not (yet) the program's stdout: inside `Output.capture`, or in
    /// a cooperative green task whose fragments the scheduler merges.
    fn output_held(&self) -> bool {
        !self.capturing.is_empty() || self.coop_suspend.is_some()
    }

    /// Run pure native `idx` on `argv`, draining finished output around it.
    pub(super) fn call_pure_live(
        &mut self,
        idx: usize,
        f: fn(&[Value], &mut String) -> Result<Value, String>,
        argv: &[Value],
    ) -> Result<Value, String> {
        loop {
            let held = self.output_held();
            crate::live_out::before_native(idx, held, &mut self.out);
            let from = self.out.len();
            let r = f(argv, &mut self.out);
            crate::live_out::after_native(held, &mut self.out, from);
            // The native waits for another task (`green::wait`): suspend, then call it again.
            match (&r, self.coop_suspend) {
                (Err(m), Some(s)) if m == crate::green::wait::WAIT_SENTINEL => {
                    let frag = self.take_fragment();
                    s.suspend(crate::green::sched::Trap::Wait, frag);
                }
                _ => return r,
            }
        }
    }

    /// `Output.capture`: run the closure and return the output it appended, diverted. A throw is
    /// handed on as the sentinel with `pending_throw` set, as the higher-order arm does.
    pub(super) fn capture_out(&mut self, rc: Rc<ClosureData>) -> Result<String, String> {
        self.capturing.push(std::mem::take(&mut self.out));
        let r = self.call_closure(rc, Vec::new());
        let captured = self.end_capture();
        if r.is_err() {
            // Nothing receives the text: it stays in the output, where the closure wrote it.
            self.out.push_str(&captured);
        }
        match r {
            Ok(_) => Ok(captured),
            Err(Signal::Throw(v)) => {
                self.pending_throw = Some(v);
                Err(THROW_SENTINEL.to_string())
            }
            Err(other) => Err(signal_msg(other)),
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
