//! The pieces `parent.constructor(…)` lowering synthesizes (split from `mod.rs`, Invariant 13): the
//! owner body method's name and parameters, and the promotion assignment.

use super::{Kind, CTOR_LOWERING_PREFIX};
use crate::ast::{CtorParam, Expr, Param, Stmt};
use crate::token::Span;

/// `__phorj_ctor<kind>_<Class>`, a qualified name spelled with `_` (as `__phorj_init_<C>` is).
pub(super) fn ctor_method(kind: Kind, class: &str) -> String {
    let safe: String = class
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let kind = match kind {
        Kind::Promote => "promote",
        Kind::Init => "init",
        Kind::Body => "body",
    };
    format!("{CTOR_LOWERING_PREFIX}{kind}_{safe}")
}

/// A constructor parameter as a plain method parameter: no promotion (the forwarding block promotes
/// before the call) and no default (every call passes every argument).
pub(super) fn plain_param(p: &CtorParam) -> Param {
    Param {
        ty: p.ty.clone(),
        name: p.name.clone(),
        default: None,
        variadic: false,
        span: p.span,
    }
}

/// A ctor param is promoted to a field iff it carries a visibility modifier (mirrors `construct.rs`).
pub(in crate::checker) fn is_promoted(p: &CtorParam) -> bool {
    p.modifiers.iter().any(|m| m.is_member_visibility())
}

/// `this.<name> = <value>;`
pub(super) fn assign_this(name: &str, value: Expr, span: Span) -> Stmt {
    Stmt::Assign {
        target: Expr::Member {
            object: Box::new(Expr::This(span)),
            name: name.to_string(),
            safe: false,
            sep: crate::ast::MemberSep::Dot,
            span,
        },
        value,
        compound: None,
        span,
    }
}
