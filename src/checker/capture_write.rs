//! DEC-357: a lambda captures its enclosing locals BY VALUE (`FEATURES.md`), so assigning a captured
//! local inside the lambda changes only the lambda's copy: the write is lost on every leg. The checker
//! refuses it, and so it does an element of a captured list or map and a field of a captured tuple
//! (DEC-809). Writing a field of a captured OBJECT stays legal (an object is shared), and so does
//! assigning the lambda's own parameters and locals.
//!
//! "Captured" = the variable was DECLARED below the innermost lambda's first scope. Every binding
//! records that scope (`home`) and a flow-narrowing shadow inherits it from the variable it narrows, so
//! narrowing a captured local inside the lambda does not hide the capture, and narrowing the lambda's
//! own local (which replaces its binding in place) does not make it look captured.
use super::*;

impl Checker {
    /// True when `name`, written inside a lambda body, names a local of an enclosing function.
    fn is_captured_local(&self, name: &str) -> bool {
        let Some(floor) = self.lambda_floor else {
            return false;
        };
        self.innermost_binding(name).is_some_and(|b| b.home < floor)
    }

    /// Report `E-CAPTURE-WRITE` when `name`, assigned or holding the place written, is a captured local; true if it was.
    pub(super) fn reject_capture_write(&mut self, name: &str, span: Span) -> bool {
        if !self.is_captured_local(name) {
            return false;
        }
        self.err_coded(
            span,
            format!(
                "`{name}` is captured by this lambda as a copy; a write to it here would change only the copy and be lost"
            ),
            "E-CAPTURE-WRITE",
            Some(format!(
                "to accumulate, use `List.reduce`/`List.sumBy`/`List.count` or return the value; to share state the caller sees, capture a `Mutable<T>` (`import Core.Mutable;`, then `{name}.value = …`) or an object field"
            )),
        );
        true
    }
}
