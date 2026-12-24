//! Call checking — UFCS navigation and resolution.

use super::named_order::native_default_expr;
use super::*;

/// How a UFCS member call was navigated (Slice 6 / F-002): a plain `.`, a `?.` on a genuinely nullable
/// receiver (needs the null-safe `match` desugar), or a `?.` on a non-null receiver (rare — a plain call
/// with an optional-typed result, matching `?.`-on-non-optional elsewhere).
#[derive(Clone, Copy)]
pub(in crate::checker) enum UfcsNav {
    Plain,
    SafeNullable,
    SafeNonNull,
}

/// The resolved UFCS call site handed to [`Checker::finish_ufcs`] — bundled so the finalizer stays
/// within the argument-count budget. `leaf = None` ⇒ a free-function call; `Some(q)` ⇒ a `q.name(…)`
/// native module call.
pub(in crate::checker) struct UfcsSite<'a> {
    span: Span,
    leaf: Option<&'a str>,
    name: &'a str,
    object: &'a crate::ast::Expr,
    args: &'a [crate::ast::Expr],
    nav: UfcsNav,
}

impl Checker {
    pub(in crate::checker) fn try_ufcs(
        &mut self,
        object: &crate::ast::Expr,
        recv_ty: &Ty,
        name: &str,
        args: &[crate::ast::Expr],
        call_span: Span,
        nav: UfcsNav,
    ) -> Option<Ty> {
        // (1) A user free function wins over any stdlib native of the same name. Single-overload only
        // (overload sets stay deferred); a non-fitting arity/first param falls through to the native
        // search rather than committing to an error.
        //
        // DEC-527: the function table is keyed by the loader-MANGLED name (`Pkg\name` outside `Main`),
        // so the lookup key is the CURRENT package's spelling — a bare lookup never found a library
        // package's own function, and from a library it found `Main`'s instead. Only the same package
        // resolves here; a function of another package stays unresolved (the cross-package half is
        // deferred to scout L7).
        let key = if self.cur_package.is_empty() {
            name.to_string()
        } else {
            format!("{}\\{name}", self.cur_package)
        };
        if let Some(sigs) = self.funcs.get(&key).cloned() {
            let left_out = match sigs.as_slice() {
                [sig] => Self::left_out_defaults(sig, args.len() + 1),
                _ => None,
            };
            if let Some(left_out) =
                left_out.filter(|_| self.ufcs_first_accepts(&sigs[0].params[0], recv_ty))
            {
                let sig = &sigs[0];
                // `private` is file-scoped for a method-position call too (DEC-527).
                if self.ufcs_private_violation(name, sig.private_window, call_span) {
                    return Some(Ty::Error);
                }
                let Some(args) = self.with_defaults(args, &left_out, call_span) else {
                    return Some(Ty::Error);
                };
                let args = args.as_slice();
                let ret = self.check_ufcs_call(
                    name,
                    &sig.params,
                    &sig.ret,
                    &sig.type_param_bounds,
                    (object, recv_ty),
                    args,
                    call_span,
                );
                return Some(self.finish_ufcs(
                    UfcsSite {
                        span: call_span,
                        leaf: None,
                        // The rewrite names the function by its mangled key — the same `Ident` the
                        // loader gives a resolved bare call, so every backend reaches it unchanged.
                        name: &key,
                        object,
                        args,
                        nav,
                    },
                    ret,
                ));
            }
        }
        // (2) An imported native `name` whose first parameter accepts the receiver. A native is
        // eligible only when its module's *leaf* is the imported qualifier (`import Core.List` ⇒
        // `imports["List"] == "Core.List"`), so the leaf we emit resolves identically on every backend
        // (`index_of_qualified` — import-map-first with a Native-excluded leaf fallback — on the
        // interpreter/compiler, the import map on the transpiler). An aliased-only core import is
        // skipped (call it explicitly). Two distinct matches ⇒ ambiguous.
        // A native that takes exactly these arguments goes before one that fills a default in.
        let mut matched: Option<(usize, &'static str)> = None;
        let mut fills = usize::MAX;
        let mut ambiguous = false;
        for (i, n) in crate::native::registry().iter().enumerate() {
            // A native matches by its own name, or (DEC-274) by a function-import alias mapping
            // this call-site name onto it (`import Core.List.reverse as rev;` ⇒ `xs.rev()`).
            let alias_hit = self
                .fn_imports
                .get(name)
                .is_some_and(|(m, real)| m == n.module && real == n.name);
            let left_out = Self::native_left_out(n, args.len() + 1);
            let Some(left_out) = left_out.filter(|_| n.name == name || alias_hit) else {
                continue;
            };
            if !Self::ufcs_eligible_native(n) {
                continue;
            }
            let leaf = n.module.rsplit('.').next().unwrap_or(n.module);
            // DEC-274 sugar gate: a native is method-position eligible when its MODULE is imported
            // (`import Core.List;` — today's rule, ratified) OR when the FUNCTION ITSELF is
            // member-imported under this call-site name (`import Core.List.reverse;` ⇒
            // `xs.reverse()` — the ruled function-level gate; aliased imports match on the alias).
            let module_imported = self.imports.get(leaf).map(String::as_str) == Some(n.module);
            let function_imported = alias_hit;
            if (module_imported || function_imported)
                && self.ufcs_first_accepts(&n.params[0], recv_ty)
            {
                if left_out < fills {
                    (matched, fills, ambiguous) = (Some((i, leaf)), left_out, false);
                } else if left_out == fills {
                    ambiguous = true;
                }
            }
        }
        if ambiguous {
            self.err_coded(
                call_span,
                format!(
                    "UFCS call `.{name}(…)` is ambiguous — more than one imported native matches"
                ),
                "E-UFCS-AMBIGUOUS",
                Some(format!(
                    "call it explicitly, e.g. `Module.{name}(receiver, …)`"
                )),
            );
            return Some(Ty::Error);
        }
        if let Some((idx, leaf)) = matched {
            let n = &crate::native::registry()[idx];
            self.require_option_for_result_bridge(n.module, n.name, call_span);
            // The rewrite must carry the native's REAL name — an aliased function import
            // (`import Core.List.reverse as rev;`, DEC-274) matched under the alias, but
            // `List.rev` resolves on no backend. The label keeps the call-site spelling for
            // diagnostics.
            let label = format!("{leaf}.{name}");
            if n.module == "Core.Conversion"
                && n.name == "toString"
                && args.is_empty()
                && !matches!(recv_ty, Ty::Error)
                && !Self::renders_as_primitive(recv_ty)
            {
                // CONVERSION-TOSTRING-UNCHECKED: the native renders primitives only. A
                // `#[ToString]` class converts through the qualified call or interpolation, which
                // lower it through its method; UFCS cannot (the rewrite is keyed by span start and
                // this call starts where its receiver does).
                self.err_coded(
                    call_span,
                    format!("`.toString()` cannot convert `{recv_ty}` — only primitives convert this way"),
                    "E-NO-TOSTRING",
                    Some("for a class with a `#[ToString]` method write `Conversion.toString(x)` or `\"{x}\"`; convert each element of a collection; unwrap an optional first".into()),
                );
            }
            let defaults = crate::native::native_defaults(n.module, n.name);
            let mut args = args.to_vec();
            args.extend(
                defaults[defaults.len() - fills..]
                    .iter()
                    .map(|d| native_default_expr(*d, call_span)),
            );
            let args = args.as_slice();
            let bounds = Self::native_bounds(n);
            let ret = self.check_ufcs_call(
                &label,
                &n.params,
                &n.ret,
                &bounds,
                (object, recv_ty),
                args,
                call_span,
            );
            return Some(self.finish_ufcs(
                UfcsSite {
                    span: call_span,
                    leaf: Some(leaf),
                    name: n.name,
                    object,
                    args,
                    nav,
                },
                ret,
            ));
        }
        None
    }

    /// The defaults a call of `sig` with `given` arguments (the receiver included) leaves out, `None`
    /// when it gives too many or leaves out a parameter without one.
    fn left_out_defaults(sig: &FnSig, given: usize) -> Option<Vec<crate::ast::Expr>> {
        let exact = sig.params.len() == given;
        if exact || sig.variadic {
            return exact.then(Vec::new);
        }
        sig.defaults.get(given..)?.iter().cloned().collect()
    }

    /// [`Self::left_out_defaults`] of a native: how many it leaves out.
    pub(super) fn native_left_out(n: &crate::native::NativeFn, given: usize) -> Option<usize> {
        let left_out = n.params.len().checked_sub(given)?;
        (left_out <= crate::native::native_defaults(n.module, n.name).len()).then_some(left_out)
    }

    /// `args`, then a copy of each default the call leaves out.
    fn with_defaults(
        &mut self,
        args: &[crate::ast::Expr],
        left_out: &[crate::ast::Expr],
        span: Span,
    ) -> Option<Vec<crate::ast::Expr>> {
        let mut all = args.to_vec();
        all.extend(self.filled(left_out.iter(), span)?);
        Some(all)
    }

    /// Does a candidate's first parameter type accept the UFCS receiver? Uses [`Self::unify`] against a
    /// throwaway substitution so a generic first parameter (`List<T>`) matches a concrete receiver
    /// (`List<int>`); for a non-generic parameter this reduces to ordinary assignability (receiver →
    /// parameter), so subtyping is honored.
    /// Whether a native may ever be reached in method position. `Reflection.typeName` is resolved
    /// from its argument's static type and erased before any backend; a UFCS-produced raw
    /// `typeName(x)` call would instead reach the backend (where its PHP erasure is only coarse)
    /// and diverge. It is excluded: call it qualified. `kind` / `className` are plain natives
    /// (byte-identical), so they stay UFCS-eligible. Shared with the DEC-617 import hint, so the
    /// hint never names an import that UFCS would still refuse. `Json.decode` / `Json.encode` are
    /// compile-time expansions, reached by a plain call only.
    pub(super) fn ufcs_eligible_native(n: &crate::native::NativeFn) -> bool {
        !(n.module == "Core.Reflection" && n.name == "typeName"
            || n.module == "Core.Json" && Self::is_json_codec(n.name))
    }

    pub(in crate::checker) fn ufcs_first_accepts(&self, param0: &Ty, recv_ty: &Ty) -> bool {
        let mut theta: HashMap<String, Ty> = HashMap::new();
        self.unify(param0, recv_ty, &mut theta)
    }

    /// Type-check a chosen UFCS candidate as `name(receiver, args)`: the receiver fills the first
    /// parameter (already shown to fit by [`Self::ufcs_first_accepts`]), the call's `args` fill the
    /// rest. A generic candidate (its signature mentions `Ty::Param`) infers the substitution from the
    /// receiver *and* the arguments and applies it to the return type — exactly [`Self::check_generic_call`]
    /// with a prepended receiver; a monomorphic candidate validates each argument by assignability.
    /// The caller guarantees `params.len() == args.len() + 1`.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::checker) fn check_ufcs_call(
        &mut self,
        label: &str,
        params: &[Ty],
        ret: &Ty,
        bounds: &[(String, String)],
        (recv, recv_ty): (&crate::ast::Expr, &Ty),
        args: &[crate::ast::Expr],
        span: Span,
    ) -> Ty {
        self.record_void_callback(recv, &params[0], recv_ty);
        if params.iter().any(ty_has_param) || ty_has_param(ret) {
            let mut theta: HashMap<String, Ty> = HashMap::new();
            // Seed θ from the receiver (the first parameter), then each remaining argument.
            self.unify(&params[0], recv_ty, &mut theta);
            let mut ok = true;
            let mut ats = Vec::with_capacity(args.len());
            for (param, arg) in params[1..].iter().zip(args) {
                let at = self.check_arg(arg, param);
                if !self.unify(param, &at, &mut theta) {
                    ok = false;
                    let want = apply_subst(param, &theta);
                    self.err(
                        span,
                        format!("`{label}` argument expects `{want}`, found `{at}`"),
                    );
                }
                ats.push(at);
            }
            if ok {
                if !self.fits_final(&params[0], recv_ty, &theta) {
                    let want = apply_subst(&params[0], &theta);
                    self.err(
                        span,
                        format!("`{label}` receiver expects `{want}`, found `{recv_ty}`"),
                    );
                }
                self.check_final_fit(&params[1..], &ats, &theta, span, |_, want, at| {
                    format!("`{label}` argument expects `{want}`, found `{at}`")
                });
            }
            self.enforce_bounds(bounds, &theta, span);
            self.record_order_call(bounds, &theta, span);
            apply_subst(ret, &theta)
        } else {
            for (param, arg) in params[1..].iter().zip(args) {
                let at = self.check_arg(arg, param);
                if !self.ty_assignable(&at, param) {
                    self.err(
                        span,
                        format!("`{label}` argument expects `{param}`, found `{at}`"),
                    );
                }
            }
            ret.clone()
        }
    }

