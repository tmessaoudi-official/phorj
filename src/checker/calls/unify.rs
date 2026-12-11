//! Type unification for generic calls — matching a declared parameter type against an argument
//! type to solve the call's type parameters.
//!
//! Split out of `overloads.rs` (Invariant 13): unification is the shared subroutine the overload
//! and generic-call paths both call, not part of either one's dispatch logic.

use super::*;

impl Checker {
    /// Structural unification of a declared type (possibly containing `Ty::Param`) against a concrete
    /// argument type, accumulating bindings in `θ`. Returns false on a mismatch. A parameter binds
    /// the first concrete type it meets; a later occurrence must be *consistent* (assignable either
    /// way, so subtyping is tolerated). A non-parameter position falls back to ordinary
    /// assignability. `Ty::Error` (poison) unifies with anything (M-RT S7). Consistency is not
    /// soundness: every caller re-checks each argument with [`Self::fits_final`] once `θ` is final.
    pub(in crate::checker) fn unify(
        &self,
        declared: &Ty,
        actual: &Ty,
        theta: &mut HashMap<String, Ty>,
    ) -> bool {
        if matches!(declared, Ty::Error) || matches!(actual, Ty::Error) {
            return true;
        }
        match (declared, actual) {
            (Ty::Param(p), a) => match theta.get(p) {
                None => {
                    theta.insert(p.clone(), a.clone());
                    true
                }
                Some(bound) => self.ty_assignable(a, bound) || self.ty_assignable(bound, a),
            },
            (Ty::List(d), Ty::List(a)) | (Ty::Set(d), Ty::Set(a)) => self.unify(d, a, theta),
            (Ty::Optional(d), Ty::Optional(a)) => self.unify(d, a, theta),
            // A non-null, non-optional argument against an `Optional(T)` parameter binds `T` from the
            // inner type — `Option.ofNullable(42)` infers `T = int` (an `int` IS assignable to `int?`,
            // so this just aligns `unify` with the existing `(other, Optional(t))` assignability rule).
            // A bare `null` is deliberately excluded: it cannot determine `T` (falls through to plain
            // assignability — `null` is assignable to any optional, but binds nothing).
            (Ty::Optional(d), a) if !matches!(a, Ty::Null) => self.unify(d, a, theta),
            (Ty::Map(dk, dv), Ty::Map(ak, av)) => {
                self.unify(dk, ak, theta) && self.unify(dv, av, theta)
            }
            // Unify params + ret only; the `throws` sets (DEC-222) are not a unification position (no
            // native carries a throwing function param, and a throws set has no positional arity to
            // bind against) — a type param appearing solely in a throws position is not inferred.
            (Ty::Function(dp, dr, _), Ty::Function(ap, ar, _)) => {
                dp.len() == ap.len()
                    && dp.iter().zip(ap).all(|(d, a)| self.unify(d, a, theta))
                    && self.unify(dr, ar, theta)
            }
            // Two generic class instances with the same head — unify their arguments so a generic
            // function over a generic class (`function unwrap<T>(Box<T> b) -> T`) binds `T` from a
            // `Box<int>` argument (M-RT generics-all). Different heads fall through to assignability.
            (Ty::Named(dn, da), Ty::Named(an, aa)) if dn == an && da.len() == aa.len() => {
                da.iter().zip(aa).all(|(d, a)| self.unify(d, a, theta))
            }
            // Same-arity tuples unify element-wise (DEC-288) — a generic `f<A, B>((A, B) p)` binds
            // `A`/`B` from an `(int, string)` argument.
            // DEC-504: labels are PART of the type, so a labelled tuple unifies only with an
            // identically-labelled one — `(a: int, b: int)` and `(c: int, d: int)` are distinct.
            (Ty::Tuple(dts, dl), Ty::Tuple(ats, al)) if dts.len() == ats.len() && dl == al => {
                dts.iter().zip(ats).all(|(d, a)| self.unify(d, a, theta))
            }
            // No type parameter at this position — ordinary assignability (actual → declared).
            (d, a) => self.ty_assignable(a, d),
        }
    }

    /// Does `actual` fit `declared` once `θ` is final (UNIFY-KEEPS-NARROW-BINDING)? [`Self::unify`]
    /// keeps a parameter's FIRST binding (DEC-053) and accepts a later occurrence related to it in
    /// either direction, comparing nested occurrences (a function parameter, a generic class argument)
    /// the same way, so `second(5, n)` with `int? n` and `apply(animal, (Dog d) => …)` checked clean
    /// and handed a `null` to an `int` or a `Cat` to a `Dog`. This re-check applies `ty_assignable`'s
    /// own variance to the final binding. A position whose type still names an unbound parameter, or
    /// either side holding the `Ty::Error` wildcard `unify` lets match anything (the unbound `E` of a
    /// lambda's `new Result.Success(x)`), is not decided by `θ` and passes.
    pub(in crate::checker) fn fits_final(
        &self,
        declared: &Ty,
        actual: &Ty,
        theta: &HashMap<String, Ty>,
    ) -> bool {
        let want = apply_subst(declared, theta);
        ty_has_param(&want)
            || ty_has_error(&want)
            || ty_has_error(actual)
            || self.ty_assignable(actual, &want)
    }

    /// Report every argument that does not fit its parameter once `θ` is final
    /// ([`Self::fits_final`]); `msg` words the error from the argument index, the wanted and the found
    /// type. Returns whether all fit.
    pub(in crate::checker) fn check_final_fit(
        &mut self,
        params: &[Ty],
        ats: &[Ty],
        theta: &HashMap<String, Ty>,
        span: Span,
        msg: impl Fn(usize, &Ty, &Ty) -> String,
    ) -> bool {
        let mut ok = true;
        for (i, (param, at)) in params.iter().zip(ats).enumerate() {
            if !self.fits_final(param, at, theta) {
                ok = false;
                let want = apply_subst(param, theta);
                self.err(span, msg(i, &want, at));
            }
        }
        ok
    }
}

/// Does `ty` hold the `Ty::Error` wildcard anywhere? Exhaustive over `Ty`, so a new container cannot
/// fall through unnoticed (the catch-all in `ty_has_param` misses `FixedList`, review F14).
fn ty_has_error(ty: &Ty) -> bool {
    match ty {
        Ty::Error => true,
        Ty::List(e) | Ty::Set(e) | Ty::Optional(e) | Ty::FixedList(e, _) => ty_has_error(e),
        Ty::Map(k, v) => ty_has_error(k) || ty_has_error(v),
        Ty::Function(ps, r, es) => {
            ps.iter().any(ty_has_error) || ty_has_error(r) || es.iter().any(ty_has_error)
        }
        Ty::Named(_, ts) | Ty::Tuple(ts, _) | Ty::Union(ts) | Ty::Intersection(ts) => {
            ts.iter().any(ty_has_error)
        }
        Ty::Int
        | Ty::Float
        | Ty::Decimal
        | Ty::Bool
        | Ty::String
        | Ty::Bytes
        | Ty::Html
        | Ty::Attr
        | Ty::Void
        | Ty::Empty
        | Ty::Never
        | Ty::Null
        | Ty::Param(_) => false,
    }
}
