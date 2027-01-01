//! `impl Checker` — DEC-331 D9a `#[Invoke]` call resolution (split from `calls/core.rs` per
//! Invariant 13). `x(args)` on a class-typed receiver resolves against the class's `#[Invoke]`
//! overload set and records the chosen method for `resolve_invoke_tostring` to rewrite.

use super::overloads::CalleeParams;
use super::select::Pick;
use super::*;

impl Checker {
    /// Resolve a call `x(args)` whose receiver `x` has type `Ty::Named(cls, cargs)`. Matches `args`
    /// against the class's `#[Invoke]` overload set (class type parameters substituted by the
    /// receiver's arguments), records the chosen method NAME keyed by the call `span` (consumed by
    /// [`crate::checker::resolve_invoke_tostring`], which rewrites `x(args)` → `x.<method>(args)`),
    /// and returns the chosen method's result type. `E-NOT-CALLABLE` when the type has no `#[Invoke]`
    /// method (or is not a class — an interface/enum receiver is out of scope this slice);
    /// `E-OVERLOAD-NO-MATCH` when no method's parameters accept the arguments. The most specific one
    /// runs, as at any other call. `#[Invoke]` methods carry no default/variadic params
    /// (`E-INVOKE-DEFAULTS`), so an exact arity match is enough.
    pub(in crate::checker) fn resolve_invoke_call(
        &mut self,
        cls: &str,
        cargs: &[Ty],
        args: &[crate::ast::Expr],
        span: Span,
        skip_throws: bool,
    ) -> Ty {
        let invoke_names = self
            .classes
            .get(cls)
            .map(|i| i.invoke_methods.clone())
            .unwrap_or_default();
        let generic = self.generic_invoke_name(cls, &invoke_names, args.len());
        if let Some((name, true)) = &generic {
            if let Some(t) = self.generic_invoke(cls, name, cargs, args, span, skip_throws) {
                return t;
            }
        }
        // Always type the arguments (so their sub-expressions are checked whether or not a match).
        let arg_tys: Vec<Ty> = args.iter().map(|a| self.check_expr(a)).collect();
        if invoke_names.is_empty() {
            // Accurate wording for a non-class `Ty::Named` (interface/enum): those cannot carry an
            // `#[Invoke]` method at all, so don't suggest adding one to "the class".
            let is_class = self.classes.contains_key(cls);
            let hint = if is_class {
                "add an `#[Invoke]` method to make instances callable, or call a named method"
            } else {
                "an interface- or enum-typed value is not callable this slice — call a named method"
            };
            return self.err_coded(
                span,
                format!("a value of type `{cls}` is not callable (no `#[Invoke]` method)"),
                "E-NOT-CALLABLE",
                Some(hint.into()),
            );
        }
        let theta = self.class_subst(cls, cargs);
        // (name, how many share it, its signature) per `#[Invoke]` overload.
        let mut candidates: Vec<(String, usize, MethodSig)> = Vec::new();
        for name in &invoke_names {
            let sigs = self.member_sigs(cls, name, &theta).unwrap_or_default();
            let n = sigs.len();
            candidates.extend(sigs.into_iter().map(|s| (name.clone(), n, s)));
        }
        let sets: Vec<&[Ty]> = candidates
            .iter()
            .map(|(_, _, s)| s.params.as_slice())
            .collect();
        // A method that names its types is more specific than a generic one, which takes the rest.
        if let Some((name, _)) = &generic {
            if matches!(self.pick_member(&sets, &arg_tys), Pick::None) {
                if let Some(t) = self.generic_invoke(cls, name, cargs, args, span, skip_throws) {
                    return t;
                }
            }
        }
        let none = |got: &str| {
            (
                format!("no `#[Invoke]` method of `{cls}` accepts arguments `({got})`"),
                "a call `x(…)` must match one `#[Invoke]` method's arity and parameter types",
            )
        };
        let Some(i) = self.pick_at_call("<invoke>", &sets, &arg_tys, none, span) else {
            return Ty::Error;
        };
        // The attribute is the way in from outside: the method's own keyword covers calls by name.
        let (name, among, sig) = &candidates[i];
        let called = self.chosen_name(name, sig, *among);
        self.invoke_call_targets
            .insert(span.start, called.unwrap_or_else(|| name.clone()));
        for e in &sig.throws {
            self.route_call_throw(skip_throws, "<invoke>", e, span);
        }
        sig.ret.clone()
    }

