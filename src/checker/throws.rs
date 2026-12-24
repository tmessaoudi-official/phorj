//! `impl Checker` — throws cluster (M-Decomp W2). See checker/mod.rs for the struct + entry points.

use super::*;

/// The result of a throws-mode `?` attempt — see [`Checker::try_throws_propagate`].
pub(in crate::checker) enum PropagateOutcome {
    /// The operand is a throwing call: propagation validated, node erased; the call's type.
    Throws(Ty),
    /// The operand is a call that throws NOTHING — already checked; its type is handed back so
    /// the caller takes the Result-mode / position-error path without a duplicate check.
    Plain(Ty),
}

/// An enclosing `try` while its body is checked: what its clauses catch, and what the body threw at it.
#[derive(Default)]
pub(in crate::checker) struct TryFrame {
    pub(super) catches: Vec<Ty>,
    pub(super) thrown: Vec<Ty>,
}

impl Checker {
    /// Flatten any union member of a resolved `throws` list into its individual exception types, so
    /// `throws A | B` becomes the set `{A, B}` — discharge and validation operate per type, and a
    /// call/`?` that propagates a union must discharge every member (M-faults 2b).
    pub(super) fn flatten_throws(tys: Vec<Ty>) -> Vec<Ty> {
        let mut out = Vec::new();
        for t in tys {
            match t {
                Ty::Union(members) => out.extend(members),
                other => out.push(other),
            }
        }
        out
    }

    /// Whether `t` is a thrown/declared/caught exception type — a class or interface that is `<:` the
    /// built-in `Error` marker (the `Error` interface itself qualifies). Anything else (a primitive,
    /// an enum, a function, a poison `<error>`) is not throwable/catchable (`E-THROW-TYPE`/
    /// `E-CATCH-TYPE`). Poison (`Ty::Error`) returns `true` so a prior error doesn't cascade.
    pub(super) fn is_error_type(&self, t: &Ty) -> bool {
        match t {
            Ty::Error => true,
            Ty::Named(n, _) => self.is_subtype(n, "Error"),
            Ty::Union(members) => members.iter().all(|m| self.is_error_type(m)),
            _ => false,
        }
    }

    /// Whether a thrown `e` is *declared* by the enclosing function — `<:` some member of
    /// [`Self::cur_throws`]. The propagate (`?`) path and a bare `throw e` both discharge this way.
    pub(super) fn throws_declared(&self, e: &Ty) -> bool {
        self.cur_throws.iter().any(|d| self.ty_assignable(e, d))
    }

    /// Whether a thrown `e` is *caught* by an enclosing `try` we are currently inside the body of —
    /// `<:` some catch-clause type in any active [`Self::try_catch_stack`] frame (innermost or outer).
    /// The innermost one that does keeps it, for a `throw` of the error it catches.
    pub(super) fn covered_by_try(&mut self, e: &Ty) -> bool {
        let at = self
            .try_catch_stack
            .iter()
            .rposition(|frame| frame.catches.iter().any(|c| self.ty_assignable(e, c)));
        let Some(at) = at else {
            return false;
        };
        let thrown = &mut self.try_catch_stack[at].thrown;
        if !thrown.contains(e) {
            thrown.push(e.clone());
        }
        true
    }

    /// The errors a `throw` of `value` can throw, `value` being of type `e`: `e` itself, each member of a
    /// union, or, for the variable of a `catch (Error e)`, what its `try` can throw at it.
    pub(super) fn thrown_types(&self, value: &crate::ast::Expr, e: Ty) -> Vec<Ty> {
        let bare = matches!(&e, Ty::Named(n, _) if n == "Error");
        let known = match value {
            crate::ast::Expr::Ident(name, _) if bare => self
                .innermost_binding(name)
                .and_then(|b| self.caught_errors.get(&b.span.start)),
            _ => None,
        };
        known
            .cloned()
            .unwrap_or_else(|| Self::flatten_throws(vec![e]))
    }

    /// Route one checked exception a call site must account for: under `?`-propagation
    /// (`skip = true`, the outermost-call suppression flag) it is COLLECTED into
    /// [`Checker::propagate_sink`] for `try_throws_propagate` to validate; at a bare call it is
    /// discharged (caught-or-error) as before. Every discharge site funnels here, so free
    /// functions, methods, and overload sets all propagate uniformly.
    pub(in crate::checker) fn route_call_throw(
        &mut self,
        skip: bool,
        name: &str,
        e: &Ty,
        span: Span,
    ) {
        if skip {
            if !self.propagate_sink.contains(e) {
                self.propagate_sink.push(e.clone());
            }
        } else {
            self.discharge_call_throw(name, e, span);
        }
    }

