//! When a field initializer runs (DEC-834). A constant one (`mutable string last = "none"`, a list or
//! map of constants too) applies before any constructor of the chain runs, as a PHP property default
//! does, so what a set hook stores while the parent's constructor runs is kept. Any other one is
//! computed where its class's turn comes ([`super::field_initializers`]).
//!
//! A constant still waits for its class's turn when it cannot be a PHP property default: some class of
//! the object hooks the name (the initializer writes through the hook, DEC-571), or two types PHP
//! composes into one class declare it. Every leg asks this one plan.

use super::*;
use crate::value::Value;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The constant initializers of a program that wait, by the class or trait that declares them.
#[derive(Default)]
pub struct FieldInitPlan {
    waits: HashSet<(String, String)>,
}

impl FieldInitPlan {
    pub fn new(program: &Program) -> Self {
        let mut classes: HashMap<&str, &ClassDecl> = HashMap::new();
        let mut traits: HashMap<&str, &TraitDecl> = HashMap::new();
        for it in &program.items {
            match it {
                Item::Class(c) => {
                    classes.insert(&c.name, c);
                }
                Item::Trait(t) => {
                    traits.insert(&t.name, t);
                }
                _ => {}
            }
        }
        let mut waits = HashSet::new();
        for c in classes.values() {
            let mut chain: Vec<&ClassDecl> = Vec::new();
            let mut stack = vec![*c];
            while let Some(d) = stack.pop() {
                if !chain.iter().any(|k| k.name == d.name) {
                    chain.push(d);
                    stack.extend(d.extends.iter().filter_map(|p| classes.get(p.as_str())));
                }
            }
            // The types whose members PHP puts in one class: a class and its traits, and the whole
            // chain once a class of it has several parents.
            let several = chain.iter().any(|d| d.extends.len() > 1);
            let mut groups: Vec<Vec<(&str, Names)>> = Vec::new();
            for d in &chain {
                let mut one = vec![(d.name.as_str(), names(&d.members))];
                let used = d.uses.iter().filter_map(|u| traits.get(u.name.as_str()));
                one.extend(used.map(|t| (t.name.as_str(), names(&t.members))));
                match groups.first_mut() {
                    Some(all) if several => all.extend(one),
                    _ => groups.push(one),
                }
            }
            let hooked: HashSet<&str> = groups
                .iter()
                .flatten()
                .flat_map(|(_, n)| n.hooks.iter().copied())
                .collect();
            for group in &groups {
                let mut by: HashMap<&str, HashSet<&str>> = HashMap::new();
                for (owner, n) in group {
                    for f in &n.fields {
                        by.entry(f).or_default().insert(owner);
                    }
                }
                for (f, owners) in by {
                    if owners.len() > 1 || hooked.contains(f) {
                        waits.extend(owners.iter().map(|o| (o.to_string(), f.to_string())));
                    }
                }
            }
        }
        FieldInitPlan { waits }
    }

    /// Whether `owner`'s initializer `init` of `field` applies before any constructor.
    pub fn is_early(&self, owner: &str, field: &str, init: &Expr) -> bool {
        constant(init).is_some() && !self.waits.contains(&(owner.to_string(), field.to_string()))
    }

    /// The constants a construction of `class` starts from, base-first over its whole chain. A field
    /// its constructor plan promotes takes the argument instead.
    pub fn constants(&self, program: &Program, class: &str) -> Vec<(String, Expr)> {
        fn walk<'p>(program: &'p Program, class: &str, out: &mut Vec<&'p ClassDecl>) {
            let decl = program.items.iter().find_map(|it| match it {
                Item::Class(c) if c.name == class => Some(c),
                _ => None,
            });
            let Some(decl) = decl.filter(|d| !out.iter().any(|o| o.name == d.name)) else {
                return;
            };
            for p in &decl.extends {
                walk(program, p, out);
            }
            if !out.iter().any(|o| o.name == decl.name) {
                out.push(decl);
            }
        }
        let mut chain = Vec::new();
        walk(program, class, &mut chain);
        let mut out: Vec<(String, Expr)> = Vec::new();
        for d in chain {
            for (owner, field, init) in initializers_with_traits(program, d) {
                if self.is_early(owner, &field, &init) {
                    out.retain(|(f, _)| *f != field);
                    out.push((field, init));
                }
            }
        }
        if !out.is_empty() {
            let plan = ctor_plan(program, class);
            let promoted = |f: &str| {
                plan.iter()
                    .flat_map(|(ps, _)| ps)
                    .any(|p| p.name == f && p.modifiers.iter().any(Modifier::is_member_visibility))
            };
            out.retain(|(f, _)| !promoted(f));
        }
        out
    }
}

/// The value of a constant initializer: a literal, a list or map of constants, or an empty one.
pub fn constant(init: &Expr) -> Option<Value> {
    match init {
        Expr::NewColl { kind, .. } => Some(match kind {
            CollKind::List => Value::List(Rc::new(Vec::new())),
            CollKind::Map => Value::Map(Rc::default()),
        }),
        e => crate::value::const_value(e),
    }
}

/// The names one type declares: its stored fields and its property hooks.
struct Names<'m> {
    fields: Vec<&'m str>,
    hooks: Vec<&'m str>,
}

fn names(members: &[ClassMember]) -> Names<'_> {
    let mut out = Names {
        fields: Vec::new(),
        hooks: Vec::new(),
    };
    for m in members {
        match m {
            ClassMember::Field {
                modifiers, name, ..
            } if !modifiers.contains(&Modifier::Static)
                && !modifiers.contains(&Modifier::Const) =>
            {
                out.fields.push(name);
            }
            ClassMember::Hook { name, .. } => out.hooks.push(name),
            ClassMember::Constructor { params, .. } => out.fields.extend(
                params
                    .iter()
                    .filter(|p| p.modifiers.iter().any(Modifier::is_member_visibility))
                    .map(|p| p.name.as_str()),
            ),
            ClassMember::Field { .. } | ClassMember::Method(_) => {}
        }
    }
    out
}
