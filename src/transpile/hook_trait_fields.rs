//! PHP transpiler — a hook over a field a class gets from a user trait (MI-HOOK-OVER-TRAIT-FIELD).
//!
//! PHP refuses a plain and a hooked property of one name meeting in a composition, and a trait
//! cannot exclude a property. So a trait's field that a class hooks inside one composition leaves the
//! PHP trait, and every class that names the trait (or composes a decomposed ancestor's `T<…>` that
//! names it) declares it, plain or hooked. Seeded with the ancestor-field case in `hook_fields.rs`.

use super::hook_fields::{ancestors, own_hook};
use super::hook_methods::{find_class, find_trait};
use super::modifiers::is_promoted;
use super::*;

impl Transpiler {
    /// A user trait's plain field that a class reaching the trait hooks leaves the trait (PHP refuses
    /// a plain and a hooked property of one name meeting in a composition): it is recorded under the
    /// trait's name, and under each decomposed class that composes the trait, whose composers then
    /// declare it; a normal class that composes it declares it itself (`emit_trait_dropped_fields`).
    pub(super) fn seed_trait_dropped_fields(&mut self, program: &Program, classes: &[&ClassDecl]) {
        for it in &program.items {
            let Item::Trait(t) = it else { continue };
            // The hook and the trait meet in one PHP composition only when the hooking class names
            // the trait itself, or composes a decomposed ancestor's `T<…>` that names it; a plain
            // `extends` reaches it by PHP inheritance, where a hook may override a plain property.
            let names = |x: &ClassDecl| traits_reached(program, &x.uses).contains(&t.name);
            let meets = |d: &ClassDecl| {
                names(d)
                    || (self.decomposed.contains(&d.name) || d.extends.len() >= 2)
                        && ancestors(program, d).iter().any(|a| {
                            self.decomposed.contains(a)
                                && find_class(program, a).is_some_and(&names)
                        })
            };
            let fields: Vec<(String, Type)> = trait_fields(t)
                .into_iter()
                .filter(|(f, _)| classes.iter().any(|d| own_hook(program, d, f) && meets(d)))
                .collect();
            if fields.is_empty() {
                continue;
            }
            let mut backed: Vec<(String, String)> = Vec::new();
            for d in classes.iter().filter(|d| meets(d)) {
                // The class's own get-only hooks, and those of the traits it uses (the hook is then
                // emitted inside that trait, so it is recorded under the trait's name).
                let mut owners: Vec<(String, &Vec<ClassMember>)> =
                    vec![(d.name.clone(), &d.members)];
                owners.extend(
                    d.uses
                        .iter()
                        .filter_map(|u| find_trait(program, &u.name))
                        .map(|ht| (ht.name.clone(), &ht.members)),
                );
                for (owner, members) in owners {
                    for m in members {
                        if let ClassMember::Hook {
                            name, set: None, ..
                        } = m
                        {
                            if fields.iter().any(|(f, _)| f == name) {
                                backed.extend([(owner.clone(), name.clone())]);
                            }
                        }
                    }
                }
            }
            self.composition.backed_hooks.extend(backed);
            for a in classes.iter().filter(|a| self.decomposed.contains(&a.name)) {
                if traits_reached(program, &a.uses).contains(&t.name) {
                    let entry = self
                        .composition
                        .hooked_over
                        .entry(a.name.clone())
                        .or_default();
                    for fld in &fields {
                        if !entry.iter().any(|(n, _)| n == &fld.0) {
                            entry.extend([fld.clone()]);
                        }
                    }
                }
            }
            self.composition.hooked_over.insert(t.name.clone(), fields);
        }
    }

    /// A normal (single-parent) class owes a plain declaration for each field left out of a trait its
    /// own `use` list reaches, unless it hooks the field itself.
    pub(super) fn emit_trait_dropped_fields(
        &mut self,
        c: &ClassDecl,
        program: &Program,
    ) -> Result<(), String> {
        let mut done: HashSet<String> = HashSet::new();
        for tn in traits_reached(program, &c.uses) {
            let Some(fs) = self.composition.hooked_over.get(&tn).cloned() else {
                continue;
            };
            for (f, ty) in fs {
                // A multi-parent class naming the trait (plain) while a parent's arm hooks the field:
                // the native legs read the plain storage, which a PHP property cannot reproduce.
                if c.extends.len() >= 2 && !own_hook(program, c, &f) && arm_hooks(program, c, &f) {
                    return Err(format!(
                        "class `{}` reaches field `{f}` hooked through one parent and plain through another; \
                         this combination does not transpile to PHP yet",
                        c.name
                    ));
                }
                // A multi-parent class reaching the field through a parent's `T<…>` too declares it
                // there (`emit_hooked_over_fields`); declaring it twice is a PHP redeclare fatal.
                let via_parent =
                    c.extends.len() >= 2 && self.reaches_hooked_over(c, program, false, &f);
                if own_hook(program, c, &f) || via_parent || !done.insert(f.clone()) {
                    continue;
                }
                let pty = self.emit_type(&ty);
                self.line(&format!("public {pty} ${f};"));
            }
        }
        Ok(())
    }

    /// Refuses a trait whose promoted constructor parameter some class reaching it hooks: the
    /// promotion declares the property inside the trait, where the hook cannot meet it.
    pub(super) fn check_trait_promoted_hooked(
        &self,
        t: &crate::ast::TraitDecl,
    ) -> Result<(), String> {
        for m in &t.members {
            if let ClassMember::Constructor { params, .. } = m {
                for p in params.iter().filter(|p| is_promoted(&p.modifiers)) {
                    if self.hooked_over(&t.name, &p.name) {
                        return Err(format!(
                            "trait `{}` promotes constructor parameter `{}`, which a class using the trait hooks; \
                             this combination does not transpile to PHP yet",
                            t.name, p.name
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// The traits a `use` list names (a trait uses no trait), each once.
pub(super) fn traits_reached(_program: &Program, uses: &[crate::ast::UseTrait]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for u in uses {
        if !out.contains(&u.name) {
            out.push(u.name.clone());
        }
    }
    out
}

/// A trait's instance fields and promoted constructor parameters, in declaration order.
pub(super) fn trait_fields(t: &crate::ast::TraitDecl) -> Vec<(String, Type)> {
    let mut out = Vec::new();
    for m in &t.members {
        match m {
            ClassMember::Field {
                modifiers,
                ty,
                name,
                ..
            } if !modifiers.contains(&Modifier::Static)
                && !modifiers.contains(&Modifier::Const) =>
            {
                out.push((name.clone(), ty.clone()));
            }
            ClassMember::Constructor { params, .. } => {
                for p in params.iter().filter(|p| is_promoted(&p.modifiers)) {
                    out.push((p.name.clone(), p.ty.clone()));
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether a direct parent of `c`, or one of its ancestors, hooks `f`.
fn arm_hooks(program: &Program, c: &ClassDecl, f: &str) -> bool {
    c.extends
        .iter()
        .filter_map(|p| find_class(program, p))
        .any(|pc| {
            own_hook(program, pc, f)
                || ancestors(program, pc)
                    .iter()
                    .filter_map(|n| find_class(program, n))
                    .any(|x| own_hook(program, x, f))
        })
}
