//! Cross-package name-resolution walkers (M-Decomp W3.2): the recursive AST rewrite
//! that mangles/qualifies definitions and call sites. Driven by `load_project`, which
//! builds the `ResolveCtx` (kept in mod.rs); these fns only read it.

use super::resolve_stmts::resolve_block;
use super::*;

/// Resolve a type *name* to its mangled FQN, or `None` if it is a local (`package Main`) type or a
/// built-in (left bare). A terminal type-import binding (unified `import`) wins; otherwise a same-package sibling type
/// (a library type referencing another type in its own package).
pub(super) fn resolve_type_ref(name: &str, ctx: &ResolveCtx) -> Option<String> {
    if ctx.type_params.borrow().iter().any(|p| p == name) {
        return None;
    }
    if let Some(m) = ctx.type_imports.get(name) {
        // Cross-package terminal import — already visibility-checked in `build_type_imports`.
        return Some(m.clone());
    }
    let key = (ctx.package.join("."), name.to_string());
    if let Some(m) = ctx.types.get(&key) {
        // Same-package sibling type: enforce file-scoped `private` (visibility modifiers). Here the
        // referrer and definition share a package, so the lattice only ever yields `E-VIS-PRIVATE`.
        if let Some(info) = ctx.prov_types.get(&key) {
            if let Some(code) = vis_violation(info, ctx.file, &ctx.package.join(".")) {
                ctx.violations.borrow_mut().push(format!(
                    "{}: type `{name}` is private to `{}` — mark it `internal` (package-wide) or \
                     `public` (everywhere) to use it from another file [{code}]",
                    one_line(ctx.file.display()),
                    one_line(info.file.display()),
                ));
            }
        }
        return Some(m.clone());
    }
    None
}

/// Rewrite every type *name* inside a type annotation to its mangled FQN (cross-package types).
/// Mirrors the exhaustive `Type` walk of `checker::erase_generics`'s `rty`; recurses through generic
/// arguments, optionals, and function types so a `List<Point>` or `(Point) -> Point` resolves too.
pub(super) fn resolve_type(ty: &Type, ctx: &ResolveCtx) -> Type {
    match ty {
        Type::Named { name, args, span } => Type::Named {
            name: resolve_type_ref(name, ctx).unwrap_or_else(|| name.clone()),
            args: args.iter().map(|a| resolve_type(a, ctx)).collect(),
            span: *span,
        },
        Type::Optional { inner, span } => Type::Optional {
            inner: Box::new(resolve_type(inner, ctx)),
            span: *span,
        },
        Type::Function {
            params,
            ret,
            throws,
            span,
        } => Type::Function {
            params: params.iter().map(|p| resolve_type(p, ctx)).collect(),
            ret: Box::new(resolve_type(ret, ctx)),
            // DEC-222: a thrown type name mangles across packages exactly like any other type.
            throws: throws.iter().map(|t| resolve_type(t, ctx)).collect(),
            span: *span,
        },
        // A union resolves each member (a cross-package member name mangles like anywhere else), M-RT S4.
        Type::Union(members, span) => Type::Union(
            members.iter().map(|m| resolve_type(m, ctx)).collect(),
            *span,
        ),
        // An intersection resolves each member likewise (M-RT S5).
        Type::Intersection(members, span) => Type::Intersection(
            members.iter().map(|m| resolve_type(m, ctx)).collect(),
            *span,
        ),
        // A tuple resolves each member type likewise (DEC-288).
        Type::Tuple(members, labels, span) => Type::Tuple(
            members.iter().map(|m| resolve_type(m, ctx)).collect(),
            labels.clone(),
            *span,
        ),
        // `[T; N]`: resolve the element's type name (a cross-package `[Point; 2]` mangles its element).
        Type::FixedList { elem, len, span } => Type::FixedList {
            elem: Box::new(resolve_type(elem, ctx)),
            len: *len,
            span: *span,
        },
        Type::Infer(s) => Type::Infer(*s),
        Type::Erased(s, i) => Type::Erased(*s, *i),
    }
}

