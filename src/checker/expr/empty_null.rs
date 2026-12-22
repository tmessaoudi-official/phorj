//! EMPTY-VALUE-OBSERVED-AS-NULL-ON-PHP (`is null` half): the `empty` value is PHP `null` on the
//! transpiled leg, so `x is null` (`is_null`) is `true` there while the interpreter and VM, which keep
//! `empty` distinct from `null`, say `false`. When the operand's static type holds `empty` and cannot
//! hold `null`, the answer is known to be `false`: the site is recorded (keyed by the test's span) and
//! `rewrite_ufcs` rebuilds it as `(x is null) && false` on every leg, so the operand is evaluated once
//! and the result is `false` everywhere (Invariant 2: the oracle is right).

use super::*;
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
    /// Record an `x is null` whose operand type `v` holds `empty` and never `null`.
    pub(in crate::checker) fn record_empty_null_test(&mut self, v: &Ty, prim: &Ty, span: Span) {
        if matches!(prim, Ty::Null) && empty_never_null(v) {
            self.cast_resolutions
                .insert(span.start, crate::ast::Expr::Bool(false, span));
        }
    }
}
