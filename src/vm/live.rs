//! The VM's side of the live stdout drain (`crate::live_out`, DEC-673): a pure native call
//! wrapped by the drain, and `Output.capture`'s diversion, which holds the drain while it runs.

use super::Vm;
use crate::value::Value;

impl Vm<'_> {
    /// Whether the output buffer is not (yet) the program's stdout: inside `Output.capture`, or in
    /// a cooperative green task whose fragments the scheduler merges.
    fn output_held(&self) -> bool {
        self.capturing > 0 || self.coop_suspend.is_some()
    }

    /// Run pure native `idx` on the args at `stack[start..]`, draining finished output around it.
    pub(super) fn call_pure_live(
        &mut self,
        idx: usize,
        f: fn(&[Value], &mut String) -> Result<Value, String>,
        start: usize,
    ) -> Result<Value, String> {
        let held = self.output_held();
        crate::live_out::before_native(idx, held, &mut self.out);
        let r = f(&self.stack[start..], &mut self.out);
        crate::live_out::after_native(held, &mut self.out);
        r
    }

    /// `Output.capture`: run the zero-arg closure and return the output it appended, diverted.
    pub(super) fn capture_out(&mut self, fv: &Value) -> Result<String, String> {
        let start = self.out.len();
        self.capturing += 1;
        let r = self.call_closure_value(fv, &[]);
        self.capturing -= 1;
        r?;
        Ok(self.out.split_off(start))
    }
}