pub(super) fn resolve_expr(expr: Expr, ctx: &ResolveCtx) -> Expr {
    match expr {
        Expr::Call {
            callee,
            args,
            type_args,
            span,
        } => resolve_call(*callee, args, type_args, span, ctx),
        Expr::Member {
            object,
            name,
            safe,
            sep: _,
            span,
        } => Expr::Member {
            object: Box::new(resolve_expr(*object, ctx)),
            name,
            safe,
            sep: crate::ast::MemberSep::Dot,
            span,
        },
        Expr::Index {
            object,
            index,
            span,
        } => Expr::Index {
            object: Box::new(resolve_expr(*object, ctx)),
            index: Box::new(resolve_expr(*index, ctx)),
            span,
        },
        Expr::Unary { op, expr, span } => Expr::Unary {
            op,
            expr: Box::new(resolve_expr(*expr, ctx)),
            span,
        },
        Expr::Binary { op, lhs, rhs, span } => Expr::Binary {
            op,
            lhs: Box::new(resolve_expr(*lhs, ctx)),
            rhs: Box::new(resolve_expr(*rhs, ctx)),
            span,
        },
        Expr::Force { inner, span } => Expr::Force {
            inner: Box::new(resolve_expr(*inner, ctx)),
            span,
        },
        Expr::Propagate { inner, span } => Expr::Propagate {
            inner: Box::new(resolve_expr(*inner, ctx)),
            span,
        },
        Expr::CloneWith {
            object,
            fields,
            span,
        } => Expr::CloneWith {
            object: Box::new(resolve_expr(*object, ctx)),
            fields: fields
                .into_iter()
                .map(|(n, e)| (n, resolve_expr(e, ctx)))
                .collect(),
            span,
        },
        Expr::List(items, span) => Expr::List(
            items.into_iter().map(|e| resolve_expr(e, ctx)).collect(),
            span,
        ),
        // A map literal `[k => v]` — resolve both the key and the value of every pair, so a
        // cross-package qualified call or type reference inside a map (e.g. `["k" => new Str(M.f())]`)
        // is rewritten just like one inside a list. Without this arm a map literal fell into the
        // `leaf` catch-all and its sub-expressions were left unresolved (the multi-package gap).
        Expr::Map(pairs, span) => Expr::Map(
            pairs
                .into_iter()
                .map(|(k, v)| (resolve_expr(k, ctx), resolve_expr(v, ctx)))
                .collect(),
            span,
        ),
        Expr::Str(parts, span) => Expr::Str(
            parts
                .into_iter()
                .map(|p| match p {
                    StrPart::Expr(e) => StrPart::Expr(Box::new(resolve_expr(*e, ctx))),
                    lit => lit,
                })
                .collect(),
            span,
        ),
        // `html"…"` holes can carry cross-package calls, so resolve them like string holes (the
        // literal itself is desugared later, by the post-check `checker::resolve_html` pass).
        Expr::Html(parts, span) => Expr::Html(
            parts
                .into_iter()
                .map(|p| match p {
                    StrPart::Expr(e) => StrPart::Expr(Box::new(resolve_expr(*e, ctx))),
                    lit => lit,
                })
                .collect(),
            span,
        ),
        Expr::Match {
            scrutinee,
            arms,
            span,
        } => Expr::Match {
            scrutinee: Box::new(resolve_expr(*scrutinee, ctx)),
            arms: arms
                .into_iter()
                .map(|a| MatchArm {
                    pattern: super::resolve_patterns::resolve_pattern(a.pattern, ctx),
                    guard: a.guard.map(|g| resolve_expr(g, ctx)),
                    body: resolve_expr(a.body, ctx),
                    span: a.span,
                })
                .collect(),
            span,
        },
        Expr::Range {
            start,
            end,
            inclusive,
            span,
        } => Expr::Range {
            start: Box::new(resolve_expr(*start, ctx)),
            end: Box::new(resolve_expr(*end, ctx)),
            inclusive,
            span,
        },
        Expr::Throw { value, span } => Expr::Throw {
            value: Box::new(resolve_expr(*value, ctx)),
            span,
        },
        Expr::If {
            cond,
            then_expr,
            else_expr,
            span,
        } => Expr::If {
            cond: Box::new(resolve_expr(*cond, ctx)),
            then_expr: Box::new(resolve_expr(*then_expr, ctx)),
            else_expr: Box::new(resolve_expr(*else_expr, ctx)),
            span,
        },
        // A bare identifier that names a cross-package type (e.g. the head of an enum access
        // `Color.Red`) resolves to the mangled FQN; the shadow guard guarantees an imported type
        // name is never also a local/variable, so rewriting every occurrence is safe.
        Expr::Ident(n, sp) => Expr::Ident(resolve_value_name(n, ctx), sp),
        Expr::InstanceOf {
            value,
            type_name,
            span,
        } => Expr::InstanceOf {
            value: Box::new(resolve_expr(*value, ctx)),
            type_name: resolve_type_ref(&type_name, ctx).unwrap_or(type_name),
            span,
        },
        // `value as TypeName` — the cast target is a type name, so (like `instanceof`) a cross-package
        // imported type must be mangled to its FQN here, before any backend sees it (M4 casting).
        Expr::Cast {
            value,
            type_name,
            span,
        } => Expr::Cast {
            value: Box::new(resolve_expr(*value, ctx)),
            type_name: resolve_type_ref(&type_name, ctx).unwrap_or(type_name),
            span,
        },
        Expr::Lambda {
            params,
            ret,
            throws,
            body,
            span,
        } => Expr::Lambda {
            params: params
                .into_iter()
                .map(|mut p| {
                    p.ty = resolve_type(&p.ty, ctx);
                    p.default = p.default.take().map(|d| Box::new(resolve_expr(*d, ctx)));
                    p
                })
                .collect(),
            ret: ret.as_ref().map(|r| resolve_type(r, ctx)),
            // DEC-222: a thrown type name mangles across packages like any other type.
            throws: throws.iter().map(|t| resolve_type(t, ctx)).collect(),
            body: match body {
                LambdaBody::Expr(e) => LambdaBody::Expr(Box::new(resolve_expr(*e, ctx))),
                LambdaBody::Block(stmts) => LambdaBody::Block(resolve_block(stmts, ctx)),
            },
            span,
        },
        // Feature C: `new <call>` — resolve the inner construction so a cross-package class/variant
        // callee is mangled to its FQN (`new Rect(…)` ⇒ `new \Acme\Geometry\Rect(…)`); the checker
        // later validates + unwraps it. Without this it would fall into the `leaf` arm unresolved.
        Expr::New(inner, span) => Expr::New(Box::new(resolve_expr(*inner, ctx)), span),
        // A `parent(Ancestor).m(args)` / `parent.m(args)` call: mangle the named ancestor to its FQN
        // (a cross-package parent class imported via a type import — unified `import`) so the lexical ancestor lookup
        // matches the mangled `extends` chain, and resolve the call arguments. Without this arm it
        // fell into the `leaf` catch-all and a cross-package `parent(Animal)` failed E-PARENT-NOT-ANCESTOR.
        Expr::ParentCall {
            ancestor,
            method,
            args,
            span,
        } => Expr::ParentCall {
            ancestor: ancestor.map(|a| resolve_type_ref(&a, ctx).unwrap_or(a)),
            method,
            args: args.into_iter().map(|e| resolve_expr(e, ctx)).collect(),
            span,
        },
        // DEC-356 / K8 (2026-09-02): the eight variants a named `leaf => leaf` used to swallow. Four
        // were LIVE defects in a library file — a same-package call inside a tuple literal, a
        // named-argument value or a pipe, and a type argument of `new List<T>()`, all reported as
        // `unknown function` / `unknown type` on the merged unit (`tests/project.rs`).
        Expr::Tuple(items, labels, span) => Expr::Tuple(
            items.into_iter().map(|e| resolve_expr(e, ctx)).collect(),
            labels,
            span,
        ),
        Expr::NamedArg {
            name,
            value,
            slot,
            span,
        } => Expr::NamedArg {
            name,
            value: Box::new(resolve_expr(*value, ctx)),
            slot,
            span,
        },
        Expr::NewColl { kind, args, span } => Expr::NewColl {
            kind,
            args: args.iter().map(|t| resolve_type(t, ctx)).collect(),
            span,
        },
        Expr::Pipe { lhs, rhs, span } => Expr::Pipe {
            lhs: Box::new(resolve_expr(*lhs, ctx)),
            rhs: Box::new(resolve_expr(*rhs, ctx)),
            span,
        },
        Expr::Spawn { call, span } => Expr::Spawn {
            call: Box::new(resolve_expr(*call, ctx)),
            span,
        },
        // A template tag names a function (function mode) or a type (protocol mode) exactly as a
        // bare identifier does, so it resolves through the same chain (scout row 5h1).
        Expr::TaggedTemplate { tag, parts, span } => Expr::TaggedTemplate {
            tag: resolve_value_name(tag, ctx),
            parts: parts
                .into_iter()
                .map(|p| match p {
                    StrPart::Expr(e) => StrPart::Expr(Box::new(resolve_expr(*e, ctx))),
                    lit => lit,
                })
                .collect(),
            span,
        },
        Expr::Inject {
            ty,
            qualified,
            span,
        } => Expr::Inject {
            ty: ty.as_ref().map(|t| resolve_type(t, ctx)),
            qualified,
            span,
        },
        // Checker-constructed (overload selection runs after loading) — it can never reach the
        // loader; kept explicit rather than folded into the leaf set so the claim stays visible.
        sel @ Expr::OverloadSelect { .. } => sel,
        // Leaves carry no nested call site or type name — the single-sourced set (DEC-356), so a new
        // `Expr` variant with sub-expressions fails to compile here instead of being swallowed. `Ident`
        // is in that set but is rewritten above (function/type references), hence the allow.
        #[allow(unreachable_patterns)]
        leaf @ (crate::expr_leaves!()) => leaf,
    }
}

