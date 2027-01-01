//! Collection pass — comparing an override's signature with the overridden one
//! (OVERRIDE-ARITY-UNCHECKED, DEC-251(a)). Split from `overrides.rs` (Invariant 13): that file
//! walks the classes and their ancestors, this one decides whether one pair of overload sets fits.

use super::*;
use crate::checker::dropped_params::unnamed;

impl Checker {
    /// Checks `child` (the overriding overload set, of `class`) against `parent` (the overridden one, declared
    /// on `anc`); returns whether the pair is clean. One non-generic signature on each side keeps the
    /// specific DEC-251(a) diagnostics (return, arity, each parameter); an overloaded or generic pair
    /// requires each parent overload to be answered by some child overload ([`Self::sig_answers`])
    /// that returns what the parent promises ([`Self::ret_fits`]).
    pub(super) fn check_override_sig(
        &mut self,
        name: &str,
        span: Span,
        (class, anc): (&str, &str),
        child: &[FnSig],
        parent: &[FnSig],
    ) -> bool {
        // DEC-676 (RETURN-OVERLOAD-OVERRIDE-BYPASSED): a return-overload set is dispatched by the
        // return its call site selects, under one mangled name per member; a plain method by its
        // name alone. So neither stands in for the other across an override: a call through `anc`
        // reached `anc`'s own body on every leg instead of this one.
        let (ro_child, ro_parent) = (is_return_overloaded(child), is_return_overloaded(parent));
        if ro_child != ro_parent {
            let (here, there) = if ro_child {
                ("is", "is not")
            } else {
                ("is not", "is")
            };
            self.err_coded(
                span,
                format!(
                    "method `{name}` {here} return-overloaded here but `{anc}`'s `{name}` {there}; a \
                     call through `{anc}` would not reach this body"
                ),
                "E-OVERRIDE-SIG",
                Some(format!(
                    "declare `{name}` the same way on both sides, or give the return-overloaded set \
                     another name"
                )),
            );
            return false;
        }
        if !self.check_override_throws(name, span, anc, child, parent) {
            return false;
        }
        for p in parent {
            let answering = child.iter().filter(|c| self.sig_answers(c, p));
            let answering: Vec<&FnSig> = answering.collect();
            if !answering.is_empty() {
                // The body it runs is told nothing of what such a call passes.
                self.note_loose(anc, name, p.params.iter());
            }
            for c in answering {
                if !self.check_taken_bounds(name, span, (class, anc), c, p) {
                    return false;
                }
            }
        }
        if let ([cs], [ps]) = (child, parent) {
            if cs.type_params.is_empty() && ps.type_params.is_empty() {
                return self.check_simple_override(name, span, anc, cs, ps);
            }
            if !self.check_override_bounds(name, span, anc, cs, ps) {
                return false;
            }
        }
        let mut clean = true;
        for p in parent {
            let answering: Vec<&FnSig> = child.iter().filter(|c| self.sig_answers(c, p)).collect();
            // An answering overload must return what the parent promises. Parameter overloads share
            // one return type, so one answering overload stands for all; a return-overloaded set
            // (same parameters, different returns) dispatches by the return the call site selects, so
            // one answering overload with a fitting return is enough there.
            if !answering.is_empty() && !answering.iter().any(|c| self.ret_fits(c, p)) {
                let c = answering[0];
                clean = false;
                let (cr, pr) = (&c.ret, &p.ret);
                self.err_coded(
                    span,
                    format!(
                        "method `{name}` overrides `{anc}`'s `{name}` but returns `{cr}`, which is \
                         not assignable to the overridden return type `{pr}`"
                    ),
                    "E-OVERRIDE-SIG",
                    Some(unnamed(anc, std::slice::from_ref(pr)).unwrap_or_else(|| {
                        format!("make `{name}`'s return type `{pr}` or a subtype of it")
                    })),
                );
                continue;
            }
            if !answering.is_empty() {
                // DEC-824: one of them must be the one a call through the parent runs.
                if !ro_child && self.best_answer(child, p).is_none() {
                    clean = false;
                    let show = |s: &FnSig| {
                        let types: Vec<String> = s.params.iter().map(|t| t.to_string()).collect();
                        format!("{name}({})", types.join(", "))
                    };
                    let both: Vec<String> =
                        answering.iter().map(|c| format!("`{}`", show(c))).collect();
                    self.err_coded(
                        span,
                        format!(
                            "a call of `{anc}`'s `{}` fits {} here, and none of them is more specific",
                            show(p),
                            both.join(" and ")
                        ),
                        "E-OVERRIDE-SIG",
                        Some(format!("add an overload `{}`", show(p))),
                    );
                }
                continue;
            }
            clean = false;
            let shown: Vec<String> = p.params.iter().map(|t| t.to_string()).collect();
            self.err_coded(
                span,
                format!(
                    "method `{name}` overrides `{anc}`'s `{name}({})`, but no overload of `{name}` \
                     here takes {} parameter(s) that accept those types; a call through `{anc}` \
                     dispatches here",
                    shown.join(", "),
                    p.params.len()
                ),
                "E-OVERRIDE-SIG",
                Some(unnamed(anc, &p.params).unwrap_or_else(|| {
                    let shown = shown.join(", ");
                    format!("add an overload `{name}({shown})` (or wider parameter types)")
                })),
            );
        }
        clean
    }

