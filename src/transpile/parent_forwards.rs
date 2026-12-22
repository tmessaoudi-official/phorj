//! PHP transpiler — a method a class takes from its one PHP parent where PHP alone would not give it.
//!
//! PHP gives a used trait's method precedence over an inherited one, and has no clause to pick the
//! parent's or to give it a second name. A class that writes `use P.m;` (or excludes the trait's
//! `m`), or `rename P.m as n;`, on its one parent gets a method of its own that calls `parent::m`.

use super::*;
use crate::ast::{Item, Resolution};

impl Transpiler {
    /// Emit the forwards of class `c`, which extends at most one class (a class with several parents
    /// takes them all as traits: `build_trait_clauses`).
    pub(super) fn emit_parent_forwards(&mut self, c: &ClassDecl, program: &Program) {
        let Some(parent) = c.extends.first() else {
            return;
        };
        if c.uses.is_empty() && c.resolutions.is_empty() {
            return;
        }
        let origins = self.method_origins(program);
        let own: HashSet<&str> = method_names(&c.members).collect();
        // (the name in `c`, the parent's name for it)
        let mut forwards: std::collections::BTreeSet<(String, String)> =
            std::collections::BTreeSet::new();
        for item in &program.items {
            let Item::Trait(t) = item else { continue };
            if !c.uses.iter().any(|u| u.name == t.name) {
                continue;
            }
            for m in method_names(&t.members).filter(|m| !own.contains(m)) {
                let key = |cls: &str| origins.get(&(cls.to_string(), m.to_string()));
                let from_trait = |o: &Origin| c.uses.iter().any(|u| u.name == o.0);
                if key(&c.name).is_some_and(|o| !from_trait(o) && key(parent) == Some(o)) {
                    forwards.insert((m.to_string(), m.to_string()));
                }
            }
        }
        for r in &c.resolutions {
            if let Resolution::Rename {
                parent: p,
                method,
                as_name,
                ..
            } = r
            {
                if p == parent && !own.contains(as_name.as_str()) {
                    forwards.insert((as_name.clone(), method.clone()));
                }
            }
        }
        for (name, method) in forwards {
            let Some(origin) = origins.get(&(parent.clone(), method.clone())) else {
                continue;
            };
            let members = origin_methods(program, origin);
            let Some(f) = members.first() else {
                continue;
            };
            // The declared parameters, so a subclass may override the method; an overload set's
            // dispatcher takes any arguments, and so does its forward.
            let (params, args) = if members.len() > 1 {
                ("...$args".to_string(), "...$args".to_string())
            } else {
                let typed = f.params.iter().map(|p| (self.emit_type(&p.ty), &p.name));
                let typed: Vec<String> = typed.map(|(t, n)| format!("{t} ${n}")).collect();
                let names: Vec<String> = f.params.iter().map(|p| format!("${}", p.name)).collect();
                (typed.join(", "), names.join(", "))
            };
            let vis = match self.alias_vis(&c.name, &origin.0, &origin.1, &name) {
                "public" => "",
                "protected" => "protected ",
                _ => "private ",
            };
            let is_static = f.modifiers.contains(&Modifier::Static);
            let stat = if is_static { "static " } else { "" };
            let ret = self.ret_suffix(&f.ret);
            let give = if matches!(ret.as_str(), ": void" | ": never") {
                ""
            } else {
                "return "
            };
            self.line(&format!(
                "{vis}{stat}function {name}({params}){ret} {{ {give}parent::{method}({args}); }}"
            ));
        }
    }
}

fn method_names(members: &[ClassMember]) -> impl Iterator<Item = &str> {
    members.iter().filter_map(|m| match m {
        ClassMember::Method(f) => Some(f.name.as_str()),
        _ => None,
    })
}

/// The declarations of the method `origin` names, in a class or a trait (several for an overload set).
fn origin_methods<'p>(program: &'p Program, origin: &Origin) -> Vec<&'p FunctionDecl> {
    let members = program.items.iter().find_map(|it| match it {
        Item::Class(c) if c.name == origin.0 => Some(&c.members),
        Item::Trait(t) if t.name == origin.0 => Some(&t.members),
        _ => None,
    });
    let of_name = |m: &'p ClassMember| match m {
        ClassMember::Method(f) if f.name == origin.1 => Some(f),
        _ => None,
    };
    members.into_iter().flatten().filter_map(of_name).collect()
}
