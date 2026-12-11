//! Program pass — entry walk: whole-program check, tests, static field-init forward-ref guard.

use super::*;

/// Walk a field initializer (Feature B) for a read of a **not-yet-initialized** field — returns the
/// first forbidden name reached via `this.X`. A BARE name is never checked here: it can never read a
/// field (any bare field read is `E-BARE-FIELD`), so treating one as a read only rejected valid
/// programs — a global `k()` beside a later field `k` — and needed match-binder scoping to stay
/// correct (panel 2026-10-08, rounds 1–4). Lambda bodies are skipped: a lambda that
/// touches `this` is independently rejected (`E-LAMBDA-THIS`), so a closure default cannot smuggle in
/// a forward reference. The set is the fields that are *not* available when this initializer runs.
/// The fields a `match (this)` reads through its arms' struct patterns, each with the span of the
/// pattern that names it (INIT-READ-VIA-STRUCT-PATTERN, 2026-12-09). A field step whose sub-pattern
/// needs the value (a binding, a literal, a nested pattern) reads it on every leg; a `_` step reads
/// nothing on any leg (whether it should is DEC-660, PENDING). Only top-level struct patterns read
/// `this`, and only those whose class `this` can be (`this_types`, from
/// [`Checker::this_pattern_types`]): an arm on an unrelated class never matches, so it reads nothing.
pub(in crate::checker) fn this_pattern_reads<'a>(
    arms: &'a [crate::ast::MatchArm],
    this_types: &std::collections::HashSet<String>,
) -> Vec<(&'a str, crate::token::Span)> {
    use crate::ast::Pattern;
    arms.iter()
        .filter_map(|a| match &a.pattern {
            Pattern::Struct {
                type_name,
                fields,
                span,
            } if this_types.contains(type_name) => Some((fields, *span)),
            _ => None,
        })
        .flat_map(|(fields, span)| {
            fields
                .iter()
                .filter(|f| !matches!(f.pat, Pattern::Wildcard(_)))
                .map(move |f| (f.field.as_str(), span))
        })
        .collect()
}

pub(in crate::checker) fn field_init_forbidden_ref(
    e: &crate::ast::Expr,
    forbidden: &std::collections::HashSet<String>,
    this_types: &std::collections::HashSet<String>,
) -> Option<String> {
    use crate::ast::{Expr, StrPart};
    use std::collections::HashSet;
    fn walk(e: &Expr, f: &HashSet<String>, t: &HashSet<String>, out: &mut Option<String>) {
        if out.is_some() {
            return;
        }
        match e {
            Expr::Member { object, name, .. } => {
                if matches!(&**object, Expr::This(_)) && f.contains(name) {
                    *out = Some(name.clone());
                } else {
                    walk(object, f, t, out);
                }
            }
            Expr::Str(parts, _) | Expr::Html(parts, _) | Expr::TaggedTemplate { parts, .. } => {
                for p in parts {
                    if let StrPart::Expr(x) = p {
                        walk(x, f, t, out);
                    }
                }
            }
            Expr::List(xs, _) | Expr::Tuple(xs, ..) => xs.iter().for_each(|x| walk(x, f, t, out)),
            Expr::Map(ps, _) => ps.iter().for_each(|(k, v)| {
                walk(k, f, t, out);
                walk(v, f, t, out);
            }),
            Expr::Unary { expr, .. } => walk(expr, f, t, out),
            Expr::Force { inner, .. } | Expr::Propagate { inner, .. } => walk(inner, f, t, out),
            Expr::Binary { lhs, rhs, .. } | Expr::Pipe { lhs, rhs, .. } => {
                walk(lhs, f, t, out);
                walk(rhs, f, t, out);
            }
            Expr::InstanceOf { value, .. } | Expr::Cast { value, .. } => walk(value, f, t, out),
            Expr::Call { callee, args, .. } => {
                walk(callee, f, t, out);
                args.iter().for_each(|a| walk(a, f, t, out));
            }
            Expr::Index { object, index, .. } => {
                walk(object, f, t, out);
                walk(index, f, t, out);
            }
            Expr::Match {
                scrutinee, arms, ..
            } => {
                walk(scrutinee, f, t, out);
                // `match (this) { R { x: a } => … }` reads `this.x` when the arm is tried.
                if matches!(&**scrutinee, Expr::This(_)) {
                    if let Some((name, _)) = this_pattern_reads(arms, t)
                        .into_iter()
                        .find(|(n, _)| f.contains(*n))
                    {
                        *out = Some(name.to_string());
                        return;
                    }
                }
                for a in arms {
                    if let Some(g) = &a.guard {
                        walk(g, f, t, out);
                    }
                    walk(&a.body, f, t, out);
                }
            }
            Expr::Range { start, end, .. } => {
                walk(start, f, t, out);
                walk(end, f, t, out);
            }
            Expr::Throw { value, .. } => walk(value, f, t, out),
            Expr::If {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                walk(cond, f, t, out);
                walk(then_expr, f, t, out);
                walk(else_expr, f, t, out);
            }
            Expr::CloneWith { object, fields, .. } => {
                walk(object, f, t, out);
                fields.iter().for_each(|(_, v)| walk(v, f, t, out));
            }
            // A construction, a named argument, a `parent` call and a spawned or overload-selected
            // call all evaluate their arguments while the initializer runs, so a later field read
            // through one is the same forward reference. These were skipped, and the read failed
            // only at runtime (audit A2, CD-32).
            Expr::New(inner, _) => walk(inner, f, t, out),
            Expr::NamedArg { value, .. } => walk(value, f, t, out),
            Expr::Spawn { call, .. } | Expr::OverloadSelect { call, .. } => walk(call, f, t, out),
            Expr::ParentCall { args, .. } => args.iter().for_each(|a| walk(a, f, t, out)),
            // A lambda's `this`-use is `E-LAMBDA-THIS`, so a closure default cannot smuggle a
            // forward read in (see the doc comment above).
            Expr::Lambda { .. } => {}
            // Type arguments only (`new List<int>()`), and `inject` is expanded before the checker.
            Expr::NewColl { .. } | Expr::Inject { .. } => {}
            crate::expr_leaves!() => {}
        }
    }
    let mut out = None;
    walk(e, forbidden, this_types, &mut out);
    out
}