    /// Record the desugared UFCS call for [`rewrite_ufcs`] (keyed by the enclosing `Call` node's
    /// `Span.start` — each call site's `(` is at a unique byte offset) and return the call site's type.
    /// `leaf = None` ⇒ a free-function call `name(object, args)`; `leaf = Some(q)` ⇒ a native module
    /// call `q.name(object, args)` (the AST shape the user would hand-write). The receiver and arguments
    /// are carried verbatim so `rewrite_ufcs` re-walks them for nested UFCS (`xs.filter(p).map(g)`).
    ///
    /// For a **null-safe** UFCS on a nullable receiver (`x?.f(a)`, F-002), the plain call would lose the
    /// null short-circuit, so the substitution is instead `match x { null => null, r => f(r, a) }` — the
    /// receiver is evaluated once, a `null` short-circuits to `null`, otherwise the unwrapped value is
    /// passed. This reuses match-over-optional (no new `Op`; runs/transpiles on every backend), and the
    /// call site's type is `opt_wrap(ret)`. A `?.` on a non-nullable receiver (rare) is a plain call
    /// with an `opt_wrap`ped type, matching the existing `?.`-on-non-optional behavior.
    pub(in crate::checker) fn finish_ufcs(&mut self, site: UfcsSite, ret: Ty) -> Ty {
        use crate::ast::{Expr, MatchArm, Pattern};
        let UfcsSite {
            span: call_span,
            leaf,
            name,
            object,
            args,
            nav,
        } = site;
        let build_call = |receiver: Expr| -> Expr {
            let mut new_args = Vec::with_capacity(args.len() + 1);
            new_args.push(receiver);
            new_args.extend(args.iter().cloned());
            let callee = match leaf {
                None => Expr::Ident(name.to_string(), call_span),
                Some(q) => Expr::Member {
                    object: Box::new(Expr::Ident(q.to_string(), call_span)),
                    name: name.to_string(),
                    safe: false,
                    sep: crate::ast::MemberSep::Dot,
                    span: call_span,
                },
            };
            Expr::Call {
                callee: Box::new(callee),
                args: new_args,
                type_args: Vec::new(),
                span: call_span,
            }
        };
        let repl = if matches!(nav, UfcsNav::SafeNullable) {
            let recv = Expr::Ident("__ufcs_recv".to_string(), call_span);
            Expr::Match {
                scrutinee: Box::new(object.clone()),
                arms: vec![
                    MatchArm {
                        pattern: Pattern::Null(call_span),
                        guard: None,
                        body: Expr::Null(call_span),
                        span: call_span,
                    },
                    MatchArm {
                        pattern: Pattern::Binding {
                            name: "__ufcs_recv".to_string(),
                            span: call_span,
                        },
                        guard: None,
                        body: build_call(recv),
                        span: call_span,
                    },
                ],
                span: call_span,
            }
        } else {
            build_call(object.clone())
        };
        self.ufcs_resolutions.insert(call_span.start, repl);
        if matches!(nav, UfcsNav::SafeNullable | UfcsNav::SafeNonNull) {
            self.record_safe_void(&ret, call_span);
            Self::opt_wrap(ret)
        } else {
            ret
        }
    }
}
