//! PHP transpiler — override signatures PHP can check while it declares a class (VARIANCE-FORWARD-CLASS).
//!
//! PHP compares an overriding method's signature with the overridden one when it declares the class,
//! and stops with `Could not check compatibility` when that needs a class the file declares later.
//! `B::make(): C` over `A::make(): A` with `C extends B` has no order that works: `C` needs `B`
//! declared first. For such an override the emitted return type is the overridden method's (DEC-605),
//! which the checker proved wider; a parameter the override widened takes the overridden parameter's
//! type as an extra union member, which its own type already covers. Every other override keeps the
//! signature the program wrote.

use super::empty_value::{holds_empty, is_named};
use super::variance_types::{alternatives, names_of};
use super::*;
use crate::token::Span;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

/// A type and the name of one of its methods.
pub(super) type Method = (String, String);

/// The span of a type built here: nothing reports on it.
pub(super) const NO_SPAN: Span = Span {
    start: 0,
    len: 0,
    line: 0,
    col: 0,
};

/// What the override check reads: where each type is emitted, and each method's first signature.
#[derive(Default)]
pub(super) struct Variance {
    /// Type name → its place in the emitted file.
    pub(super) pos: HashMap<String, usize>,
    traits: HashSet<String>,
    /// `(type, method)` → its return type and parameter types (none for an overload set, whose
    /// dispatcher takes any arguments).
    pub(super) sigs: HashMap<(String, String), (Option<Type>, Vec<Type>)>,
    /// Type → the types that name it as a parent, an interface or a trait.
    pub(super) users: HashMap<String, Vec<String>>,
    /// The second name a class's `rename P.m as n` gives a method → the method it runs. PHP checks a
    /// class's `n` like a method written there, with the signature of the one it runs.
    pub(super) renamed: BTreeMap<Method, Method>,
    /// The parameters whose emitted type is being worked out: two classes can rename each other's.
    busy: RefCell<HashSet<Method>>,
    /// Those worked out, as `(type, method#place)`.
    params: RefCell<HashMap<Method, Type>>,
    /// What each method returns in PHP (`settle_rets`), and whether that is worked out.
    pub(super) rets: RefCell<HashMap<Method, Option<Type>>>,
    pub(super) settled: Cell<bool>,
    /// The methods a class compares with one it inherits instead: `C.n` where `D extends B, C` says
    /// `use B.n;`, with `C` below `B`.
    pub(super) beside: RefCell<HashSet<Method>>,
}

impl Transpiler {
    /// Record `owner.f`'s signature for the overrides of it.
    pub(super) fn record_variance_sig(&mut self, owner: &str, f: &FunctionDecl) {
        self.variance
            .sigs
            .entry((owner.to_string(), f.name.clone()))
            .and_modify(|s| s.1.clear())
            .or_insert_with(|| {
                let params = f.params.iter().map(|p| p.ty.clone()).collect();
                (f.ret.clone(), params)
            });
    }

    /// Record the second names `rename` clauses give.
    pub(super) fn record_renames(&mut self, program: &Program) {
        let origins = self.method_origins(program);
        for item in &program.items {
            let Item::Class(c) = item else { continue };
            for r in &c.resolutions {
                if let crate::ast::Resolution::Rename { as_name, .. } = r {
                    let key = (c.name.clone(), as_name.clone());
                    if let Some(runs) = origins.get(&key) {
                        self.variance.renamed.insert(key, runs.clone());
                    }
                }
            }
        }
    }

