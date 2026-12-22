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
                }
                self.check_resolved_override_sigs(c, &ancestors, &mro);
            }
        }
        self.check_trait_requirement_sigs(program);
    }

    /// The signature of every name in the class's RESOLVED method table (declared, inherited, picked
    /// by a multi-parent `use`/`exclude`/`rename` clause, or supplied by a trait) is checked against
    /// EVERY ancestor whose table carries the name, because a receiver typed as any of them dispatches
    /// here (a second `extends` branch, a trait-composed parent). A nearer ancestor that already
    /// overrides cleanly answers a farther one too, so the first refusal is enough. An inherited entry
    /// is skipped against the ancestor it came from and that ancestor's own ancestors: their pair was
    /// checked where it was declared.
    fn check_resolved_override_sigs(
        &mut self,
        c: &crate::ast::ClassDecl,
        ancestors: &[String],
        mro: &std::collections::BTreeMap<String, Vec<String>>,
    ) {
        let declared = |name: &str| {
            c.members.iter().find_map(|m| match m {
                crate::ast::ClassMember::Method(f) if f.name == name => Some(f.span),
                _ => None,
            })
        };
        let mut names: Vec<String> = self
            .classes
            .get(&c.name)
            .map(|ci| ci.methods.keys().cloned().collect())
            .unwrap_or_default();
        names.sort();
        for name in names {
            let Some(child) = self.method_sigs(&c.name, &name) else {
                continue;
            };
            let span = declared(&name);
            let covered: Vec<&str> = match span {
                Some(_) => Vec::new(),
                None => match ancestors.iter().find(|a| {
                    self.method_sigs(a, &name)
                        .is_some_and(|p| same_sigs(&p, &child))
                }) {
                    Some(src) => std::iter::once(src.as_str())
                        .chain(mro.get(src).into_iter().flatten().map(String::as_str))
                        .collect(),
                    None => Vec::new(),
                },
            };
            for anc in ancestors {
                if covered.contains(&anc.as_str()) {
                    continue;
                }
                let Some(parent) = self.method_sigs(anc, &name) else {
                    continue;
                };
                if !self.check_override_sig(&name, span.unwrap_or(c.span), anc, &child, &parent) {
                    break;
                }
            }
        }
    }

    /// A trait's bodies call its own methods (`this.m(1)`) against the trait's signature, and the call
    /// dispatches to the using class's method of that name: an `abstract` requirement it implements,
    /// a concrete trait method it replaces, or the winner a `use`/`exclude`/`rename` clause picks from
    /// another trait or a parent. So that method must answer the trait's like an override. Where the
    /// class's entry is the trait's own copy the signatures are the same; an unresolved clash is
    /// `E-MI-CONFLICT`'s alone (one diagnostic per mistake).
    fn check_trait_requirement_sigs(&mut self, program: &crate::ast::Program) {
        use crate::ast::{ClassMember, Item};
        let (_, conflicts) = crate::ast::class_method_origins(program);
        let clashes: std::collections::HashSet<(String, String)> =
            conflicts.into_iter().map(|(c, n, _)| (c, n)).collect();
        let mut reqs: std::collections::HashMap<&str, Vec<&str>> = std::collections::HashMap::new();
        for item in &program.items {
            if let Item::Trait(t) = item {
                for m in &t.members {
                    if let ClassMember::Method(f) = m {
                        reqs.entry(t.name.as_str())
                            .or_default()
                            .push(f.name.as_str());
                    }
                }
            }
        }
        for item in &program.items {
            let Item::Class(c) = item else { continue };
            for u in &c.uses {
                for &name in reqs.get(u.name.as_str()).into_iter().flatten() {
                    let declared = c.members.iter().find_map(|m| match m {
                        ClassMember::Method(f) if f.name == name => Some(f.span),
                        _ => None,
                    });
                    if clashes.contains(&(c.name.clone(), name.to_string())) {
                        continue;
                    }
                    let (Some(child), Some(parent)) = (
                        self.method_sigs(&c.name, name),
                        self.method_sigs(&u.name, name),
                    ) else {
                        continue; // an unmet requirement is `E-ABSTRACT-UNIMPL`'s
                    };
                    let span = declared.unwrap_or(c.span);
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

/// Whether two overload sets are the same signatures in the same order (an inherited table entry is a
/// copy of the declaring ancestor's).
fn same_sigs(a: &[FnSig], b: &[FnSig]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.params == y.params
                && x.ret == y.ret
                && x.type_params == y.type_params
                && x.throws == y.throws
        })
}