/// Resolve a bare identifier in value position — also a template tag's name: a same-package or
/// imported type, then a same-package function (visibility enforced), then a member-imported
/// function (DEC-197), else the name as written.
fn resolve_value_name(n: String, ctx: &ResolveCtx) -> String {
    if let Some(m) = resolve_type_ref(&n, ctx) {
        m
    } else if let Some(f) = ctx
        .defined
        .get(&(ctx.package.join("."), n.clone()))
        .cloned()
    {
        // A bare reference to a same-package function used as a *value* (a first-class
        // function reference, e.g. `var f = dbl;` or passing `dbl` to a higher-order call):
        // mangle it to its FQN so the backends resolve the (mangled) function, mirroring the
        // call-site path in `resolve_call`. For `package Main` the mangle is a no-op (bare
        // name preserved), so single-package programs are byte-identical. Visibility is
        // enforced exactly as for a same-package call.
        check_fn_visibility(ctx, &ctx.package.join("."), &n);
        f
    } else if let Some(mangled) = ctx.function_imports.get(&n).cloned() {
        // DEC-197: a bare member-imported cross-package function used as a VALUE
        // (`import App.Text.banner; var f = banner;`) — the value-position mirror of the
        // call-position arm in `resolve_call`, so "scope = all functions" holds for first-class
        // references too. Resolves AFTER the same-package table (`local > user fn > imported`);
        // visibility was enforced when the import map was built (`build_function_imports`).
        mangled
    } else {
        n
    }
}

