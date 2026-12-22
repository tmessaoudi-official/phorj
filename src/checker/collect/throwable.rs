//! Collection pass — what a class that implements `Error` may be (DEC-792, DEC-793). In the generated
//! PHP it extends `\\Exception`, the one parent it can have there, so a parent class that is not an
//! `Error` would be lost, and a field PHP's `Exception` declares too must fit that declaration.

use super::member_rules::Kind;
use super::*;
use crate::ast::{source_name, ClassDecl, Program};

/// The fields PHP's `Exception` declares that a subclass sees, with the type it gives them.
const EXCEPTION_FIELDS: [(&str, Option<Ty>); 4] = [
    ("message", None),
    ("code", None),
    ("file", Some(Ty::String)),
    ("line", Some(Ty::Int)),
];

/// Whether PHP's `Exception` declares a field `name` that a subclass sees.
pub(in crate::checker) fn is_exception_field(name: &str) -> bool {
    EXCEPTION_FIELDS.iter().any(|(n, _)| *n == name)
}

impl Checker {
    pub(super) fn check_throwable_shape(&mut self, program: &Program, c: &ClassDecl) {
        for p in &c.extends {
            if !self.classes.contains_key(p) || self.is_subtype(p, "Error") {
                continue;
            }
            self.err_coded(
                c.span,
                format!("`{}` implements `Error`, but its parent class `{p}` does not", c.name),
                "E-ERROR-PARENT",
                Some(format!(
                    "make `{p}` implement `Error`, or hold a `{p}` in a field: in PHP an error class \
                     has `Exception` as its parent and cannot have another"
                )),
            );
        }
        for (name, props) in self.own_props(c, program) {
            let shown = source_name(&name);
            let Some((_, want)) = EXCEPTION_FIELDS.iter().find(|(n, _)| *n == shown) else {
                continue;
            };
            for p in props {
                let (why, hint) = if p.kind == Kind::Static {
                    (
                        "is static",
                        "give the static field another name".to_string(),
                    )
                } else if p.vis == MemberVis::Private {
                    (
                        "is private",
                        format!("make `{shown}` `protected` or wider, or rename it"),
                    )
                } else if want
                    .as_ref()
                    .is_some_and(|w| p.ty != Ty::Error && p.ty != *w)
                {
                    let ty = want.as_ref().map_or(String::new(), Ty::to_string);
                    (
                        "has another type",
                        format!("declare it as `{ty}`, or rename it"),
                    )
                } else {
                    continue;
                };
                let span = if p.from_trait { c.span } else { p.span };
                self.err_coded(
                    span,
                    format!(
                        "`{}` implements `Error`, and PHP's `Exception` has a field `{shown}` that this \
                         {} does not fit: it {why}",
                        c.name,
                        p.kind.word()
                    ),
                    "E-ERROR-FIELD",
                    Some(hint),
                );
            }
        }
    }

    /// DEC-794: PHP's `Exception` gives its fields a value, so one a constructor leaves unset reads
    /// as empty there and faults here. A constructor of an error class sets each one it inherits, by
    /// calling `parent.constructor(…)` or by assigning it.
    pub(in crate::checker) fn check_inherited_error_fields(
        &mut self,
        c: &ClassDecl,
        program: &Program,
    ) {
        use crate::ast::{body_forwards, ClassMember, Item};
        if c.foreign || !self.is_subtype(&c.name, "Error") {
            return;
        }
        let find = |n: &str| {
            program.items.iter().find_map(|it| match it {
                Item::Class(p) if p.name == *n => Some(p),
                _ => None,
            })
        };
        // The constructor that runs: the class's own, else one of a trait it uses.
        let used = program.items.iter().filter_map(|it| match it {
            Item::Trait(t) if c.uses.iter().any(|u| u.name == t.name) => Some(&t.members),
            _ => None,
        });
        let ctor = std::iter::once(&c.members)
            .chain(used)
            .flatten()
            .find_map(|m| match m {
                ClassMember::Constructor {
                    params, body, span, ..
                } => Some((params.as_slice(), body.as_slice(), *span)),
                _ => None,
            });
        let (params, body, span) = match ctor {
            Some((_, body, _)) if body_forwards(body) => return,
            Some(ctor) => ctor,
            None if c.extends.is_empty() => (&[][..], &[][..], c.span),
            None => return, // the parent's runs, checked at the parent
        };
        let mut set: HashSet<String> = params
            .iter()
            .filter(|p| p.modifiers.iter().any(|m| m.is_member_visibility()))
            .map(|p| p.name.clone())
            .collect();
        let mut todo = vec![c];
        let mut seen: HashSet<&str> = HashSet::new();
        while let Some(k) = todo.pop() {
            if !seen.insert(&k.name) {
                continue;
            }
            for (name, props) in self.own_props(k, program) {
                if !is_exception_field(&name) || !set.insert(name.clone()) {
                    continue;
                }
                let p = &props[0];
                if k.name == c.name && !p.from_trait {
                    continue; // `check_definite_assignment`
                }
                if p.kind != Kind::Stored
                    || matches!(p.ty, Ty::Optional(_))
                    || self.field_starts_set(k, &name, program)
                    || self.block_assigns_field(body, &name)
                {
                    continue;
                }
                self.err_coded(
                    span,
                    format!(
                        "`{}` leaves `{name}`, a field it gets from `{}`, without a value",
                        c.name,
                        p.origin
                    ),
                    "E-FIELD-UNINITIALIZED",
                    Some(format!(
                        "call `parent.constructor(…)`, take `{name}` as a constructor parameter, or give \
                         it a value where it is declared"
                    )),
                );
            }
            todo.extend(k.extends.iter().filter_map(|p| find(p)));
        }
    }

    /// Whether the declaration of `name` in `k` (or in a trait it uses) has a first value.
    fn field_starts_set(&self, k: &ClassDecl, name: &str, program: &Program) -> bool {
        use crate::ast::{ClassMember, Item};
        let has = |ms: &[ClassMember]| {
            ms.iter().any(
                |m| matches!(m, ClassMember::Field { name: n, init: Some(_), .. } if n == name),
            )
        };
        has(&k.members)
            || program.items.iter().any(|it| {
                matches!(it, Item::Trait(t) if k.uses.iter().any(|u| u.name == t.name)
                    && has(&t.members))
            })
    }
}
