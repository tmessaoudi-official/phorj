//! Method-call dispatch — the `Ty::Intersection` receiver arm of `check_method_call`.

use super::overloads::CalleeParams;
use super::*;

impl Checker {
    /// Dispatch `object.name(args)` when the receiver is an intersection `Ty::Intersection(members)`
    /// (M-RT S5, DEC-245) — extracted from `check_method_call`. Collects `name`'s signatures from
    /// EVERY member (interfaces + the lone class) into one merged OVERLOAD SET, enforces visibility on
    /// the declaring class member, then dispatches through the DEC-058 overload machinery. Returns the
    /// FINAL type: the tail results are `opt_wrap`ped under a `?.` call (`safe`), while the UFCS
    /// fallback early-`return`s raw (its null-safety is already applied by `try_ufcs` via `ufcs_nav`) —
    /// byte-identical to the pre-split control flow.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::checker) fn dispatch_intersection_call(
        &mut self,
        object: &crate::ast::Expr,
        members: Vec<Ty>,
        name: &str,
        args: &[crate::ast::Expr],
        tf: &[Ty],
        fill_callee: Option<&crate::ast::Expr>,
        safe: bool,
        span: Span,
        ufcs_nav: UfcsNav,
    ) -> Ty {
        // An interface of the intersection answers first: its methods are the ones everyone sees.
        let class = members.iter().find_map(|m| match m {
            Ty::Named(n, _) if self.classes.contains_key(n) => Some(n.clone()),
            _ => None,
        });
        let promised = members.iter().any(|m| {
            matches!(m, Ty::Named(n, _) if self.interfaces.contains_key(n)
                && self.iface_method_sig(n, name).is_some())
        });
        let key = class
            .filter(|_| !promised)
            .map(|c| self.member_key(MemberKind::Method, &c, name, span));
        let name = key.as_deref().unwrap_or(name);
        // Member access over an intersection (M-RT S5, DEC-245): collect `name`'s
        // signatures from EVERY member (interfaces + the lone class) into one merged
        // OVERLOAD SET — identical signatures dedupe, distinct parameter lists coexist
        // and dispatch through the DEC-058 overload machinery (`check_method_sigs`
        // multi-arm); the uninhabitable same-params/different-return combo was rejected
        // at the type site (`E-INTERSECT-SIG`, narrowed). None → E-INTERSECT-NO-MEMBER.
        // The value is a concrete instance underneath, so dispatch stays polymorphic at
        // runtime — no Op change.
        let mut found: Option<Vec<MethodSig>> = None;
        // DEC-208 slice A: ordered type-parameter names of the resolved member method (for
        // turbofish seeding). Only a lone class-method signature contributes any.
        let (mut found_tps, mut found_bounds): (Vec<String>, Vec<(String, String)>) =
            (Vec::new(), Vec::new());
        for m in &members {
            if let Ty::Named(mn, margs) = m {
                let theta = self.class_subst(mn, margs);
                let sig = self.member_sigs(mn, name, &theta);
                if let Some(sigs) = sig {
                    if found.is_none() {
                        // Turbofish seeding stays first-declarer (a generic member method
                        // is single-overload by collection, so the merge can't grow it).
                        (found_tps, found_bounds) = self
                            .classes
                            .get(mn)
                            .and_then(|info| info.methods.get(name))
                            .filter(|v| v.len() == 1)
                            .map(|v| (v[0].type_params.clone(), v[0].type_param_bounds.clone()))
                            .unwrap_or_default();
                    }
                    let set = found.get_or_insert_with(Vec::new);
                    for s in sigs {
                        // Merge identical signatures; the FIRST occurrence wins. DEC-251(c): it takes
                        // the class's visibility, whichever member it was found on, so an interface
                        // declaring the name never opens a private or protected method.
                        match set
                            .iter_mut()
                            .find(|o| o.params == s.params && o.ret == s.ret)
                        {
                            Some(o) => o.vis = o.vis.take().or(s.vis),
                            None => set.push(s),
                        }
                    }
                }
            }
        }
        let ret = match found {
            Some(applied) => self.check_method_sigs(
                name,
                &applied,
                CalleeParams {
                    names: &found_tps,
                    bounds: &found_bounds,
                    ..CalleeParams::default()
                },
                fill_callee,
                args,
                tf,
                span,
            ),
            None => {
                self.reject_turbofish(tf, name, span);
                if let Some(ret) = self.try_ufcs(
                    object,
                    &Ty::Intersection(members.clone()),
                    name,
                    args,
                    span,
                    ufcs_nav,
                ) {
                    return ret;
                }
                for a in args {
                    self.check_expr(a);
                }
                self.err_coded(
                    span,
                    format!(
                        "no member of `{}` has method `{name}`",
                        Ty::Intersection(members)
                    ),
                    "E-INTERSECT-NO-MEMBER",
                    None,
                )
            }
        };
        if safe {
            Self::opt_wrap(ret)
        } else {
            ret
        }
    }
}
