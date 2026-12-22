//! Collection pass — what a class may say again about a constant: as for a field (`member_rules.rs`),
//! its type stays, it stays at least as visible, and one class has it once. PHP refuses to load a class
//! that breaks one of them.

use super::*;
use crate::ast::{ClassDecl, ClassMember, Item, Modifier, Program};

/// One constant, as a class or a trait writes it.
struct Const<'a> {
    name: &'a String,
    span: Span,
    /// The class or trait whose text it is.
    origin: &'a String,
    init: Option<&'a crate::ast::Expr>,
}

/// The constants `origin` writes itself.
fn declared<'a>(origin: &'a String, members: &'a [ClassMember]) -> impl Iterator<Item = Const<'a>> {
    members.iter().filter_map(move |m| match m {
        ClassMember::Field {
            modifiers,
            name,
            span,
            init,
            ..
        } if modifiers.contains(&Modifier::Const) => Some(Const {
            name,
            span: *span,
            origin,
            init: init.as_ref(),
        }),
        _ => None,
    })
}

impl Checker {
    pub(super) fn check_const_redeclarations(&mut self, program: &Program) {
        for item in &program.items {
            if let Item::Class(c) = item {
                self.check_class_consts(c, program);
            }
        }
    }

    fn check_class_consts(&mut self, c: &ClassDecl, program: &Program) {
        // The class's own text comes first, then each trait's.
        let mut own: Vec<Const<'_>> = declared(&c.name, &c.members).collect();
        for item in &program.items {
            if let Item::Trait(t) = item {
                if c.uses.iter().any(|u| u.name == t.name) {
                    own.extend(declared(&t.name, &t.members).map(|k| Const { span: c.span, ..k }));
                }
            }
        }
        for (i, k) in own.iter().enumerate() {
            let name = k.name;
            if let Some(first) = own[..i].iter().find(|f| f.name == name) {
                if !self.same_const(first, k) {
                    self.err_coded(
                        k.span,
                        format!(
                            "class `{}` gets the constant `{name}` twice, from `{}` and from `{}`",
                            c.name, first.origin, k.origin
                        ),
                        "E-FIELD-OVERRIDE",
                        Some("a constant has one value; drop or rename one".into()),
                    );
                }
                continue;
            }
            for parent in &c.extends {
                if !self.check_const_over(c, k, parent) {
                    break;
                }
            }
        }
    }

    /// Whether two texts give a constant the same type, visibility and value.
    fn same_const(&self, a: &Const<'_>, b: &Const<'_>) -> bool {
        let of = |k: &Const<'_>| self.classes.get(k.origin)?.consts.get(k.name);
        let value = |k: &Const<'_>| k.init.and_then(crate::value::const_literal);
        let (Some(x), Some(y)) = (of(a), of(b)) else {
            return true;
        };
        let same_value = match (value(a), value(b)) {
            (Some(v), Some(w)) => v.eq_val(&w),
            _ => true, // no literal: reported at the constant
        };
        same_value && x.ty == y.ty && x.vis == y.vis
    }

    /// The constant `k` of `c` against the one `parent` hands down.
    fn check_const_over(&mut self, c: &ClassDecl, k: &Const<'_>, parent: &str) -> bool {
        let Const {
            name, span, origin, ..
        } = *k;
        let of = |class: &str| self.classes.get(class)?.consts.get(name).cloned();
        let (Some(p), Some(q)) = (of(origin), of(parent)) else {
            return true;
        };
        if q.vis == MemberVis::Private {
            return true;
        }
        if p.ty != q.ty && p.ty != Ty::Error && q.ty != Ty::Error {
            self.err_coded(
                span,
                format!(
                    "constant `{name}` is `{}` here, but `{}` declares it as `{}`",
                    p.ty, q.owner, q.ty
                ),
                "E-FIELD-OVERRIDE",
                Some(format!("declare it as `{}`, or give it another name", q.ty)),
            );
            return false;
        }
        if !self.vis_covers((p.vis, &c.name), (q.vis, &q.owner)) {
            self.err_narrower(span, "constant", name, (p.vis, q.vis, ""), &q.owner);
            return false;
        }
        true
    }
}
