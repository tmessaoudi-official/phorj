//! Statement checking — narrowing, loops.

use super::*;

impl Checker {
    /// Check `block` with the given flow-narrowings (`(var, narrowed-type)`) installed as shadows in
    /// a fresh child scope. Each narrowed shadow inherits its outer binding's mutability, so a
    /// `mutable` variable stays reassignable inside the narrowed block (reassignment is still checked
    /// against the narrowed type, keeping narrowing sound — the M-mut.1 smart-cast interaction). An
    /// empty narrowing list just checks the block in the current scope (no extra frame).
    pub(in crate::checker) fn check_block_narrowed(
        &mut self,
        block: &[crate::ast::Stmt],
        narrowings: &[(String, Ty)],
        span: Span,
    ) {
        if narrowings.is_empty() {
            self.check_block(block);
            return;
        }
        self.push_scope();
        for (name, ty) in narrowings {
            let m = self.lookup_binding(name).map(|(_, m)| m).unwrap_or(false);
            self.declare_narrowed(name, ty.clone(), m, span); // DEC-339: synthesized, not authored
        }
        // The block's statements run in the SAME scope as its shadows (`check_block` would push a
        // second one), so a direct assignment finds its shadow innermost — DEC-537's "direct" test.
        self.check_body(block);
        self.pop_scope();
    }

    /// The variables a boolean condition narrows when it evaluates to `polarity` (`true` = then-branch,
    /// `false` = else-branch), as `(var, narrowed-type)` shadows. Flow-narrowing engine (S5.3); a `&self`
    /// query (installation is the caller's job). Sources: `x instanceof T` (true ⇒ `T`; false ⇒ the
    /// remaining union members), `x == null` / `x != null` over a `T?` (both polarities), `!c` (flips
    /// polarity), and `a && b` (true side) / `a || b` (false side, De Morgan).
    pub(in crate::checker) fn check_for(&mut self, stmt: &crate::ast::Stmt) {
        if let crate::ast::Stmt::For {
            ty,
            name,
            val,
            iter,
            body,
            span,
        } = stmt
        {
            let iter_ty = self.check_expr(iter);
            self.push_scope();
            if let Some((vty, vname)) = val {
                // B1 two-binding form `for (K k, V v in map)` — requires a `Map<K, V>`. The first
                // binding takes the key type, the second the value type.
                let (kt, vt) = match iter_ty {
                    Ty::Map(k, v) => {
                        self.record_key_read(Some(&k), *span);
                        (*k, *v)
                    }
                    Ty::Error => (Ty::Error, Ty::Error),
                    other => {
                        self.err(
                            *span,
                            format!(
                                "two-binding `for (k, v in …)` requires a Map, found `{other}`"
                            ),
                        );
                        (Ty::Error, Ty::Error)
                    }
                };
                let kd = self.bind_loop_var(ty, name, &kt, *span);
                self.declare(name, kd.clone(), *span);
                let vd = self.bind_loop_var(vty, vname, &vt, *span);
                self.declare(vname, vd.clone(), *span);
                // DEC-280: record inferred bindings for post-check AST materialization
                // (Invariant 7 — the VM compiler must see the concrete operand types).
                let rk = matches!(ty, crate::ast::Type::Infer(_)).then_some(kd);
                let rv = matches!(vty, crate::ast::Type::Infer(_)).then_some(vd);
                if rk.is_some() || rv.is_some() {
                    self.for_bind_resolutions.insert(span.start, (rk, rv));
                }
            } else {
                let elem = match iter_ty {
                    // B1 iteration protocol: a `List<T>` or `Set<T>` iterates its elements (`T`).
                    Ty::List(e) | Ty::Set(e) => *e,
                    // A `string` iterates its characters, each a 1-char `string`.
                    Ty::String => Ty::String,
                    // A `Map<K, V>` requires the two-binding form.
                    Ty::Map(_, _) => {
                        self.err(
                            *span,
                            "iterating a Map needs two bindings — `for (K k, V v in map)`"
                                .to_string(),
                        );
                        Ty::Error
                    }
                    Ty::Error => Ty::Error,
                    // DEC-257: an `Iterator<E>` implementor (or an `Iterator<E>`-typed value)
                    // iterates its element type via the hasNext/next pull protocol. The loop is
                    // lowered to a while-pull BLOCK before any backend (`lower_foreach_iter`);
                    // the concrete methods' throws are discharged HERE (the ruled
                    // auto-propagation: caught by an enclosing try, or the enclosing function
                    // declares them — same rule as any bare throwing call).
                    Ty::Named(ref n, ref cargs) if self.iterator_elem(n, cargs).is_some() => {
                        let (elem, throws) = self.iterator_elem(n, cargs).expect("guard checked");
                        self.for_iter_lowerings.insert(span.start);
                        // The ruled auto-propagation: a throwing iterator's foreach is legal when
                        // each fault is caught by an enclosing `try` OR declared by the enclosing
                        // function (the union a `?` pull would give — the lowered pulls unwind
                        // identically at runtime either way).
                        for e in &throws {
                            if !self.covered_by_try(e) && !self.throws_declared(e) {
                                self.err_coded(
                                    *span,
                                    format!(
                                        "iterating this value can throw `{e}` (its `hasNext`/`next` declare it), which is not handled here"
                                    ),
                                    "E-CALL-UNHANDLED",
                                    Some(format!(
                                        "wrap the loop in `try {{ … }} catch ({e} e) {{ … }}`, or declare `throws {e}` on the enclosing function"
                                    )),
                                );
                            }
                        }
                        elem
                    }
                    other => {
                        let hint = if matches!(&other, Ty::Named(n, _)
                            if self.class_implements.get(n.as_str())
                                .is_some_and(|is| is.iter().any(|i| i == "Iterator" || i == "ThrowingIterator")))
                        {
                            // The parent is generic and named without its arguments (DEC-856), so
                            // nothing says what the elements are.
                            " (it implements `Iterator` or `ThrowingIterator` only through a parent: \
                             name that interface on the class itself to loop over it)"
                        } else {
                            ""
                        };
                        self.err(
                            *span,
                            format!(
                                "`for`-`in` requires a List, Set, string, Map, or an `Iterator<T>` implementor, found `{other}`{hint}"
                            ),
                        );
                        Ty::Error
                    }
                };
                let declared = self.bind_loop_var(ty, name, &elem, *span);
                self.declare(name, declared.clone(), *span);
                if matches!(ty, crate::ast::Type::Infer(_)) {
                    self.for_bind_resolutions
                        .insert(span.start, (Some(declared), None));
                }
            }
            self.loop_depth += 1;
            for s in body {
                self.check_stmt(s);
            }
            self.loop_depth -= 1;
            self.pop_scope();
        }
    }

