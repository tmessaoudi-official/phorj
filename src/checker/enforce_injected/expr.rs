//! The expression half of the injected-import walk (split from `mod.rs` by cohesion).
use super::{Ctx, Rule};
use crate::ast::{Expr, LambdaBody, Pattern, StrPart};
use crate::diagnostic::Diagnostic;

impl Ctx {
    pub(super) fn walk_expr(&self, e: &Expr, errs: &mut Vec<Diagnostic>) {
        match e {
            // Construction `new Router(…)` — the callee is a bare injected type name. A qualified
            // `new Http.Router(…)` (callee is a `Member`) is fine. Recurse into the args regardless.
            Expr::New(inner, span) => {
                if let Expr::Call { callee, args, .. } = inner.as_ref() {
                    if let Expr::Ident(name, _) = callee.as_ref() {
                        self.check_class_name(name, *span, errs);
                    }
                    for a in args {
                        self.walk_expr(a, errs);
                    }
                } else {
                    self.walk_expr(inner, errs);
                }
            }
            // `value instanceof Router` / `value as Router` — the type name is a bare string.
            Expr::InstanceOf {
                value,
                type_name,
                span,
            }
            | Expr::Cast {
                value,
                type_name,
                span,
            } => {
                self.check_name(type_name, *span, errs);
                self.walk_expr(value, errs);
            }
            Expr::OverloadSelect { ty, call, .. } => {
                self.walk_type(ty, errs);
                self.walk_expr(call, errs);
            }
            // Structural recursion through every expr that holds sub-expressions.
            Expr::Unary { expr, .. }
            | Expr::Force { inner: expr, .. }
            | Expr::Propagate { inner: expr, .. } => self.walk_expr(expr, errs),
            Expr::Binary { lhs, rhs, .. } | Expr::Pipe { lhs, rhs, .. } => {
                self.walk_expr(lhs, errs);
                self.walk_expr(rhs, errs);
            }
            Expr::PipePlaceholder(_) => {}
            Expr::Call {
                callee,
                args,
                type_args,
                ..
            } => {
                // An explicit call type argument (`id<Duration>(x)`) is an annotation too.
                for t in type_args {
                    self.walk_type(t, errs);
                }
                self.walk_expr(callee, errs);
                for a in args {
                    self.walk_expr(a, errs);
                }
            }
            Expr::Member { object, .. } => self.walk_expr(object, errs),
            Expr::Index { object, index, .. } => {
                self.walk_expr(object, errs);
                self.walk_expr(index, errs);
            }
            Expr::ParentCall { args, .. } => {
                for a in args {
                    self.walk_expr(a, errs);
                }
            }
            Expr::List(items, _) | Expr::Tuple(items, _, _) => {
                for i in items {
                    self.walk_expr(i, errs);
                }
            }
            Expr::NamedArg { value, .. } => self.walk_expr(value, errs),
            // `new List<T>()` — the type arguments are annotations like any other: a bare injected
            // type there needs its import too (type resolution does not check it).
            Expr::NewColl { args, .. } => {
                for t in args {
                    self.walk_type(t, errs);
                }
            }
            Expr::Map(pairs, _) => {
                for (k, v) in pairs {
                    self.walk_expr(k, errs);
                    self.walk_expr(v, errs);
                }
            }
            Expr::Match {
                scrutinee, arms, ..
            } => {
                self.walk_expr(scrutinee, errs);
                for arm in arms {
                    self.walk_pattern(&arm.pattern, errs);
                    if let Some(g) = &arm.guard {
                        self.walk_expr(g, errs);
                    }
                    self.walk_expr(&arm.body, errs);
                }
            }
            Expr::Range { start, end, .. } => {
                self.walk_expr(start, errs);
                self.walk_expr(end, errs);
            }
            Expr::Throw { value, .. } => self.walk_expr(value, errs),
            Expr::If {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.walk_expr(cond, errs);
                self.walk_expr(then_expr, errs);
                self.walk_expr(else_expr, errs);
            }
            Expr::Lambda {
                params, ret, body, ..
            } => {
                for p in params {
                    self.walk_type(&p.ty, errs);
                }
                if let Some(r) = ret {
                    self.walk_type(r, errs);
                }
                match body {
                    LambdaBody::Expr(ex) => self.walk_expr(ex, errs),
                    LambdaBody::Block(b) => self.walk_block(b, errs),
                }
            }
            Expr::CloneWith { object, fields, .. } => {
                self.walk_expr(object, errs);
                for (_, v) in fields {
                    self.walk_expr(v, errs);
                }
            }
            Expr::Spawn { call, span } => {
                if self.rule == Rule::Concurrency {
                    super::concurrency::note("spawn", *span, errs);
                }
                self.walk_expr(call, errs);
            }
            // Leaves — no sub-expressions and no type name to check.
            Expr::Int(..)
            | Expr::Float(..)
            | Expr::Decimal { .. }
            | Expr::Bool(..)
            | Expr::Null(..)
            | Expr::Bytes(..)
            | Expr::Ident(..)
            | Expr::This(..) => {}
            // Interpolation, html and tagged-template holes are expressions too.
            Expr::Str(parts, _) | Expr::Html(parts, _) | Expr::TaggedTemplate { parts, .. } => {
                for part in parts {
                    if let StrPart::Expr(e) = part {
                        self.walk_expr(e, errs);
                    }
                }
            }
            // `inject<T>()` names its type like an annotation.
            Expr::Inject { ty, .. } => {
                if let Some(t) = ty {
                    self.walk_type(t, errs);
                }
            }
        }
    }

    /// A match pattern names types too: a type pattern's and a struct pattern's class (`Duration x`,
    /// `Point { x }`), and the sub-patterns of a variant or struct pattern.
    fn walk_pattern(&self, p: &Pattern, errs: &mut Vec<Diagnostic>) {
        match p {
            Pattern::Type {
                type_name, span, ..
            } => self.check_name(type_name, *span, errs),
            Pattern::Struct {
                type_name,
                fields,
                span,
            } => {
                self.check_name(type_name, *span, errs);
                for f in fields {
                    self.walk_pattern(&f.pat, errs);
                }
            }
            Pattern::Variant { fields, .. } => {
                for f in fields {
                    self.walk_pattern(f, errs);
                }
            }
            Pattern::Wildcard(_)
            | Pattern::Binding { .. }
            | Pattern::Int(..)
            | Pattern::Float(..)
            | Pattern::Decimal { .. }
            | Pattern::Str(..)
            | Pattern::Bool(..)
            | Pattern::Null(_) => {}
        }
    }
}
