//! Collection pass — interface flattening and the nominal subtype / assignability oracle. Split from
//! `inherit.rs` (Invariant 13), which keeps the member merging.

use super::*;

/// The parameters and the return type of each method of an interface.
type IfaceMethods = HashMap<String, (Vec<Ty>, Ty)>;

impl Checker {
    /// True if `name`'s `extends` chain reaches `name` again (a cycle). Visited-guarded.
    pub(in crate::checker) fn iface_in_cycle(
        &self,
        name: &str,
        stack: &mut std::collections::BTreeSet<String>,
    ) -> bool {
        fn walk(
            this: &Checker,
            cur: &str,
            target: &str,
            seen: &mut std::collections::BTreeSet<String>,
        ) -> bool {
            let Some(info) = this.interfaces.get(cur) else {
                return false;
            };
            for parent in &info.extends {
                if parent == target {
                    return true;
                }
                if seen.insert(parent.clone()) && walk(this, parent, target, seen) {
                    return true;
                }
            }
            false
        }
        walk(self, name, name, stack)
    }

    /// An interface's flattened method set: its own methods plus every (transitive) parent's,
    /// the child's signature winning on a name clash. Cycle-guarded.
    pub(in crate::checker) fn iface_flat_methods(
        &self,
        name: &str,
    ) -> Vec<(String, (Vec<Ty>, Ty))> {
        let methods = self.iface_collect_methods(name, &mut HashMap::new());
        let mut out: Vec<_> = methods.into_iter().collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// [`Self::iface_flat_methods`], unsorted. `done` holds what each interface was found to have; one
    /// still being walked has nothing, which ends a cycle.
    fn iface_collect_methods(
        &self,
        name: &str,
        done: &mut HashMap<String, IfaceMethods>,
    ) -> IfaceMethods {
        if let Some(methods) = done.get(name) {
            return methods.clone();
        }
        done.insert(name.to_string(), HashMap::new());
        let Some(info) = self.interfaces.get(name) else {
            return HashMap::new();
        };
        let known = |p: &str| info.type_params.iter().any(|own| own == p);
        let mut acc = IfaceMethods::new();
        for parent in &info.extends {
            for (m, (mut params, mut ret)) in self.iface_collect_methods(parent, done) {
                // A parent's type parameter this one does not declare is a type nobody knows. Where one
                // way up says so and another does not, a call may come by either.
                let old = acc.get(&m);
                if old.is_some_and(|(ps, r)| {
                    ps.iter()
                        .chain([r])
                        .any(|t| dropped_params::dropped_in(t).is_some())
                }) {
                    continue;
                }
                for ty in params.iter_mut().chain([&mut ret]) {
                    *ty = dropped_params::drop_in(ty, &known);
                }
                acc.insert(m, (params, ret));
            }
        }
        // Its own signature wins over its parents'.
        for (m, sig) in &info.methods {
            acc.insert(m.clone(), (sig.params.clone(), sig.ret.clone()));
        }
        done.insert(name.to_string(), acc.clone());
        acc
    }

    /// A class method conforms to an interface signature when arities match and each parameter type
    /// and the return type are equal (exact — no variance this slice, matching `assignable`'s
    /// function rule).
    /// `have` is the class's overload set for the method name (M-RT overloading): conformance holds
    /// when *any* overload matches the interface signature exactly.
    pub(in crate::checker) fn sig_conforms(&self, have: &[FnSig], want: &(Vec<Ty>, Ty)) -> bool {
        have.iter().any(|h| Self::one_sig_conforms(h, want))
    }

    /// Whether ONE overload matches the interface signature exactly — extracted from
    /// [`Self::sig_conforms`] so DEC-379's conformance check can ask *which* overload matches, not just
    /// whether any does. Single-sourced deliberately: two copies of this predicate could drift, and the
    /// visibility rule would then enforce against a different overload than the one conformance blessed.
    pub(in crate::checker) fn one_sig_conforms(h: &FnSig, want: &(Vec<Ty>, Ty)) -> bool {
        // A type parameter of its own takes what the interface knows nothing of.
        let own = |p: &str| !h.type_params.iter().any(|own| own == p);
        let same = |a: &Ty, b: &Ty| a == b || dropped_params::drop_in(a, &own) == *b;
        h.params.len() == want.0.len()
            && h.params.iter().zip(&want.0).all(|(a, b)| same(a, b))
            && (same(&h.ret, &want.1)
                || want
                    .0
                    .iter()
                    .all(|p| dropped_params::dropped_in(p).is_none())
                    && dropped_params::gives(&h.ret, &want.1))
    }

    /// Nominal subtyping for assignability and `instanceof`: `a` is a subtype of `b` when they are
    /// equal, when class `a` implements interface `b` (transitively, via [`Self::class_implements`]),
    /// when class `a` extends class `b` (transitively, via [`Self::class_supertypes`] — M-RT S6), or
    /// when interface `a` extends interface `b` (transitively).
    pub(in crate::checker) fn is_subtype(&self, a: &str, b: &str) -> bool {
        if a == b {
            return true;
        }
        if self
            .class_implements
            .get(a)
            .is_some_and(|ifaces| ifaces.iter().any(|i| i == b))
        {
            return true;
        }
        // class `a` extends class `b` transitively (M-RT S6)?
        if self
            .class_supertypes
            .get(a)
            .is_some_and(|sup| sup.iter().any(|s| s == b))
        {
            return true;
        }
        // interface `a` extends `b` transitively?
        if self.interfaces.contains_key(a) {
            let mut seen = std::collections::BTreeSet::new();
            return self.iface_in_cycle_to(a, b, &mut seen);
        }
        false
    }

    pub(in crate::checker) fn iface_in_cycle_to(
        &self,
        cur: &str,
        target: &str,
        seen: &mut std::collections::BTreeSet<String>,
    ) -> bool {
        let Some(info) = self.interfaces.get(cur) else {
            return false;
        };
        for parent in &info.extends {
            if parent == target {
                return true;
            }
            if seen.insert(parent.clone()) && self.iface_in_cycle_to(parent, target, seen) {
                return true;
            }
        }
        false
    }

    /// The type arguments class `class<cargs>` implements the generic interface `iface` with, its own
    /// or those of the ancestor that implements it. `None` when nothing says them: `extends` names a
    /// generic parent without arguments, so what reaches `iface` through one is of no known type.
    pub(in crate::checker) fn iface_args_of(
        &self,
        class: &str,
        cargs: &[Ty],
        iface: &str,
    ) -> Option<Vec<Ty>> {
        let ci = self.classes.get(class)?;
        if let Some(args) = ci.iface_args.get(iface) {
            let theta: HashMap<String, Ty> = ci
                .type_params
                .iter()
                .cloned()
                .zip(cargs.iter().cloned())
                .collect();
            let subst = |a| crate::checker::common::apply_subst(a, &theta);
            return Some(args.iter().map(subst).collect());
        }
        let ancestors = self.class_supertypes.get(class)?;
        ancestors.iter().find_map(|a| {
            let up = self.classes.get(a)?;
            let args = up.iface_args.get(iface)?;
            let open: HashMap<String, Ty> = up
                .type_params
                .iter()
                .map(|p| (p.clone(), Ty::Void))
                .collect();
            let known = |t: &Ty| crate::checker::common::apply_subst(t, &open) == *t;
            args.iter().all(known).then(|| args.clone())
        })
    }

    /// Records the arguments each class gives the generic interfaces it implements (`Ints` →
    /// `Producer<int>`), for every assignability question the later passes ask. A wrong count is
    /// left to [`Self::check_class_conformance`].
    pub(in crate::checker) fn record_iface_args(&mut self, program: &crate::ast::Program) {
        for item in &program.items {
            let crate::ast::Item::Class(c) = item else {
                continue;
            };
            for (iface, args) in c.implements.iter().zip(&c.implements_args) {
                let arity = self
                    .interfaces
                    .get(iface)
                    .map_or(0, |i| i.type_params.len());
                if arity == 0 || arity != args.len() {
                    continue;
                }
                self.active_type_params = c.type_params.clone();
                let args: Vec<Ty> = args.iter().map(|t| self.resolve_type(t)).collect();
                self.active_type_params.clear();
                if let Some(ci) = self.classes.get_mut(&c.name) {
                    ci.iface_args.insert(iface.clone(), args);
                }
            }
        }
    }

    /// Context-aware assignability: [`Ty::assignable`] plus this checker's nominal subtyping.
    pub(in crate::checker) fn ty_assignable(&self, from: &Ty, to: &Ty) -> bool {
        Ty::assignable_with(from, to, &|a, b| self.named_subtype(a, b))
    }

    /// The nominal edge [`Ty::assignable_with`] asks for, at any depth of `?`, `|` and `&`.
    fn named_subtype(&self, from: &Ty, to: &Ty) -> bool {
        // DEC-211: a BOUNDED type parameter is assignable to its bound interface (and anything the
        // bound is assignable to) — so `T` where `T: Comparable` satisfies a `Comparable` parameter.
        if let Ty::Param(p) = from {
            let mut bounds = self.active_type_param_bounds.iter();
            return bounds
                .find(|(n, _)| n == p)
                .is_some_and(|(_, b)| self.ty_assignable(&Ty::Named(b.clone(), Vec::new()), to));
        }
        let (Ty::Named(fc, fargs), Ty::Named(tn, targs)) = (from, to) else {
            return false;
        };
        if !self.is_subtype(fc, tn) {
            return false;
        }
        // DEC-257 generic interfaces: a class instance flowing into a PARAMETERIZED type (`Ints` →
        // `Producer<int>`) must match the arguments its class implements the interface with. Invariant
        // per argument (`Ty::Error` is the wildcard, as for same-head generics).
        if targs.is_empty() || fc == tn {
            return true;
        }
        let have = self.iface_args_of(fc, fargs, tn).unwrap_or_default();
        have.len() == targs.len()
            && have
                .iter()
                .zip(targs)
                .all(|(h, t)| h == t || *h == Ty::Error || *t == Ty::Error)
    }

    /// Whether `concrete` satisfies the DEC-211 bound `bound`. An interface bound is nominal
    /// assignability. A trait bound (DEC-211 admits one) cannot be: a trait is not a type, so it holds
    /// when the class or one of its ancestors `use`s the trait, or when `concrete` is a type parameter
    /// bounded by the same trait (TRAIT-BOUND-REFUSES-USER).
    pub(in crate::checker) fn satisfies_bound(&self, concrete: &Ty, bound: &str) -> bool {
        if !self.traits.contains(bound) {
            return self.ty_assignable(concrete, &Ty::Named(bound.to_string(), Vec::new()));
        }
        match concrete {
            Ty::Named(c, _) => {
                let uses = self.trait_users.get(bound).is_some_and(|users| {
                    users.iter().any(|u| {
                        u == c
                            || self
                                .class_supertypes
                                .get(c)
                                .is_some_and(|sup| sup.contains(u))
                    })
                });
                // The bounded body calls the trait's public methods as public, so a class that
                // narrows one (`private function speak()` beside `use Speaks;`) does not meet the
                // bound, as an interface implemented privately is refused (DEC-251(c);
                // TRAIT-BOUND-PRIVATE-OVERRIDE).
                uses && self.keeps_trait_publics(c, bound)
            }
            Ty::Param(p) => self
                .active_type_param_bounds
                .iter()
                .any(|(n, b)| n == p && b == bound),
            Ty::Error => true,
            _ => false,
        }
    }

    /// Whether every public method of trait `t` is still public on class `c`.
    fn keeps_trait_publics(&self, c: &str, t: &str) -> bool {
        let (Some(ti), Some(ci)) = (self.classes.get(t), self.classes.get(c)) else {
            return true;
        };
        ti.method_vis
            .iter()
            .filter(|(_, (v, _))| *v == MemberVis::Public)
            .all(|(m, _)| {
                ci.method_vis
                    .get(m)
                    .is_none_or(|(v, _)| *v == MemberVis::Public)
            })
    }
}
