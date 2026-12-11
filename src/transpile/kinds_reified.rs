//! Transpiler — the checker's proved operand types as a fallback kind source
//! (GENERIC-NARROW-PHP-CHECKED-ARITH).
//!
//! The transpiler types operands from annotations ([`Transpiler::expr_kind_annotated`]). It cannot
//! see a type the checker proved by flow, so a member read through a narrowing (`Box b =>`,
//! `x instanceof Box`, `x as Box` over `Box<int> | Other`) had no kind: `b.v * b.v` took PHP's bare
//! `*`, which overflows to a float where both native legs fault `integer overflow`. The checker
//! records the type of every `Call`/`Member`/`Index` whose result is an operand
//! ([`crate::checker::Reified`]); the VM compiler falls back on that table when its own resolution
//! collapses (`compiler::cty::ctype`), and so does this, in the same order and for the same nodes:
//! the annotated kind wins whenever it is known, so the table only fills what was unknown. A key the
//! checker wrote twice with different types is skipped: a wrong kind is worse than none here.

use super::*;
use crate::checker::Reified;
use crate::types::Ty;

impl Transpiler {
    /// The operand kind of `e`: its annotated kind, else, for a `Call`/`Member`/`Index` whose
    /// annotated kind is unknown, the type the checker proved for it.
    pub(super) fn expr_kind(&self, e: &Expr) -> OpKind {
        let own = self.expr_kind_annotated(e);
        if !matches!(kinds_calls::known(own.clone()), OpKind::Other) {
            return own;
        }
        let span = match e {
            Expr::Call { span, .. } | Expr::Member { span, .. } | Expr::Index { span, .. } => span,
            _ => return own,
        };
        self.reified_kinds.get(&span.start).cloned().unwrap_or(own)
    }
}

/// The kinds the transpiler may take from the checker: every recorded operand type that was never
/// recorded with another type, mapped as [`kind_of_ty`] maps it, unknown kinds left out.
pub(super) fn reified_kinds(r: &Reified) -> HashMap<usize, OpKind> {
    r.operands
        .iter()
        .filter(|(k, _)| !r.operand_conflicts.contains(k))
        .filter_map(|(k, ty)| match kinds_calls::known(kind_of_ty(ty)) {
            OpKind::Other => None,
            kind => Some((*k, kind)),
        })
        .collect()
}

/// A checker type's operand kind: what [`kinds_generic::kind_of_type_in`] gives the annotation that
/// spells the same type (pinned by `the_ty_map_agrees_with_the_annotation_map`).
pub(super) fn kind_of_ty(ty: &Ty) -> OpKind {
    match ty {
        Ty::Int => OpKind::Int,
        Ty::Float => OpKind::Float,
        Ty::Decimal => OpKind::Decimal,
        Ty::String => OpKind::Str,
        Ty::Bool => OpKind::Bool,
        Ty::List(e) => OpKind::List(Box::new(kind_of_ty(e))),
        Ty::Map(k, v) => OpKind::Map(Box::new(kind_of_ty(k)), Box::new(kind_of_ty(v))),
        Ty::Named(n, args) if args.is_empty() => OpKind::Class(n.clone()),
        Ty::Named(n, args) => {
            let mut parts = vec![OpKind::Class(n.clone())];
            parts.extend(args.iter().map(kind_of_ty));
            OpKind::Wrapped(parts)
        }
        Ty::Optional(inner) => OpKind::Wrapped(vec![kind_of_ty(inner)]),
        Ty::Tuple(ts, _) => OpKind::Tuple(ts.iter().map(kind_of_ty).collect()),
        _ => OpKind::Other,
    }
}

#[cfg(test)]
#[path = "kinds_reified_tests.rs"]
mod tests;
