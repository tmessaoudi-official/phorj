//! Collection pass — interface `extends` graph, throwable-naming, and class→interface conformance.

use super::*;

impl Checker {
    /// `extends` targets must be interfaces; detect cycles (`E-IFACE-IMPL` / `E-IFACE-CYCLE`).
    pub(in crate::checker) fn check_interface_extends(&mut self, program: &crate::ast::Program) {
        use crate::ast::Item;
        for item in &program.items {
            if let Item::Interface(i) = item {
                for parent in &i.extends {
                    if !self.interfaces.contains_key(parent) {
                        self.err_coded(
                            i.span,
                            format!(
                                "interface `{}` extends `{parent}`, which is not an interface",
                                i.name
                            ),
                            "E-IFACE-IMPL",
                            Some("`extends` on an interface lists other interfaces".into()),
                        );
                    }
                }
                let mut visited = std::collections::BTreeSet::new();
                if self.iface_in_cycle(&i.name, &mut visited) {
                    self.err_coded(
                        i.span,
                        format!("interface `{}` is part of an `extends` cycle", i.name),
                        "E-IFACE-CYCLE",
                        Some("interfaces may not extend themselves transitively".into()),
                    );
                }
            }
        }
    }

    /// DEC-275: a throwable type must READ as one — any class that implements `Error`
    /// (directly, via a parent class, or via interface extends — `class_implements` is fully
    /// transitive) must be named `*Error` or `*Exception`. Enforced for stdlib and user code
    /// alike ("the normal behavior", developer-ruled 2026-07-16); the motivating ambiguity was
    /// `catch (InvalidUrl e)` reading like a value type at every site.
    pub(in crate::checker) fn check_error_names(&mut self, program: &crate::ast::Program) {
        use crate::ast::Item;
        for item in &program.items {
            if let Item::Class(c) = item {
                let throwable = self
                    .class_implements
                    .get(&c.name)
                    .is_some_and(|is| is.iter().any(|i| i == "Error"));
                if throwable && !(c.name.ends_with("Error") || c.name.ends_with("Exception")) {
                    self.err_coded(
                        c.span,
                        format!(
                            "`{}` implements `Error` but its name does not say so — a throwable type must end in `Error` or `Exception`",
                            c.name
                        ),
                        "E-ERROR-NAME",
                        Some(format!("rename it, e.g. `{}Error`", c.name)),
                    );
                }
                // A `declare class` DESCRIBES an existing PHP class rather than defining one, so
                // declaring a signature for a method that is final over there is exactly right — it is
                // how `examples/interop/exceptions.phg` binds PHP's own `DivisionByZeroError`. Only a
                // class we EMIT can collide. (Caught by the pre-push gate, not by reasoning.)
                if throwable && !c.foreign {
                    self.check_throwable_shape(program, c);
                    self.check_error_message(program, c);
                    self.check_final_parent_method_collisions(program, c);
                }
            }
        }
    }

