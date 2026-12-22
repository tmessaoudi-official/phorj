//! What the checker knows about the `empty` value that PHP cannot see: which calls give it
//! (`record_held_empty`), and which `x is null` it makes `false`. A `void` result held through a type
//! parameter is still PHP `null`, so `x is null` (`is_null`) can be `true` there while the interpreter
//! and VM, which keep `empty` distinct from `null`, say `false`. When the operand's static type holds `empty` and cannot
//! hold `null`, the answer is known to be `false`: the site is recorded (keyed by the test's span) and
//! `rewrite_ufcs` rebuilds it as `(x is null) && false` on every leg, so the operand is evaluated once
//! and the result is `false` everywhere (Invariant 2: the oracle is right).

use super::*;
use crate::checker::HeldEmpty;
use crate::types::Ty;

/// Holds `empty`, and nothing that could be `null` at run time.
fn empty_never_null(t: &Ty) -> bool {
    match t {
        Ty::Empty => true,
        Ty::Union(ms) => {
            ms.iter().any(|m| matches!(m, Ty::Empty))
                && ms.iter().all(|m| {
                    !matches!(
                        m,
                        Ty::Null
                            | Ty::Optional(_)
                            | Ty::Param(_)
                            | Ty::Unknown
                            | Ty::Error
                            | Ty::Union(_)
                    )
                })
        }
        _ => false,
    }
}

impl Checker {
    /// Record what the call at `start` gives, for the transpiler ([`crate::checker::Reified::empties`]).
    pub(in crate::checker) fn record_held_empty(&mut self, start: usize, ty: &Ty) {
        let held = match ty {
            Ty::Void | Ty::Empty => HeldEmpty::Always,
            _ => HeldEmpty::Unknown,
        };
        let slot = self.reified_operands.empties.entry(start).or_insert(held);
        if *slot != held {
            *slot = HeldEmpty::Unknown;
        }
    }

    /// Record an `x is null` whose operand type `v` holds `empty` and never `null`.
    pub(in crate::checker) fn record_empty_null_test(&mut self, v: &Ty, prim: &Ty, span: Span) {
        if matches!(prim, Ty::Null) && empty_never_null(v) {
            self.cast_resolutions
                .insert(span.start, crate::ast::Expr::Bool(false, span));
        }
    }
}
