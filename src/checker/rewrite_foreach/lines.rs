//! The lowering of `for (string line in FileSystem.lines(path))`: the chunk the iterator has read is
//! walked as a list, not pulled line by line (PERF-LOSS-FSLINES: two method calls per line were most of
//! the time). Every engine and the PHP output see the same block:
//!
//! ```text
//! { var __for_it_<n> = FileSystem.lines(path); mutable bool __for_end_<n> = false;
//!   while (!__for_end_<n> && __for_it_<n>.hasNext()) {
//!     List<string> __for_ready_<n> = __for_it_<n>.ready();
//!     for (string line in __for_ready_<n>) { <body> } } }
//! ```
//!
//! Only the call itself qualifies: an iterator the program can name must give up its lines one by one.
//! A chunk is still read when the loop comes to it, so a read fails after the same line as before.

use super::pull;
use crate::ast::{CatchClause, Expr, Item, Program, Stmt, Type, UnaryOp};
use crate::token::Span;

/// Does the program hold the prelude's own `FileSystem` and `FileLines`? A class of the program with
/// one of these names has the span of its own file.
pub(super) fn has_line_reader(program: &Program) -> bool {
    let injected = |name: &str| {
        program
            .items
            .iter()
            .any(|i| matches!(i, Item::Class(c) if c.name == name && c.span.is_injected()))
    };
    injected("FileSystem") && injected("FileLines")
}

/// Is `iter` the call `FileSystem.lines(…)`?
pub(super) fn is_lines_call(iter: &Expr) -> bool {
    let Expr::Call { callee, .. } = iter else {
        return false;
    };
    matches!(&**callee, Expr::Member { object, name, .. }
        if name == "lines" && matches!(&**object, Expr::Ident(class, _) if class == "FileSystem"))
}

/// The statements after `var <it_name> = …;`.
pub(super) fn by_chunk(
    it_name: &str,
    (ty, name): (Type, String),
    mut body: Vec<Stmt>,
    span: Span,
) -> Vec<Stmt> {
    let end = format!("__for_end_{}", span.start);
    let ready = format!("__for_ready_{}", span.start);
    let leaves = mark_breaks(&mut body, &end);
    let has_next = pull(it_name, "hasNext", span);
    let lines = Stmt::VarDecl {
        ty: Type::Named {
            name: "List".to_string(),
            args: vec![ty.clone()],
            span,
        },
        name: ready.clone(),
        init: pull(it_name, "ready", span),
        mutable: false,
        span,
    };
    let each = Stmt::For {
        ty,
        name,
        val: None,
        iter: Expr::Ident(ready, span),
        body,
        span,
    };
    let chunks = |cond| Stmt::While {
        cond,
        body: vec![lines, each],
        post_cond: false,
        span,
    };
    if !leaves {
        return vec![chunks(has_next)];
    }
    let goes_on = Expr::Unary {
        op: UnaryOp::Not,
        expr: Box::new(Expr::Ident(end.clone(), span)),
        span,
    };
    vec![
        Stmt::VarDecl {
            ty: Type::Infer(span),
            name: end,
            init: Expr::Bool(false, span),
            mutable: true,
            span,
        },
        chunks(Expr::Binary {
            op: crate::ast::BinaryOp::And,
            lhs: Box::new(goes_on),
            rhs: Box::new(has_next),
            span,
        }),
    ]
}

/// Make every `break` of this loop also set `end`, so it leaves the walk over the chunks too. Returns
/// whether there was one. A nested loop keeps its own.
fn mark_breaks(stmts: &mut [Stmt], end: &str) -> bool {
    let mut found = false;
    for s in stmts {
        found |= match s {
            Stmt::Break(span) => {
                let span = *span;
                *s = Stmt::Block(
                    vec![
                        Stmt::Assign {
                            target: Expr::Ident(end.to_string(), span),
                            value: Expr::Bool(true, span),
                            compound: None,
                            span,
                        },
                        Stmt::Break(span),
                    ],
                    span,
                );
                true
            }
            Stmt::If {
                then_block,
                else_block,
                ..
            } => {
                let then = mark_breaks(then_block, end);
                then | else_block.as_mut().is_some_and(|b| mark_breaks(b, end))
            }
            Stmt::Block(b, _) | Stmt::Using { body: b, .. } => mark_breaks(b, end),
            Stmt::Try {
                body,
                catches,
                finally_block,
                ..
            } => {
                let mut any = mark_breaks(body, end);
                for CatchClause { body, .. } in catches {
                    any |= mark_breaks(body, end);
                }
                any | finally_block.as_mut().is_some_and(|b| mark_breaks(b, end))
            }
            Stmt::Destructure { else_block, .. } => {
                else_block.as_mut().is_some_and(|b| mark_breaks(b, end))
            }
            Stmt::For { .. } | Stmt::While { .. } | Stmt::CFor { .. } => false,
            Stmt::VarDecl { .. }
            | Stmt::Assign { .. }
            | Stmt::Return { .. }
            | Stmt::Expr(..)
            | Stmt::Discard(..)
            | Stmt::Throw { .. }
            | Stmt::Continue(..) => false,
        };
    }
    found
}
