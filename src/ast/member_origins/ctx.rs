//! The clause resolver of [`super::member_origins`]: per class, the origin of every member name
//! after override, multi-parent and trait composition and the `use`/`rename`/`exclude` clauses.

use super::super::*;
use super::ClauseFault;
use std::collections::{BTreeMap, BTreeSet};

/// Per member name, the `(direct parent or trait, origin)` pairs that supply it.
pub(super) type Sources = BTreeMap<String, Vec<(String, (String, String))>>;

pub(super) struct Ctx {
    pub(super) decl: BTreeMap<String, BTreeSet<String>>,
    pub(super) extends: BTreeMap<String, Vec<String>>,
    /// M-RT S8: class → the traits it `use`s. A used trait contributes its methods like a parent's
    /// table, so trait collisions and `use`/`rename`/`exclude` clauses reuse the same machinery.
    pub(super) uses: BTreeMap<String, Vec<String>>,
    /// M-RT S8: trait name → its declared method names.
    pub(super) trait_decl: BTreeMap<String, BTreeSet<String>>,
    pub(super) resolutions: BTreeMap<String, Vec<Resolution>>,
    pub(super) spans: BTreeMap<String, Span>,
    pub(super) memo: BTreeMap<String, BTreeMap<String, (String, String)>>,
    pub(super) conflicts: Vec<(String, String, Span)>,
    /// Methods only: the `use`/`rename`/`exclude` clauses that name nothing or leave nothing.
    pub(super) clause_faults: Vec<ClauseFault>,
    pub(super) in_progress: BTreeSet<String>,
    /// Hooks only (DEC-584): a clash leaves a slot; a trait's entry is one declaration in every user.
    pub(super) hooks: bool,
    pub(super) via_trait: BTreeMap<(String, String), String>,
}

/// The trait a copy was made of, or `name` itself.
fn trait_source(name: &str) -> &str {
    trait_copy_source(name).map_or(name, |(t, _)| t)
}

