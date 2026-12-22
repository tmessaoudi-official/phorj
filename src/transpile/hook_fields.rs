//! PHP transpiler — a hook over an ancestor's real field, in a decomposed chain (MI-HOOK-OVER-FIELD).
//!
//! A decomposed class's fields live in its trait `T<name>`. When a descendant hooks one of them, the
//! descendant's PHP class meets the trait's plain property and its own hooked one, which PHP refuses
//! (a trait cannot exclude a property). So such a field leaves the trait, and each concrete class
//! that composes the trait declares it plain unless it emits the hook itself (`emit_hook_delegates`).

use super::hook_methods::{find_class, find_trait};
use super::modifiers::is_promoted;
use super::*;

impl Transpiler {
    /// Every instance field of a decomposed class that some descendant class hooks, in declaration
    /// order: those are declared by the composers, not by `T<name>`.
    pub(super) fn seed_hooked_over_fields(&mut self, program: &Program) {
        let classes: Vec<&ClassDecl> = program
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Class(c) => Some(c),
                _ => None,
            })
            .collect();
        for a in &classes {
            if !self.decomposed.contains(&a.name) {
                continue;
            }
            let hooked_below = |f: &str| {
                classes.iter().any(|d| {
                    d.name != a.name
                        && own_hook(program, d, f)
                        && ancestors(program, d).iter().any(|x| x == &a.name)
                })
            };
            let fields: Vec<(String, Type)> = instance_fields(a)
                .into_iter()
                .filter(|(f, _)| hooked_below(f))
                .collect();
            if !fields.is_empty() {
                self.composition.hooked_over.insert(a.name.clone(), fields);
            }
        }
        self.seed_trait_dropped_fields(program, &classes);
        // A multi-parent class's own get-only hook over such a field stays backed, as a delegate does.
        for d in classes.iter().filter(|d| d.extends.len() >= 2) {
            for m in &d.members {
                if let ClassMember::Hook {
                    name, set: None, ..
                } = m
                {
                    if ancestors(program, d)
                        .iter()
                        .any(|x| self.hooked_over(x, name))
                    {
                        self.composition
                            .backed_hooks
                            .insert((d.name.clone(), name.clone()));
                    }
                }
            }
        }
    }

    /// A user trait's plain field that a class reaching the trait hooks leaves the trait (PHP refuses
    /// a plain and a hooked property of one name meeting in a composition): it is recorded under the
    /// trait's name, and under each decomposed class that composes the trait, whose composers then
    /// declare it; a normal class that composes it declares it itself (`emit_trait_dropped_fields`).
    fn seed_trait_dropped_fields(&mut self, program: &Program, classes: &[&ClassDecl]) {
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

    /// Whether `T<class>` leaves `field` out (a descendant hooks it).
    pub(super) fn hooked_over(&self, class: &str, field: &str) -> bool {
        self.composition
            .hooked_over
            .get(class)
            .is_some_and(|fs| fs.iter().any(|(f, _)| f == field))
    }

    /// Whether `c` (with its own `T<c>` when `own`) reaches a trait that left out `field`.
    pub(super) fn reaches_hooked_over(
        &self,
        c: &ClassDecl,
        program: &Program,
        own: bool,
        field: &str,
    ) -> bool {
        let mut reach = ancestors(program, c);
        if own {
            reach.insert(0, c.name.clone());
        }
        reach.iter().any(|x| self.hooked_over(x, field))
    }

    /// The plain declarations a composer of `T<…>` owes: every field left out of a trait it reaches
    /// (its own `T<c>` when `own`, and each ancestor's), minus the names it already declares hooked.
    /// A multi-parent class whose hook meets an arm that reaches the field with no hook is refused:
    /// the native legs then read that arm's plain storage, which a PHP property cannot reproduce.
    pub(super) fn emit_hooked_over_fields(
        &mut self,
        c: &ClassDecl,
        program: &Program,
        own: bool,
        declared: &HashSet<String>,
    ) -> Result<(), String> {
        let mut reach: Vec<String> = Vec::new();
        if own {
            reach.push(c.name.clone());
        }
        reach.extend(ancestors(program, c));
        let mut done: HashSet<String> = HashSet::new();
        for x in &reach {
            let Some(fs) = self.composition.hooked_over.get(x).cloned() else {
                continue;
            };
            for (f, ty) in fs {
                if declared.contains(&f) {
                    if c.extends.len() >= 2 && mixed_arms(program, c, &f) {
                        return Err(format!(
                            "class `{}` reaches field `{f}` hooked through one parent and plain through another; \
                             this combination does not transpile to PHP yet",
                            c.name
                        ));
                    }
                    continue;
                }
                if done.insert(f.clone()) {
                    let pty = self.emit_type(&ty);
                    self.line(&format!("public {pty} ${f};"));
                }
            }
        }
        Ok(())
    }
}

/// `c`'s strict ancestors, nearest first, each once.
fn ancestors(program: &Program, c: &ClassDecl) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut stack: Vec<String> = c.extends.iter().rev().cloned().collect();
    while let Some(p) = stack.pop() {
        if out.contains(&p) {
            continue;
        }
        if let Some(pc) = find_class(program, &p) {
            stack.extend(pc.extends.iter().rev().cloned());
        }
        out.push(p);
    }
    out
}

/// Whether `c` declares a hook named `f`, itself or through a trait it uses.
fn own_hook(program: &Program, c: &ClassDecl, f: &str) -> bool {
    let is_hook = |m: &ClassMember| matches!(m, ClassMember::Hook { name, .. } if name == f);
    c.members.iter().any(is_hook)
        || c.uses
            .iter()
            .filter_map(|u| find_trait(program, &u.name))
            .any(|t| t.members.iter().any(is_hook))
}

/// A class's instance fields and promoted constructor parameters, in declaration order.
fn instance_fields(c: &ClassDecl) -> Vec<(String, Type)> {
    let mut out = Vec::new();
    for m in &c.members {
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

/// The traits a `use` list names (a trait uses no trait), each once.
fn traits_reached(_program: &Program, uses: &[crate::ast::UseTrait]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for u in uses {
        if !out.contains(&u.name) {
            out.push(u.name.clone());
        }
    }
    out
}

/// A trait's instance fields and promoted constructor parameters, in declaration order.
fn trait_fields(t: &crate::ast::TraitDecl) -> Vec<(String, Type)> {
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

/// Whether one direct parent of `c` reaches `f` with a hook on its arm and another reaches it with none.
fn mixed_arms(program: &Program, c: &ClassDecl, f: &str) -> bool {
    let mut hooked = false;
    let mut plain = false;
    for p in &c.extends {
        let Some(pc) = find_class(program, p) else {
            continue;
        };
        let mut arm: Vec<&ClassDecl> = vec![pc];
        arm.extend(
            ancestors(program, pc)
                .iter()
                .filter_map(|n| find_class(program, n)),
        );
        if arm.iter().any(|x| own_hook(program, x, f)) {
            hooked = true;
        } else if arm.iter().any(|x| {
            instance_fields(x).iter().any(|(n, _)| n == f)
                || traits_reached(program, &x.uses)
                    .iter()
                    .filter_map(|tn| find_trait(program, tn))
                    .any(|t| trait_fields(t).iter().any(|(n, _)| n == f))
        }) {
            plain = true;
        }
    }
    hooked && plain
}
