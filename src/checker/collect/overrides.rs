//! Collection pass — method-override checks: `open`-required, return covariance, and that an
//! override accepts every call its overridden method accepts (arity, parameter contravariance, every
//! overload answered).

use super::*;

impl Checker {
    /// M-RT S6: a method that overrides an ancestor's method requires that ancestor's method to be
    /// `open` (final-by-default), else `E-OVERRIDE-FINAL`; plus DEC-251(a) return-covariance /
    /// parameter-contravariance (`E-OVERRIDE-SIG`). `method_open[(class, name)]` is true if the class
    /// declares that name with at least one `open` overload.
    ///
    /// OVERRIDE-ARITY-UNCHECKED: a call is checked against the STATIC receiver's signature and
    /// dispatched at run time to the subclass's method, whose own overload set replaces the
    /// ancestor's (`inherit.rs` copies a parent's methods only under a name the child does not
    /// declare). So the override must accept every call the overridden method accepts: the same
    /// arity, and an answering overload for each of the ancestor's overloads. Before this, another
    /// arity skipped the check, and the VM ran the callee on a frame that read the caller's operand
    /// stack while the tree-walker faulted and PHP refused the class.
    pub(in crate::checker) fn check_method_overrides(&mut self, program: &crate::ast::Program) {
        use crate::ast::Item;
        let mut method_open: std::collections::HashMap<(String, String), bool> =
            std::collections::HashMap::new();
        // Shared method-resolution order (nearest-first BFS over *every* parent) — the same table the
        // backends dispatch through, so the override check sees the exact ancestor a call would (M-RT
        // S6b: multi-parent, not just the first-parent chain).
        let mro = crate::ast::class_mro(program);
        for item in &program.items {
            if let Item::Class(c) = item {
                for m in &c.members {
                    if let crate::ast::ClassMember::Method(f) = m {
                        // An `abstract` method is implicitly `open` (it exists to be implemented).
                        let is_open = f.modifiers.contains(&crate::ast::Modifier::Open)
                            || f.modifiers.contains(&crate::ast::Modifier::Abstract);
                        method_open
                            .entry((c.name.clone(), f.name.clone()))
                            .and_modify(|v| *v = *v || is_open)
                            .or_insert(is_open);
                    }
                }
            }
        }
        for item in &program.items {
            if let Item::Class(c) = item {
                let ancestors = mro.get(&c.name).cloned().unwrap_or_default();
                let mut checked: std::collections::BTreeSet<&str> =
                    std::collections::BTreeSet::new();
                for m in &c.members {
                    let crate::ast::ClassMember::Method(f) = m else {
                        continue;
                    };
                    if !checked.insert(f.name.as_str()) {
                        continue; // one diagnostic per overridden name
                    }
                    // Nearest ancestor (across every parent, nearest-first) that declares this name.
                    for anc in &ancestors {
                        if let Some(&open) = method_open.get(&(anc.clone(), f.name.clone())) {
                            if !open {
                                self.err_coded(
                                    f.span,
                                    format!(
                                        "method `{}` overrides `{anc}`'s `{}`, which is not `open`",
                                        f.name, f.name
                                    ),
                                    "E-OVERRIDE-FINAL",
                                    Some(format!(
                                        "mark it `open function {}(…)` on `{anc}` to allow overriding",
                                        f.name
                                    )),
                                );
                            }
                            break; // the nearest declaration decides
                        }
                    }
                    // The signature is checked against EVERY ancestor whose method table carries the
                    // name — declared, inherited or supplied by a trait — because a receiver typed as
                    // any of them dispatches here (a second `extends` branch, a trait-composed parent).
                    // A nearer ancestor that already overrides cleanly answers a farther one too, so
                    // the first refusal is enough.
                    let Some(child) = self.method_sigs(&c.name, &f.name) else {
                        continue;
                    };
                    for anc in &ancestors {
                        let Some(parent) = self.method_sigs(anc, &f.name) else {
                            continue;
                        };
                        if !self.check_override_sig(&f.name, f.span, anc, &child, &parent) {
                            break;
                        }
                    }
                }
            }
        }
        self.check_trait_requirement_sigs(program);
    }

    /// A trait's `abstract function` is called by the trait's own bodies (`this.m(1)`) against the
    /// requirement's signature, so the using class's method must answer it like an override.
    fn check_trait_requirement_sigs(&mut self, program: &crate::ast::Program) {
        use crate::ast::{ClassMember, Item, Modifier};
        let mut reqs: std::collections::HashMap<&str, Vec<&str>> = std::collections::HashMap::new();
        for item in &program.items {
            if let Item::Trait(t) = item {
                for m in &t.members {
                    if let ClassMember::Method(f) = m {
                        if f.modifiers.contains(&Modifier::Abstract) {
                            reqs.entry(t.name.as_str())
                                .or_default()
                                .push(f.name.as_str());
                        }
                    }
                }
            }
        }
        for item in &program.items {
            let Item::Class(c) = item else { continue };
            for u in &c.uses {
                for name in reqs.get(u.name.as_str()).into_iter().flatten() {
                    let (Some(child), Some(parent)) = (
                        self.method_sigs(&c.name, name),
                        self.method_sigs(&u.name, name),
                    ) else {
                        continue; // an unmet requirement is `E-ABSTRACT-UNIMPL`'s
                    };
                    let span = c
                        .members
                        .iter()
                        .find_map(|m| match m {
                            ClassMember::Method(f) if f.name == *name => Some(f.span),
                            _ => None,
                        })
                        .unwrap_or(c.span);
                    self.check_override_sig(name, span, &u.name, &child, &parent);
                }
            }
        }
    }

    fn method_sigs(&self, class: &str, name: &str) -> Option<Vec<FnSig>> {
        self.classes
            .get(class)
            .and_then(|ci| ci.methods.get(name))
            .cloned()
    }
}