impl Ctx {
    pub(super) fn resolve(&mut self, c: &str) -> BTreeMap<String, (String, String)> {
        if let Some(m) = self.memo.get(c) {
            return m.clone();
        }
        if !self.in_progress.insert(c.to_string()) {
            // `extends` cycle — reported as `E-MI-CYCLE` elsewhere; break to avoid infinite loop.
            return BTreeMap::new();
        }
        let mut map: BTreeMap<String, (String, String)> = BTreeMap::new();
        // Own methods win over anything inherited (override).
        if let Some(ms) = self.decl.get(c).cloned() {
            for m in ms {
                map.insert(m.clone(), (c.to_string(), m));
            }
        }
        // Gather each direct parent's resolved contributions, tracking the direct parent the
        // method arrives through (so a `use/rename/exclude P.m` clause can target it) and the true
        // origin (so a diamond dedups by origin).
        let mut contrib: Sources = BTreeMap::new();
        // A method C overrides still feeds a `rename` of it (PHP aliases it too), so it is kept
        // aside for the rename snapshot below.
        let mut overridden: Sources = BTreeMap::new();
        for p in self.extends.get(c).cloned().unwrap_or_default() {
            let p_map = self.resolve(&p);
            for (name, origin) in p_map {
                let into = if map.contains_key(&name) {
                    &mut overridden // C's own method wins the name
                } else {
                    &mut contrib
                };
                into.entry(name).or_default().push((p.clone(), origin));
            }
        }
        // M-RT S8: each `use`d trait contributes its own declared methods. Tracked by the trait
        // name (so a `use/rename/exclude Trait.m` clause can target it) with origin `(trait, m)`
        // (so two traits supplying the *same* method collide and need resolution; the class's own
        // method still wins via the `map.contains_key` guard).
        for t in self.uses.get(c).cloned().unwrap_or_default() {
            for name in self.trait_decl.get(&t).cloned().unwrap_or_default() {
                if map.contains_key(&name) {
                    overridden
                        .entry(name.clone())
                        .or_default()
                        .push((t.clone(), (t.clone(), name)));
                    continue; // overridden by C itself
                }
                contrib
                    .entry(name.clone())
                    .or_default()
                    .push((t.clone(), (t.clone(), name)));
            }
        }
        // Apply the resolution clauses, whatever order they are written in. A `rename` takes its source
        // from the sources as they were before any clause ran, so a `use P.m`/`exclude P.m` cannot hide
        // the method it aliases; and those two pick among the sources' own `m`s, never what a
        // `rename … as m` adds.
        let mut before = contrib.clone();
        for (name, v) in overridden {
            before.entry(name).or_default().extend(v);
        }
        let clauses = self.resolutions.get(c).cloned().unwrap_or_default();
        let mut renamed: Sources = BTreeMap::new();
        for r in clauses.clone() {
            match r {
                Resolution::Use { parent, method, .. } => {
                    if let Some(v) = contrib.get_mut(&method) {
                        v.retain(|(pn, _)| pn == &parent);
                    }
                }
                Resolution::Exclude { parent, method, .. } => {
                    if let Some(v) = contrib.get_mut(&method) {
                        v.retain(|(pn, _)| pn != &parent);
                    }
                }
                Resolution::Rename {
                    parent,
                    method,
                    as_name,
                    ..
                } => {
                    // DEC-823: a rename adds a name and removes none, like PHP's `as`.
                    let named: Vec<(String, (String, String))> = before
                        .get(&method)
                        .map(|v| v.iter().filter(|(pn, _)| pn == &parent).cloned().collect())
                        .unwrap_or_default();
                    if !named.is_empty() {
                        renamed.entry(as_name).or_default().extend(named);
                    }
                }
            }
        }
        for (name, v) in renamed {
            contrib.entry(name).or_default().extend(v);
        }
        if !self.hooks {
            self.check_clauses(c, &clauses, &before, &contrib, &map);
        }
        // Hooks: a property clashes when two direct parents bring it with different declaration sets
        // (classes or traits, any accessor); one parent's get override over a stored field is not one.
        let prop = |n: &str| n.rsplit_once('$').map_or(n, |(p, _)| p).to_string();
        let mut by_parent: BTreeMap<String, BTreeMap<&String, BTreeSet<String>>> = BTreeMap::new();
        if self.hooks {
            for (name, v) in &contrib {
                for (via, o) in v {
                    let d = self.via_trait.get(o).unwrap_or(&o.0).clone();
                    by_parent
                        .entry(prop(name))
                        .or_default()
                        .entry(via)
                        .or_default()
                        .insert(d);
                }
            }
        }
        let clashes: BTreeSet<String> = by_parent
            .into_iter()
            .filter(|(_, per)| per.values().collect::<BTreeSet<_>>().len() > 1)
            .map(|(p, _)| p)
            .collect();
        // Finalize each inherited name: dedup by origin (diamond), else conflict.
        for (name, v) in contrib {
            if map.contains_key(&name) {
                continue;
            }
            // Two copies of one trait are one declaration, and the copy this class uses runs.
            let own = self.uses.get(c);
            let used = v
                .iter()
                .find(|(via, _)| own.is_some_and(|u| u.contains(via)))
                .map(|(_, o)| o.clone());
            let sources: BTreeSet<(&str, &str)> = v
                .iter()
                .map(|(_, (d, m))| (trait_source(d), m.as_str()))
                .collect();
            let several = sources.len() > 1;
            let distinct: BTreeSet<(String, String)> = v.into_iter().map(|(_, o)| o).collect();
            let clash = if self.hooks {
                clashes.contains(&prop(&name))
            } else {
                several
            };
            let first = distinct.into_iter().next();
            match used.filter(|_| !several).or(first) {
                None => {}
                Some(first) => {
                    if clash {
                        let span = self.spans.get(c).copied().unwrap_or(Span {
                            start: 0,
                            len: 0,
                            line: 1,
                            col: 1,
                        });
                        self.conflicts.push((c.to_string(), name.clone(), span));
                    }
                    if clash && self.hooks {
                        // Slot marker: no hook runs; a subclass sees `c` as one more declaration.
                        map.insert(name.clone(), (c.to_string(), name));
                    } else {
                        map.insert(name, first); // deterministic pick (sorted-first)
                    }
                }
            }
        }
        self.in_progress.remove(c);
        self.memo.insert(c.to_string(), map.clone());
        map
    }
}
