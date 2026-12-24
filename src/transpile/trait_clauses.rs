//! PHP transpiler — the `use` block clauses of a multi-parent class and of a class composing traits:
//! `insteadof`/`as` resolution for trait-method collisions (M-RT S6b, Wave 1.3). Split from
//! `classes_synth.rs` (Invariant 13).

use super::*;

impl Transpiler {
    /// The `insteadof`/`as` clauses for the `use` block of a class whose parents are `use`d as traits:
    /// a multi-parent class, or a decomposed class's `T<name>` (M-RT S6b). The sources are the direct
    /// parents (`T<P>`) and the class's own `use`d traits together (DECOMPOSED-PARENT-TRAITS), as
    /// `class_method_origins` composes them. A method name supplied by ≥2 sources with **distinct
    /// origins** is a real PHP trait collision needing `insteadof` (a diamond shared base, or one trait
    /// reached through a parent and directly — same origin — is skipped, PHP auto-merges it). The winner
    /// is the source named by a `use X.m` clause, else the single source left after the `exclude`
    /// clauses; every other providing source is listed after `insteadof`. A class that
    /// overrides the method itself needs no clause (the class method wins). A `rename X.m as n` also
    /// emits `<X>::m as <vis> n;`, the alias keyword from `alias_vis` (`method_vis.rs`).
    pub(super) fn build_trait_clauses(&self, c: &ClassDecl, program: &Program) -> Vec<String> {
        use crate::ast::{Item, Resolution};
        let origins = self.method_origins(program);
        // method name -> [(direct parent or used trait, origin (declaring class or trait, method))]
        let mut provides: std::collections::BTreeMap<String, Vec<(String, Origin)>> =
            std::collections::BTreeMap::new();
        for ((cls, name), origin) in origins.iter() {
            if c.extends.contains(cls) {
                provides
                    .entry(name.clone())
                    .or_default()
                    .push((cls.clone(), origin.clone()));
            }
        }
        for u in &c.uses {
            let declared = program.items.iter().find_map(|it| match it {
                Item::Trait(t) if t.name == u.name => Some(&t.members),
                _ => None,
            });
            for m in declared.into_iter().flatten() {
                if let ClassMember::Method(f) = m {
                    provides
                        .entry(f.name.clone())
                        .or_default()
                        .push((u.name.clone(), (u.name.clone(), f.name.clone())));
                }
            }
        }
        // A parent is `use`d as its trait `T<P>`, a trait under its own name.
        let src = |n: &str| -> String {
            if c.extends.iter().any(|p| p == n) {
                self.mi_companion_ref("T", n)
            } else {
                self.type_pos_ref(n)
            }
        };
        let own: std::collections::BTreeSet<&str> = c
            .members
            .iter()
            .filter_map(|m| match m {
                ClassMember::Method(f) => Some(f.name.as_str()),
                _ => None,
            })
            .collect();
        let mut clauses = Vec::new();
        let aside = self.aside_names(program);
        for (m, entries) in &provides {
            let distinct: std::collections::BTreeSet<&Origin> =
                entries.iter().map(|(_, o)| o).collect();
            // A name some class forwards may be one method for the other legs and several for PHP.
            let one = distinct.len() < 2 && !(aside.contains(m) && entries.len() > 1);
            if one || own.contains(m.as_str()) {
                continue; // diamond auto-merge, single source, or overridden by the class itself
            }
            let providing: std::collections::BTreeSet<String> =
                entries.iter().map(|(p, _)| p.clone()).collect();
            // The winner: `use P.m` names it; otherwise the one source left after `exclude`.
            let used = c.resolutions.iter().find_map(|r| match r {
                Resolution::Use { parent, method, .. } if method == m => Some(parent.clone()),
                _ => None,
            });
            let removed: std::collections::BTreeSet<String> = c
                .resolutions
                .iter()
                .filter_map(|r| match r {
                    Resolution::Exclude { parent, method, .. } if method == m => {
                        Some(parent.clone())
                    }
                    _ => None,
                })
                .collect();
            // What the other legs run, or the one source `exclude` leaves.
            let runs = origins.get(&(c.name.clone(), m.clone()));
            let truth = entries.iter().find(|(_, o)| Some(o) == runs);
            let winner = used
                .or_else(|| truth.map(|(p, _)| p.clone()))
                .or_else(|| providing.iter().find(|p| !removed.contains(*p)).cloned());
            if let Some(w) = winner {
                let losers: Vec<String> = providing
                    .iter()
                    .filter(|p| **p != w)
                    .map(|p| src(p))
                    .collect();
                if !losers.is_empty() {
                    clauses.push(format!("{}::{m} insteadof {};", src(&w), losers.join(", ")));
                }
            }
        }
        for r in &c.resolutions {
            if let Resolution::Rename {
                parent,
                method,
                as_name,
                ..
            } = r
            {
                if let Some(alias) = self.aside_name(c, program, as_name, true) {
                    clauses.push(format!("{}::{method} as private {alias};", src(parent)));
                    continue;
                }
                let vis = self.alias_vis(&c.name, parent, method, as_name);
                clauses.push(format!("{}::{method} as {vis} {as_name};", src(parent)));
            }
        }
        clauses
    }

