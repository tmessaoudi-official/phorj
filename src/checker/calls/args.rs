//! Call checking — native calls, argument checking, default-parameter fill.

use super::*;

/// DEC-297: does this argument list contain any named argument (`name: value`)?
pub(in crate::checker) fn has_named_args(args: &[crate::ast::Expr]) -> bool {
    args.iter()
        .any(|a| matches!(a, crate::ast::Expr::NamedArg { .. }))
}

impl Checker {
    /// DEC-297: front-normalize a mixed positional/named argument list into a plain **positional**
    /// `Vec<Expr>` (leading positionals in order, named args placed in their declared slots, omitted
    /// defaulted slots filled with the default literal) — so the existing positional arity/type check
    /// and the backends see an ordinary full-arity call (Invariant #5). Returns `None` (after emitting
    /// the diagnostic) on any error: positional-after-named, unknown name, duplicate/slot collision, or
    /// a required slot left unfilled. `param_names`/`defaults` are parallel to the callee's params.
    pub(in crate::checker) fn normalize_named_args(
        &mut self,
        label: &str,
        param_names: &[String],
        defaults: &[Option<crate::ast::Expr>],
        args: &[crate::ast::Expr],
        span: Span,
    ) -> Option<Vec<crate::ast::Expr>> {
        use crate::ast::Expr;
        let n = param_names.len();
        let mut slots: Vec<Option<Expr>> = vec![None; n];
        let mut seen_named = false;
        for (i, arg) in args.iter().enumerate() {
            match arg {
                Expr::NamedArg {
                    name,
                    value,
                    span: asp,
                    ..
                } => {
                    seen_named = true;
                    match param_names.iter().position(|p| p == name) {
                        None => {
                            self.err_coded(
                                *asp,
                                format!("`{label}` has no parameter named `{name}`"),
                                "E-NAMED-ARG-UNKNOWN",
                                Some(format!("parameters are: {}", param_names.join(", "))),
                            );
                            return None;
                        }
                        Some(slot) => {
                            if slots[slot].is_some() {
                                self.err_coded(
                                    *asp,
                                    format!("argument `{name}` is already supplied for `{label}`"),
                                    "E-NAMED-ARG-DUPLICATE",
                                    Some(
                                        "a parameter may be given once (positionally OR by name)"
                                            .into(),
                                    ),
                                );
                                return None;
                            }
                            slots[slot] = Some((**value).clone());
                        }
                    }
                }
                other => {
                    if seen_named {
                        self.err_coded(
                            Self::expr_span(other),
                            format!("`{label}`: a positional argument cannot follow a named one"),
                            "E-NAMED-ARG-POSITIONAL-AFTER",
                            Some("move positional arguments before every `name:` argument".into()),
                        );
                        return None;
                    }
                    if i >= n {
                        self.err_coded(
                            span,
                            format!("`{label}` expects {n} argument(s), found more"),
                            "E-NAMED-ARG-UNKNOWN",
                            None,
                        );
                        return None;
                    }
                    slots[i] = Some(other.clone());
                }
            }
        }
        // Fill omitted slots from defaults; a required (non-default) hole is an error.
        let mut out = Vec::with_capacity(n);
        for (i, slot) in slots.into_iter().enumerate() {
            match slot {
                Some(e) => out.push(e),
                None => match defaults.get(i).and_then(|d| d.clone()) {
                    Some(def) => out.push(def),
                    None => {
                        self.err_coded(
                            span,
                            format!(
                                "`{label}` is missing a value for required parameter `{}`",
                                param_names[i]
                            ),
                            "E-NAMED-ARG-MISSING",
                            Some("supply it positionally or by name".into()),
                        );
                        return None;
                    }
                },
            }
        }
        Some(out)
    }