    /// The one generic `#[Invoke]` method that takes `count` arguments, and whether it is the only method
    /// that does.
    fn generic_invoke_name(
        &self,
        cls: &str,
        names: &[String],
        count: usize,
    ) -> Option<(String, bool)> {
        let methods = &self.classes.get(cls)?.methods;
        let takes = |n: &&String| {
            let decls = methods.get(*n).into_iter().flatten();
            decls.clone().any(|d| d.params.len() == count)
        };
        let among: Vec<&String> = names.iter().filter(takes).collect();
        let is_generic = |n: &&&String| match methods.get(**n).map(Vec::as_slice) {
            Some([only]) => !only.type_params.is_empty(),
            _ => false,
        };
        let generic: Vec<&&String> = among.iter().filter(is_generic).collect();
        match generic.as_slice() {
            [one] => Some(((***one).clone(), among.len() == 1)),
            _ => None,
        }
    }

    /// `x(args)` on the generic `#[Invoke]` method `name`: its type parameters come from the arguments
    /// and its bounds hold, as at `x.name(args)`.
    fn generic_invoke(
        &mut self,
        cls: &str,
        name: &str,
        cargs: &[Ty],
        args: &[crate::ast::Expr],
        span: Span,
        skip_throws: bool,
    ) -> Option<Ty> {
        let [decl] = self.classes.get(cls)?.methods.get(name)?.as_slice() else {
            return None;
        };
        if decl.type_params.is_empty() {
            return None;
        }
        let (params, bounds) = (decl.type_params.clone(), decl.type_param_bounds.clone());
        let theta = self.class_subst(cls, cargs);
        let sig = self.member_sigs(cls, name, &theta)?.pop()?;
        let called = self.chosen_name(name, &sig, 1);
        self.invoke_call_targets
            .insert(span.start, called.unwrap_or_else(|| name.to_string()));
        for e in &sig.throws {
            self.route_call_throw(skip_throws, "<invoke>", e, span);
        }
        Some(self.check_generic_call(
            name,
            CalleeParams {
                names: &params,
                bounds: &bounds,
                settled: &sig.settled,
            },
            &sig.params,
            &sig.ret,
            &[],
            args,
            span,
        ))
    }

    /// DEC-331 D9b (spec §2 P2): `Conversion.toString(x)` on a class instance stringifies through the
    /// SAME `#[ToString]` call as interpolation — record the ARGUMENT for the `<x>.<method>()` wrap
    /// (`resolve_invoke_tostring` leaves the outer `Conversion.toString(x.m())`, whose string arg is
    /// identity → byte-identical). A primitive is unchanged (returns `string`, stays a native call for
    /// the backends), and so is a union whose every member is a primitive (the native renders each).
    /// Anything else is `E-NO-TOSTRING`, as in interpolation: a class without `#[ToString]`, and a
    /// list, map, set, tuple, optional, function, `unit` or type parameter, which the native cannot
    /// render on the native legs while PHP's `(string)` prints `Array` or an empty string and goes on
    /// (CONVERSION-TOSTRING-UNCHECKED).
    pub(in crate::checker) fn check_conversion_to_string(
        &mut self,
        args: &[crate::ast::Expr],
        tf: &[Ty],
        name: &str,
        span: Span,
    ) -> Ty {
        self.reject_turbofish(tf, name, span);
        let at = self.check_expr(&args[0]);
        let asp = Self::expr_span(&args[0]);
        if matches!(at, Ty::Error) || Self::renders_as_primitive(&at) {
            return Ty::String;
        }
        if let Ty::Named(cls, _) = &at {
            if !self.record_to_string_target(&at, asp) {
                self.err_coded(
                    asp,
                    format!("`Conversion.toString` needs a `#[ToString]` method on `{cls}`"),
                    "E-NO-TOSTRING",
                    Some("add `#[ToString] function toString(): string { … }` to the class, or convert a primitive".into()),
                );
            }
            return Ty::String;
        }
        self.err_coded(
            asp,
            format!("`Conversion.toString` cannot convert `{at}` — only primitives and classes with a `#[ToString]` method convert"),
            "E-NO-TOSTRING",
            Some("convert each element, or unwrap the optional first (`??`, `if let`)".into()),
        );
        Ty::String
    }

