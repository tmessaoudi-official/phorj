//! The initializer guard of DEC-674 (a) (DIAMOND-INIT-LOSES-WRITE): see `ast::ctor_guard`. A class whose
//! `__phorj_ctorinit_<C>` method a forward runs gets the hidden field, and the method runs its
//! initializers only while the field is `false`. Every such method is a forward's, so the set of
//! guarded classes is exactly the set of `Kind::Init` methods the lowering synthesizes.

use super::synth::assign_this;
use crate::ast::{
    ctor_guard_field, ClassMember, Expr, FunctionDecl, MemberSep, Modifier, Stmt, Type,
};

/// The members a synthesized method adds to `class`: itself, preceded by its guard field when it is
/// the class's `__phorj_ctorinit_` method.
pub(super) fn with_guard(kind: super::Kind, mut f: FunctionDecl, class: &str) -> Vec<ClassMember> {
    let mut out = Vec::new();
    if kind == super::Kind::Init {
        out.push(guard_init(&mut f, class));
    }
    out.push(ClassMember::Method(f));
    out
}

/// Wrap `init` (the `__phorj_ctorinit_<class>` method) in its guard and return the guard field to
/// add to `class`: `if (this.g) {} else { this.g = true; <initializers> }`.
fn guard_init(init: &mut FunctionDecl, class: &str) -> ClassMember {
    let span = init.span;
    let g = ctor_guard_field(class);
    let mut set = vec![assign_this(&g, Expr::Bool(true, span), span)];
    set.append(&mut init.body);
    init.body = vec![Stmt::If {
        cond: Expr::Member {
            object: Box::new(Expr::This(span)),
            name: g.clone(),
            safe: false,
            sep: MemberSep::Dot,
            span,
        },
        bind: None,
        guard: None,
        then_block: Vec::new(),
        else_block: Some(set),
        span,
    }];
    ClassMember::Field {
        // `protected`: a subclass's construction prelude sets it (a PHP `private` property of a
        // parent is not writable from a subclass's scope).
        modifiers: vec![Modifier::Protected, Modifier::Mutable],
        ty: Type::Named {
            name: "bool".into(),
            args: Vec::new(),
            span,
        },
        name: g,
        init: None,
        span,
    }
}
