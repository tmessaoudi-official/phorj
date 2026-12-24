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
                Some(bound) => {
                    let ok = self.ty_assignable(a, bound) || self.ty_assignable(bound, a);
                    if ok && holds_wildcard_arg(bound) {
                        let filled = fill_wildcards(bound.clone(), a);
                        theta.insert(p.clone(), filled);
                    }
                    ok
                }
            },
            (Ty::List(d), Ty::List(a)) | (Ty::Set(d), Ty::Set(a)) => self.unify(d, a, theta),
            (Ty::FixedList(d, n), Ty::FixedList(a, m)) => n == m && self.unify(d, a, theta),
            (Ty::List(d), Ty::FixedList(a, _)) => self.unify(d, a, theta),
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
                    && dp
                        .iter()
                        .zip(ap)
                        .all(|(d, a)| self.unify_taken(d, a, theta))
                    && self.unify(dr, ar, theta)
            }
            // Two generic class instances with the same head — unify their arguments so a generic
            // function over a generic class (`function unwrap<T>(Box<T> b) -> T`) binds `T` from a
            // `Box<int>` argument (M-RT generics-all). Different heads fall through to assignability.
            (Ty::Named(dn, da), Ty::Named(an, aa)) if dn == an && da.len() == aa.len() => {
                da.iter().zip(aa).all(|(d, a)| self.unify(d, a, theta))
            }
            // A class instance where a generic interface is declared: the arguments the class
            // implements it with (`function first<T>(Source<T> s)` given a `Five implements Source<int>`).
            (Ty::Named(dn, da), Ty::Named(an, aa))
                if !da.is_empty() && dn != an && self.is_subtype(an, dn) =>
            {
                let have = self.iface_args_of(an, aa, dn).unwrap_or_default();
                have.len() == da.len() && da.iter().zip(&have).all(|(d, a)| self.unify(d, a, theta))
            }
            // A type parameter with a bound where a generic type is declared: the bound says what it
            // implements (`first(x)` with `U: Five`).
            (Ty::Named(..), Ty::Param(p)) if ty_has_param(declared) => {
                let mut bounds = self.active_type_param_bounds.iter();
                let bound = bounds.find(|(n, _)| n == p).map(|(_, b)| b.clone());
                bound.is_some_and(|b| self.unify(declared, &Ty::Named(b, Vec::new()), theta))
            }
            // `Source<T> & Named`: the argument meets every member. `Source<T> | string`: a member
            // without a type parameter takes the argument first, else the first member that solves it.
            // A union argument fits when each of its members does, an intersection when one does.
            (Ty::Intersection(ds), a) if ty_has_param(declared) => {
                ds.iter().all(|d| self.unify(d, a, theta))
            }
            (d, Ty::Union(parts)) if ty_has_param(d) => {
                parts.iter().all(|a| self.unify(d, a, theta))
            }
            (Ty::Union(ds), a) if ty_has_param(declared) => {
                let (open, plain): (Vec<_>, Vec<_>) = ds.iter().partition(|d| ty_has_param(d));
                plain.iter().any(|d| self.ty_assignable(a, d))
                    || (*a != Ty::Null && open.iter().any(|d| self.try_unify(d, a, theta)))
            }
            (d, Ty::Intersection(parts)) if ty_has_param(d) => {
                parts.iter().any(|a| self.try_unify(d, a, theta))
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

    /// [`Self::unify`], keeping no binding of an attempt that fails.
    fn try_unify(&self, declared: &Ty, actual: &Ty, theta: &mut HashMap<String, Ty>) -> bool {
        let mut attempt = theta.clone();
        let ok = self.unify(declared, actual, &mut attempt);
        if ok {
            *theta = attempt;
        }
        ok
    }

    /// [`Self::unify`] at a function type's parameter, where the direction turns: the function is
    /// given a `declared`, so it may name a type above it (`Named` for a `Five`), never one below.
    fn unify_taken(&self, declared: &Ty, actual: &Ty, theta: &mut HashMap<String, Ty>) -> bool {
        match (declared, actual) {
            (Ty::Named(dn, da), Ty::Named(an, aa)) if dn != an && !da.is_empty() => {
                let above = self.iface_args_of(dn, da, an).unwrap_or_default();
                self.is_subtype(dn, an)
                    && (aa.is_empty()
                        || above.len() == aa.len()
                            && above.iter().zip(aa).all(|(d, a)| self.unify(d, a, theta)))
            }
            _ => self.unify(declared, actual, theta),
        }
    }

    /// Does `actual` fit `declared` once `θ` is final (UNIFY-KEEPS-NARROW-BINDING)? [`Self::unify`]
    /// keeps a parameter's FIRST binding (DEC-053) and accepts a later occurrence related to it in
    /// either direction, comparing nested occurrences (a function parameter, a generic class argument)
    /// the same way, so `second(5, n)` with `int? n` and `apply(animal, (Dog d) => …)` checked clean
    /// and handed a `null` to an `int` or a `Cat` to a `Dog`. This re-check applies `ty_assignable`'s
    /// own variance to the final binding. A parameter `θ` does not bind, and the `Ty::Error` wildcard on
    /// either side (the unbound `E` of a lambda's `new Result.Success(x)`), fit anything in their own
    /// place and leave the rest of the type to be compared.
    pub(in crate::checker) fn fits_final(
        &self,
        declared: &Ty,
        actual: &Ty,
        theta: &HashMap<String, Ty>,
    ) -> bool {
        let want = subst_or(declared, theta, &|_| Ty::Error);
        let got = self.widen_open(actual, settle(actual, &want), &want);
        self.ty_assignable(&got, &settle(&want, &got))
    }

    /// `got`, the settled `actual`, with the arguments of a value fresh from an enum constructor widened to
    /// what `want` asks: `new Result.Success(4)` has no error type yet, so nothing says it is a `Result<int, …>`
    /// rather than a `Result<int?, …>`, and a payload is only read. Not where a payload could be handed a
    /// value of the wider type (a function's parameter, an object's field). The fresh value may sit in a
    /// list, a map, a tuple or another payload: all of them are values too.
    fn widen_open(&self, actual: &Ty, got: Ty, want: &Ty) -> Ty {
        let all = |open: &[Ty], got: Vec<Ty>, want: &[Ty]| -> Vec<Ty> {
            let parts = open.iter().zip(got).zip(want);
            parts.map(|((a, g), w)| self.widen_open(a, g, w)).collect()
        };
        match (actual, got, want) {
            (Ty::Named(n, open), Ty::Named(_, args), Ty::Named(m, wanted))
                if n == m && args.len() == wanted.len() && open.len() == wanted.len() =>
            {
                let fresh = open.contains(&Ty::Error);
                let args = open.iter().zip(args).zip(wanted).enumerate();
                let args = args.map(|(i, ((a, g), w))| {
                    if !self.payloads_only_read(n, i) {
                        return g;
                    }
                    let g = self.widen_open(a, g, w);
                    if fresh && self.ty_assignable(&g, w) {
                        w.clone()
                    } else {
                        g
                    }
                });
                Ty::Named(n.clone(), args.collect())
            }
            (Ty::List(a), Ty::List(g), Ty::List(w)) => {
                Ty::List(Box::new(self.widen_open(a, *g, w)))
            }
            (Ty::FixedList(a, _), Ty::FixedList(g, n), Ty::List(w) | Ty::FixedList(w, _)) => {
                Ty::FixedList(Box::new(self.widen_open(a, *g, w)), n)
            }
            (Ty::Map(_, a), Ty::Map(k, g), Ty::Map(_, w)) => {
                Ty::Map(k, Box::new(self.widen_open(a, *g, w)))
            }
            (Ty::Tuple(a, _), Ty::Tuple(g, names), Ty::Tuple(w, _))
                if a.len() == g.len() && g.len() == w.len() =>
            {
                Ty::Tuple(all(a, g, w), names)
            }
            (Ty::Optional(a), Ty::Optional(g), Ty::Optional(w)) => {
                Ty::Optional(Box::new(self.widen_open(a, *g, w)))
            }
            (a, g, Ty::Optional(w)) => self.widen_open(a, g, w),
            (Ty::Function(_, a, _), Ty::Function(ps, g, es), Ty::Function(_, w, _)) => {
                Ty::Function(ps, Box::new(self.widen_open(a, *g, w)), es)
            }
            (_, g, _) => g,
        }
    }

    /// Whether `name` is an enum whose payloads hold its type parameter `i` as a value only. What a payload
    /// that is an enum itself does with the parameter is what that enum does with its own: `enum R<T, E> {
    /// B(Box<E> b), Rec(R<E, T> r) }` reaches a `Box<T>` through `Rec`.
    fn payloads_only_read(&self, name: &str, i: usize) -> bool {
        self.enum_only_reads(name, i, &mut Vec::new())
    }

    /// `asked` holds the parameters on the way here: one that comes back adds nothing new.
    fn enum_only_reads(&self, name: &str, i: usize, asked: &mut Vec<(String, usize)>) -> bool {
        let Some(e) = self.enums.get(name) else {
            return false;
        };
        let Some(param) = e.type_params.get(i) else {
            return false;
        };
        if asked.iter().any(|(n, at)| n == name && *at == i) {
            return true;
        }
        asked.push((name.to_string(), i));
        let gone = HashMap::from([(param.clone(), Ty::Error)]);
        let mut payloads = e.variants.values().flatten();
        payloads.all(|t| self.only_reads(t, &gone, asked))
    }

    /// Whether type `t` holds the parameter `gone` names as a value only, or not at all.
    fn only_reads(
        &self,
        t: &Ty,
        gone: &HashMap<String, Ty>,
        asked: &mut Vec<(String, usize)>,
    ) -> bool {
        if apply_subst(t, gone) == *t {
            return true;
        }
        match t {
            Ty::Param(_) => true,
            Ty::Optional(t) | Ty::List(t) | Ty::FixedList(t, _) | Ty::Set(t) => {
                self.only_reads(t, gone, asked)
            }
            Ty::Map(k, v) => self.only_reads(k, gone, asked) && self.only_reads(v, gone, asked),
            Ty::Tuple(ts, _) | Ty::Union(ts) => ts.iter().all(|t| self.only_reads(t, gone, asked)),
            Ty::Named(n, ts) => ts.iter().enumerate().all(|(at, t)| {
                apply_subst(t, gone) == *t
                    || (self.enum_only_reads(n, at, asked) && self.only_reads(t, gone, asked))
            }),
            _ => false,
        }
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

/// `t` with each wildcard replaced by what `like` has in the same place, looking through a `?`, a union or
/// an intersection that only one of the two has. The result still differs from `like` wherever the two name
/// different types.
fn settle(t: &Ty, like: &Ty) -> Ty {
    let boxed = |t: &Ty, l: &Ty| Box::new(settle(t, l));
    let all = |ts: &[Ty], ls: &[Ty]| -> Vec<Ty> {
        if ts.len() == ls.len() {
            ts.iter().zip(ls).map(|(t, l)| settle(t, l)).collect()
        } else {
            ts.to_vec()
        }
    };
    match (t, like) {
        (Ty::Error, l) => l.clone(),
        (Ty::Optional(t), Ty::Optional(l)) => Ty::Optional(boxed(t, l)),
        (Ty::Optional(t), l) => Ty::Optional(boxed(t, l)),
        (t, Ty::Optional(l)) => settle(t, l),
        (Ty::Union(ts), l) => Ty::union_of(ts.iter().map(|t| settle(t, l)).collect()),
        (Ty::Intersection(ts), l) => Ty::intersection_of(ts.iter().map(|t| settle(t, l)).collect()),
        (t, Ty::Union(ls) | Ty::Intersection(ls)) => {
            let head = |l: &&Ty| match (t, l) {
                (Ty::Named(a, _), Ty::Named(b, _)) => a == b,
                (t, l) => std::mem::discriminant(t) == std::mem::discriminant(*l),
            };
            ls.iter()
                .find(head)
                .map_or_else(|| t.clone(), |l| settle(t, l))
        }
        (Ty::Named(n, ts), Ty::Named(m, ls)) if n == m => Ty::Named(n.clone(), all(ts, ls)),
        (Ty::Tuple(ts, names), Ty::Tuple(ls, _)) => Ty::Tuple(all(ts, ls), names.clone()),
        (Ty::List(t), Ty::List(l) | Ty::FixedList(l, _)) => Ty::List(boxed(t, l)),
        (Ty::FixedList(t, n), Ty::List(l) | Ty::FixedList(l, _)) => Ty::FixedList(boxed(t, l), *n),
        (Ty::Set(t), Ty::Set(l)) => Ty::Set(boxed(t, l)),
        (Ty::Map(k, v), Ty::Map(lk, lv)) => Ty::Map(boxed(k, lk), boxed(v, lv)),
        (Ty::Function(ps, r, es), Ty::Function(lp, lr, _)) => {
            Ty::Function(all(ps, lp), boxed(r, lr), es.clone())
        }
        (t, _) => t.clone(),
    }
}