    /// DEC-676: a class's return-overload set named `mname` against interface `iface`'s single
    /// method of that name: a call through `iface` is dispatched by name and would not reach the set.
    pub(super) fn err_return_overload_implements(
        &mut self,
        class: &str,
        mname: &str,
        iface: &str,
        span: Span,
    ) {
        self.err_coded(
            span,
            format!(
                "class `{class}` method `{mname}` is return-overloaded, but interface `{iface}` \
                 declares it once; a call through `{iface}` would not reach it"
            ),
            "E-OVERRIDE-SIG",
            Some(format!(
                "declare one `{mname}` for `{iface}`, or give the return-overloaded set another name"
            )),
        );
    }

    /// The overload of `child` that a call checked against the parent's `p` runs: the most specific
    /// that answers it. `None` when none does, or when no single one is the most specific.
    pub(super) fn best_answer<'s>(&self, child: &'s [FnSig], p: &FnSig) -> Option<&'s FnSig> {
        use crate::checker::calls::select::Pick;
        let answering: Vec<&FnSig> = child.iter().filter(|c| self.sig_answers(c, p)).collect();
        if answering.len() < 2 || is_return_overloaded(child) {
            return answering.first().copied();
        }
        let sets: Vec<&[Ty]> = answering.iter().map(|c| c.params.as_slice()).collect();
        match self.pick_member(&sets, &p.params) {
            Pick::One(i) => Some(answering[i]),
            Pick::None | Pick::Tie(_) => None,
        }
    }

    /// Whether child overload `c` accepts every call parent overload `p` accepts: the same arity, and
    /// at each position the parent's parameter type flows into the child's. With as many type
    /// parameters on each side, the child's are matched to the parent's by position (as
    /// [`Self::ret_fits`] does), so `m<U>(List<U>)` does not answer `m<T>(T)` while `m<U>(U)` does;
    /// otherwise the child's own type parameters accept anything (`Ty::Error`, the assignability
    /// wildcard, stands in for them). A type already reported as an error answers anything, so one
    /// mistake gives one diagnostic.
    pub(super) fn sig_answers(&self, c: &FnSig, p: &FnSig) -> bool {
        if c.params.len() != p.params.len() {
            return false;
        }
        let map: HashMap<String, Ty> = if c.type_params.len() == p.type_params.len() {
            c.type_params
                .iter()
                .cloned()
                .zip(p.type_params.iter().map(|t| Ty::Param(t.clone())))
                .collect()
        } else {
            c.type_params
                .iter()
                .map(|t| (t.clone(), Ty::Error))
                .collect()
        };
        c.params.iter().zip(&p.params).all(|(cp, pp)| {
            ty_has_error(pp) || ty_has_error(cp) || self.ty_assignable(pp, &apply_subst(cp, &map))
        })
    }

    /// Return covariance for an overloaded or generic pair. The child's method type parameters are
    /// matched to the parent's by position (`m<U>(U) -> U` overrides `m<T>(T) -> T`); a child type
    /// parameter with no counterpart stays a parameter, which no concrete parent return accepts (a
    /// conservative refusal: such a child may return whatever it was given).
    fn ret_fits(&self, c: &FnSig, p: &FnSig) -> bool {
        if ty_has_error(&c.ret) || ty_has_error(&p.ret) {
            return true;
        }
        let rename: HashMap<String, Ty> = if c.type_params.len() == p.type_params.len() {
            c.type_params
                .iter()
                .cloned()
                .zip(p.type_params.iter().map(|t| Ty::Param(t.clone())))
                .collect()
        } else if dropped_params::dropped_in(&p.ret).is_some() {
            // No signature here can name that type: one that takes any stands for it where it is given it.
            let mut map = HashMap::new();
            let mut each = c.params.iter().zip(&p.params);
            match each.all(|(cp, pp)| self.unify(cp, pp, &mut map)) {
                true => map,
                false => HashMap::new(),
            }
        } else {
            HashMap::new()
        };
        self.ty_assignable(&apply_subst(&c.ret, &rename), &p.ret)
    }

    /// One non-generic signature on each side: DEC-251(a) return covariance, the same arity, and
    /// parameter contravariance. Returns whether the pair is clean.
    fn check_simple_override(
        &mut self,
        name: &str,
        span: Span,
        anc: &str,
        child_sig: &FnSig,
        parent_sig: &FnSig,
    ) -> bool {
        let mut clean = true;
        // M-DX S1 (soundness hole B): an override's return type must be a subtype of the overridden
        // one (covariance). A wider/unrelated return used to type-check clean, then store a
        // wrong-typed value on the Rust backends — and *fatal* in transpiled PHP (`Sub::k(): string`
        // vs `Base::k(): int`).
        let (child_ret, parent_ret) = (&child_sig.ret, &parent_sig.ret);
        if !self.ty_assignable(child_ret, parent_ret) {
            clean = false;
            self.err_coded(
                span,
                format!(
                    "method `{name}` overrides `{anc}`'s `{name}` but returns `{child_ret}`, which is \
                     not assignable to the overridden return type `{parent_ret}`"
                ),
                "E-OVERRIDE-SIG",
                Some(unnamed(anc, std::slice::from_ref(parent_ret)).unwrap_or_else(|| {
                    format!("make `{name}`'s return type `{parent_ret}` or a subtype of it")
                })),
            );
        }
        // OVERRIDE-ARITY-UNCHECKED: a call through the ancestor passes exactly its arity (defaults
        // are filled from the static receiver's signature, so a defaulted extra parameter here is
        // never passed either). PHP's own rule, which admits extra defaulted parameters, is PENDING
        // as DEC-665.
        let (have, want) = (child_sig.params.len(), parent_sig.params.len());
        if have != want {
            self.err_coded(
                span,
                format!(
                    "method `{name}` overrides `{anc}`'s `{name}` but takes {have} parameter(s) where \
                     the overridden method takes {want}; a call through `{anc}` passes {want} \
                     argument(s)"
                ),
                "E-OVERRIDE-SIG",
                Some(format!(
                    "give `{name}` the overridden {want} parameter(s), or give the new form another name"
                )),
            );
            return false;
        }
        // DEC-251(a): parameter types are CONTRAVARIANT — an override may WIDEN a parameter (accept a
        // supertype) but NARROWING it is unsound and *transpile-fatal* (PHP "Declaration must be
        // compatible"). The sound, PHP-compatible rule (META-7: Kotlin/C# invariant, PHP
        // contravariant): the parent's param type must be assignable TO the child's at each position.
        for (i, (cp, pp)) in child_sig
            .params
            .iter()
            .zip(parent_sig.params.iter())
            .enumerate()
        {
            if !self.ty_assignable(pp, cp) {
                clean = false;
                self.err_coded(
                    span,
                    format!(
                        "method `{name}` overrides `{anc}`'s `{name}` but narrows parameter {} to \
                         `{cp}`, which the overridden parameter type `{pp}` is not assignable to \
                         (parameters are contravariant — a narrower parameter is unsound and fatal \
                         in transpiled PHP)",
                        i + 1
                    ),
                    "E-OVERRIDE-SIG",
                    Some(unnamed(anc, std::slice::from_ref(pp)).unwrap_or_else(|| {
                        format!(
                            "make parameter {}'s type `{pp}` or a supertype of it",
                            i + 1
                        )
                    })),
                );
            }
        }
        clean
    }
}

/// A return-overload set (M-RT S2.2): two or more signatures with the same parameters and pairwise
/// distinct returns, the rule `finalize_method_overloads` mangles by.
pub(super) fn is_return_overloaded(set: &[FnSig]) -> bool {
    set.len() >= 2
        && set.iter().all(|s| s.params == set[0].params)
        && set
            .iter()
            .enumerate()
            .all(|(i, s)| set[..i].iter().all(|t| t.ret != s.ret))
}