impl Checker {
    /// The classes a struct pattern over `this` can match in `class`'s code: the class and its
    /// ancestors, and with `descendants` also its subclasses (a constructor or initializer of `class`
    /// also runs while a subclass is built). Struct patterns name classes only (E-STRUCT-PAT-TYPE).
    pub(in crate::checker) fn this_pattern_types(
        &self,
        class: &str,
        descendants: bool,
    ) -> std::collections::HashSet<String> {
        self.classes
            .keys()
            .filter(|k| self.is_subtype(class, k) || (descendants && self.is_subtype(k, class)))
            .cloned()
            .collect()
    }
}

impl Checker {
    /// Phase 2 — check every function/method body.
    pub(in crate::checker) fn check_program(&mut self, program: &Program) {
        use crate::ast::Item;
        // Reshape slice 2a: identifier casing is a hard, front-end-only rule. Run it first so its
        // diagnostics surface regardless of body-level errors (it is purely declaration-shaped).
        self.check_casing(program);
        // M5 S1: every file is packaged, never inferred. empty ⇒ no declaration; a `core` root is
        // reserved for the standard library. (Strict folder=path and loose-mode `main`-only land
        // with the project model in S2 — `docs/specs/2026-06-18-m5-project-model-design.md`.)
        if program.package.is_empty() {
            self.err_coded(
                program.span,
                "every file must declare a package (e.g. `package Main;`) as its first line",
                "E-NO-PACKAGE",
                Some(
                    "add `package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;` at the top of the file".into(),
                ),
            );
        } else if program.package[0] == "Core" {
            self.err_coded(
                program.span,
                "`Core` is a reserved package root (the standard library)",
                "E-RESERVED-PACKAGE",
                Some("use a different root, e.g. `package App;`".into()),
            );
        }
        // Reshape slice 2b: package + import path segments are PascalCase (`E-PKG-CASE`) — a 1:1
        // mapping to PHP namespaces with no casing transform. Front-end-only, so it cannot affect
        // byte-identity (every backend sees the same AST; the rule only gates which programs reach
        // them). The reserved `Main`/`Core` roots are already PascalCase. An empty package is left to
        // `E-NO-PACKAGE` above (the loop is empty), so the two never double-report.
        for seg in &program.package {
            if !is_pascal(seg) {
                self.err_coded(
                    program.span,
                    format!("package segment `{seg}` must be PascalCase"),
                    "E-PKG-CASE",
                    Some(format!("did you mean `package {}`?", to_pascal(seg))),
                );
            }
        }
        for item in &program.items {
            if let Item::Import {
                path, alias, span, ..
            } = item
            {
                // Carve-out for member imports naming a VALUE (a function or a fault intrinsic):
                // `import Core.Output.printLine;` / `import Core.Abort.panic;` deliberately end in a
                // camelCase leaf — the value's name — so the LEAF is exempt from the PascalCase segment
                // rule (DEC-196 intrinsics + DEC-197 module functions). Prefix segments are still checked
                // (`Core`/`Output` are PascalCase). Leaf validity (is it a real function/intrinsic of that
                // module?) is enforced by `resolve_function_imports`/`resolve_intrinsic_imports`, not here.
                // A type/variant member import keeps a PascalCase leaf and is checked as usual.
                let member_value_leaf = path.len() >= 3 && path.last().is_some_and(|l| is_camel(l));
                let last = path.len().saturating_sub(1);
                for (i, seg) in path.iter().enumerate() {
                    if member_value_leaf && i == last {
                        continue;
                    }
                    if !is_pascal(seg) {
                        self.err_coded(
                            *span,
                            format!("import segment `{seg}` must be PascalCase"),
                            "E-PKG-CASE",
                            Some(format!("did you mean `{}`?", to_pascal(seg))),
                        );
                    }
                }
                // An alias renames the call-site name (`import A.B as C;`). For a value-leaf import the
                // alias is a value identifier (camelCase, like the function it renames — DEC-197
                // `import Core.List.map as listMap;`); otherwise it occupies a package-qualifier position
                // and follows the same PascalCase rule as the segments.
                // DEC-459: an injected prelude's raw-native alias is isolated under a spelling that
                // is deliberately not an identifier (`NativeHttp#prelude`) — never a user spelling.
                if let Some(a) = alias.as_ref().filter(|_| !span.is_injected()) {
                    if member_value_leaf {
                        if !is_camel(a) {
                            self.err_coded(
                                *span,
                                format!(
                                    "import alias `{a}` must be camelCase (it renames a function)"
                                ),
                                "E-NAME-CASE",
                                Some(format!("did you mean `as {}`?", to_camel(a))),
                            );
                        }
                    } else if !is_pascal(a) {
                        self.err_coded(
                            *span,
                            format!("import alias `{a}` must be PascalCase"),
                            "E-PKG-CASE",
                            Some(format!("did you mean `as {}`?", to_pascal(a))),
                        );
                    }
                }
            }
        }
        self.check_no_surviving_wildcard_imports(program);
        self.check_variant_import_collisions(program);
        self.check_function_import_collisions(program);
        // Feature B-static: type-check every static field's (now arbitrary) initializer, after all
        // classes + functions are collected, with no `this` — so an initializer may call a function or
        // read another static.
        self.check_static_inits(program);
        // DEC-331 D1 / DEC-337: entries are declared by `#[Entry(kind: EntryKind.Cli|Web)]` — validate
        // every attributed candidate (target/kind/signature/duplicate). See `check_entry_points`.
        self.check_entry_points(program);
        for item in &program.items {
            match item {
                Item::Function(f) => self.check_function(f),
                // M8.5: a foreign `declare class` has only bodyless member signatures (its bodies live
                // in PHP) — skip body/definite-assignment/totality validation. It is still registered for
                // member-call resolution by the collect pass, so `new Name(…)` / `o.m(…)` type-check.
                Item::Class(c) if c.foreign => {}
                Item::Class(c) => {
                    self.check_class_attributes(c);
                    self.check_invoke_tostring_class(c); // DEC-331 D9 uniqueness
                    self.check_type_body(&c.name, &c.type_params, &c.type_param_bounds, &c.members);
                }
                // M-RT S8: a trait's method/ctor/hook bodies are checked once, in trait context
                // (correct spans, no double-reporting), with the trait's own collected members as
                // `this`. A trait has no type parameters this slice.
                Item::Trait(t) => {
                    // DEC-331 D9: enforce uniqueness on the trait too (it flattens into using classes).
                    self.check_invoke_tostring_members(&t.name, &t.members, t.span);
                    self.check_type_body(&t.name, &[], &[], &t.members);
                }
                // M-Test: a `test "name" { … }` block is checked like a `-> void` body with no `this`,
                // but only under `phg test`; in a normal build it is rejected (production code cannot
                // smuggle test blocks).
                Item::Test { name, body, span } => self.check_test(name, body, *span),
                // Interface method signatures have no body to check (the conformance/graph
                // validation ran in `collect`); enums/imports/aliases have nothing here.
                Item::Enum(_)
                | Item::Interface(_)
                | Item::Import { .. }
                | Item::TypeAlias { .. } => {}
            }
        }
    }

    /// Type-check one `test "name" { … }` item (M-Test). Outside test mode it is an error so test
    /// blocks cannot appear in production code. In test mode the body is checked like a `-> void`
    /// function body — fresh scope, no parameters, no `this`, no return value expected.
    pub(in crate::checker) fn check_test(
        &mut self,
        _name: &str,
        body: &[crate::ast::Stmt],
        span: crate::token::Span,
    ) {
        if !self.test_mode {
            self.err_coded(
                span,
                "a `test` block cannot be run, transpiled or built — it is executed by `phg test`",
                "E-TEST-OUTSIDE-TESTS",
                Some(
                    "run it with `phg test <file>` (`phg check` and the editors accept `test` items)"
                        .into(),
                ),
            );
            return;
        }
        let prev_ret = std::mem::replace(&mut self.cur_ret, Ty::Void);
        let prev_class = self.cur_class.take();
        self.check_block(body);
        self.cur_ret = prev_ret;
        self.cur_class = prev_class;
    }
}
