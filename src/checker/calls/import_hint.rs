//! DEC-617 (1): a method missing only for want of a Core import says which import.
//!
//! `xs.length()` on a `List<int>` resolves through UFCS to `List.length(xs)` only when `Core.List`
//! is imported (DEC-274's module gate). Without the import the call is ``type `List<int>` has no
//! method `length` ``, which reads as "lists have no length". The hint names the module.

use super::*;

impl Checker {
    /// The hint for an unknown `name` that a Core module of functions is called.
    pub(in crate::checker) fn missing_module_hint(name: &str) -> Option<String> {
        let module = format!("Core.{name}");
        crate::native::registry()
            .iter()
            .any(|n| n.module == module)
            .then(|| format!("`{name}` is the module `{module}`: add `import {module};`"))
    }

    /// The error for a member the library type `ty` lacks, with a hint when the module of its name has a
    /// function so called: `Regex.compile(p)` in a file with no `import Core.Regex;`.
    pub(super) fn err_module_of(
        &mut self,
        span: Span,
        message: String,
        ty: &str,
        name: &str,
    ) -> Ty {
        let has = crate::native::index_of(&format!("Core.{ty}"), name).is_some();
        let hint = Self::missing_module_hint(ty).filter(|_| has);
        self.err_hinted(span, message, hint)
    }

    /// The hint for an unresolved method call `recv.name(args…)`: the Core modules holding a native
    /// `name` whose first parameter accepts `recv_ty` and whose arity fits, when none of them is
    /// imported. `None` when no native would fit (the error stays bare: no invented import).
    pub(super) fn missing_import_hint(
        &self,
        recv_ty: &Ty,
        name: &str,
        argc: usize,
    ) -> Option<String> {
        let mut modules: Vec<&'static str> = crate::native::registry()
            .iter()
            .filter(|n| n.name == name && Self::native_left_out(n, argc + 1).is_some())
            .filter(|n| !n.module.starts_with("Core.Native."))
            .filter(|n| Self::ufcs_eligible_native(n))
            .filter(|n| self.ufcs_first_accepts(&n.params[0], recv_ty))
            .map(|n| n.module)
            .collect();
        modules.sort_unstable();
        modules.dedup();
        match modules.as_slice() {
            [] => None,
            [m] => Some(format!("`{name}` comes from `{m}`: add `import {m};`")),
            many => Some(format!(
                "`{name}` comes from one of {}: import the one you mean",
                many.iter()
                    .map(|m| format!("`{m}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }
}
