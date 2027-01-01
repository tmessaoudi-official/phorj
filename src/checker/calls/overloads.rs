//! Call checking — overload sets, method signatures, generic unification.

use super::*;
use std::borrow::Cow;

/// The type parameters a callee's signature names.
#[derive(Clone, Copy, Default)]
pub(in crate::checker) struct CalleeParams<'a> {
    /// Those it declares itself, in order.
    pub(in crate::checker) names: &'a [String],
    pub(in crate::checker) bounds: &'a [(String, String)],
    /// Those of the code around the call, which no argument binds: the receiver's type arguments brought them in.
    pub(in crate::checker) settled: &'a [String],
}

/// The type parameters the receiver's type arguments name.
pub(in crate::checker) fn settled(theta: &HashMap<String, Ty>) -> Vec<String> {
    let found = std::cell::RefCell::new(Vec::new());
    for ty in theta.values() {
        ty.any(&|t| {
            if let Ty::Param(p) = t {
                let mut found = found.borrow_mut();
                if !found.contains(p) {
                    found.push(p.clone());
                }
            }
            false
        });
    }
    found.into_inner()
}

/// What a method's own type parameter `p` is called in its signature as the receiver sees it: another name
/// where the code around has a `p` too. [`Ty`] prints it as written.
pub(in crate::checker) fn own_name<'a>(p: &'a str, settled: &[String]) -> Cow<'a, str> {
    match settled.iter().any(|s| s == p) {
        true => Cow::Owned(format!("{p}{}", crate::types::OWN_MARK)),
        false => Cow::Borrowed(p),
    }
}

impl Checker {
    /// Resolve a multi-overload free-function call (M-RT): the arguments' types choose one overload
    /// ([`Self::pick_member`]), whose checked exceptions are discharged here.
    pub(in crate::checker) fn check_overload_call(
        &mut self,
        name: &str,
        sigs: &[FnSig],
        args: &[crate::ast::Expr],
        span: Span,
        skip_throws: bool,
    ) -> Ty {
        let arg_tys: Vec<Ty> = args.iter().map(|a| self.check_expr(a)).collect();
        let sets: Vec<&[Ty]> = sigs.iter().map(|s| s.params.as_slice()).collect();
        let none = |got: &str| {
            (
                format!("no overload of `{name}` accepts arguments `({got})`"),
                "the argument types must match one overload's parameter types",
            )
        };
        let Some(i) = self.pick_at_call(name, &sets, &arg_tys, none, span) else {
            return Ty::Error;
        };
        for e in &sigs[i].throws {
            self.route_call_throw(skip_throws, name, e, span);
        }
        self.choose_function(name, &sigs[i], span);
        sigs[i].ret.clone()
    }