    /// `console.println(args)` — a namespaced native call resolved through the import map (M3
    /// Wave 1). The native single-sources its signature, so checking is the same arg/arity pass as a
    /// free function; the leaf-qualified label (`console.println`) drives the error messages.
    pub(in crate::checker) fn check_native_call(
        &mut self,
        idx: usize,
        args: &[crate::ast::Expr],
        span: Span,
    ) -> Ty {
        let n = &crate::native::registry()[idx];
        let leaf = n.module.rsplit('.').next().unwrap_or(n.module);
        let label = format!("{leaf}.{}", n.name);
        // DEC-297: native stdlib functions carry no ordered parameter-name list, so named arguments
        // can't be resolved to slots — reject cleanly (v1) rather than let a `NamedArg` reach the arg
        // check as a confusing E-NAMED-ARG-MISPLACED.
        if has_named_args(args) {
            self.err_coded(
                span,
                format!("`{label}`: named arguments are not supported on a stdlib native (v1)"),
                "E-NAMED-ARG-UNSUPPORTED",
                Some("call the native with positional arguments".into()),
            );
            return n.ret.clone();
        }
        // `Conversion.toString(x)` stringifies by the interpolation rule whatever route reached it
        // (a function import, `toString(x)`, lands here; the qualified call is routed in
        // `calls/core.rs`): a `#[ToString]` class is rewritten through its method, a value the
        // native cannot render is `E-NO-TOSTRING` (CONVERSION-TOSTRING-UNCHECKED).
        if n.module == "Core.Conversion" && n.name == "toString" && args.len() == 1 {
            return self.check_conversion_to_string(args, &[], &label, span);
        }
        // W-DEPRECATED (rock 3): a deprecated stdlib symbol keeps working but warns, naming its
        // replacement + removal version (a non-fatal lint on the warning channel). The flag lives in
        // the `deprecation_of` side table — empty in a release build — so this is a no-op for every
        // current native. `n` borrows the `'static` registry, so the `&mut self` lint doesn't alias.
        if let Some(dep) = crate::native::deprecation_of(n.module, n.name) {
            self.warn_coded(
                span,
                format!(
                    "`{label}` is deprecated and will be removed in {}",
                    dep.removed_in
                ),
                "W-DEPRECATED",
                Some(format!("use {} instead", dep.replacement)),
            );
        }
        // W-SECRET (Fork B): a freshly-`expose()`d `Secret` flowing *directly* into a sink is almost
        // certainly a leak (the plaintext gets logged / persisted). Syntactic on the direct argument —
        // a value laundered through a local is not flagged (full taint analysis is out of scope; the
        // type-system non-printability of `Secret` is the real guarantee). Sinks: Output.printLine/print,
        // File.write. `n` borrows the `'static` registry, so the `&mut self` lint call does not alias.
        if matches!(
            (n.module, n.name),
            ("Core.Output", "printLine") | ("Core.Output", "print") | ("Core.File", "write")
        ) {
            for a in args {
                if self.arg_is_secret_expose(a) {
                    self.warn_coded(
                        span,
                        "exposing a Secret directly into a sink — the plaintext will be logged or persisted",
                        "W-SECRET",
                        Some("bind the exposed value and use it deliberately, or avoid sending a secret's plaintext to a sink".into()),
                    );
                }
            }
        }
        // A native whose stored signature carries a type parameter (`Map.keys(Map<K,V>) -> List<K>`,
        // `List.reverse(List<T>) -> List<T>`) is checked exactly like a generic free function: unify
        // the declared params against the argument types, then substitute into the return (M-RT S7b).
        // `θ` lives only in `check_generic_call`; the native's `Ty::Param` is registry-only and never
        // reaches a backend (the compiler types a native call by expression shape → `CTy::Other`, and
        // the transpiler emits via the `php` closure). `n` borrows the `'static` registry, so passing
        // `&n.params`/`&n.ret` alongside `&mut self` does not alias.
        if n.params.iter().any(ty_has_param) || ty_has_param(&n.ret) {
            // Natives carry no ordered type-parameter list and take no turbofish (rejected upstream),
            // so type-params + turbofish are empty here — pure argument-driven inference (M-RT S7b).
            self.check_generic_call(&label, &[], &n.params, &n.ret, &[], &[], args, span)
        } else {
            // M4: a native may declare defaults for trailing params (e.g. `parseFloat(string, bool
            // permissive = false)`). Build the parallel `Option<Expr>` list from `native_defaults` —
            // `None` for the leading required params, then the trailing default literals — and run the
            // defaulted-arity check (a native with no defaults gets all-`None` ⇒ exact arity).
            let nd = crate::native::native_defaults(n.module, n.name);
            let ret = n.ret.clone();
            let params = n.params.clone();
            let mut defaults: Vec<Option<crate::ast::Expr>> = vec![None; params.len()];
            for (off, d) in nd.iter().enumerate() {
                let idx = params.len() - nd.len() + off;
                defaults[idx] = Some(native_default_expr(*d, span));
            }
            self.check_args_defaulted(&label, &params, &defaults, args, span);
            ret
        }
    }

