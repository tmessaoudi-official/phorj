//! Call checking — overload sets, method signatures, generic unification.

use super::*;

/// A resolved method-overload signature for call checking (Batch C): `(params, ret, throws)`, with
/// the class type-argument substitution already applied. The `throws` set is discharged at the call
/// site exactly like a free-function call.
// (params, ret, throws, defaults, param_names) — `param_names` (DEC-297) resolves named method args.
pub(in crate::checker) type MethodSig = (
    Vec<Ty>,
    Ty,
    Vec<Ty>,
    Vec<Option<crate::ast::Expr>>,
    Vec<String>,
);

impl Checker {
    /// Resolve a multi-overload free-function call (M-RT). Evaluates the argument types, selects the
    /// statically-matching overloads (arity + assignability), reports `E-OVERLOAD-NO-MATCH` when none
    /// match, discharges the union of the matching overloads' checked exceptions, and returns the
    /// shared return type (all overloads share it by `E-OVERLOAD-RETURN`).
    pub(in crate::checker) fn check_overload_call(
        &mut self,
        name: &str,
        sigs: &[FnSig],
        args: &[crate::ast::Expr],
        span: Span,
        skip_throws: bool,
    ) -> Ty {
        let arg_tys: Vec<Ty> = args.iter().map(|a| self.check_expr(a)).collect();
        let matches: Vec<&FnSig> = sigs
            .iter()
            .filter(|s| {
                s.params.len() == arg_tys.len()
                    && s.params
                        .iter()
                        .zip(&arg_tys)
                        .all(|(p, a)| self.ty_assignable(a, p))
            })
            .collect();
        if matches.is_empty() {
            let got = arg_tys
                .iter()
                .map(|t| t.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            return self.err_coded(
                span,
                format!("no overload of `{name}` accepts arguments `({got})`"),
                "E-OVERLOAD-NO-MATCH",
                Some("the argument types must match one overload's parameter types".into()),
            );
        }
        {
            let mut discharged: Vec<Ty> = Vec::new();
            for m in &matches {
                for e in &m.throws {
                    if !discharged.contains(e) {
                        discharged.push(e.clone());
                        self.route_call_throw(skip_throws, name, e, span);
                    }
                }
            }
        }
        matches[0].ret.clone()
    }

    /// Resolve a *method* call against its overload set `applied` (class type-parameters already
    /// substituted in each `(params, ret)`). One overload → the pre-overloading path, including a
    /// method-level generic (`check_generic_call`). Multiple → a static match by arity +
    /// assignability, returning the shared return type (`E-OVERLOAD-RETURN`); none → `E-OVERLOAD-NO-MATCH`.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::checker) fn check_method_sigs(
        &mut self,
        name: &str,
        applied: &[MethodSig],
        type_params: &[String],
        bounds: &[(String, String)],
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
        if applied.len() == 1 {
            let (params, ret, throws, defaults, param_names) = &applied[0];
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
                    let mut full: Vec<crate::ast::Expr> = args.to_vec();
                    full.extend(
                        defaults[args.len()..]
                            .iter()
                            .map(|d| d.clone().expect("all Some")),
                    );
                    let ret_ty = self.check_generic_call(
                        name,
                        type_params,
                        params,
                        ret,
                        bounds,
                        tf,
                        &full,
                        span,
                    );
                    match callee {
                        Some(c) => {
                            self.pending_fill = Some(
                                defaults[args.len()..]
                                    .iter()
                                    .map(|d| d.clone().expect("all Some"))
                                    .collect(),
                            );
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
                self.check_generic_call(name, type_params, params, ret, bounds, tf, args, span)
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
        // Discharge the union of every statically-matching overload's throws — runtime dispatch may
        // pick any of them (mirrors `check_overload_call`).
        {
            let mut discharged: Vec<Ty> = Vec::new();
            for (params, _, throws, _, _) in applied {
                let matches = params.len() == arg_tys.len()
                    && params
                        .iter()
                        .zip(&arg_tys)
                        .all(|(p, a)| self.ty_assignable(a, p));
                if matches {
                    for e in throws {
                        if !discharged.contains(e) {
                            discharged.push(e.clone());
                            self.route_call_throw(skip_throws, name, e, span);
                        }
                    }
                }
            }
        }
        let matched = applied.iter().find(|(params, _, _, _, _)| {
            params.len() == arg_tys.len()
                && params
                    .iter()
                    .zip(&arg_tys)
                    .all(|(p, a)| self.ty_assignable(a, p))
        });
        match matched {
            Some((_, ret, _, _, _)) => ret.clone(),
            None => {
                let got = arg_tys
                    .iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.err_coded(
                    span,
                    format!("no overload of method `{name}` accepts arguments `({got})`"),
                    "E-OVERLOAD-NO-MATCH",
                    Some("the argument types must match one overload's parameter types".into()),
                )
            }
        }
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
        type_params: &[String],
        params: &[Ty],
        ret: &Ty,
        bounds: &[(String, String)],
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
        let mut theta: HashMap<String, Ty> = HashMap::new();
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
                    theta.insert(p.clone(), t.clone());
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
        self.enforce_bounds(bounds, &theta, span);
        apply_subst(ret, &theta)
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
            if let Some(concrete) = theta.get(p) {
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
