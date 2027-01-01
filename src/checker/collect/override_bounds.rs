//! Collection pass: the bounds of a generic method against the ones of the method it overrides. A call
//! through the ancestor is checked against the ancestor's bounds and runs this body, so a bound the
//! ancestor lacks would let in a value the body cannot use (`a.name()` on an `int`, a sort of objects).

use super::*;

impl Checker {
    /// Reports `E-OVERRIDE-SIG` when `child` asks more of a type parameter than `parent` does; returns
    /// whether the pair is clean. The parameters are matched by position.
    pub(super) fn check_override_bounds(
        &mut self,
        name: &str,
        span: Span,
        anc: &str,
        child: &FnSig,
        parent: &FnSig,
    ) -> bool {
        let same_count = child.type_params.len() == parent.type_params.len();
        let bounds_of = |sig: &FnSig, at: usize| -> Vec<String> {
            let of = sig.type_params.get(at);
            let mine = sig.type_param_bounds.iter();
            let mine = mine.filter(|(p, b)| Some(p) == of && !key_carry::is_carried(b));
            mine.map(|(_, b)| b.clone()).collect()
        };
        for at in 0..child.type_params.len().max(parent.type_params.len()) {
            let (own, theirs) = (bounds_of(child, at), bounds_of(parent, at));
            // With another number of parameters nothing pairs them up by position: an interface bound
            // is judged by what a call through the ancestor puts in the parameter.
            let extra = own
                .iter()
                .find(|b| match same_count || self.is_known_bound(b) {
                    true => !self.bound_is_met_by(b, &theirs),
                    false => !self.bound_holds_from(&child.type_params[at], b, child, parent),
                });
            // An `Ordered` parameter is one more argument on the PHP leg: both sides or neither.
            let lost = theirs
                .iter()
                .find(|b| *b == "Ordered" && self.is_known_bound(b) && !own.contains(b));
            let (bound, sig, problem) = match (extra, lost) {
                (Some(b), _) => (b, child, "adds"),
                (None, Some(b)) => (b, parent, "drops"),
                (None, None) => continue,
            };
            let msg = format!(
                "method `{name}` overrides `{anc}`'s `{name}` but {problem} the bound `{}: {bound}`; a \
                 call through `{anc}` is checked against `{anc}`'s bounds and runs this body",
                sig.type_params[at]
            );
            self.err_coded(
                span,
                msg,
                "E-OVERRIDE-SIG",
                Some("write the same bound on both methods".into()),
            );
            return false;
        }
        true
    }

    /// Reports `E-OVERRIDE-SIG` when `class` has its method `name`, `child`, from a generic class that asks more of
    /// its type parameter than a call through `anc`, which knows nothing of the type it passes, is checked for;
    /// returns whether the pair is clean.
    pub(super) fn check_taken_bounds(
        &mut self,
        name: &str,
        span: Span,
        (class, anc): (&str, &str),
        child: &FnSig,
        parent: &FnSig,
    ) -> bool {
        let asked = self.taken_bounds(class, name, class);
        let checked = self.taken_bounds(anc, name, class);
        let asked = asked.iter().find(|(p, b)| {
            let mut pairs = child.params.iter().zip(&parent.params);
            !key_carry::is_carried(b)
                && pairs.any(|(have, want)| match self.given_to(p, have, want) {
                    Some(Ty::Param(q))
                        if dropped_params::dropped_in(&Ty::Param(q.clone())).is_some() =>
                    {
                        let theirs = checked.iter().filter(|(n, _)| *n == q);
                        let theirs: Vec<String> = theirs.map(|(_, b)| b.clone()).collect();
                        !self.bound_is_met_by(b, &theirs)
                    }
                    _ => false,
                })
        });
        let Some((p, bound)) = asked else {
            return true;
        };
        let p = dropped_params::declared_name(p);
        let msg = format!(
            "method `{name}` overrides `{anc}`'s `{name}` but adds the bound `{p}: {bound}`; a call through `{anc}` \
             is checked against `{anc}`'s bounds and runs this body"
        );
        self.err_coded(
            span,
            msg,
            "E-OVERRIDE-SIG",
            Some("write the same bound on the type parameters of both classes".into()),
        );
        false
    }

    /// Whether every value a call through `parent` puts in `child`'s type parameter `p` meets `bound`.
    fn bound_holds_from(&self, p: &str, bound: &str, child: &FnSig, parent: &FnSig) -> bool {
        let mut theta = HashMap::new();
        for (c, a) in child.params.iter().zip(&parent.params) {
            self.unify(c, a, &mut theta);
        }
        match theta.get(p) {
            // The ancestor's parameters say nothing of it.
            None | Some(Ty::Error) => true,
            Some(Ty::Param(q)) => {
                let theirs = parent.type_param_bounds.iter().filter(|(n, _)| n == q);
                let theirs: Vec<String> = theirs.map(|(_, b)| b.clone()).collect();
                self.bound_is_met_by(bound, &theirs)
            }
            Some(t) => self.ty_assignable(t, &Ty::Named(bound.to_string(), Vec::new())),
        }
    }

    /// Whether a type that meets one of `theirs` meets `bound` too.
    fn bound_is_met_by(&self, bound: &str, theirs: &[String]) -> bool {
        theirs.iter().any(|t| {
            let named = |b: &str| Ty::Named(b.to_string(), Vec::new());
            t == bound
                || (!self.traits.contains(bound)
                    && !self.traits.contains(t)
                    && self.ty_assignable(&named(t), &named(bound)))
        })
    }
}