    /// Throws-mode `?` (M-faults 2b): `f()?` / `recv.m()?` / `new X(…)?` where the callee (a free
    /// function, method, or DEC-221 throwing constructor) declares `throws E`. The construction operand
    /// (`Expr::New(box Call)`) is a new additive case; the method operand closed the old
    /// `free_call_throws` deferral earlier (Ω-1). Checks the inner call ONCE with discharge
    /// suppressed; the sites collect the
    /// callee's throws into [`Checker::propagate_sink`]. A non-empty set is validated against
    /// the enclosing `throws` (propagation — not a `try`), the node recorded for erasure, and
    /// the call's *normal* type returned as [`PropagateOutcome::Throws`]. An empty set means
    /// the call throws nothing — [`PropagateOutcome::Plain`] hands the already-computed type
    /// back so the caller can take the Result-mode / position-error path WITHOUT re-checking.
    /// `None` = not a call operand at all (nothing was checked).
    pub(super) fn try_throws_propagate(
        &mut self,
        inner: &crate::ast::Expr,
        span: Span,
    ) -> Option<PropagateOutcome> {
        // A throwing operand is a call (`f()?`, `parent.m()?`) OR a throwing construction (`new X()?`, DEC-221):
        // `new X()` is `Expr::New(box Call)`, and the construction site honors the same `skip_throws`
        // suppression as a call (see `try_variant_or_class_call`), so both collect into `propagate_sink`.
        let is_throwing_operand = match inner {
            crate::ast::Expr::Call { .. } | crate::ast::Expr::ParentCall { .. } => true,
            crate::ast::Expr::New(boxed, _) => matches!(&**boxed, crate::ast::Expr::Call { .. }),
            _ => false,
        };
        if !is_throwing_operand {
            return None;
        }
        let prev_sink = std::mem::take(&mut self.propagate_sink);
        // The wrapped call propagates instead of discharging locally — suppress its own check.
        self.skip_throws_discharge = true;
        let t = self.check_expr(inner);
        // Defensive: if the operand never reached a consuming call-check, clear the flag.
        self.skip_throws_discharge = false;
        let collected = std::mem::replace(&mut self.propagate_sink, prev_sink);
        if collected.is_empty() {
            return Some(PropagateOutcome::Plain(t));
        }
        for e in &collected {
            // An enclosing `try` still catches it: a `throw` of what that catches must know.
            self.covered_by_try(e);
            if !self.throws_declared(e) {
                self.err_coded(
                    span,
                    format!(
                        "`?` propagates `{e}`, but the enclosing function does not declare `throws {e}`"
                    ),
                    "E-CALL-UNHANDLED",
                    Some(format!(
                        "add `throws {e}` to the enclosing function, or wrap the call in `try`/`catch`"
                    )),
                );
            }
        }
        // Record for erasure: a throws-mode `?` is a checker-only marker (the call's own throw
        // unwinds), so the backend-facing AST keeps just the inner call (see `resolve_html`).
        self.html_resolutions.insert(span.start, inner.clone());
        Some(PropagateOutcome::Throws(t))
    }

    /// Validate a function's `throws` declaration (M-faults 2b): the entry `main` may not declare it
    /// (`E-UNCAUGHT-THROW`); every declared type must implement `Error` (`E-THROW-TYPE`); and naming
    /// the bare `Error` root is too broad (`E-THROWS-TOO-BROAD` — declare the specific subtype so
    /// callers know what to catch). `throws` is resolved into `resolved` in declaration order.
    pub(super) fn validate_throws_decl(&mut self, f: &crate::ast::FunctionDecl, resolved: &[Ty]) {
        // DEC-191 (supersedes the Batch-1 D main-may-not-throw rule): entries are attribute-
        // declared and MAY declare `throws` — an escaped fault is the ruled behavior (process
        // exit 1 for a CLI entry, HTTP 500 for a web handler), identical to any other unhandled
        // fault. No name-keyed restriction survives; `main` is an ordinary function name now.
        self.validate_throw_types(resolved, f.span);
    }

    /// Validate each entry of a *resolved* declared throws set (the per-type half of
    /// [`Self::validate_throws_decl`], shared with the constructor path — DEC-221): every type must
    /// implement `Error` (`E-THROW-TYPE`) and the bare `Error` root is too broad
    /// (`E-THROWS-TOO-BROAD`). Poison (`Ty::Error`) is skipped so a prior error doesn't cascade. The
    /// `main`-specific `E-UNCAUGHT-THROW` check stays in [`Self::validate_throws_decl`] (it applies to
    /// functions only — a constructor is never the entry point).
    pub(super) fn validate_throw_types(&mut self, resolved: &[Ty], span: Span) {
        for t in resolved {
            match t {
                Ty::Error => {} // poison from an earlier error — don't cascade
                Ty::Named(n, _) if n == "Error" => {
                    self.err_coded(
                        span,
                        "`throws Error` is too broad — declare the specific exception type(s) you throw",
                        "E-THROWS-TOO-BROAD",
                        Some("e.g. `throws BadInput` so callers know exactly what to catch".into()),
                    );
                }
                _ if !self.is_error_type(t) => {
                    self.err_coded(
                        span,
                        format!(
                            "`throws {t}` is not allowed — a thrown type must implement `Error`"
                        ),
                        "E-THROW-TYPE",
                        Some("declare the throwing type `class Foo implements Error { … }`".into()),
                    );
                }
                _ => {}
            }
        }
    }
}