    /// Record the order the types of this file are emitted in.
    pub(super) fn record_emit_order<'i>(&mut self, items: impl Iterator<Item = &'i Item>) {
        self.variance.pos.clear();
        self.variance.settled.set(false);
        self.variance.params.borrow_mut().clear();
        for (i, item) in items.enumerate() {
            let name = match item {
                Item::Class(c) if !c.foreign => &c.name,
                Item::Interface(d) => &d.name,
                Item::Trait(t) => {
                    self.variance.traits.insert(t.name.clone());
                    &t.name
                }
                Item::Enum(e) => &e.name,
                Item::Class(_)
                | Item::Function(_)
                | Item::Import { .. }
                | Item::TypeAlias { .. }
                | Item::Test { .. } => continue,
            };
            self.variance.pos.insert(name.clone(), i);
        }
        let mut users: HashMap<String, Vec<String>> = HashMap::new();
        for t in self.variance.pos.keys() {
            for s in self.supers_of(t) {
                users.entry(s).or_default().push(t.clone());
            }
        }
        users.values_mut().for_each(|v| v.sort());
        self.variance.users = users;
    }

    /// Whether `name` is a type emitted after place `at`.
    pub(super) fn is_later(&self, name: &str, at: usize) -> bool {
        self.variance.pos.get(name).is_some_and(|&p| p > at)
    }

    /// Whether PHP, declaring the type at place `at`, needs a class it has not declared yet to see
    /// that `sub` fits `sup`. A name written on both sides fits without a lookup, and one of an
    /// intersection is enough: `X & Y` fits `Y` whatever `X` is.
    pub(super) fn check_needs_later_type(&self, sub: &Type, sup: &Type, at: usize) -> bool {
        let wide = self.emit_type(sup);
        if wide == "mixed" || wide == self.emit_type(sub) {
            return false;
        }
        let known = alternatives(sup);
        let written = |way: &Vec<&str>| known.iter().any(|up| up.iter().all(|p| way.contains(p)));
        let subs = alternatives(sub);
        let mut unknown = subs.iter().filter(|way| !written(way));
        unknown.any(|way| way.iter().any(|n| self.is_later(n, at)))
    }

    pub(super) fn declares_method(&self, t: &str, name: &str) -> bool {
        let key = (t.to_string(), name.to_string());
        self.variance.sigs.contains_key(&key) || self.variance.renamed.contains_key(&key)
    }

    /// The types whose declaration makes PHP check `owner`'s method `name`: `owner` itself, and each
    /// type that inherits or composes it without another method of that name in between.
    fn override_check_sites(&self, owner: &str, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = vec![owner.to_string()];
        let own = (owner.to_string(), name.to_string());
        let own = self.variance.renamed.get(&own).cloned().unwrap_or(own);
        while let Some(t) = stack.pop() {
            if !seen.insert(t.clone()) {
                continue;
            }
            // A class that runs another method of the name compares that one.
            let origins = self.origins.get();
            let runs = origins.and_then(|o| o.get(&(t.clone(), name.to_string())));
            if t != owner && runs.is_some_and(|m| *m != own) {
                continue;
            }
            let from_other_trait = |s: &String| {
                s != owner && self.variance.traits.contains(s) && self.declares_method(s, name)
            };
            let picked = || {
                let runs = self.origins.get().and_then(|o| {
                    o.get(&(t.clone(), name.to_string()))
                        .map(|(d, m)| d == owner && m == name)
                });
                runs == Some(true)
            };
            if t != owner
                && (self.declares_method(&t, name)
                    || (self.supers_of(&t).iter().any(from_other_trait) && !picked()))
            {
                continue;
            }
            if !self.variance.traits.contains(&t) {
                out.push(t.clone());
            }
            stack.extend(self.variance.users.get(&t).into_iter().flatten().cloned());
        }
        out
    }

    /// The nearest types above `t` that declare `name`, `owner` left out. A trait `t` composes itself
    /// is not checked against `t`'s own method; one an ancestor composes is that ancestor's method.
    fn overridden_owners(
        &self,
        t: &str,
        name: &str,
        owner: &str,
        top: bool,
        seen: &mut HashSet<String>,
        out: &mut Vec<String>,
    ) {
        for s in self.supers_of(t) {
            if s == owner || (top && self.variance.traits.contains(&s)) {
                continue;
            }
            if self.declares_method(&s, name) {
                let private = self.method_vis.get(&s).and_then(|m| m.get(name)) == Some(&2);
                if !private && !out.contains(&s) {
                    out.push(s);
                }
            } else if seen.insert(s.clone()) {
                self.overridden_owners(&s, name, owner, false, seen, out);
            }
        }
    }

    /// `ret`, what `owner.name` returns, as PHP can check it against what the types above say.
    pub(super) fn checked_ret(&self, owner: &str, name: &str, ret: &Option<Type>) -> Option<Type> {
        let ret = &self.written_out(owner, name, ret);
        let own = ret.clone();
        let Some(ty) = ret.as_ref().filter(|t| !is_named(t, "void")) else {
            // Called through the overridden method, its result is the `empty` value.
            let gives_empty =
                |(_, up): &(usize, Method)| self.said_ret(up).is_some_and(|t| holds_empty(&t));
            let empty = || Type::Named {
                name: "empty".into(),
                args: Vec::new(),
                span: NO_SPAN,
            };
            return if self.checked_pairs(owner, name).iter().any(gives_empty) {
                Some(empty())
            } else {
                own
            };
        };
        // Every type that extends, implements or composes `owner` comes after it, so only a name
        // later than `owner` can matter.
        let at = self.variance.pos.get(owner).copied();
        if !at.is_some_and(|at| names_of(ty).iter().any(|n| self.is_later(n, at))) {
            return own;
        }
        let mut needed = false;
        let mut wider: Vec<Type> = Vec::new();
        let mut sites: Vec<usize> = Vec::new();
        for (site, up) in self.checked_pairs(owner, name) {
            let over = self.said_ret(&up);
            let Some(over) = over.filter(|o| self.emit_type(o) != "mixed") else {
                continue;
            };
            needed = needed || self.check_needs_later_type(ty, &over, site);
            wider.push(over);
            sites.push(site);
        }
        if !needed {
            return own;
        }
        let known = |t: &&Type| {
            let mut all = wider.iter().zip(&sites);
            all.all(|(over, &site)| !self.check_needs_later_type(t, over, site))
        };
        // The narrowest may name a type PHP cannot compare with the others either.
        let least = self.narrowest(ty, &wider);
        if least.as_ref().filter(known).is_none() {
            let known: Vec<Type> = wider.iter().filter(known).cloned().collect();
            if !known.is_empty() {
                return self.narrowest(ty, &known).or(least).or(own);
            }
        }
        least.or(own)
    }

    /// The type parameter `i` of the method `name` carries in PHP.
    pub(super) fn php_method_param(
        &self,
        owner: Option<&str>,
        name: &str,
        i: usize,
        ty: &Type,
    ) -> Type {
        let Some(owner) = owner.filter(|o| self.declares_method(o, name)) else {
            return ty.clone();
        };
        let mut members: Vec<Type> = vec![ty.clone()];
        let key = (owner.to_string(), format!("{name}#{i}"));
        if self.variance.busy.borrow_mut().insert(key.clone()) {
            for (site, up) in self.checked_pairs(owner, name) {
                let sig = self.variance.sigs.get(&up);
                let Some(p) = sig.and_then(|(_, ps)| ps.get(i)) else {
                    continue;
                };
                if self.emit_type(p) == "mixed" && self.emit_type(ty) != "mixed" {
                    self.variance.busy.borrow_mut().remove(&key);
                    return p.clone(); // PHP takes nothing narrower than `mixed` here
                }
                if self.check_needs_later_type(p, ty, site) {
                    let above = (up.0.clone(), format!("{}#{i}", up.1));
                    let known = self.variance.params.borrow().get(&above).cloned();
                    let said = known.unwrap_or_else(|| {
                        let said = self.php_method_param(Some(&up.0), &up.1, i, p);
                        self.variance
                            .params
                            .borrow_mut()
                            .insert(above, said.clone());
                        said
                    });
                    members.push(said);
                }
            }
            self.variance.busy.borrow_mut().remove(&key);
        }
        if members.len() == 1 {
            return ty.clone();
        }
        let mut flat: Vec<Type> = Vec::new();
        for m in members {
            match m {
                Type::Union(ms, _) => flat.extend(ms),
                other => flat.push(other),
            }
        }
        Type::Union(flat, NO_SPAN)
    }

    /// Each check PHP makes of `owner`'s method `name`, under a second name too: the place it makes it
    /// at, and the method it compares with.
    pub(super) fn checked_pairs(&self, owner: &str, name: &str) -> Vec<(usize, Method)> {
        let own = (owner.to_string(), name.to_string());
        let again = self
            .variance
            .renamed
            .iter()
            .filter(|(_, runs)| **runs == own);
        let mut out = Vec::new();
        for (class, called) in std::iter::once(&own).chain(again.map(|(key, _)| key)) {
            for site in self.override_check_sites(class, called) {
                let Some(&at) = self.variance.pos.get(&site) else {
                    continue;
                };
                let mut above = Vec::new();
                let mut seen = HashSet::new();
                self.overridden_owners(&site, called, class, true, &mut seen, &mut above);
                for s in above {
                    let key = (s, called.clone());
                    let up = self.variance.renamed.get(&key).cloned().unwrap_or(key);
                    if up != own {
                        out.push((at, up));
                    }
                }
            }
        }
        out
    }
}
