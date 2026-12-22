//! The statement half of the shared type-rewriting walk (see `rewrite_generics_walk.rs`).
use super::*;

pub(in crate::checker) fn rstmt(s: &Stmt, params: &dyn TyMap) -> Stmt {
    match s {
        Stmt::VarDecl {
            ty,
            name,
            init,
            mutable,
            span,
        } => Stmt::VarDecl {
            ty: params.ty(ty),
            name: name.clone(),
            init: rexpr(init, params),
            mutable: *mutable,
            span: *span,
        },
        Stmt::Assign {
            target,
            value,
            span,
            compound,
        } => Stmt::Assign {
            target: rexpr(target, params),
            value: rexpr(value, params),
            compound: *compound,
            span: *span,
        },
        Stmt::Return { value, span } => Stmt::Return {
            value: value.as_ref().map(|e| rexpr(e, params)),
            span: *span,
        },
        Stmt::If {
            cond,
            bind,
            guard,
            then_block,
            else_block,
            span,
        } => Stmt::If {
            cond: rexpr(cond, params),
            bind: bind.clone(),
            guard: guard.as_ref().map(|g| rexpr(g, params)),
            then_block: then_block.iter().map(|s| rstmt(s, params)).collect(),
            else_block: else_block
                .as_ref()
                .map(|b| b.iter().map(|s| rstmt(s, params)).collect()),
            span: *span,
        },
        Stmt::For {
            ty,
            name,
            val,
            iter,
            body,
            span,
        } => Stmt::For {
            ty: params.ty(ty),
            name: name.clone(),
            val: val.as_ref().map(|(t, n)| (params.ty(t), n.clone())),
            iter: rexpr(iter, params),
            body: body.iter().map(|s| rstmt(s, params)).collect(),
            span: *span,
        },
        Stmt::Using {
            ty,
            name,
            init,
            body,
            span,
        } => Stmt::Using {
            ty: params.ty(ty),
            name: name.clone(),
            init: rexpr(init, params),
            body: body.iter().map(|s| rstmt(s, params)).collect(),
            span: *span,
        },
        Stmt::While {
            cond,
            body,
            post_cond,
            span,
        } => Stmt::While {
            cond: rexpr(cond, params),
            body: body.iter().map(|s| rstmt(s, params)).collect(),
            post_cond: *post_cond,
            span: *span,
        },
        Stmt::CFor {
            init,
            cond,
            step,
            body,
            span,
        } => Stmt::CFor {
            init: init.as_ref().map(|s| Box::new(rstmt(s, params))),
            cond: cond.as_ref().map(|e| rexpr(e, params)),
            step: step.as_ref().map(|s| Box::new(rstmt(s, params))),
            body: body.iter().map(|s| rstmt(s, params)).collect(),
            span: *span,
        },
        Stmt::Break(span) => Stmt::Break(*span),
        Stmt::Continue(span) => Stmt::Continue(*span),
        Stmt::Block(stmts, span) => {
            Stmt::Block(stmts.iter().map(|s| rstmt(s, params)).collect(), *span)
        }
        Stmt::Expr(e, span) => Stmt::Expr(rexpr(e, params), *span),
        Stmt::Discard(e, span) => Stmt::Discard(rexpr(e, params), *span),
        Stmt::Throw { value, span } => Stmt::Throw {
            value: rexpr(value, params),
            span: *span,
        },
        Stmt::Try {
            body,
            catches,
            finally_block,
            span,
        } => Stmt::Try {
            body: body.iter().map(|s| rstmt(s, params)).collect(),
            catches: catches
                .iter()
                .map(|c| crate::ast::CatchClause {
                    ty: params.ty(&c.ty),
                    name: c.name.clone(),
                    body: c.body.iter().map(|s| rstmt(s, params)).collect(),
                    span: c.span,
                })
                .collect(),
            finally_block: finally_block
                .as_ref()
                .map(|b| b.iter().map(|s| rstmt(s, params)).collect()),
            span: *span,
        },
        // Slice 5: erase generics in the init expr and the `else` block. The struct head is a bare
        // class name with no type arguments in destructure syntax, so the pattern is cloned as-is.
        Stmt::Destructure {
            pat,
            init,
            else_block,
            span,
        } => Stmt::Destructure {
            // A tuple binder's explicit type (`(T a, int b) = …`) is an annotation like any other.
            pat: match pat {
                crate::ast::DestructurePat::Tuple { binders, span } => {
                    crate::ast::DestructurePat::Tuple {
                        binders: binders
                            .iter()
                            .map(|(t, n, sp)| (t.as_ref().map(|t| params.ty(t)), n.clone(), *sp))
                            .collect(),
                        span: *span,
                    }
                }
                other @ (crate::ast::DestructurePat::Struct { .. }
                | crate::ast::DestructurePat::List { .. }) => other.clone(),
            },
            init: rexpr(init, params),
            else_block: else_block
                .as_ref()
                .map(|b| b.iter().map(|s| rstmt(s, params)).collect()),
            span: *span,
        },
    }
}