    /// Resolve a *method* call against its overload set `applied` (class type-parameters already
    /// substituted in each `(params, ret)`). One overload → the pre-overloading path, including a
    /// method-level generic (`check_generic_call`). Multiple → the arguments' types choose one
    /// ([`Self::pick_member`]).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::checker) fn check_method_sigs(
        &mut self,
        name: &str,
        applied: &[MethodSig],
        params_of: CalleeParams<'_>,
        callee: Option<&crate::ast::Expr>,
        args: &[crate::ast::Expr],
        tf: &[Ty],
        span: Span,
    ) -> Ty {
        // Batch C: a method call discharges its declared checked exceptions exactly like a free-fn
        // call (finding #3 — previously dropped, letting a `throws E` escape uncaught). The `?`
        // suppression flag is honored for symmetry, though method-`?` propagation is still the
        // documented `free_call_throws` deferral (a method throw must be caught in a `try`).
        let skip_throws = std::mem::take(&mut self.skip_throws_discharge);
        if let [sig] = applied {
            self.enforce_member_vis(sig.vis.clone(), name, span, false);
            self.choose_method(name, sig, 1, span);
            let params_of = CalleeParams {
                settled: &sig.settled,
                ..params_of
            };
            let MethodSig {
                params,
                ret,
                throws,
                defaults,
                param_names,
                ..
            } = sig;
            for e in throws.clone() {
                self.route_call_throw(skip_throws, name, &e, span);
            }
            // DEC-297: named args on a GENERIC method are rejected in v1 (inference + reorder combo) —
            // give the clean unsupported error, not the confusing MISPLACED a NamedArg would trigger
            // inside `check_generic_call`.
            if (params.iter().any(ty_has_param) || ty_has_param(ret))
                && crate::checker::calls::args::has_named_args(args)
            {
                self.err_coded(
                    span,
                    format!("`{name}`: named arguments are not supported on a generic method (v1)"),
                    "E-NAMED-ARG-UNSUPPORTED",
                    Some("call the generic method with positional arguments".into()),
                );
                return ret.clone();
            }
            return if params.iter().any(ty_has_param) || ty_has_param(ret) {
                // A generic method is single-overload, so its DEC-211 bounds (`bounds`, read by the
                // caller from the lone signature) are enforced exactly as a free function's are.
                // DEC-208 slice A: a generic method accepts turbofish (`obj.queryInto<User>()`),
                // consumed by `check_generic_call` to pre-seed the substitution.
                // DEC-249: a generic method may still have NON-generic defaulted trailing params
                // (`db.transaction(fn, int retries = 0)` — generic-typed defaults are rejected at
                // collection). Fill them BEFORE inference: append the default literals to the arg
                // list and record the full-arity rewrite so every backend sees full arity.
                let omitted = params.len().saturating_sub(args.len());
                let fillable = omitted > 0
                    && args.len() >= defaults.iter().take_while(|d| d.is_none()).count()
                    && defaults[args.len()..].iter().all(Option::is_some);
                if fillable {
                    let Some(fill) = self.filled(defaults[args.len()..].iter().flatten(), span)
                    else {
                        return ret.clone();
                    };
                    let mut full: Vec<crate::ast::Expr> = args.to_vec();
                    full.extend(fill.iter().cloned());
                    let ret_ty =
                        self.check_generic_call(name, params_of, params, ret, tf, &full, span);
                    match callee {
                        Some(c) => {
                            self.pending_fill = Some(fill);
                            self.record_pending_fill(c, args, span);
                        }
                        None => {
                            self.err_coded(
                                span,
                                format!("omitting defaulted arguments on a null-safe `?.{name}(…)` call is not supported yet"),
                                "E-DEFAULT-PARAM-CONTEXT",
                                Some("pass every argument explicitly on `?.` calls (a documented deferral)".into()),
                            );
                        }
                    }
                    return ret_ty;
                }
                self.check_generic_call(name, params_of, params, ret, tf, args, span)
            } else {
                self.reject_turbofish(tf, name, span);
                // DEC-297: a named/positional-mixed METHOD call is front-normalized to positional
                // (reorder + fill omitted defaults) and recorded as a REPLACE fill via `pending_named`,
                // so every backend sees a plain positional method call. Falls through to the
                // default/exact path when no arg is named. A `?.` call with named args is rejected
                // (no fill target) below via the same `None` guard that catches omitted defaults.
                if crate::checker::calls::args::has_named_args(args) {
                    // No param names available (e.g. an interface-typed receiver's flattened sig) →
                    // can't resolve slots; reject cleanly rather than mis-report unknown names.
                    if param_names.is_empty() {
                        self.err_coded(
                            span,
                            format!("`{name}`: named arguments are not supported here (no parameter names available) (v1)"),
                            "E-NAMED-ARG-UNSUPPORTED",
                            Some("call with positional arguments".into()),
                        );
                        return ret.clone();
                    }
                    if let Some(pos) =
                        self.normalize_named_args(name, param_names, defaults, args, span)
                    {
                        self.check_args(name, params, &pos, span);
                        match callee {
                            // Record the REPLACE fill against the method-call callee, so `rewrite_ufcs`
                            // splices the resolved form (DEC-643: positional, or slotted written order).
                            Some(c) => {
                                self.set_pending_named(args, pos, param_names);
                                self.record_pending_fill(c, args, span);
                            }
                            None => {
                                self.err_coded(
                                    span,
                                    format!("named arguments on a null-safe `?.{name}(…)` call are not supported yet"),
                                    "E-NAMED-ARG-UNSUPPORTED",
                                    Some("pass every argument positionally on `?.` calls".into()),
                                );
                            }
                        }
                    }
                    return ret.clone();
                }
                // DEC-249: a single-signature method call may omit trailing defaulted arguments —
                // the same `check_args_defaulted` + `pending_fill` machinery as free functions;
                // `record_pending_fill` rebuilds the full-arity call (applied by `rewrite_ufcs`),
                // so every backend sees full arity (byte-identity by construction).
                self.check_args_defaulted(name, params, defaults, args, span);
                match callee {
                    Some(c) => self.record_pending_fill(c, args, span),
                    None => {
                        // `?.` (no fill target): omitting defaulted args is a clean deferral —
                        // never leave a dangling `pending_fill` to leak into the next call.
                        if self.pending_fill.take().is_some() {
                            self.err_coded(
                                span,
                                format!("omitting defaulted arguments on a null-safe `?.{name}(…)` call is not supported yet"),
                                "E-DEFAULT-PARAM-CONTEXT",
                                Some("pass every argument explicitly on `?.` calls (a documented deferral)".into()),
                            );
                        }
                    }
                }
                ret.clone()
            };
        }
        // A multi-overload method set is monomorphic (overloaded generics are rejected at collection),
        // so it takes no turbofish (DEC-208 slice A).
        self.reject_turbofish(tf, name, span);
        // DEC-297: named args on an OVERLOADED method are rejected in v1 (slot resolution would have to
        // pick the overload first) — the clean unsupported error, not MISPLACED from the arg walk below.
        if crate::checker::calls::args::has_named_args(args) {
            self.err_coded(
                span,
                format!("`{name}`: named arguments are not supported on an overloaded method (v1)"),
                "E-NAMED-ARG-UNSUPPORTED",
                Some("call an overloaded method with positional arguments".into()),
            );
        }
        let arg_tys: Vec<Ty> = args.iter().map(|a| self.check_expr(a)).collect();
        let sets: Vec<&[Ty]> = applied.iter().map(|s| s.params.as_slice()).collect();
        let none = |got: &str| {
            (
                format!("no overload of method `{name}` accepts arguments `({got})`"),
                "the argument types must match one overload's parameter types",
            )
        };
        let Some(i) = self.pick_at_call(name, &sets, &arg_tys, none, span) else {
            return Ty::Error;
        };
        let sig = &applied[i];
        self.enforce_member_vis(sig.vis.clone(), name, span, false);
        for e in &sig.throws {
            self.route_call_throw(skip_throws, name, e, span);
        }
        self.choose_method(name, sig, applied.len(), span);
        sig.ret.clone()
    }

    /// Discharge one checked exception `e` a called function `name` may throw at a *bare* (non-`?`)
    /// call site: it must be caught by an enclosing `try`, else `E-CALL-UNHANDLED`. Propagation is
    /// the `?` path ([`Self::try_throws_propagate`]) — a bare call may not silently propagate.
    pub(in crate::checker) fn discharge_call_throw(&mut self, name: &str, e: &Ty, span: Span) {
        if self.covered_by_try(e) {
            return;
        }
        self.err_coded(
            span,
            format!("call to `{name}` can throw `{e}`, which is not handled here"),
            "E-CALL-UNHANDLED",
            Some(format!(
                "wrap the call in `try {{ … }} catch ({e} e) {{ … }}`, or propagate it with `?` and declare `throws {e}`"
            )),
        );
    }

    /// Check a call to a *generic* function (M-RT S7). Unifies each declared parameter type (which
    /// contains `Ty::Param` occurrences) against the inferred argument type to build a substitution
    /// `θ`, then applies `θ` to the declared return type. First-binding-wins, structural; `θ` lives
    /// only here and never touches the AST (the function's type params are erased separately, before
    /// any backend). A unification failure is a normal argument-type error.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::checker) fn check_generic_call(
        &mut self,
        name: &str,
        params_of: CalleeParams<'_>,
        params: &[Ty],
        ret: &Ty,
        turbofish: &[Ty],
        args: &[crate::ast::Expr],
        span: Span,
    ) -> Ty {
        if params.len() != args.len() {
            self.err(
                span,
                format!(
                    "`{name}` expects {} argument(s), found {}",
                    params.len(),
                    args.len()
                ),
            );
            for a in args {
                self.check_expr(a);
            }
            return Ty::Error;
        }
        let CalleeParams {
            names: type_params,
            bounds,
            settled,
        } = params_of;
        // What the receiver settled no argument binds: `this.put(1.5d)` in `Cell<T>` gives no `T` (DEC-914).
        let same = |p: &String| (p.clone(), Ty::Param(p.clone()));
        let mut theta: HashMap<String, Ty> = settled.iter().map(same).collect();
        // DEC-208 slice A: an explicit turbofish pre-seeds the substitution. Its arity must equal the
        // callee's declared type-parameter count (`E-TYPE-ARG-COUNT`); each `type_params[i]` binds to
        // `turbofish[i]`, and the unify loop below then verifies every value argument AGREES with the
        // seeded binding (a disagreement surfaces as the ordinary argument-type error). Empty in the
        // common inferred form, leaving the pure-inference path byte-identical.
        if !turbofish.is_empty() {
            if turbofish.len() != type_params.len() {
                self.err_coded(
                    span,
                    format!(
                        "`{name}` takes {} type argument(s), found {}",
                        type_params.len(),
                        turbofish.len()
                    ),
                    "E-TYPE-ARG-COUNT",
                    Some(format!(
                        "write {} explicit type argument(s) between `<` and `>`, or none to infer them",
                        type_params.len()
                    )),
                );
            } else {
                for (p, t) in type_params.iter().zip(turbofish) {
                    theta.insert(own_name(p, settled).into_owned(), t.clone());
                }
            }
        }
        let mut ok = true;
        let mut ats = Vec::with_capacity(args.len());
        for (i, (param, arg)) in params.iter().zip(args).enumerate() {
            let at = self.check_arg(arg, param);
            if !self.unify(param, &at, &mut theta) {
                ok = false;
                let want = apply_subst(param, &theta);
                self.err(
                    span,
                    format!("`{name}` argument {} expects `{want}`, found `{at}`", i + 1),
                );
            }
            ats.push(at);
        }
        if ok {
            ok = self.check_final_fit(params, &ats, &theta, span, |i, want, at| {
                format!("`{name}` argument {} expects `{want}`, found `{at}`", i + 1)
            });
        }
        if !ok {
            return Ty::Error;
        }
        let ret = apply_subst(ret, &theta);
        // The bounds name the callee's type parameters as it declares them.
        for p in type_params.iter().filter(|p| settled.contains(p)) {
            match theta.remove(&*own_name(p, settled)) {
                Some(is) => theta.insert(p.clone(), is),
                None => theta.remove(p),
            };
        }
        self.enforce_bounds(bounds, &theta, span);
        self.record_order_call(bounds, &theta, span);
        ret
    }

    /// A generic class or enum construction: check the type arguments it ends with (after inference
    /// and any expected-type fill) against the type's declared DEC-211 bounds.
    pub(in crate::checker) fn enforce_type_bounds(
        &mut self,
        ty: &str,
        type_params: &[String],
        inst_args: &[Ty],
        span: Span,
    ) {
        if let Some(bounds) = self.type_decl_bounds.get(ty).cloned() {
            let bound: HashMap<String, Ty> = type_params
                .iter()
                .cloned()
                .zip(inst_args.iter().cloned())
                .collect();
            self.enforce_bounds(&bounds, &bound, span);
            if self.classes.contains_key(ty) {
                self.record_order_call(&bounds, &bound, span); // an enum has no code to order with
            }
        }
    }

    /// DEC-211: enforce each type-parameter bound against the concrete type its call or construction
    /// bound it to (θ). This is the soundness guarantee behind the def-site's bounded-`T` member
    /// resolution: once `T` is fixed to a concrete `X`, `X` must implement the bound interface, so the
    /// bound's methods (resolved at the definition site) genuinely exist on `X` after erasure.
    pub(in crate::checker) fn enforce_bounds(
        &mut self,
        bounds: &[(String, String)],
        theta: &HashMap<String, Ty>,
        span: Span,
    ) {
        for (p, iface) in bounds {
            let iface = heir_bounds::written(iface);
            if let Some(concrete) = theta.get(p) {
                let p = dropped_params::declared_name(p);
                if self.enforce_known_bound(p, iface, concrete, span) {
                    continue;
                }
                if !self.satisfies_bound(concrete, iface) {
                    let verb = if self.traits.contains(iface) {
                        "use the trait"
                    } else {
                        "implement"
                    };
                    self.err_coded(
                        span,
                        format!(
                            "type argument `{concrete}` for `{p}` does not satisfy the bound `: {iface}`"
                        ),
                        "E-BOUND-NOT-SATISFIED",
                        Some(format!("`{concrete}` must {verb} `{iface}`")),
                    );
                }
            }
        }
    }
}