    /// W-SECRET helper (Fork B): is `arg` syntactically `<recv>.expose()` where `recv: Secret<_>`?
    /// Matches the method-call shape (`Call` whose callee is a `Member` named `expose`, no args) and
    /// confirms the receiver's type. Re-checking the receiver is side-effect-free for the common case
    /// (a local var read) and span-keyed records are idempotent, so the later full arg-check is safe.
    pub(in crate::checker) fn arg_is_secret_expose(&mut self, arg: &crate::ast::Expr) -> bool {
        if let crate::ast::Expr::Call { callee, args, .. } = arg {
            if args.is_empty() {
                if let crate::ast::Expr::Member { object, name, .. } = callee.as_ref() {
                    if name == "expose" {
                        return matches!(self.check_expr(object), Ty::Named(n, _) if n == "Secret");
                    }
                }
            }
        }
        false
    }

    /// Check a single call argument against its expected parameter type. Like `check_expr`, but a
    /// NON-empty list/map literal is threaded against a concrete collection param (so `f([1, "x"])`
    /// checks each element against a `List<int | string>` param — UA-1.6 / DEC-178). A bare **empty
    /// `[]`** is rejected here with `E-EMPTY-LITERAL` (DEC-214 part-2): this was formerly the one
    /// bidirectional position where an empty `[]` adopted the param's `List<T>` element type, but an
    /// empty collection now must be constructed with `new List<T>()` / `new Map<K,V>()`.
    pub(in crate::checker) fn check_arg(&mut self, arg: &crate::ast::Expr, expected: &Ty) -> Ty {
        // DEC-214 part-2: a bare empty `[]` call argument is rejected — an empty collection needs
        // `new List<T>()` / `new Map<K,V>()`, never contextual inference from the parameter type (this
        // was the one bidirectional empty-`[]`→`List<T>` position; it is now a hard `E-EMPTY-LITERAL`).
        if let crate::ast::Expr::List(elems, span) = arg {
            if elems.is_empty() {
                return self.err_empty_literal(*span);
            }
        }
        // Thread a NON-empty list/map LITERAL against a CONCRETE collection type — so `f([1, "x"])`
        // checks against a `List<int | string>` param (each element against the union), exactly like
        // the declaration-initializer / return-position threading (UA-1.6 / DEC-178, Wave C
        // foundation). Checker-only: the runtime value is already a `List`/`Map`, so every backend is
        // unchanged (byte-identity-safe).
        //
        // CRITICAL: thread ONLY a CONCRETE expected type. A generic callee's param is `List<T>` with
        // `T` an unbound `Ty::Param` — `thread_literal_expected` would still match `Ty::List(_)` and
        // wrongly check each element against the unbound `T` (breaking `Set.of([1,2,3])`). The
        // `ty_has_param` guard leaves every generic callee on the existing unify path (deferred).
        if !ty_has_param(expected) {
            if let Some(t) = self.thread_literal_expected(arg, expected) {
                return t;
            }
            return self.check_expr_against(arg, expected);
        }
        self.check_expr(arg)
    }

