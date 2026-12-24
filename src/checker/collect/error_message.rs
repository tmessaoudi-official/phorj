//! Collection pass — every error carries a text: a class that implements `Error` has a public
//! `string message`, its own or inherited, so `e.message` reads on a value known only as an `Error`.

use super::member_rules::{Kind, Prop};
use super::*;
use crate::ast::{source_name, ClassDecl, Item, Program};
use std::collections::BTreeSet;

/// The field every error has.
pub(in crate::checker) const ERROR_MESSAGE: &str = "message";

impl Checker {
    /// `E-ERROR-MESSAGE`. An abstract class is not asked: no value is of that class alone.
    pub(super) fn check_error_message(&mut self, program: &Program, c: &ClassDecl) {
        if c.is_abstract {
            return;
        }
        let why = match self.message_of(program, c) {
            None => "has none".to_string(),
            Some(p) if p.kind == Kind::Static || p.ty == Ty::Error => return,
            Some(p) if p.vis == MemberVis::Private => return,
            Some(p) if p.ty != Ty::String => format!("has one of type `{}`", p.ty),
            Some(p) if p.vis != MemberVis::Public => "has one that is not public".into(),
            Some(p) if !p.has_get => "has one that only a `set` writes".into(),
            Some(_) => return,
        };
        self.err_coded(
            c.span,
            format!(
                "`{}` implements `Error`, which asks for a public `string message`, and {why}",
                source_name(&c.name)
            ),
            "E-ERROR-MESSAGE",
            Some(
                "take it in the constructor: `constructor(public string message) {}`, or give it a \
                 value: `public string message = \"…\";`"
                    .to_string(),
            ),
        );
    }

    /// The `message` an object of class `c` has: the nearest one, its own text before its parents'. A
    /// static and a private one are `E-ERROR-FIELD`'s to refuse.
    fn message_of(&self, program: &Program, c: &ClassDecl) -> Option<Prop> {
        let mut todo = std::collections::VecDeque::from([c]);
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        while let Some(k) = todo.pop_front() {
            if !seen.insert(&k.name) {
                continue;
            }
            for (name, props) in self.own_props(k, program) {
                if source_name(&name) == ERROR_MESSAGE {
                    return props.into_iter().next();
                }
            }
            todo.extend(k.extends.iter().filter_map(|p| {
                program.items.iter().find_map(|it| match it {
                    Item::Class(d) if d.name == *p => Some(d),
                    _ => None,
                })
            }));
        }
        None
    }

    /// Whether `ty` is known to be an error, and no class of the program says where its `message` is:
    /// `Error`, an interface below it, an abstract class that leaves it to its heirs, a union of errors,
    /// or an intersection with one of these.
    pub(in crate::checker) fn is_some_error(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Named(n, _) => {
                let silent = |c: &ClassInfo| {
                    !c.fields.contains_key(ERROR_MESSAGE) && !c.hooks.contains_key(ERROR_MESSAGE)
                };
                self.is_error_type(ty) && self.classes.get(n).is_none_or(silent)
            }
            Ty::Intersection(members) => {
                members.iter().any(|m| self.is_error_type(m))
                    && members.iter().all(|m| match m {
                        Ty::Named(n, _) if self.classes.contains_key(n) => self.is_some_error(m),
                        _ => true,
                    })
            }
            Ty::Union(members) => members.iter().all(|m| self.is_error_type(m)),
            _ => false,
        }
    }
}
