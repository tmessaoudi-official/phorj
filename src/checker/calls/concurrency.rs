//! Call checking — the green-thread forms: `spawn`, `Channel` and `Task` (split from `variants.rs`).

use super::*;

impl Checker {
    /// `spawn <call>` — type a green-task spawn (M6 W4 / S4.3). The operand must be a call; its return
    /// type `T` becomes the handle type `Task<T>`. A `void`/`never` call can't be a task payload this
    /// slice (the `join` result would be uncapturable) — `E-SPAWN-VOID`. The result types as
    /// `Ty::Named("Task", [T, errors…])`: the nominal shape `resolve_type` produces for a `Task<T>`
    /// annotation, then the errors the call can throw, which `join` throws (DEC-862).
    pub(in crate::checker) fn check_spawn(&mut self, call: &crate::ast::Expr, span: Span) -> Ty {
        if !matches!(
            call,
            crate::ast::Expr::Call { .. } | crate::ast::Expr::ParentCall { .. }
        ) {
            let _ = self.check_expr(call); // surface nested errors
            return self.err_coded(
                span,
                "`spawn` must be applied to a function or method call, e.g. `spawn work(x)`",
                "E-SPAWN-NOT-CALL",
                Some("`spawn` starts a task from a call; it cannot wrap a plain value".into()),
            );
        }
        // The call throws where the task is joined, not here: collect its errors as `?` does.
        let outer = std::mem::take(&mut self.propagate_sink);
        self.skip_throws_discharge = true;
        let result = self.check_expr(call);
        self.skip_throws_discharge = false;
        let errors = std::mem::replace(&mut self.propagate_sink, outer);
        match result {
            Ty::Error => Ty::Error,
            t @ (Ty::Void | Ty::Never) => self.err_coded(
                span,
                format!("a `spawn`ned call must return a value, found `{t}`"),
                "E-SPAWN-VOID",
                Some(
                    "spawn a call that returns a value; fire-and-forget void tasks are a follow-up"
                        .into(),
                ),
            ),
            t => {
                let mut args = vec![t];
                args.extend(errors);
                Ty::Named("Task".into(), args)
            }
        }
    }

    /// The type a binding declared `declared` takes from `actual`: `Task<int> t = spawn f();` keeps the
    /// errors `f` throws, which the written type has no place for (DEC-862).
    pub(in crate::checker) fn with_task_errors(declared: Ty, actual: &Ty) -> Ty {
        match (declared, actual) {
            (Ty::Named(n, d), Ty::Named(m, a))
                if n == "Task" && m == "Task" && d.len() == 1 && a.len() > 1 && d[0] == a[0] =>
            {
                actual.clone()
            }
            (Ty::List(d), Ty::List(a)) => Ty::List(Box::new(Self::with_task_errors(*d, a))),
            (Ty::Optional(d), Ty::Optional(a)) => {
                Ty::Optional(Box::new(Self::with_task_errors(*d, a)))
            }
            (declared, _) => declared,
        }
    }

    /// `true` if `e` is exactly the built-in channel constructor `Channel.new()` (M6 W4). Used by the
    /// `VarDecl` checker to type it from the binding's `Channel<T>` annotation (the static call has no
    /// argument to infer `T` from).
    pub(in crate::checker) fn is_channel_new(e: &crate::ast::Expr) -> bool {
        matches!(
            e,
            crate::ast::Expr::Call { callee, .. }
                if matches!(&**callee, crate::ast::Expr::Member { object, name, safe: false, .. }
                    if name == "create" && matches!(&**object, crate::ast::Expr::Ident(h, _) if h == "Channel"))
        )
    }

    /// Static call on a built-in concurrency type — `Channel.new()` / (no `Task` statics yet). Reached
    /// only when `Channel.new()` is used **without** a `Channel<T>` binding context (e.g. `return
    /// Channel.new();`): with no argument to infer the element type, an explicit annotation is required
    /// (`E-CHANNEL-ANNOTATION`). The annotated-`VarDecl` path types it directly and never funnels here.
    pub(in crate::checker) fn check_concurrency_static(
        &mut self,
        head: &str,
        name: &str,
        args: &[crate::ast::Expr],
        span: Span,
    ) -> Ty {
        for a in args {
            self.check_expr(a);
        }
        match (head, name) {
            ("Channel", "create") => self.err_coded(
                span,
                "`Channel.create()` needs a `Channel<T>` annotation to fix its element type".to_string(),
                "E-CHANNEL-ANNOTATION",
                Some("bind it to an annotated local first, e.g. `Channel<int> ch = Channel.create();`".into()),
            ),
            ("Channel", other) => self.err_coded(
                span,
                format!("`Channel` has no static method `{other}` — did you mean `Channel.create()`?"),
                "E-CONCURRENCY-METHOD",
                None,
            ),
            (_, other) => self.err_coded(
                span,
                format!("`{head}` has no static method `{other}`"),
                "E-CONCURRENCY-METHOD",
                None,
            ),
        }
    }

    /// Built-in method dispatch for the concurrency handle types (M6 W4): `Channel<T>` `send`/`recv`,
    /// `Task<T>` `join`, which throws the task's `errors`. `elem` is the element type `T`. Returns `None` if `name` is not a known
    /// built-in method, so the caller falls through to ordinary class-method dispatch.
    pub(in crate::checker) fn check_concurrency_method(
        &mut self,
        head: &str,
        elem: &Ty,
        errors: &[Ty],
        name: &str,
        args: &[crate::ast::Expr],
        span: Span,
    ) -> Option<Ty> {
        let skip = std::mem::take(&mut self.skip_throws_discharge);
        match (head, name) {
            ("Channel", "send") => {
                if args.len() != 1 {
                    return Some(self.err_coded(
                        span,
                        format!("`send` takes exactly one argument, got {}", args.len()),
                        "E-CONCURRENCY-ARITY",
                        None,
                    ));
                }
                let at = self.check_expr(&args[0]);
                if !self.ty_assignable(&at, elem) {
                    self.err_assign(span, &at, elem);
                }
                Some(Ty::Void)
            }
            ("Channel", "receive") => {
                if !args.is_empty() {
                    return Some(self.err_coded(
                        span,
                        "`receive` takes no arguments".to_string(),
                        "E-CONCURRENCY-ARITY",
                        None,
                    ));
                }
                Some(elem.clone())
            }
            ("Task", "join") => {
                if !args.is_empty() {
                    return Some(self.err_coded(
                        span,
                        "`join` takes no arguments".to_string(),
                        "E-CONCURRENCY-ARITY",
                        None,
                    ));
                }
                for e in errors {
                    self.route_call_throw(skip, "join", e, span);
                }
                Some(elem.clone())
            }
            _ => {
                for a in args {
                    self.check_expr(a);
                }
                Some(self.err_coded(
                    span,
                    format!("`{head}<T>` has no method `{name}`"),
                    "E-CONCURRENCY-METHOD",
                    None,
                ))
            }
        }
    }
}
