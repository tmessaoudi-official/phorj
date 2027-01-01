//! Collection pass — which parent or trait each inherited method comes from, after the class's
//! `use`/`rename`/`exclude` clauses, and the clauses that name nothing.

use super::*;
use crate::ast::{ClassMember, ClauseFaultKind, Item, Resolution};

/// What the checker knows of one method name of a class.
#[derive(Clone)]
struct MethodEntry {
    sigs: Vec<FnSig>,
    vis: Option<(MemberVis, String)>,
    overload_vis: Option<Vec<MemberVis>>,
    is_static: bool,
}

impl Checker {
    /// [`Self::inherit_class_members`] copies a method from the first parent or trait that has it. The
    /// class runs the one its clauses pick (`ast::class_method_origins`, the table both engines
    /// dispatch through), so each inherited name is typed from that source here: its signature, its
    /// visibility and whether it is static. A `rename` makes its new name the same way, and a
    /// subclass then inherits it. Parents are settled before their children.
    pub(in crate::checker) fn settle_inherited_methods(&mut self, program: &crate::ast::Program) {
        let classes: HashMap<&str, &crate::ast::ClassDecl> = program
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Class(c) => Some((c.name.as_str(), c)),
                _ => None,
            })
            .collect();
        let mut done: std::collections::HashSet<String> = std::collections::HashSet::new();
        for item in &program.items {
            if let Item::Class(c) = item {
                self.settle_class(c, &classes, &mut done);
            }
        }
    }

    fn settle_class(
        &mut self,
        c: &crate::ast::ClassDecl,
        classes: &HashMap<&str, &crate::ast::ClassDecl>,
        done: &mut std::collections::HashSet<String>,
    ) {
        if !done.insert(c.name.clone()) {
            return;
        }
        for p in &c.extends {
            if let Some(p) = classes.get(p.as_str()) {
                self.settle_class(p, classes, done);
            }
        }
        let own: std::collections::HashSet<&str> = c
            .members
            .iter()
            .filter_map(|m| match m {
                ClassMember::Method(f) => Some(f.name.as_str()),
                _ => None,
            })
            .collect();
        let inherited: Vec<(String, (String, String))> = self
            .parent_origins
            .range((c.name.clone(), String::new())..)
            .take_while(|((cls, _), _)| *cls == c.name)
            .filter(|((_, name), _)| !own.contains(name.as_str()))
            .map(|((_, name), origin)| (name.clone(), origin.clone()))
            .collect();
        for (name, origin) in inherited {
            if let Some(entry) = self.settled_source(c, &name, &origin) {
                self.set_method_entry(&c.name, &name, entry);
            }
        }
    }

    /// The entry of the direct source `name` comes from: a used trait's (its restricted methods
    /// belong to the class using it), else a parent's, under the name the source gives it.
    fn settled_source(
        &self,
        c: &crate::ast::ClassDecl,
        name: &str,
        origin: &(String, String),
    ) -> Option<MethodEntry> {
        let renamed = c.resolutions.iter().filter_map(|r| match r {
            Resolution::Rename {
                parent,
                method,
                as_name,
                ..
            } if as_name == name => Some((parent.as_str(), method.as_str())),
            _ => None,
        });
        let plain = c
            .uses
            .iter()
            .map(|u| u.name.as_str())
            .chain(c.extends.iter().map(String::as_str))
            .map(|s| (s, name));
        for (source, method) in renamed.chain(plain) {
            let is_trait = c.uses.iter().any(|u| u.name == source);
            let from = if is_trait {
                Some((source.to_string(), method.to_string()))
            } else {
                self.parent_origins
                    .get(&(source.to_string(), method.to_string()))
                    .cloned()
            };
            if from.as_ref() != Some(origin) {
                continue;
            }
            let info = self.classes.get(source)?;
            let mut sigs = info.methods.get(method)?.clone();
            for sig in &mut sigs {
                dropped_params::drop_in_sig(sig, &c.type_params);
            }
            let vis = info.method_vis.get(method).map(|(v, owner)| {
                let owner = if is_trait { &c.name } else { owner };
                (*v, owner.clone())
            });
            return Some(MethodEntry {
                sigs,
                vis,
                overload_vis: info.method_overload_vis.get(method).cloned(),
                is_static: info.static_methods.contains(method),
            });
        }
        None
    }

    fn set_method_entry(&mut self, class: &str, name: &str, e: MethodEntry) {
        let Some(info) = self.classes.get_mut(class) else {
            return;
        };
        info.methods.insert(name.to_string(), e.sigs);
        match e.vis {
            Some(v) => info.method_vis.insert(name.to_string(), v),
            None => info.method_vis.remove(name),
        };
        match e.overload_vis {
            Some(v) => info.method_overload_vis.insert(name.to_string(), v),
            None => info.method_overload_vis.remove(name),
        };
        if e.is_static {
            info.static_methods.insert(name.to_string());
        } else {
            info.static_methods.remove(name);
        }
    }

    /// Refuse a `use`/`rename`/`exclude` clause that names no parent, trait or method of the class,
    /// and clauses that together leave a method with no source (`E-MI-CLAUSE`).
    pub(in crate::checker) fn check_resolution_clauses(&mut self, program: &crate::ast::Program) {
        for f in crate::ast::class_clause_faults(program) {
            let c = &f.class;
            let (msg, hint) = match &f.kind {
                ClauseFaultKind::NotASource { source } => (
                    format!("`{source}` is neither a parent nor a used trait of class `{c}`"),
                    format!(
                        "name a type listed after `extends`, or a trait `{c}` composes with `use`"
                    ),
                ),
                ClauseFaultKind::NoSuchMethod { source, method } => (
                    format!("`{source}` has no method `{method}`"),
                    format!("name a method that `{source}` declares or inherits"),
                ),
                ClauseFaultKind::NoSourceLeft { method } => (
                    format!("the clauses of class `{c}` leave method `{method}` with no source"),
                    format!("keep one source of `{method}`, or declare it in `{c}`"),
                ),
            };
            self.err_coded(f.span, msg, "E-MI-CLAUSE", Some(hint));
        }
    }
}