    /// The `insteadof`/`as` clauses for an explicit trait-composition (`use P; use Q;`) block when two
    /// composed traits supply the same method name (Wave 1.3). The Phorj-side resolution
    /// (`use P.m`/`rename`/`exclude`) is already validated by the checker; this lowers it to PHP. The
    /// trait-composition analogue of [`build_trait_clauses`] (which handles MI-decomposed parents and
    /// uses `T<parent>` names): here the providing sources are the directly-declared methods of each
    /// `use`d trait, named directly. A method the class overrides itself, or supplied by only one trait,
    /// needs no clause. (A collision via a trait's *own* nested `use` is not detected here — only direct
    /// declarations; that narrower case is caught by the PHP oracle if it ever arises.)
    pub(super) fn build_use_trait_clauses(&self, c: &ClassDecl, program: &Program) -> Vec<String> {
        use crate::ast::{Item, Resolution};
        // Directly-declared method names of a `use`d trait.
        let trait_methods = |name: &str| -> std::collections::BTreeSet<String> {
            program
                .items
                .iter()
                .find_map(|it| match it {
                    Item::Trait(t) if t.name == name => Some(
                        t.members
                            .iter()
                            .filter_map(|m| match m {
                                ClassMember::Method(f) => Some(f.name.clone()),
                                _ => None,
                            })
                            .collect(),
                    ),
                    _ => None,
                })
                .unwrap_or_default()
        };
        // method name -> set of composed traits supplying it directly.
        let mut provides: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
            std::collections::BTreeMap::new();
        for u in &c.uses {
            for m in trait_methods(&u.name) {
                provides.entry(m).or_default().insert(u.name.clone());
            }
        }
        let own: std::collections::BTreeSet<&str> = c
            .members
            .iter()
            .filter_map(|m| match m {
                ClassMember::Method(f) => Some(f.name.as_str()),
                _ => None,
            })
            .collect();
        let mut clauses = Vec::new();
        for (m, traits) in &provides {
            if traits.len() < 2 || own.contains(m.as_str()) {
                continue; // single source, or the class overrides it (the class method wins)
            }
            // The winner: `use P.m` names it; else the one trait left after `exclude`. When the
            // class's parent wins, any trait may stand here: `emit_parent_forwards` overrides it.
            let used = c.resolutions.iter().find_map(|r| match r {
                Resolution::Use { parent, method, .. } if method == m => Some(parent.clone()),
                _ => None,
            });
            let used = used.filter(|w| traits.contains(w));
            let removed: std::collections::BTreeSet<String> = c
                .resolutions
                .iter()
                .filter_map(|r| match r {
                    Resolution::Exclude { parent, method, .. } if method == m => {
                        Some(parent.clone())
                    }
                    _ => None,
                })
                .collect();
            let winner = used
                .or_else(|| traits.iter().find(|p| !removed.contains(*p)).cloned())
                .or_else(|| traits.first().cloned());
            if let Some(w) = winner {
                let losers: Vec<String> = traits
                    .iter()
                    .filter(|p| **p != w)
                    .map(|p| self.type_pos_ref(p))
                    .collect();
                if !losers.is_empty() {
                    clauses.push(format!(
                        "{}::{m} insteadof {};",
                        self.type_pos_ref(&w),
                        losers.join(", ")
                    ));
                }
            }
        }
        for r in &c.resolutions {
            if let Resolution::Rename {
                parent,
                method,
                as_name,
                ..
            } = r
            {
                if c.extends.contains(parent) {
                    continue; // a PHP parent has no alias clause: `emit_parent_forwards` names it
                }
                let src = self.type_pos_ref(parent);
                if let Some(alias) = self.aside_name(c, program, as_name, false) {
                    clauses.push(format!("{src}::{method} as private {alias};"));
                    continue;
                }
                let vis = self.alias_vis(&c.name, parent, method, as_name);
                clauses.push(format!("{src}::{method} as {vis} {as_name};"));
            }
        }
        clauses
    }
}
