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
use super::*;
use crate::token::Span;

/// The span of a type built here: nothing reports on it.
const NO_SPAN: Span = Span {
    start: 0,
    len: 0,
    line: 0,
    col: 0,
};

/// What the override check reads: where each type is emitted, and each method's first signature.
#[derive(Default)]
pub(super) struct Variance {
    /// Type name → its place in the emitted file.
    pos: HashMap<String, usize>,
    traits: HashSet<String>,
    /// `(type, method)` → its return type and parameter types (none for an overload set, whose
    /// dispatcher takes any arguments).
    sigs: HashMap<(String, String), (Option<Type>, Vec<Type>)>,
    /// Type → the types that name it as a parent, an interface or a trait.
    users: HashMap<String, Vec<String>>,
}

/// The names of a type PHP writes as a name or a union of names; none for one it sees as `mixed`,
/// `array` or `\Closure`.
fn names_of(t: &Type) -> Vec<&str> {
    match t {
        Type::Named { name, .. } => vec![name],
        Type::Union(ms, _) | Type::Intersection(ms, _) => ms.iter().flat_map(names_of).collect(),
        // Only a nullable union is written out (`emit_type`).
        Type::Optional { inner, .. } if matches!(**inner, Type::Union(..)) => names_of(inner),
        Type::Optional { .. }
        | Type::Infer(_)
        | Type::Function { .. }
        | Type::FixedList { .. }
        | Type::Tuple(..)
        | Type::Erased(..) => Vec::new(),
    }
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

    /// Record the order the types of this file are emitted in.
    pub(super) fn record_emit_order<'i>(&mut self, items: impl Iterator<Item = &'i Item>) {
        self.variance.pos.clear();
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
    fn is_later(&self, name: &str, at: usize) -> bool {
        self.variance.pos.get(name).is_some_and(|&p| p > at)
    }

    /// Whether PHP, declaring the type at place `at`, needs a class it has not declared yet to see
    /// that `sub` fits `sup`. A name written on both sides fits without a lookup.
    fn check_needs_later_type(&self, sub: &Type, sup: &Type, at: usize) -> bool {
        let wide = self.emit_type(sup);
        if wide == "mixed" || wide == self.emit_type(sub) {
            return false;
        }
        let known = names_of(sup);
        let subs = names_of(sub);
        let mut unknown = subs.iter().filter(|n| !known.contains(n));
        unknown.any(|n| self.is_later(n, at))
    }

    fn declares_method(&self, t: &str, name: &str) -> bool {
        let key = (t.to_string(), name.to_string());
        self.variance.sigs.contains_key(&key)
    }

    /// The types whose declaration makes PHP check `owner`'s method `name`: `owner` itself, and each
    /// type that inherits or composes it without another method of that name in between.
    fn override_check_sites(&self, owner: &str, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = vec![owner.to_string()];
        while let Some(t) = stack.pop() {
            if !seen.insert(t.clone()) {
                continue;
            }
            let from_other_trait = |s: &String| {
                s != owner && self.variance.traits.contains(s) && self.declares_method(s, name)
            };
            if t != owner
                && (self.declares_method(&t, name)
                    || self.supers_of(&t).iter().any(from_other_trait))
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
            } else {
                self.overridden_owners(&s, name, owner, false, out);
            }
        }
    }

    /// The return type the method `name` of the type being emitted (`cur_class`, or an interface)
    /// carries in PHP.
    pub(super) fn php_method_ret(
        &self,
        owner: Option<&str>,
        name: &str,
        ret: &Option<Type>,
    ) -> Option<Type> {
        let own = ret.clone();
        let Some(owner) = owner else {
            return own;
        };
        let Some(ty) = ret.as_ref().filter(|t| !is_named(t, "void")) else {
            // Called through the overridden method, its result is the `empty` value.
            let gives_empty = |(_, s): &(usize, String)| {
                let sig = self.variance.sigs.get(&(s.clone(), name.to_string()));
                sig.and_then(|(r, _)| self.php_method_ret(Some(s), name, r))
                    .is_some_and(|t| holds_empty(&t))
            };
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
        for (site, s) in self.checked_pairs(owner, name) {
            let sig = self.variance.sigs.get(&(s.clone(), name.to_string()));
            let over = sig.and_then(|(r, _)| self.php_method_ret(Some(&s), name, r));
            let Some(over) = over.filter(|o| self.emit_type(o) != "mixed") else {
                continue;
            };
            needed = needed || self.check_needs_later_type(ty, &over, site);
            wider.push(over);
        }
        if !needed {
            return own;
        }
        // The narrowest of the overridden types; unrelated ones meet in an intersection.
        let covered = |i: usize| {
            wider.iter().enumerate().any(|(j, u)| {
                let t = &wider[i];
                i != j && self.type_fits(u, t) && (!self.type_fits(t, u) || j < i)
            })
        };
        let mut least: Vec<Type> = (0..wider.len())
            .filter(|&i| !covered(i))
            .map(|i| wider[i].clone())
            .collect();
        if least.len() > 1 && least.iter().all(|t| matches!(t, Type::Named { .. })) {
            return Some(Type::Intersection(least, NO_SPAN));
        }
        // Unrelated unions have no one PHP spelling: the written type stays, and PHP refuses the file.
        if least.len() == 1 {
            least.pop()
        } else {
            own
        }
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
        for (site, s) in self.checked_pairs(owner, name) {
            let sig = self.variance.sigs.get(&(s.clone(), name.to_string()));
            let Some(p) = sig.and_then(|(_, ps)| ps.get(i)) else {
                continue;
            };
            if self.check_needs_later_type(p, ty, site) {
                members.push(self.php_method_param(Some(&s), name, i, p));
            }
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

    /// Each check PHP makes of `owner`'s method `name`: the place it makes it at, and the type whose
    /// method it compares with.
    fn checked_pairs(&self, owner: &str, name: &str) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for site in self.override_check_sites(owner, name) {
            if let Some(&at) = self.variance.pos.get(&site) {
                let mut above = Vec::new();
                self.overridden_owners(&site, name, owner, true, &mut above);
                out.extend(above.into_iter().map(|s| (at, s)));
            }
        }
        out
    }

    /// Whether every value of `sub` is one of `sup`, for the shapes an override's return can take.
    fn type_fits(&self, sub: &Type, sup: &Type) -> bool {
        let (subs, sups) = (names_of(sub), names_of(sup));
        let nullable = |t: &Type| matches!(t, Type::Optional { .. });
        let fits = |a: &&str| sups.iter().any(|b| a == b || self.is_below(a, b));
        (!nullable(sub) || nullable(sup) || sups.contains(&"null"))
            && !subs.is_empty()
            && subs.iter().all(fits)
    }

    /// Whether type `a` has `b` above it.
    fn is_below(&self, a: &str, b: &str) -> bool {
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = self.supers_of(a);
        while let Some(t) = stack.pop() {
            if t == b {
                return true;
            }
            if seen.insert(t.clone()) {
                stack.extend(self.supers_of(&t));
            }
        }
        false
    }
}