    /// Resolve a loop-variable annotation against the element type it iterates. An inferred binding
    /// (`var x` / `foreach … as x`) takes the element type directly; an explicit `T x` is validated
    /// against it (`E`-less diagnostic on mismatch). Returns the binding's resolved type.
    pub(in crate::checker) fn bind_loop_var(
        &mut self,
        ty: &crate::ast::Type,
        name: &str,
        elem: &Ty,
        span: Span,
    ) -> Ty {
        if matches!(ty, crate::ast::Type::Infer(_)) {
            elem.clone()
        } else {
            let d = self.resolve_type(ty);
            let d = Self::with_task_errors(d, elem);
            if !self.ty_assignable(elem, &d) {
                self.err(
                    span,
                    format!("loop variable `{name}` declared `{d}` but iterating `{elem}`"),
                );
            }
            d
        }
    }

    /// `while (cond) { .. }` / `do { .. } while (cond);` (M-mut.3). The condition must be `bool` and
    /// is checked in the loop's *outer* scope (the body's own bindings are not visible to it — true
    /// for do-while too, matching the interpreter's scope-pop-before-retest).
    pub(in crate::checker) fn check_while(
        &mut self,
        cond: &crate::ast::Expr,
        body: &[crate::ast::Stmt],
        _post_cond: bool,
        span: Span,
    ) {
        let ct = self.check_expr(cond);
        if !self.ty_assignable(&ct, &Ty::Bool) {
            self.err(span, format!("loop condition must be `bool`, found `{ct}`"));
        }
        self.push_scope();
        self.loop_depth += 1;
        for s in body {
            self.check_stmt(s);
        }
        self.loop_depth -= 1;
        self.pop_scope();
    }

    /// C-style `for (init; cond; step) { .. }` (M-mut.3). `init`'s binding lives in the loop's own
    /// scope and is visible to `cond`/`step`/`body`; `cond` (if present) must be `bool`.
    pub(in crate::checker) fn check_cfor(
        &mut self,
        init: Option<&crate::ast::Stmt>,
        cond: Option<&crate::ast::Expr>,
        step: Option<&crate::ast::Stmt>,
        body: &[crate::ast::Stmt],
    ) {
        self.push_scope();
        if let Some(s) = init {
            self.check_stmt(s);
        }
        if let Some(c) = cond {
            let ct = self.check_expr(c);
            if !self.ty_assignable(&ct, &Ty::Bool) {
                self.err(
                    Self::expr_span(c),
                    format!("loop condition must be `bool`, found `{ct}`"),
                );
            }
        }
        // `step` runs each iteration (not the loop body) but is checked once; a bare `break`/
        // `continue` in `step` is nonsensical, so it is NOT inside the loop-depth bump.
        if let Some(s) = step {
            self.check_stmt(s);
        }
        self.loop_depth += 1;
        for s in body {
            self.check_stmt(s);
        }
        self.loop_depth -= 1;
        self.pop_scope();
    }
}
