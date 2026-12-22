//! DEC-357: a lambda captures its enclosing locals BY VALUE (`FEATURES.md`), so assigning a captured
//! local inside the lambda changes only the lambda's copy: the write is lost on every leg. The checker
//! refuses it. Writing a field of a captured OBJECT stays legal (an object is shared), and so does
//! assigning the lambda's own parameters and locals.
//!
//! "Captured" = the variable's AUTHORED binding lives below the innermost lambda's first scope. A flow
//! narrowing shadow (`declared` is `Some`) is skipped, so narrowing a captured local inside the lambda
//! does not hide the capture.
use super::*;

impl Checker {
    /// True when `name`, written inside a lambda body, names a local of an enclosing function.
    fn is_captured_local(&self, name: &str) -> bool {
        let Some(floor) = self.lambda_floor else {
            return false;
        };
        self.scopes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, scope)| scope.get(name).filter(|b| b.declared.is_none()).map(|_| i))
            .is_some_and(|i| i < floor)
    }

    /// Report `E-CAPTURE-WRITE` when the assignment target `name` is a captured local; true if it was.
    pub(super) fn reject_capture_write(&mut self, name: &str, span: Span) -> bool {
        if !self.is_captured_local(name) {
            return false;
        }
        self.err_coded(
            span,
            format!(
                "`{name}` is captured by this lambda as a copy; assigning it here would change only the copy, so the write would be lost"
            ),
            "E-CAPTURE-WRITE",
            Some(format!(
                "to accumulate, use `List.reduce`/`List.sumBy`/`List.count` or return the value; to share state the caller sees, capture a `Mutable<T>` (`import Core.Mutable;`, then `{name}.value = …`) or an object field"
            )),
        );
        true
    }
}
