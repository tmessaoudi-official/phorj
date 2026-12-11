//! VOID-TYPED-DECLARATION: `void` is the uncapturable nothing (DEC-086), so a field, a hook or a
//! parameter cannot be typed `void` — it would hold the value that cannot be held. PHP refuses those
//! declarations outright (`Property A::$x cannot have type void`, `void cannot be used as a parameter
//! type`), so letting them through split the native legs from PHP. One pass over every declaration
//! site, following type aliases to what they name; `void` inside a function type (`() => void`) is a
//! return type and stays. A lambda parameter, a variadic and `void?` agree on every leg and are left
//! alone (PENDING DEC-694).

use super::super::Checker;
use crate::ast::{ClassMember, Item, Program, Type};
use crate::token::Span;

impl Checker {
    pub(in crate::checker) fn check_void_declarations(&mut self, program: &Program) {
        let aliases: std::collections::HashMap<&str, &Type> = program
            .items
            .iter()
            .filter_map(|it| match it {
                Item::TypeAlias { name, ty, .. } => Some((name.as_str(), ty)),
                _ => None,
            })
            .collect();
        let mut hits: Vec<(Span, String)> = Vec::new();
        let mut slot = |ty: &Type, span: Span, what: String| {
            if names_void(ty, &aliases) {
                hits.push((span, what));
            }
        };
        let params =
            |ps: &[crate::ast::Param], owner: &str, slot: &mut dyn FnMut(&Type, Span, String)| {
                for p in ps.iter().filter(|p| !p.variadic) {
                    slot(
                        &p.ty,
                        p.span,
                        format!("parameter `{}` of `{owner}`", p.name),
                    );
                }
            };
        let members =
            |ms: &[ClassMember], owner: &str, slot: &mut dyn FnMut(&Type, Span, String)| {
                for m in ms {
                    match m {
                        ClassMember::Field { ty, name, span, .. } => {
                            slot(ty, *span, format!("field `{owner}.{name}`"));
                        }
                        ClassMember::Hook { ty, name, span, .. } => {
                            slot(ty, *span, format!("property `{owner}.{name}`"));
                        }
                        ClassMember::Constructor { params: ps, .. } => {
                            for p in ps {
                                slot(
                                    &p.ty,
                                    p.span,
                                    format!("constructor parameter `{}` of `{owner}`", p.name),
                                );
                            }
                        }
                        ClassMember::Method(f) => {
                            params(&f.params, &format!("{owner}.{}", f.name), slot);
                        }
                    }
                }
            };
        for it in &program.items {
            match it {
                Item::Function(f) => params(&f.params, &f.name, &mut slot),
                Item::Class(c) => members(&c.members, &c.name, &mut slot),
                Item::Trait(t) => members(&t.members, &t.name, &mut slot),
                Item::Interface(i) => {
                    for f in &i.methods {
                        params(&f.params, &format!("{}.{}", i.name, f.name), &mut slot);
                    }
                }
                Item::Enum(e) => {
                    for v in &e.variants {
                        params(&v.fields, &format!("{}.{}", e.name, v.name), &mut slot);
                    }
                }
                _ => {}
            }
        }
        for (span, what) in hits {
            self.err_coded(
                span,
                format!("{what} is typed `void`, which no value can have"),
                "E-VOID-CAPTURE",
                Some(
                    "`void` is only a return type; use `empty` for the holdable nothing, or drop the slot"
                        .into(),
                ),
            );
        }
    }
}

/// Whether `ty` is `void` itself, directly or through aliases (a cycle answers no: it is reported
/// as an alias cycle elsewhere).
fn names_void(ty: &Type, aliases: &std::collections::HashMap<&str, &Type>) -> bool {
    let mut cur = ty;
    for _ in 0..=aliases.len() {
        let Type::Named { name, args, .. } = cur else {
            return false;
        };
        if !args.is_empty() {
            return false;
        }
        if name == "void" {
            return true;
        }
        match aliases.get(name.as_str()) {
            Some(next) => cur = next,
            None => return false,
        }
    }
    false
}
