//! What each `type` alias names once every alias inside it is followed.

use super::collect::entry::collect_alias_refs;
use crate::ast::{Item, Program, Type};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The aliases of a program. One is followed to its end when it is first used, and once: a chain of thousands is
/// walked in one go, and one that nobody uses may name a type too large to write out.
#[derive(Clone)]
pub(super) struct Aliases {
    written: Rc<HashMap<String, Type>>,
    ends: Rc<RefCell<HashMap<String, Rc<Type>>>>,
    /// The type parameters around, each of which hides an alias of its name.
    hidden: Vec<String>,
}

impl Aliases {
    pub(super) fn of(program: &Program) -> Aliases {
        let written = program.items.iter().filter_map(|i| match i {
            Item::TypeAlias { name, ty, .. } => Some((name.clone(), ty.clone())),
            _ => None,
        });
        Aliases {
            written: Rc::new(written.collect()),
            ends: Rc::default(),
            hidden: Vec::new(),
        }
    }

    /// These, but for the names of `params`.
    pub(super) fn without(&self, params: &[String]) -> Cow<'_, Aliases> {
        let hides: Vec<&String> = params
            .iter()
            .filter(|p| self.written.contains_key(*p))
            .collect();
        if hides.is_empty() {
            return Cow::Borrowed(self);
        }
        let mut inside = self.clone();
        inside.hidden.extend(hides.into_iter().cloned());
        Cow::Owned(inside)
    }

    fn end(&self, name: &String) -> Option<Rc<Type>> {
        if self.hidden.contains(name) || !self.written.contains_key(name) {
            return None;
        }
        if !self.ends.borrow().contains_key(name) {
            self.follow(name);
        }
        self.ends.borrow().get(name).cloned()
    }

    /// Settle `name` after every alias it leads to. Where it is declared no type parameter hides a name.
    fn follow(&self, name: &str) {
        let top = Aliases {
            hidden: Vec::new(),
            ..self.clone()
        };
        let mut open = vec![(name.to_string(), false)];
        while let Some((name, inside_done)) = open.pop() {
            let ty = &self.written[&name];
            if inside_done {
                let end = Rc::new(top.expand(ty));
                self.ends.borrow_mut().insert(name, end);
                continue;
            }
            if self.ends.borrow().contains_key(&name) {
                continue;
            }
            let mut inside = Vec::new();
            collect_alias_refs(ty, &self.written, &mut inside);
            // Stands for itself meanwhile: a cycle, which the checker refused, ends here.
            self.ends
                .borrow_mut()
                .insert(name.clone(), Rc::new(ty.clone()));
            open.push((name, true));
            open.extend(inside.into_iter().map(|n| (n, false)));
        }
    }

    pub(super) fn expand(&self, ty: &Type) -> Type {
        match ty {
            Type::Named { name, args, span } => {
                if let Some(target) = self.end(name) {
                    target.as_ref().clone()
                } else {
                    Type::Named {
                        name: name.clone(),
                        args: args.iter().map(|x| self.expand(x)).collect(),
                        span: *span,
                    }
                }
            }
            Type::Optional { inner, span } => Type::Optional {
                inner: Box::new(self.expand(inner)),
                span: *span,
            },
            Type::Function {
                params,
                ret,
                throws,
                span,
            } => Type::Function {
                params: params.iter().map(|p| self.expand(p)).collect(),
                ret: Box::new(self.expand(ret)),
                // DEC-222: dealias the throws types too (an alias used as a thrown type dealiases here).
                throws: throws.iter().map(|t| self.expand(t)).collect(),
                span: *span,
            },
            // A union expands each member (an alias used as a member dealiases here), M-RT S4.
            Type::Union(members, span) => {
                Type::Union(members.iter().map(|m| self.expand(m)).collect(), *span)
            }
            Type::Tuple(members, labels, span) => Type::Tuple(
                members.iter().map(|m| self.expand(m)).collect(),
                labels.clone(),
                *span,
            ),
            // An intersection expands each member likewise (M-RT S5).
            Type::Intersection(members, span) => {
                Type::Intersection(members.iter().map(|m| self.expand(m)).collect(), *span)
            }
            // `[T; N]`: dealias the element (`[MyAlias; 2]` expands its element here).
            Type::FixedList { elem, len, span } => Type::FixedList {
                elem: Box::new(self.expand(elem)),
                len: *len,
                span: *span,
            },
            Type::Infer(s) => Type::Infer(*s),
            Type::Erased(s, i) => Type::Erased(*s, *i),
        }
    }
}