    /// M4 default parameters: consume a `pending_fill` (set by `check_named_call`/`check_native_call`
    /// when a call legally omitted trailing defaulted args) and record the full replacement `Call`
    /// (provided args + appended default literals) in `default_fills`, keyed by the call span. The
    /// replacement is applied by `rewrite_ufcs` like any other call rewrite, so every backend sees a
    /// full-arity call (byte-identity-safe — the default literal is identical on all three).
    pub(in crate::checker) fn record_pending_fill(
        &mut self,
        callee: &crate::ast::Expr,
        args: &[crate::ast::Expr],
        span: Span,
    ) {
        // DEC-297: a named call was front-normalized to a full positional list — REPLACE the args
        // with it (a NamedArg must never reach a backend). Consumed post-resolution with the callee.
        if let Some(positional) = self.pending_named.take() {
            self.default_fills.insert(
                span.start,
                crate::ast::Expr::Call {
                    callee: Box::new(callee.clone()),
                    args: positional,
                    type_args: Vec::new(),
                    span,
                },
            );
            return;
        }
        // DEC-298: a variadic call REPLACES the trailing args with one `[..]` list literal (vs
        // defaults, which APPEND). Consumed here, post-resolution, so overload selection is done.
        if let Some(fixed) = self.pending_variadic.take() {
            let mut full: Vec<crate::ast::Expr> = args[..fixed].to_vec();
            full.push(crate::ast::Expr::List(args[fixed..].to_vec(), span));
            self.default_fills.insert(
                span.start,
                crate::ast::Expr::Call {
                    callee: Box::new(callee.clone()),
                    args: full,
                    type_args: Vec::new(),
                    span,
                },
            );
            return;
        }
        if let Some(defaults) = self.pending_fill.take() {
            let mut full: Vec<crate::ast::Expr> = args.to_vec();
            full.extend(defaults);
            self.default_fills.insert(
                span.start,
                crate::ast::Expr::Call {
                    callee: Box::new(callee.clone()),
                    args: full,
                    type_args: Vec::new(),
                    span,
                },
            );
        }
    }

    /// M4 default parameters: type-check a call that may omit trailing defaulted arguments. `defaults`
    /// is parallel to `params` (`Some(literal)` for a defaulted param). The required arity is the count
    /// of leading non-default params. A call with `args.len()` in `[required, params.len()]` is valid:
    /// the provided args are checked against their params, and if any trailing params were omitted the
    /// caller is told (via `pending_fill`) to append their default literals. Outside that range, the
    /// usual "expects N argument(s)" error fires. Returns nothing (the caller owns the return type).
    pub(in crate::checker) fn check_args_defaulted(
        &mut self,
        name: &str,
        params: &[Ty],
        defaults: &[Option<crate::ast::Expr>],
        args: &[crate::ast::Expr],
        span: Span,
    ) {
        self.check_args_defaulted_v(name, params, defaults, args, span, false)
    }

