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
            let extra = own.iter().find(|b| {
                // With another number of parameters nothing pairs them up; an interface bound is left
                // to `sig_answers`, which lets the child's parameters accept anything.
                (same_count || self.is_known_bound(b)) && !self.bound_is_met_by(b, &theirs)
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
