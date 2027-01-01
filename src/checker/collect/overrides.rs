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
        let mut refused: std::collections::HashSet<(String, String)> =
            std::collections::HashSet::new();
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
                    // Every ancestor that declares this name has a say: a call through any of them runs
                    // this method. The nearest closed one is named. A name that is static on one side
                    // only has its own report, below.
                    let closed = ancestors.iter().find(|anc| {
                        method_open.get(&((*anc).clone(), f.name.clone())) == Some(&false)
                            && !self.method_kinds_differ(&f.name, &c.name, anc)
                    });
                    if let Some(anc) = closed {
                        refused.insert((c.name.clone(), f.name.clone()));
                        self.err_coded(
                            f.span,
                            format!(
                                "method `{}` overrides `{anc}`'s `{}`, which is not `open`",
                                f.name, f.name
                            ),
                            "E-OVERRIDE-FINAL",
                            Some(self.closed_hint(&f.name, anc, "give this one another name")),
                        );
                    }
                }
                self.check_trait_replaces_closed(c, &ancestors, &method_open, &mut refused);
                self.check_resolved_override_sigs(c, &ancestors, &mro, &refused);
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
        refused: &std::collections::HashSet<(String, String)>,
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
            let span = declared(&name);
            // What an only parent hands down as it is was compared with every other ancestor there.
            if let (None, [up]) = (span, c.extends.as_slice()) {
                if self.same_entry(&c.name, up, &name) {
                    continue;
                }
            }
            let Some(child) = self.method_sigs(&c.name, &name) else {
                continue;
            };
            let covered: Vec<&str> = match span {
                Some(_) => Vec::new(),
                None => match ancestors.iter().find(|a| {
                    // The same letters may be another class's method (`use Other.m;`).
                    self.origin_of(a, &name) == self.origin_of(&c.name, &name)
                        && self
                            .sigs_seen(a, &c.name, &name)
                            .is_some_and(|p| same_sigs(&p, &child))
                }) {
                    Some(src) => std::iter::once(src.as_str())
                        .chain(mro.get(src).into_iter().flatten().map(String::as_str))
                        .collect(),
                    None => Vec::new(),
                },
            };
            let at = span.unwrap_or(c.span);
            let from = self.origin_of(&c.name, &name).cloned();
            for anc in ancestors {
                let Some(parent) = self.sigs_seen(anc, &c.name, &name) else {
                    continue;
                };
                // A private method is not overridden, a member of an overload set included.
                let shown: Vec<FnSig> = (0..parent.len())
                    .filter(|&i| self.overload_vis(anc, &name, i) != MemberVis::Private)
                    .map(|i| parent[i].clone())
                    .collect();
                if shown.is_empty() {
                    continue;
                }
                if !covered.contains(&anc.as_str())
                    && !self.check_override_sig(&name, at, (&c.name, anc), &child, &shown)
                {
                    break;
                }
                if self.origin_of(anc, &name) != from.as_ref()
                    && !refused.contains(&(c.name.clone(), name.clone()))
                    && !self.check_override_reach(&name, at, &c.name, anc, &child, &parent)
                {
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
                    self.check_override_sig(name, span, (&c.name, &u.name), &child, &parent);
                }
            }
        }
    }

    /// DEC-779 and DEC-819: an override is static when what it overrides is, and everyone who may
    /// call the overridden method may call it. A private method of `anc` is not overridden.
    fn check_override_reach(
        &mut self,
        name: &str,
        span: Span,
        class: &str,
        anc: &str,
        child: &[FnSig],
        parent: &[FnSig],
    ) -> bool {
        let seen = parent
            .iter()
            .enumerate()
            .map(|(i, p)| (p, self.overload_vis(anc, name, i)))
            .filter(|(_, v)| *v != MemberVis::Private);
        for (p, was) in seen.collect::<Vec<_>>() {
            if self.method_kinds_differ(name, class, anc) {
                let (here, there) = if self.is_static_method(class, name) {
                    ("static", "is not")
                } else {
                    ("not static", "is")
                };
                self.err_coded(
                    span,
                    format!("method `{name}` is {here} here, but `{anc}`'s `{name}` {there}"),
                    "E-MEMBER-KIND",
                    Some("a name is static or per object, not both; rename one of them".into()),
                );
                return false;
            }
            let best = self
                .best_answer(child, p)
                .and_then(|b| child.iter().position(|c| std::ptr::eq(b, c)));
            if let Some(i) = best {
                let now = self.overload_vis(class, name, i);
                if !self.vis_covers((now, class), (was, anc)) {
                    self.err_narrower(span, "method", name, (now, was, ""), anc);
                    return false;
                }
            }
        }
        true
    }

    fn is_static_method(&self, class: &str, name: &str) -> bool {
        let info = self.classes.get(class);
        info.is_some_and(|i| i.static_methods.contains(name))
    }

    /// Whether `name` is static on one of the two classes only; a private one of `anc` is not seen.
    pub(super) fn method_kinds_differ(&self, name: &str, class: &str, anc: &str) -> bool {
        self.is_static_method(class, name) != self.is_static_method(anc, name)
            && self.classes.get(anc).is_some_and(|i| {
                i.method_vis
                    .get(name)
                    .is_none_or(|(v, _)| *v != MemberVis::Private)
            })
    }

    /// What to do about `anc`'s closed method `name`: a static method cannot be `open`.
    pub(super) fn closed_hint(&self, name: &str, anc: &str, otherwise: &str) -> String {
        if self.is_static_method(anc, name) {
            return format!("a static method cannot be `open`: {otherwise}");
        }
        format!("mark it `open function {name}(…)` on `{anc}`, or {otherwise}")
    }

    /// The visibility of overload `i` of `class`'s `name`; the set's own when the table is short.
    fn overload_vis(&self, class: &str, name: &str, i: usize) -> MemberVis {
        let Some(info) = self.classes.get(class) else {
            return MemberVis::Public;
        };
        info.method_overload_vis
            .get(name)
            .and_then(|v| v.get(i).copied())
            .or_else(|| info.method_vis.get(name).map(|(v, _)| *v))
            .unwrap_or(MemberVis::Public)
    }

    /// The class that wrote `class`'s `name`, and the name it has there.
    fn origin_of(&self, class: &str, name: &str) -> Option<&(String, String)> {
        let at = (class.to_string(), name.to_string());
        self.parent_origins.get(&at)
    }

    /// Whether both classes' `name` is one method, with the same signatures.
    fn same_entry(&self, class: &str, up: &str, name: &str) -> bool {
        let sigs = |c: &str| self.classes.get(c).and_then(|ci| ci.methods.get(name));
        let from = |c: &str| self.origin_of(c, name);
        sigs(class).zip(sigs(up)).is_some_and(|(a, _)| {
            self.sigs_seen(up, class, name)
                .is_some_and(|b| same_sigs(a, &b))
        }) && from(class) == from(up)
    }

    /// The signatures of `anc`'s `name` as an instance of `class`, which extends it, has them.
    fn sigs_seen(&self, anc: &str, class: &str, name: &str) -> Option<Vec<FnSig>> {
        let mut sigs = self.method_sigs(anc, name)?;
        let kept = self.kept_params(class, anc);
        for sig in &mut sigs {
            dropped_params::drop_in_sig(sig, &kept);
        }
        Some(sigs)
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