    /// Class conformance: every interface method (own + inherited) must be provided
    /// (`E-IFACE-IMPL` / `E-TYPE-ARG-COUNT` / `E-IFACE-UNIMPL` / `E-IFACE-SIG` / `E-IFACE-VIS`).
    pub(in crate::checker) fn check_class_conformance(&mut self, program: &crate::ast::Program) {
        use crate::ast::Item;
        for item in &program.items {
            if let Item::Class(c) = item {
                for (iface_idx, iface) in c.implements.iter().enumerate() {
                    if !self.interfaces.contains_key(iface) {
                        self.err_coded(
                            c.span,
                            format!(
                                "class `{}` implements `{iface}`, which is not an interface",
                                c.name
                            ),
                            "E-IFACE-IMPL",
                            Some("`implements` lists declared interfaces".into()),
                        );
                        continue;
                    }
                    // DEC-257 generic interfaces: `implements Iterator<int>` must supply exactly the
                    // interface's declared arity; the arguments (resolved with the class's own type
                    // parameters in scope, so `DatabaseStream<T> implements Iterator<T>` works) substitute
                    // into the interface's method signatures before conformance is compared.
                    let iface_tps = self.interfaces[iface].type_params.clone();
                    let arg_asts = c
                        .implements_args
                        .get(iface_idx)
                        .cloned()
                        .unwrap_or_default();
                    if arg_asts.len() != iface_tps.len() {
                        self.err_coded(
                            c.span,
                            format!(
                                "interface `{iface}` takes {} type argument{}, but `{}` implements it with {}",
                                iface_tps.len(),
                                if iface_tps.len() == 1 { "" } else { "s" },
                                c.name,
                                arg_asts.len()
                            ),
                            "E-TYPE-ARG-COUNT",
                            Some(format!(
                                "write `implements {iface}<…>` with exactly {} argument{}",
                                iface_tps.len(),
                                if iface_tps.len() == 1 { "" } else { "s" }
                            )),
                        );
                        continue;
                    }
                    let theta: HashMap<String, Ty> = if iface_tps.is_empty() {
                        HashMap::new()
                    } else {
                        let args = self.classes.get(&c.name);
                        let args = args.and_then(|ci| ci.iface_args.get(iface)).cloned();
                        let args = args.unwrap_or_default(); // `record_iface_args`
                        iface_tps.into_iter().zip(args).collect()
                    };
                    let mut required = self.iface_flat_methods(iface);
                    if !theta.is_empty() {
                        for (_, (params, ret)) in &mut required {
                            for p in params.iter_mut() {
                                *p = crate::checker::common::apply_subst(p, &theta);
                            }
                            *ret = crate::checker::common::apply_subst(ret, &theta);
                        }
                    }
                    for (mname, sig) in &required {
                        let have_sigs = self
                            .classes
                            .get(&c.name)
                            .and_then(|ci| ci.methods.get(mname))
                            .cloned();
                        if let Some(have_sigs) = have_sigs {
                            let fits = have_sigs.iter().find(|h| Self::one_sig_conforms(h, sig));
                            if let Some(h) = fits {
                                let to = (&**iface, &*sig.0);
                                self.check_loose_bounds(&c.name, mname, h, to, c.span);
                            }
                            self.check_iface_throws(iface, mname, &have_sigs, &theta, c.span);
                        }
                        match self
                            .classes
                            .get(&c.name)
                            .and_then(|ci| ci.methods.get(mname))
                        {
                            None => {
                                self.err_coded(
                                    c.span,
                                    format!(
                                        "class `{}` does not implement method `{mname}` required by interface `{iface}`",
                                        c.name
                                    ),
                                    "E-IFACE-UNIMPL",
                                    Some(format!("add `function {mname}(…)` to `{}`", c.name)),
                                );
                            }
                            Some(have) => {
                                // DEC-676: an interface method is never return-overloaded.
                                if super::override_sigs::is_return_overloaded(have) {
                                    let (cn, span) = (&c.name, c.span);
                                    self.err_return_overload_implements(cn, mname, iface, span);
                                    continue;
                                }
                                if !self.sig_conforms(have, sig) {
                                    let inherited =
                                        have.iter().flat_map(|h| h.params.iter().chain([&h.ret]));
                                    let inherited: Vec<Ty> = inherited.cloned().collect();
                                    let mut types = sig.0.iter().chain([&sig.1]);
                                    let hint = match types.find_map(dropped_params::dropped_in) {
                                        Some(p) => format!(
                                            "`{}` does not declare `{p}`, which its parent writes `{mname}` with: declare it there and on the way down, and give it in `implements`",
                                            self.dropping_iface(iface, mname).unwrap_or_else(|| iface.clone())
                                        ),
                                        None => match inherited.iter().find_map(dropped_params::dropped_in) {
                                            Some(p) => format!(
                                                "nothing here can name the `{p}` that `{mname}` was inherited with: declare `{p}` in each class on the way down, and give it in `implements`"
                                            ),
                                            None => "the parameter types and return type must match the interface".into(),
                                        },
                                    };
                                    self.err_coded(
                                        c.span,
                                        format!(
                                            "class `{}` method `{mname}` does not match interface `{iface}`'s signature",
                                            c.name
                                        ),
                                        "E-IFACE-SIG",
                                        Some(hint),
                                    );
                                }
                                // DEC-251(c) root cause: an interface method is public, so implementing
                                // it as `private`/`protected` REDUCES visibility — PHP fatals on this,
                                // and it is what let a private method slip through an intersection-typed
                                // receiver (the resolver could find the public interface member first).
                                // Rejecting it here closes the hole at its source.
                                //
                                // DEC-379 — the BYPASS is closed. This used to bail out whenever the
                                // class had more than one overload of `mname`, because `method_vis`
                                // collapses an overload set to its first-declared modifiers and so could
                                // not say WHICH overload satisfies the interface. That made the check
                                // trivially defeatable: adding any throwaway second overload beside a
                                // `private` conforming one switched it off entirely, and the private
                                // method was then reachable through a plain interface-typed receiver.
                                // Reproduced before the fix — all three legs printed the private
                                // method's result.
                                //
                                // Now `method_overload_vis` is index-aligned with the `Vec<FnSig>`, so
                                // the visibility enforced is that of the overload that CONFORMS. That is
                                // the precise rule, and it is what keeps
                                // `implementing_interface_via_a_public_overload_beside_a_private_one_is_ok`
                                // valid: a private NON-conforming overload is nobody's business but the
                                // class's. Order-independent — the conforming overload may be declared
                                // anywhere in the set.
                                let impl_vis = self.classes.get(&c.name).and_then(|ci| {
                                    let sigs = ci.methods.get(mname)?;
                                    let viss = ci.method_overload_vis.get(mname);
                                    sigs.iter()
                                        .enumerate()
                                        .find(|(_, have)| Self::one_sig_conforms(have, sig))
                                        .and_then(|(idx, _)| {
                                            // Fall back to the collapsed per-name visibility when the
                                            // per-overload vector is absent or short (an inherited set
                                            // whose parent predates this field): never silently treat a
                                            // missing entry as public.
                                            viss.and_then(|v| v.get(idx).copied()).or_else(|| {
                                                ci.method_vis.get(mname).map(|(v, _)| *v)
                                            })
                                        })
                                });
                                if matches!(
                                    impl_vis,
                                    Some(MemberVis::Private)
                                        | Some(MemberVis::Protected)
                                        | Some(MemberVis::Internal)
                                ) {
                                    // Q-B DV-3: `internal` is ALSO a reduction below the public
                                    // interface contract — else the member-`internal` boundary is
                                    // bypassable by upcasting to the interface (the concrete-call path
                                    // does enforce it, so the two would disagree).
                                    let kind = match impl_vis {
                                        Some(MemberVis::Private) => "private",
                                        Some(MemberVis::Internal) => "internal",
                                        _ => "protected",
                                    };
                                    self.err_coded(
                                        c.span,
                                        format!(
                                            "class `{}` implements interface `{iface}`'s method `{mname}` as {kind}, but an interface method is public — reducing its visibility is not allowed",
                                            c.name
                                        ),
                                        "E-IFACE-VIS",
                                        Some(format!("make `{mname}` public on `{}`", c.name)),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