/// Resolve a call. A bare `Ident` head resolves against the caller's own package (mangled if that
/// package is non-`main`; a no-op for `main`, and for variants/classes/unknowns which aren't in the
/// function table). A `Member` head `q.name` is a qualified user call iff `q` is a non-`core` import
/// leaf whose target package defines `name` — rewritten to a bare call on the mangled name;
/// otherwise it is a native call or a method on a value and is left intact (receiver resolved).
/// Buffer a function-visibility violation against `ctx.violations` (no-op when visible). `pkg` is the
/// package the function lives in — the referrer's package for a bare call, the import target for a
/// qualified `q.fn()` call.
pub(super) fn check_fn_visibility(ctx: &ResolveCtx, pkg: &str, name: &str) {
    if let Some(info) = ctx.prov_fns.get(&(pkg.to_string(), name.to_string())) {
        if let Some(code) = vis_violation(info, ctx.file, &ctx.package.join(".")) {
            ctx.violations.borrow_mut().push(format!(
                "{}: function `{name}` is not visible here — it is `{}` in package `{}`; widen its \
                 visibility to call it [{code}]",
                one_line(ctx.file.display()),
                vis_word(info.vis),
                if pkg.is_empty() { "main" } else { pkg },
            ));
        }
    }
}

pub(super) fn resolve_call(
    callee: Expr,
    args: Vec<Expr>,
    type_args: Vec<Type>,
    span: Span,
    ctx: &ResolveCtx,
) -> Expr {
    let args: Vec<Expr> = args.into_iter().map(|a| resolve_expr(a, ctx)).collect();
    // DEC-208 slice A: turbofish type arguments name types like any other annotation, so they mangle too.
    let type_args = type_args.iter().map(|t| resolve_type(t, ctx)).collect();
    match callee {
        Expr::Ident(n, isp) => {
            // A type name wins (a constructor call `Point(x)` — a name is a type XOR a function in a
            // file, guarded by `E-TYPE-IMPORT-SHADOW`); else the same-package function table.
            let resolved = if let Some(t) = resolve_type_ref(&n, ctx) {
                t
            } else if let Some(f) = ctx
                .defined
                .get(&(ctx.package.join("."), n.clone()))
                .cloned()
            {
                // Same-package function: enforce file-scoped `private` (visibility modifiers).
                check_fn_visibility(ctx, &ctx.package.join("."), &n);
                f
            } else if let Some(mangled) = ctx.function_imports.get(&n).cloned() {
                // DEC-197: a bare member-imported cross-package function (`import App.Utils.helper;`
                // ⇒ `helper(…)`). Resolved AFTER the same-package table (`local > user fn > imported`);
                // visibility was already enforced when the import map was built (`build_function_imports`),
                // and the rewrite target is the SAME mangled FQN a qualified `Utils.helper(…)` call
                // produces, so byte-identity is inherited from the proven qualified cross-package path.
                mangled
            } else {
                n
            };
            Expr::Call {
                callee: Box::new(Expr::Ident(resolved, isp)),
                args,
                type_args,
                span,
            }
        }
        Expr::Member {
            object,
            name,
            safe,
            sep: _,
            span: msp,
        } => {
            if !safe {
                if let Expr::Ident(q, _) = object.as_ref() {
                    if let Some(target) = ctx.user_imports.get(q) {
                        if let Some(mangled) = ctx.defined.get(&(target.join("."), name.clone())) {
                            // Cross-package qualified call: enforce `internal`/`public`.
                            check_fn_visibility(ctx, &target.join("."), &name);
                            return Expr::Call {
                                callee: Box::new(Expr::Ident(mangled.clone(), msp)),
                                args,
                                type_args,
                                span,
                            };
                        }
                    }
                }
            }
            Expr::Call {
                callee: Box::new(Expr::Member {
                    object: Box::new(resolve_expr(*object, ctx)),
                    name,
                    safe,
                    sep: crate::ast::MemberSep::Dot,
                    span: msp,
                }),
                args,
                type_args,
                span,
            }
        }
        other => Expr::Call {
            callee: Box::new(resolve_expr(other, ctx)),
            args,
            type_args,
            span,
        },
    }
}