    /// `u as string` on a union lowers to `Conversion.toString`, which renders primitives only: a
    /// member that is a class, a collection or an optional faults on the native legs while PHP's
    /// `(string)` may print `Array` and go on (CONVERSION-TOSTRING-UNCHECKED): records the
    /// lowering and returns `string`, else reports `E-CAST-TYPE`.
    pub(in crate::checker) fn union_as_string(
        &mut self,
        v: &Ty,
        value: &crate::ast::Expr,
        span: Span,
    ) -> Ty {
        if !Self::renders_as_primitive(v) {
            self.err_coded(
                span,
                format!("`{v} as string` needs every member of the union to be a primitive"),
                "E-CAST-TYPE",
                Some(
                    "narrow the value first (`match`, `instanceof`), then convert the member"
                        .into(),
                ),
            );
            return Ty::Error;
        }
        self.record_cast_call("Core.Conversion", "toString", value, span);
        Ty::String
    }

    /// A value of type `t` renders through the shared display kernel on every leg: an `int`, `float`,
    /// `decimal`, `bool` or `string`, or a union all of whose members are one of those. The set
    /// interpolation accepts without a `#[ToString]` call (`check_str`), widened to such unions, which
    /// `Conversion.toString` and `as string` have always run alike.
    pub(in crate::checker) fn renders_as_primitive(t: &Ty) -> bool {
        let prim = |t: &Ty| matches!(t, Ty::Int | Ty::Float | Ty::Decimal | Ty::Bool | Ty::String);
        match t {
            Ty::Union(ms) => ms.iter().all(prim),
            other => prim(other),
        }
    }

    /// DEC-331 D9b: if `t` is a class type with a `#[ToString]` method, record the string-context
    /// rewrite for the expression at `sp` (keyed by `sp.start`) and return `true`; else `false` (the
    /// caller emits `E-NO-TOSTRING`). Shared by interpolation (`check_str`) and the `Conversion.toString`
    /// argument path so the two contexts lower identically (spec §2 P2).
    pub(in crate::checker) fn record_to_string_target(&mut self, t: &Ty, sp: Span) -> bool {
        if let Ty::Named(cls, _) = t {
            if let Some(method) = self
                .classes
                .get(cls)
                .and_then(|i| i.to_string_method.clone())
            {
                self.to_string_targets.insert(sp.start, method);
                return true;
            }
        }
        false
    }

    /// DEC-331 D9b: a non-primitive interpolation hole `e: t` — record the `#[ToString]` rewrite when
    /// `t` is a class with one, else `E-NO-TOSTRING`. Extracted from `check_str` (Invariant 13).
    pub(in crate::checker) fn check_string_context_hole(&mut self, t: &Ty, e: &crate::ast::Expr) {
        let sp = Self::expr_span(e);
        if !self.record_to_string_target(t, sp) {
            self.err_coded(
                sp,
                format!("type `{t}` cannot be interpolated into a string — only primitives auto-stringify, or add a `#[ToString]` method"),
                "E-NO-TOSTRING",
                Some("give the class a `#[ToString] function toString(): string { … }`, or interpolate a primitive".into()),
            );
        }
    }
}
