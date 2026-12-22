//! PHP transpiler: the `empty` value (DEC-801). PHP has one nothing, `null`, and gives it for every call
//! that returns nothing, so an `empty` held in a variable, a field or a list would read as `null` there:
//! `is null`, a `null` match arm, `??` and `!` would answer differently from the interpreter and the VM.
//! The generated PHP therefore holds one shared `__PhorjEmpty` object for it:
//!
//! - a function declared to return `empty` returns it, at its end and at a bare `return;`;
//! - a `void` or `empty` call whose result is used gives it, whatever the PHP call returned.
//!
//! A call run as a statement is left as it is, so ordinary `void` code shows no trace of this.

use super::*;
use crate::checker::{HeldEmpty, Reified};

/// The class and the one instance of it. A class without a parent is declared before the file runs, so
/// `main` may use it above its text.
const EMPTY: &str = "final class __PhorjEmpty { }
function __phorj_empty() {
static $empty = null;
return $empty ??= new __PhorjEmpty();
}";

/// The calls whose value the checker proved to be, or maybe be, `empty`.
pub(super) fn held_empties(r: &Reified) -> HashMap<usize, HeldEmpty> {
    r.empties
        .iter()
        .filter(|(_, held)| **held != HeldEmpty::Unknown)
        .map(|(k, held)| (*k, *held))
        .collect()
}

pub(super) fn is_named(t: &Type, n: &str) -> bool {
    matches!(t, Type::Named { name, args, .. } if name == n && args.is_empty())
}

/// Whether a value of type `t` can be `empty` as far as its own spelling says.
pub(super) fn holds_empty(t: &Type) -> bool {
    match t {
        Type::Optional { inner, .. } => holds_empty(inner),
        Type::Union(ms, _) => ms.iter().any(holds_empty),
        _ => is_named(t, "empty"),
    }
}

/// The PHP a `Output.print`/`printLine` call becomes where a value is wanted: `echo` is a statement.
fn echo_as_expression(php: &str) -> Option<String> {
    let shown = php.strip_prefix("echo ")?;
    let (value, end) = match shown.strip_suffix(", \"\\n\"") {
        Some(v) => (v, " . \"\\n\""),
        None => (shown, ""),
    };
    Some(format!("print ({value}){end}"))
}

impl Transpiler {
    /// The PHP expression for the `empty` value.
    fn empty_php(&mut self) -> String {
        self.gates.uses_empty = true;
        let bs = if self.namespaced { "\\" } else { "" };
        format!("{bs}__phorj_empty()")
    }

    /// The `empty` member of a PHP union hint.
    pub(super) fn empty_type_php(&self) -> String {
        let bs = if self.namespaced { "\\" } else { "" };
        format!("{bs}__PhorjEmpty")
    }

    /// `php`, the call `e` emits, as a value: PHP's `null` for it becomes the `empty` value.
    pub(super) fn call_value(&mut self, e: &Expr, php: String) -> String {
        let Expr::Call { span, .. } = e else {
            return php;
        };
        match self.held_empties.get(&span.start).copied() {
            Some(HeldEmpty::Always) => {
                let call = echo_as_expression(&php).unwrap_or(php);
                format!("[{call}, {}][1]", self.empty_php())
            }
            Some(HeldEmpty::Unknown) | None => php,
        }
    }

    /// Enter a body whose declared return type is `ret`: what a bare `return;` in it means. Gives the
    /// value to hand to [`Self::end_body`].
    pub(super) fn begin_body(&mut self, ret: &Option<Type>) -> bool {
        std::mem::replace(
            &mut self.returns_empty,
            ret.as_ref().is_some_and(holds_empty),
        )
    }

    /// Leave a body: one declared `empty` that can run off its end gives the `empty` value there.
    pub(super) fn end_body(&mut self, ret: &Option<Type>, body: &[Stmt], outer: bool) {
        self.returns_empty = outer;
        let ends = matches!(body.last(), Some(Stmt::Return { .. } | Stmt::Throw { .. }));
        if !ends && ret.as_ref().is_some_and(|t| is_named(t, "empty")) {
            let v = self.empty_php();
            self.line(&format!("return {v};"));
        }
    }

    /// A bare `return;`.
    pub(super) fn emit_bare_return(&mut self) {
        if self.returns_empty {
            let v = self.empty_php();
            self.line(&format!("return {v};"));
        } else {
            self.line("return;");
        }
    }

    pub(super) fn emit_empty_helper(&mut self) {
        if self.gates.uses_empty {
            for line in EMPTY.lines() {
                self.line(line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::echo_as_expression;

    #[test]
    fn echo_becomes_a_print_expression() {
        assert_eq!(
            echo_as_expression("echo $a, \"\\n\"").as_deref(),
            Some("print ($a) . \"\\n\"")
        );
        assert_eq!(
            echo_as_expression("echo $a ? 1 : 2").as_deref(),
            Some("print ($a ? 1 : 2)")
        );
        assert_eq!(echo_as_expression("f($a)"), None);
    }
}
