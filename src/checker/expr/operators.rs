//! Expression checking — unary/binary operators, `is`, casts.

use super::*;

impl Checker {
    pub(in crate::checker) fn check_unary(
        &mut self,
        op: crate::ast::UnaryOp,
        expr: &crate::ast::Expr,
        span: Span,
    ) -> Ty {
        use crate::ast::UnaryOp;
        let t = self.check_expr(expr);
        if t == Ty::Error {
            return Ty::Error;
        }
        match op {
            UnaryOp::Neg if t == Ty::Int || t == Ty::Float || t == Ty::Decimal => t,
            UnaryOp::Neg => self.err(
                span,
                format!("unary `-` requires int, float, or decimal, found `{t}`"),
            ),
            UnaryOp::Not if t == Ty::Bool => Ty::Bool,
            UnaryOp::Not => self.err(span, format!("unary `!` requires `bool`, found `{t}`")),
            UnaryOp::BitNot if t == Ty::Int => Ty::Int,
            UnaryOp::BitNot => self.err(span, format!("unary `~` requires `int`, found `{t}`")),
        }
    }

    pub(in crate::checker) fn check_binary(
        &mut self,
        op: crate::ast::BinaryOp,
        lhs: &crate::ast::Expr,
        rhs: &crate::ast::Expr,
        span: Span,
    ) -> Ty {
        use crate::ast::BinaryOp;
        let l = self.check_expr(lhs);
        let r = match op {
            BinaryOp::And => self.check_expr_narrowed(rhs, lhs, true, span), // DEC-535
            BinaryOp::Or => self.check_expr_narrowed(rhs, lhs, false, span),
            _ => self.check_expr(rhs),
        };
        if l == Ty::Error || r == Ty::Error {
            return match op {
                BinaryOp::Eq
                | BinaryOp::NotEq
                | BinaryOp::Lt
                | BinaryOp::Gt
                | BinaryOp::Le
                | BinaryOp::Ge
                | BinaryOp::And
                | BinaryOp::Or => Ty::Bool,
                // `<=>` yields an `int`, so it recovers as one — recovering as `Ty::Error` would
                // cascade a second, misleading error out of every enclosing arithmetic expression.
                BinaryOp::Spaceship => Ty::Int,
                _ => Ty::Error,
            };
        }
        match op {
            // `+` is overloaded for string concatenation (Phase 1 string slice): `string + string`
            // → `string`. It is type-directed with **no coercion** — `string + int` stays an error
            // (the typed system kills JS's `"1" + 1` footgun). Only `+` concatenates; `-`/`*`/`/`/`%`
            // remain numeric-only.
            BinaryOp::Add if l == Ty::String && r == Ty::String => Ty::String,
            // `decimal` arithmetic. All of `+ - * / %` over decimals yield `decimal`; `decimal ⊕ int`
            // (either order) widens the int and stays `decimal` — the one ergonomic coercion (qty
            // math). `/` is *exact-or-fault* at runtime (a non-terminating quotient like `1d/3d`
            // faults; use `Decimal.divide(a, b, scale, mode)` for a rounded one) and `%` is the exact
            // remainder — both type as `decimal` here. A `decimal ⊕ float` mix is the bug this
            // primitive prevents (`E-DECIMAL-FLOAT-MIX`). Checked before the int/float arm so a decimal
            // operand never reaches the matching-int-or-float test.
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
                if l == Ty::Decimal || r == Ty::Decimal =>
            {
                let other = if l == Ty::Decimal { &r } else { &l };
                match other {
                    Ty::Decimal | Ty::Int => Ty::Decimal,
                    Ty::Float => self.err_coded(
                        span,
                        "cannot mix `decimal` and `float` in arithmetic — they are distinct types"
                            .to_string(),
                        "E-DECIMAL-FLOAT-MIX",
                        Some(
                            "convert explicitly (a `float` literal `1.5` and a `decimal` `1.50d` are \
                             different); keep money math in `decimal`"
                                .into(),
                        ),
                    ),
                    _ => self.err(
                        span,
                        format!("`decimal` arithmetic requires a `decimal` or `int` operand, found `{l}` and `{r}`"),
                    ),
                }
            }
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                if (l == Ty::Int && r == Ty::Int) || (l == Ty::Float && r == Ty::Float) {
                    l
                } else if op == BinaryOp::Add && (l == Ty::String || r == Ty::String) {
                    self.err(span, format!("`+` concatenates two `string`s or adds two numbers — no coercion; found `{l}` and `{r}`"))
                } else {
                    self.err(span, format!("arithmetic requires matching int or float operands, found `{l}` and `{r}`"))
                }
            }
            // `**` power is type-directed like the other arithmetic ops but never concatenates:
            // `int**int→int`, `float**float→float`, anything else is an error (no coercion).
            BinaryOp::Pow => {
                if (l == Ty::Int && r == Ty::Int) || (l == Ty::Float && r == Ty::Float) {
                    l
                } else {
                    self.err(
                        span,
                        format!(
                            "`**` requires matching int or float operands, found `{l}` and `{r}`"
                        ),
                    )
                }
            }
            BinaryOp::Lt | BinaryOp::Gt | BinaryOp::Le | BinaryOp::Ge => {
                let sym = match op {
                    BinaryOp::Lt => "<",
                    BinaryOp::Gt => ">",
                    BinaryOp::Le => "<=",
                    _ => ">=",
                };
                self.check_relational(&l, &r, sym, span)
            }
            // `<=>` shares `check_relational`'s operand predicate by construction — both live in
            // `ordering.rs` and call one `unorderable_leaf` (DEC-505/DEC-512).
            BinaryOp::Spaceship => self.check_spaceship(&l, &r, span),
            BinaryOp::Eq | BinaryOp::NotEq => {
                // `decimal == int` (either order) is numeric equality (the operator-level int-widen);
                // every other cross-type pairing still requires explicit conversion.
                let dec_int =
                    (l == Ty::Decimal && r == Ty::Int) || (l == Ty::Int && r == Ty::Decimal);
                if l != r && !dec_int {
                    self.err(
                        span,
                        format!(
                            "cross-type comparison requires explicit conversion (`{l}` vs `{r}`)"
                        ),
                    );
                } else if !dec_int {
                    self.record_equal(&super::calls::fill_wildcards(l, &r), span);
                }
                Ty::Bool
            }
            BinaryOp::And | BinaryOp::Or => {
                if l != Ty::Bool || r != Ty::Bool {
                    self.err(
                        span,
                        format!("`&&`/`||` require `bool` operands, found `{l}` and `{r}`"),
                    );
                }
                Ty::Bool
            }
            BinaryOp::Coalesce => {
                match &l {
                    Ty::Error => Ty::Error,
                    Ty::Null => r.clone(), // `null ?? b` is always `b`
                    Ty::Optional(inner) => {
                        let inner = (**inner).clone();
                        // Either side may hold the `Ty::Error` wildcard (`maybe(new None())` is an
                        // `Opt<?>?`): the result takes the other side's argument there, as every
                        // merge does (GENERIC-WILDCARD-ALIAS, `calls::fill_wildcards`).
                        if self.ty_assignable(&r, &inner) {
                            // `a ?? b` yields the unwrapped `T` when the default is a `T`
                            super::calls::fill_wildcards(inner, &r)
                        } else {
                            if !self.ty_assignable(&r, &Ty::Optional(Box::new(inner.clone()))) {
                                self.err(
                                span,
                                format!("`??` default of type `{r}` is not compatible with `{inner}?`"),
                            );
                            }
                            let r_inner = match &r {
                                Ty::Optional(x) => (**x).clone(),
                                other => other.clone(),
                            };
                            // both sides optional → stays `T?`
                            Ty::Optional(Box::new(super::calls::fill_wildcards(inner, &r_inner)))
                        }
                    }
                    other => self.err(
                        span,
                        format!("left operand of `??` must be optional, found `{other}`"),
                    ),
                }
            }
            BinaryOp::BitAnd
            | BinaryOp::BitOr
            | BinaryOp::BitXor
            | BinaryOp::Shl
            | BinaryOp::Shr => {
                if l == Ty::Int && r == Ty::Int {
                    Ty::Int
                } else {
                    self.err(
                        span,
                        format!("bitwise operators require `int` operands, found `{l}` and `{r}`"),
                    )
                }
            }
            BinaryOp::Pipe => unreachable!("`|>` is lowered to a call in the parser"),
        }
    }

    /// `value as TypeName` — the checked downcast (M4 casting axis 2). Validates the same operands as
    /// `instanceof` (a class/union/intersection value on the left; a class or interface name on the
    /// right) but types the result `TypeName?` (the cast yields the value when it really is a
    /// `TypeName` at runtime, else `null`). A *primitive* `as` (e.g. `x as int`) is rejected with a
    /// hint toward `Core.Conversion`/`parse*` — value conversion is a different axis from type assertion.
    pub(in crate::checker) fn check_cast(
        &mut self,
        value: &crate::ast::Expr,
        type_name: &str,
        span: Span,
    ) -> Ty {
        let v = self.check_expr(value);
        // M4 as-matrix: a primitive target is a value CONVERSION (or identity), not a class downcast.
        // `value as int/float/string/bool/decimal` is typed here (and conversions are rewritten to a
        // native call), so it never falls into the class/interface path below.
        if matches!(type_name, "int" | "float" | "string" | "bool" | "decimal") {
            return self.check_cast_primitive(value, &v, type_name, span);
        }
        // A trait is reuse, not a type — same guard as `instanceof`.
        if self.traits.contains(type_name) {
            return self.err_coded(
                span,
                format!("`{type_name}` is a trait, not a type"),
                "E-CAST-TYPE",
                Some("a trait is reuse, not a type; cast to a class or interface".into()),
            );
        }
        let is_class = self.classes.contains_key(type_name);
        if !is_class && !self.interfaces.contains_key(type_name) {
            // Tailor the hint for a primitive target: `as` is *assertion*, not conversion.
            let hint = if is_builtin_type_name(type_name) {
                "`as` is a checked downcast, not a value conversion — use `Core.Conversion` (e.g. \
                 `Conversion.toFloat`/`truncate`) or `Core.String.parseInt`/`parseFloat` to change a value's type"
            } else {
                "only a declared class or interface can be a cast target"
            };
            return self.err_coded(
                span,
                format!(
                    "`as` requires a class or interface name on the right, found `{type_name}`"
                ),
                "E-CAST-TYPE",
                Some(hint.into()),
            );
        }
        match &v {
            // A poisoned operand already reported; still type the cast as `TypeName?`.
            Ty::Error => {}
            // A class instance — or a union (S4) / intersection (S5) of them — is the meaningful left
            // operand (same surface as `instanceof`).
            Ty::Named(..) | Ty::Union(..) | Ty::Intersection(..) => {}
            other => {
                self.err_coded(
                    span,
                    format!("`as` left operand must be a class instance, found `{other}`"),
                    "E-CAST-TYPE",
                    Some(
                        "`as` downcasts a class instance to a more specific class or interface"
                            .into(),
                    ),
                );
            }
        }
        // Result is `TypeName?`. `as` sees no runtime type arguments, so a generic class takes them
        // from the operand's type when that is sound, else erased ones (`generic_narrow`).
        Ty::Optional(Box::new(self.narrowed_class_ty(type_name, &v)))
    }

    /// `value as <primitive>` (M4 as-matrix, S1 — concrete-primitive sources). Types the result per
    /// the **Unified, fallibility-typed** model (lossless → total `T`, lossy/fallible → `T?`) and, for
    /// a real conversion, records a span-keyed rewrite to a module-qualified native call
    /// (`Core.Conversion.toFloat(v)` / `Core.String.parseInt(v)` …), a full path that needs no import. **Identity** (`T as T`) is total, fires `W-REDUNDANT-CAST`, and is NOT
    /// rewritten — the `Cast` node survives and each backend emits the value unchanged. Bool cells,
    /// `float as decimal`, `string as decimal`, and union/erased *assertion* sources land in later
    /// slices (rejected for now with a forward-looking hint). No new `Op`/`Value`.
    pub(in crate::checker) fn check_cast_primitive(
        &mut self,
        value: &crate::ast::Expr,
        v: &Ty,
        target: &str,
        span: Span,
    ) -> Ty {
        let target_ty = match target {
            "int" => Ty::Int,
            "float" => Ty::Float,
            "string" => Ty::String,
            "bool" => Ty::Bool,
            "decimal" => Ty::Decimal,
            _ => unreachable!("guarded by the caller"),
        };
        // Identity — already the target type. Total, no rewrite, redundant-cast lint.
        if *v == target_ty {
            self.warn_coded(
                span,
                format!("redundant cast: value is already `{target}`"),
                "W-REDUNDANT-CAST",
                Some("remove the `as` — the value already has this type".into()),
            );
            return target_ty;
        }
        // A poisoned operand already reported; type the cast as the (likely) target to avoid a cascade.
        if matches!(v, Ty::Error) {
            return target_ty;
        }
        // Union source (S2): the value is one-of, so `as P` is a runtime ASSERTION → `P?` (the value
        // when its runtime variant is `P`, else null) — except `as string`, the `toString` conversion
        // of a union of primitives (else `E-CAST-TYPE`). `decimal` is deferred (its PHP carrier is a
        // string, indistinguishable from a `string` union member).
        if matches!(v, Ty::Union(_)) {
            let assert_cell: Option<&str> = match target {
                "int" => Some("asInt"),
                "float" => Some("asFloat"),
                "bool" => Some("asBool"),
                _ => None,
            };
            if let Some(name) = assert_cell {
                self.record_cast_call("Core.Conversion", name, value, span);
                return Ty::Optional(Box::new(target_ty));
            }
            if target == "string" {
                return self.union_as_string(v, value, span);
            }
            // `as decimal` on a union — deferred (carrier conflation).
            self.err_coded(
                span,
                format!("`{v} as {target}` is not a supported conversion"),
                "E-CAST-TYPE",
                Some(
                    "`as decimal` on a union is deferred (decimal shares PHP's string carrier)"
                        .into(),
                ),
            );
            return Ty::Error;
        }
        // (source, target) → (module, native name, result type). `opt(t)` = `T?`.
        let opt = |t: Ty| Ty::Optional(Box::new(t));
        let cell: Option<(&str, &str, Ty)> = match (v, target) {
            (Ty::Int, "float") => Some(("Core.Conversion", "toFloat", Ty::Float)),
            (Ty::Int, "decimal") => Some(("Core.Conversion", "intToDecimal", Ty::Decimal)),
            (Ty::Float, "int") => Some(("Core.Conversion", "floatToIntExact", opt(Ty::Int))),
            (Ty::Decimal, "int") => Some(("Core.Conversion", "decimalToIntExact", opt(Ty::Int))),
            (Ty::Decimal, "float") => Some(("Core.Conversion", "decimalToFloat", Ty::Float)),
            (Ty::String, "int") => Some(("Core.String", "parseInt", opt(Ty::Int))),
            (Ty::String, "float") => Some(("Core.String", "parseFloat", opt(Ty::Float))),
            // S4 decimal extras — float via the shortest-string parse; string via `Decimal.of`.
            (Ty::Float, "decimal") => Some(("Core.Conversion", "floatToDecimal", opt(Ty::Decimal))),
            (Ty::String, "decimal") => Some(("Core.Decimal", "of", opt(Ty::Decimal))),
            // S3 bool cells — total numeric↔bool (explicit `!= 0` / `1`/`0`), strict string parse.
            (Ty::Int, "bool") => Some(("Core.Conversion", "intToBool", Ty::Bool)),
            (Ty::Float, "bool") => Some(("Core.Conversion", "floatToBool", Ty::Bool)),
            (Ty::Decimal, "bool") => Some(("Core.Conversion", "decimalToBool", Ty::Bool)),
            (Ty::Bool, "int") => Some(("Core.Conversion", "boolToInt", Ty::Int)),
            (Ty::Bool, "float") => Some(("Core.Conversion", "boolToFloat", Ty::Float)),
            (Ty::Bool, "decimal") => Some(("Core.Conversion", "boolToDecimal", Ty::Decimal)),
            (Ty::String, "bool") => Some(("Core.String", "parseBool", opt(Ty::Bool))),
            // any primitive → string is total (Convert.toString is generic).
            (Ty::Int | Ty::Float | Ty::Decimal | Ty::Bool, "string") => {
                Some(("Core.Conversion", "toString", Ty::String))
            }
            _ => None,
        };
        match cell {
            Some((module, name, ret)) => {
                self.record_cast_call(module, name, value, span);
                ret
            }
            None => {
                // Deferred cell (bool, float→decimal, string→decimal) or an impossible pair.
                self.err_coded(
                    span,
                    format!("`{v} as {target}` is not a supported conversion"),
                    "E-CAST-TYPE",
                    Some(
                        "convert via `Core.Conversion` / `Core.String.parse*`; bool/decimal-from-float/string \
                         casts ship in a later slice"
                            .into(),
                    ),
                );
                Ty::Error
            }
        }
    }

    /// Record a primitive `as`-cast rewrite: `value as T` ⇒ a call of the native `name` under its
    /// module's full path (which needs no import), keyed by the cast node's span. The synthetic call must be full-arity — the default-param fill pass does not see a
    /// post-check rewrite — so `String.parseFloat` (which takes `(string, bool permissive=false)`) gets
    /// its `false` (strict) default supplied explicitly.
    pub(in crate::checker) fn record_cast_call(
        &mut self,
        module: &str,
        name: &str,
        value: &crate::ast::Expr,
        span: Span,
    ) {
        use crate::ast::Expr;
        let callee = Expr::Member {
            object: Box::new(Expr::Ident(module.to_string(), span)),
            name: name.to_string(),
            safe: false,
            sep: crate::ast::MemberSep::Dot,
            span,
        };
        let mut call_args = vec![value.clone()];
        if name == "parseFloat" {
            call_args.push(Expr::Bool(false, span));
        }
        self.cast_resolutions.insert(
            span.start,
            Expr::Call {
                callee: Box::new(callee),
                args: call_args,
                type_args: Vec::new(),
                span,
            },
        );
    }

    // ---- stubs replaced in later tasks ----
}
