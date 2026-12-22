//! PHP transpiler — a hook over an ancestor's real field, in a decomposed chain (MI-HOOK-OVER-FIELD).
//!
//! A decomposed class's fields live in its trait `T<name>`. When a descendant hooks one of them, the
//! descendant's PHP class meets the trait's plain property and its own hooked one, which PHP refuses
//! (a trait cannot exclude a property). So such a field leaves the trait, and each concrete class
//! that composes the trait declares it plain unless it emits the hook itself (`emit_hook_delegates`).

use super::hook_methods::{find_class, find_trait};
use super::hook_trait_fields::{trait_fields, traits_reached};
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
pub(super) fn ancestors(program: &Program, c: &ClassDecl) -> Vec<String> {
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
pub(super) fn own_hook(program: &Program, c: &ClassDecl, f: &str) -> bool {
    let is_hook = |m: &ClassMember| matches!(m, ClassMember::Hook { name, .. } if name == f);
    c.members.iter().any(is_hook)
        || c.uses
            .iter()
            .filter_map(|u| find_trait(program, &u.name))
            .any(|t| t.members.iter().any(is_hook))
}

/// A class's instance fields and promoted constructor parameters, in declaration order.
pub(super) fn instance_fields(c: &ClassDecl) -> Vec<(String, Type)> {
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