    /// DEC-298: as [`check_args_defaulted`], plus a `variadic` flag. When the callee's LAST param is
    /// variadic (`FnSig.variadic`), `params.last()` is its EFFECTIVE `List<T>` type: the FIXED params
    /// (`params[..len-1]`) are matched positionally and every remaining arg is checked against the
    /// element type `T`, then collected into one `[..]` list literal via `pending_variadic`
    /// (consumed by `record_pending_fill`, post-resolution → overload-safe).
    pub(in crate::checker) fn check_args_defaulted_v(
        &mut self,
        name: &str,
        params: &[Ty],
        defaults: &[Option<crate::ast::Expr>],
        args: &[crate::ast::Expr],
        span: Span,
        variadic: bool,
    ) {
        if variadic && !params.is_empty() {
            let fixed = params.len() - 1;
            let elem = match &params[fixed] {
                Ty::List(inner) => (**inner).clone(),
                other => other.clone(),
            };
            if args.len() < fixed {
                self.err(
                    span,
                    format!(
                        "`{name}` expects at least {fixed} argument(s), found {}",
                        args.len()
                    ),
                );
                for a in args {
                    self.check_expr(a);
                }
                return;
            }
            // Fixed params matched positionally; trailing args each checked against the element type.
            for (i, (param, arg)) in params[..fixed].iter().zip(&args[..fixed]).enumerate() {
                let at = self.check_arg(arg, param);
                if !self.ty_assignable(&at, param) {
                    self.err(
                        span,
                        format!(
                            "`{name}` argument {} expects `{param}`, found `{at}`",
                            i + 1
                        ),
                    );
                }
            }
            for (j, arg) in args[fixed..].iter().enumerate() {
                let at = self.check_arg(arg, &elem);
                if !self.ty_assignable(&at, &elem) {
                    self.err(
                        span,
                        format!(
                            "`{name}` variadic argument {} expects `{elem}`, found `{at}`",
                            fixed + j + 1
                        ),
                    );
                }
            }
            // Collect trailing args into a `[..]` list literal (REPLACE fill, recorded post-resolution).
            self.pending_variadic = Some(fixed);
            return;
        }
        let required = defaults.iter().take_while(|d| d.is_none()).count();
        if args.len() < required || args.len() > params.len() {
            let detail = if required == params.len() {
                format!("{}", params.len())
            } else {
                format!("{required} to {}", params.len())
            };
            self.err(
                span,
                format!(
                    "`{name}` expects {detail} argument(s), found {}",
                    args.len()
                ),
            );
            for a in args {
                self.check_expr(a);
            }
            return;
        }
        // Type-check the provided args against their params (the omitted defaults were validated at
        // the signature, so they need no re-check here).
        for (i, (param, arg)) in params.iter().zip(args).enumerate() {
            let at = self.check_arg(arg, param);
            if !self.ty_assignable(&at, param) {
                self.err(
                    span,
                    format!(
                        "`{name}` argument {} expects `{param}`, found `{at}`",
                        i + 1
                    ),
                );
            }
        }
        // Record the trailing defaults to append (only when some were omitted).
        if args.len() < params.len() {
            let fill: Vec<crate::ast::Expr> = defaults[args.len()..]
                .iter()
                .map(|d| d.clone().expect("trailing params are defaulted"))
                .collect();
            self.pending_fill = Some(fill);
        }
    }

    /// Check call arguments against expected parameter types.
    pub(in crate::checker) fn check_args(
        &mut self,
        name: &str,
        params: &[Ty],
        args: &[crate::ast::Expr],
        span: Span,
    ) {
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
            return;
        }
        for (i, (param, arg)) in params.iter().zip(args).enumerate() {
            let at = self.check_arg(arg, param);
            if !self.ty_assignable(&at, param) {
                self.err(
                    span,
                    format!(
                        "`{name}` argument {} expects `{param}`, found `{at}`",
                        i + 1
                    ),
                );
            }
        }
    }
}

/// Convert a native parameter's [`NativeDefault`] literal to the equivalent `Expr` literal, used when
/// filling an omitted trailing native argument (M4 default parameters). The span is the call site's
/// (the synthesized literal needs *a* span; it is never re-matched by the call-rewrite pass since its
/// offset differs from the call key only conceptually — it carries no nested sugar regardless).
pub(in crate::checker) fn native_default_expr(
    d: crate::native::NativeDefault,
    span: Span,
) -> crate::ast::Expr {
    use crate::ast::{Expr, StrPart};
    use crate::native::NativeDefault as D;
    match d {
        D::Bool(b) => Expr::Bool(b, span),
        D::Int(n) => Expr::Int(n, span),
        D::Float(f) => Expr::Float(f, span),
        D::Str(s) => Expr::Str(vec![StrPart::Literal(s.to_string())], span),
        D::Null => Expr::Null(span),
    }
}
