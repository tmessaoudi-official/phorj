//! PHP transpiler — a method a class takes from its one PHP parent where PHP alone would not give it.
//!
//! PHP gives a used trait's method precedence over an inherited one, and has no clause to pick the
//! parent's or to give it a second name. A class that writes `use P.m;` (or excludes the trait's
//! `m`), or `rename P.m as n;`, on its one parent gets a method of its own that calls `parent::m`.
//!
//! PHP has no clause to leave a trait's method out either: `exclude Q.n; rename P.m as n;` takes `P.m`
//! under a private name, and a method `n` of the class, which wins over `Q`'s, calls it.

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
            if let Some(origin) = origins.get(&(parent.clone(), method.clone())) {
                self.emit_forward(c, program, origin, &name, &format!("parent::{method}"));
            }
        }
    }

    /// The private name `c` takes a renamed method under when another trait it uses already gives it a
    /// method `name`. `parents_are_traits`: `c` is written with its parents as traits.
    pub(super) fn aside_name(
        &self,
        c: &ClassDecl,
        program: &Program,
        name: &str,
        parents_are_traits: bool,
    ) -> Option<String> {
        if method_names(&c.members).any(|m| m == name) {
            return None; // `c`'s own method wins the name
        }
        let of_trait = program.items.iter().any(|item| match item {
            Item::Trait(t) => {
                c.uses.iter().any(|u| u.name == t.name)
                    && method_names(&t.members).any(|m| m == name)
            }
            _ => false,
        });
        let of_parent = || {
            let origins = self.method_origins(program);
            let has = |p: &String| origins.contains_key(&(p.clone(), name.to_string()));
            parents_are_traits && c.extends.iter().any(has)
        };
        (of_trait || of_parent()).then(|| {
            let of = c.name.replace(|ch: char| !ch.is_ascii_alphanumeric(), "_");
            format!("__as_{of}_{name}")
        })
    }

    /// The names a class of `program` gives a method of its own in PHP to call one it took aside.
    pub(super) fn aside_names(&self, program: &Program) -> HashSet<String> {
        let mut out = HashSet::new();
        for item in &program.items {
            let Item::Class(c) = item else { continue };
            for r in &c.resolutions {
                if let Resolution::Rename { as_name, .. } = r {
                    if self.aside_name(c, program, as_name, true).is_some() {
                        out.insert(as_name.clone());
                    }
                }
            }
        }
        out
    }

    /// Emit the methods of `c` that call one it took under [`Self::aside_name`].
    pub(super) fn emit_aside_forwards(
        &mut self,
        c: &ClassDecl,
        program: &Program,
        parents_are_traits: bool,
    ) {
        for r in &c.resolutions {
            let Resolution::Rename {
                parent, as_name, ..
            } = r
            else {
                continue;
            };
            if !parents_are_traits && c.extends.contains(parent) {
                continue; // `emit_parent_forwards` writes it
            }
            let Some(alias) = self.aside_name(c, program, as_name, parents_are_traits) else {
                continue;
            };
            let origins = self.method_origins(program);
            if let Some(origin) = origins.get(&(c.name.clone(), as_name.clone())) {
                self.emit_forward(c, program, origin, as_name, &format!("self::{alias}"));
            }
        }
    }

    /// Emit `name`, a method of `c` that gives what `callee` gives, with the signature of the method
    /// `origin` that runs.
    fn emit_forward(
        &mut self,
        c: &ClassDecl,
        program: &Program,
        origin: &Origin,
        name: &str,
        callee: &str,
    ) {
        let members = origin_methods(program, origin);
        let Some(f) = members.first() else {
            return;
        };
        // The declared parameters, so a subclass may override the method; an overload set's
        // dispatcher takes any arguments, and so does its forward.
        let (params, args) = if members.len() > 1 {
            ("...$args".to_string(), "...$args".to_string())
        } else {
            let typed = self.method_params(Some(&origin.0), f);
            let names: Vec<String> = f.params.iter().map(|p| format!("${}", p.name)).collect();
            (typed.join(", "), names.join(", "))
        };
        let vis = match self.alias_vis(&c.name, &origin.0, &origin.1, name) {
            "public" => "",
            "protected" => "protected ",
            _ => "private ",
        };
        let is_static = f.modifiers.contains(&Modifier::Static);
        let stat = if is_static { "static " } else { "" };
        let ret = self.method_ret(Some(&origin.0), f);
        let give = if matches!(ret.as_str(), ": void" | ": never") {
            ""
        } else {
            "return "
        };
        self.line(&format!(
            "{vis}{stat}function {name}({params}){ret} {{ {give}{callee}({args}); }}"
        ));
    }
}

fn method_names(members: &[ClassMember]) -> impl Iterator<Item = &str> {
    members.iter().filter_map(|m| match m {
        ClassMember::Method(f) => Some(f.name.as_str()),
        _ => None,
    })
}

/// The declarations of the method `origin` names, in a class or a trait (several for an overload set).
pub(super) fn origin_methods<'p>(program: &'p Program, origin: &Origin) -> Vec<&'p FunctionDecl> {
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
