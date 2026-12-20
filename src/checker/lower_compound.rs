//! Compound assignments evaluate their place once (DEC-643, COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE).
//!
//! The parser builds `place op= value` as `place = place op value` and marks it
//! (`Stmt::Assign::compound`), so every check runs on that desugar and reports exactly what it always
//! has. Here, after every expression rewrite and before `materialize_inferred_types`, each marked
//! statement whose place has a part that could be observed running twice (`ast::compound_hoists`;
//! a field step whose value is a class instance counts, so a get hook on it runs once)
//! becomes a block that binds those parts to immutable temporaries, in the order written, then
//! assigns through them:
//!
//! ```text
//! a[k(c)] += 5;   ==>   { var __phorj_ca<n>_0 = k(c); a[__phorj_ca<n>_0] = a[__phorj_ca<n>_0] + 5; }
//! ```
//!
//! Each temporary is declared `var` at the span of the part it replaces; the checker recorded that
//! part's type under the same span (`Checker::record_compound_hoists`), so the materializer writes it
//! like any inferred `var` (Invariant 7). A place with nothing to bind is left exactly as it was, so
//! every program without such a place reaches the backends unchanged. All three legs run the one
//! lowered tree (Invariant 1), and the PHP leg gets the temporaries as plain locals.

use super::rewrite_foreach::{walk_member_stmts, walk_stmts};
use super::rewrite_pipe::walk::{vexpr, visit_exprs_mut};
use super::Checker;
use crate::ast::{Expr, Item, LambdaBody, Program, Stmt, Type};
use crate::types::Ty;
use std::collections::HashMap;

/// Lower every compound assignment whose place has a part to bind once. `inferred` holds the type
/// the checker recorded for each part; a field step is bound exactly when a class instance was recorded
/// for it.
pub fn lower_compound_assigns(mut program: Program, inferred: &HashMap<usize, Ty>) -> Program {
    let mut lower = |s: &mut Stmt| lower(s, inferred);
    for item in &mut program.items {
        match item {
            Item::Function(f) => walk_stmts(&mut f.body, &mut lower),
            Item::Class(c) => walk_member_stmts(&mut c.members, &mut lower),
            Item::Trait(t) => walk_member_stmts(&mut t.members, &mut lower),
            Item::Test { body, .. } => walk_stmts(body, &mut lower),
            _ => {}
        }
    }
    visit_exprs_mut(&mut program, &mut |e| {
        if let Expr::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = e
        {
            walk_stmts(stmts, &mut lower);
        }
    });
    program
}

/// The name of the `i`-th temporary of the compound assignment at `at`.
fn temp(at: usize, i: usize) -> String {
    format!("__phorj_ca{at}_{i}")
}

fn lower(s: &mut Stmt, inferred: &HashMap<usize, Ty>) {
    let Stmt::Assign {
        target,
        value,
        compound: Some(_),
        span,
    } = s
    else {
        return;
    };
    let mut bind = |e: &Expr| {
        matches!(
            inferred.get(&Checker::expr_span(e).start),
            Some(Ty::Named(..))
        )
    };
    let parts: Vec<Expr> = crate::ast::compound_hoists(target, &mut bind)
        .into_iter()
        .cloned()
        .collect();
    if parts.is_empty() {
        return;
    }
    let span = *span;
    let (mut target, mut value) = (target.clone(), value.clone());
    let mut block = Vec::with_capacity(parts.len() + 1);
    for (i, part) in parts.into_iter().enumerate() {
        let at = Checker::expr_span(&part);
        let name = temp(span.start, i);
        // The part appears twice, in the target and in the desugar's read of it: both become the
        // temporary. Matched by span and kind: no other expression of the statement has its span.
        let mut swaps = 0;
        let mut swap = |e: &mut Expr| {
            if Checker::expr_span(e) == at
                && std::mem::discriminant(e) == std::mem::discriminant(&part)
            {
                *e = Expr::Ident(name.clone(), at);
                swaps += 1;
            }
        };
        vexpr(&mut target, true, &mut swap);
        vexpr(&mut value, true, &mut swap);
        // Once in the target and once in the desugar's read. A miss would quietly run the part
        // twice again, so every test build checks it.
        debug_assert_eq!(swaps, 2, "compound place part not found in its statement");
        block.push(Stmt::VarDecl {
            ty: Type::Infer(at),
            name,
            init: part,
            mutable: false,
            span: at,
        });
    }
    block.push(Stmt::Assign {
        target,
        value,
        compound: None,
        span,
    });
    *s = Stmt::Block(block, span);
}

impl Checker {
    /// Type each part of a compound assignment's place that `lower_compound_assigns` will bind, under
    /// the part's span, as for an inferred `var`. The statement's desugar was checked already, so
    /// this second look at the same parts reports nothing new: its diagnostics are dropped.
    pub(in crate::checker) fn record_compound_hoists(&mut self, place: &Expr) {
        let (errors, warnings) = (self.errors.len(), self.warnings.len());
        // A field step is bound exactly when `record_inferred_var` will record it as a class
        // instance, the one fact the lowering reads; the parts inside it are recorded too, so a
        // step the lowering leaves in place still finds its inner parts typed.
        let mut instance = |e: &Expr| {
            let ty = self.check_expr(e);
            let span = Self::expr_span(e);
            let bind = span.len > 0
                && matches!(&ty, Ty::Named(n, args) if (self.classes.contains_key(n) || self.interfaces.contains_key(n))
                    && args.iter().all(super::resolutions::writable_type_arg));
            if !bind {
                // A step declined here and bound in another check of the same body (one span,
                // two contexts) then reads as a conflict, which the lowering does not bind.
                self.record_inferred_var(&Ty::Error, span);
            }
            bind
        };
        let mut parts = crate::ast::compound_hoists(place, &mut instance);
        parts.extend(crate::ast::compound_hoists(place, &mut |_: &Expr| false));
        for part in parts {
            let ty = self.check_expr(part);
            self.record_inferred_var(&ty, Self::expr_span(part));
        }
        self.errors.truncate(errors);
        self.warnings.truncate(warnings);
    }
}
