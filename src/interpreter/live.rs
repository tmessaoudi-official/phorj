//! The tree-walker's side of the live stdout drain (`crate::live_out`, DEC-673), the twin of
//! `vm::live`: a pure native call wrapped by the drain, and `Output.capture`'s diversion.

use super::*;

impl Interp<'_> {
    /// Whether the output buffer is not (yet) the program's stdout: inside `Output.capture`, or in
    /// a cooperative green task whose fragments the scheduler merges.
    fn output_held(&self) -> bool {
        self.capturing > 0 || self.coop_suspend.is_some()
    }

    /// Run pure native `idx` on `argv`, draining finished output around it.
    pub(super) fn call_pure_live(
        &mut self,
        idx: usize,
        f: fn(&[Value], &mut String) -> Result<Value, String>,
        argv: &[Value],
    ) -> Result<Value, String> {
        let held = self.output_held();
        crate::live_out::before_native(idx, held, &mut self.out);
        let r = f(argv, &mut self.out);
        crate::live_out::after_native(held, &mut self.out);
        r
    }

    /// `Output.capture`: run the closure and return the output it appended, diverted. A throw is
    /// handed on as the sentinel with `pending_throw` set, as the higher-order arm does.
    pub(super) fn capture_out(&mut self, rc: Rc<ClosureData>) -> Result<String, String> {
        let start = self.out.len();
        self.capturing += 1;
        let r = self.call_closure(rc, Vec::new());
        self.capturing -= 1;
        match r {
            Ok(_) => Ok(self.out.split_off(start)),
            Err(Signal::Throw(v)) => {
                self.pending_throw = Some(v);
                Err(THROW_SENTINEL.to_string())
            }
            Err(other) => Err(signal_msg(other)),
        }
    }
}
