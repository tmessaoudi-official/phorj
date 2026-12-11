//! Core.Reflection — the precise `typeName` static-type pass (Tier 3 of the core-reflect design; its
//! spec was retired in the docs consolidation `b35c21da`, and the user-facing contract is now the
//! `guide/reflect.phg` row of `examples/README.md`).
//!
//! `Reflection.typeName(x)` cannot be both precise (distinguish `List`/`Map`/`Set`/`bytes`/enum) AND a
//! plain runtime native (PHP erases those distinctions — a `Map` is just a PHP `array`). The locked
//! resolution: compute the answer from `x`'s **static type** at compile time, then erase the call to
//! that answer before any backend — so all three backends emit the *same* result and PHP's erased
//! runtime is never consulted. A value type → a baked string literal; an object → the runtime
//! `Reflection.className(x)` (`get_class`, byte-identical); an optional → a single-eval `match`
//! null-branch; a union holding a primitive → a single-eval `match` with one type-pattern arm per
//! member PHP can test (`union_type_name`); an erased generic → the coarse `Reflection.kind(x)`.
//!
//! This is the same "erase front-end sugar before any backend" discipline as `type` aliases /
//! generics / `html"…"` / UFCS: the checker records a span-keyed substitution; [`rewrite_ufcs`]
//! (fed the merged call-rewrite map) applies it. No new `Op`/`Value`; byte-identical by construction.

use super::*;
use crate::ast::{Expr, MatchArm, Pattern, StrPart};
use crate::token::Span;
use crate::types::Ty;

/// A span that can never collide with a real call-site rewrite key: a `Span.start` is a byte offset
/// into the source, and `usize::MAX` is never one. Every node `typeName` *synthesizes* uses it, so
/// the combined call-rewrite walker never re-matches a synthesized node's root as a rewrite key
/// (which would loop), while the embedded original argument keeps its real span and is still
/// re-resolved for nested sugar (UFCS / nested `typeName`).
const fn synth_span() -> Span {
    Span {
        start: usize::MAX,
        len: 0,
        line: 0,
        col: 0,
    }
}

impl Checker {
    /// Intercept `q.typeName(x)` (before the generic-native path): check the argument, record a
    /// span-keyed precise replacement built from its STATIC type, and yield `string`. `qual` is the
    /// qualifier the call used (`Reflect`, or a user alias) — reused for the synthesized
    /// `className`/`kind` calls so the transpiler's import-map resolution agrees with the
    /// interpreter/compiler's leaf resolution.
    pub(super) fn check_reflect_type_name(&mut self, qual: &str, args: &[Expr], span: Span) -> Ty {
        if args.len() != 1 {
            for a in args {
                self.check_expr(a);
            }
            return self.err(span, "Reflection.typeName expects exactly one argument");
        }
        let arg_ty = self.check_expr(&args[0]);
        // The argument already failed to type — it is reported; still surface `string` so a downstream
        // use of the result isn't a second, cascading error.
        if matches!(arg_ty, Ty::Error) {
            return Ty::String;
        }
        let repl = self.type_name_replacement(&arg_ty, &args[0], qual);
        self.reflect_resolutions.insert(span.start, repl);
        Ty::String
    }

    /// Build the precise `typeName` replacement for a value of static type `ty`, applying runtime ops
    /// to `value` (the expression to evaluate — the original argument at top level, the bound non-null
    /// value inside an optional's match arm). `qual` is the Reflect qualifier to emit on synthesized
    /// calls.
    fn type_name_replacement(&self, ty: &Ty, value: &Expr, qual: &str) -> Expr {
        match ty {
            Ty::Int => lit("int"),
            Ty::Float => lit("float"),
            Ty::Bool => lit("bool"),
            Ty::String => lit("string"),
            Ty::Bytes => lit("bytes"),
            Ty::Html => lit("Html"),
            Ty::Attr => lit("Attr"),
            // A fixed-length list is still a `List` at runtime.
            Ty::List(_) | Ty::FixedList(..) => lit("List"),
            Ty::Map(..) => lit("Map"),
            Ty::Set(_) => lit("Set"),
            Ty::Function(..) => lit("function"),
            Ty::Null => lit("null"),
            // A nominal: an enum is named by the ENUM (the static type — variants aren't types), a
            // class/interface by its RUNTIME class (`className` ≡ `get_class`, byte-identical).
            Ty::Named(name, _) => {
                if self.enums.contains_key(name) {
                    lit(name)
                } else {
                    reflect_call(qual, "className", value.clone())
                }
            }
            // An intersection value is always a concrete instance → its runtime class; so is a union
            // of classes and interfaces only. A union holding a primitive is not (TYPENAME-PRIMITIVE-
            // UNION-NULL: `className` of an `int` is `null`), so it names the member the value belongs to.
            Ty::Intersection(_) => reflect_call(qual, "className", value.clone()),
            Ty::Union(members) if members.iter().all(|m| matches!(m, Ty::Named(..))) => {
                reflect_call(qual, "className", value.clone())
            }
            Ty::Union(members) => self.union_type_name(members, value, qual),
            // A `decimal` keeps its name, like `bytes` (the static type is known; PHP's carrier is a
            // string, so the coarse `kind` said "string").
            Ty::Decimal => lit("decimal"),
            // Optional: evaluate `value` ONCE via `match`; null → "null", else the inner rule on the
            // bound (non-null) value. The scrutinee keeps `value`'s real span (re-resolved for nested
            // sugar); everything synthesized uses `synth_span()`. Single-eval — no double evaluation
            // of a side-effecting argument (the reason this isn't a `value === null ? … : …` ternary).
            Ty::Optional(inner) => {
                let binder = "__phorj_tn".to_string();
                let bound = Expr::Ident(binder.clone(), synth_span());
                let inner_repl = self.type_name_replacement(inner, &bound, qual);
                Expr::Match {
                    scrutinee: Box::new(value.clone()),
                    arms: vec![
                        MatchArm {
                            pattern: Pattern::Null(synth_span()),
                            guard: None,
                            body: lit("null"),
                            span: synth_span(),
                        },
                        MatchArm {
                            pattern: Pattern::Binding {
                                name: binder,
                                span: synth_span(),
                            },
                            guard: None,
                            body: inner_repl,
                            span: synth_span(),
                        },
                    ],
                    span: synth_span(),
                }
            }
            // Erased generic / unbound type parameter / anything not statically known → coarse `kind`.
            _ => reflect_call(qual, "kind", value.clone()),
        }
    }
}

impl Checker {
    /// `typeName` of a union value that may hold a primitive: one single-eval `match` on `value`,
    /// with an arm per member a runtime type test can tell apart on every leg, PHP included —
    /// `int`/`float`/`bool`/`string` by their `is_*` type patterns (DEC-184), a class or interface by
    /// its type pattern (then its runtime `className`) — and a last catch-all arm for the rest.
    /// The rest are the members PHP erases to a string (`decimal`, `bytes`, `Html`, `Attr`) and
    /// `empty` (PHP `null`). When exactly one of them is present and `string` is not a member, nothing
    /// else can reach the catch-all, so it gets that member's own rule: its name for the string-erased
    /// ones, the coarse `kind` ("null") for `empty`, which has no precise name. Otherwise PHP cannot tell them apart
    /// from each other or from a `string` (its `is_string` matches a decimal), so the catch-all gives
    /// the coarse `kind`, the same on every leg ("string"); the precise answer there is DEC-687.
    fn union_type_name(&self, members: &[Ty], value: &Expr, qual: &str) -> Expr {
        let binder = "__phorj_tu".to_string();
        let bound = Expr::Ident(binder.clone(), synth_span());
        let mut arms = Vec::new();
        let mut rest: Vec<&Ty> = Vec::new();
        for m in members {
            let tested = match m {
                Ty::Int => Some(("int".to_string(), lit("int"))),
                Ty::Float => Some(("float".to_string(), lit("float"))),
                Ty::Bool => Some(("bool".to_string(), lit("bool"))),
                Ty::String => Some(("string".to_string(), lit("string"))),
                // The member's own rule on the bound value: `className` for a class or interface
                // (an enum cannot be a union member, E-UNION-MEMBER; it would get its enum's name).
                Ty::Named(name, _) => {
                    Some((name.clone(), self.type_name_replacement(m, &bound, qual)))
                }
                _ => None,
            };
            match tested {
                Some((type_name, body)) => arms.push(MatchArm {
                    pattern: Pattern::Type {
                        type_name,
                        binding: Some(binder.clone()),
                        span: synth_span(),
                    },
                    guard: None,
                    body,
                    span: synth_span(),
                }),
                None => rest.push(m),
            }
        }
        let has_string = members.iter().any(|m| matches!(m, Ty::String));
        let fallback = match rest.as_slice() {
            [] => None,
            [only] if !has_string => Some(self.type_name_replacement(only, &bound, qual)),
            _ => Some(reflect_call(qual, "kind", bound.clone())),
        };
        if let Some(body) = fallback {
            arms.push(MatchArm {
                pattern: Pattern::Binding {
                    name: binder.clone(),
                    span: synth_span(),
                },
                guard: None,
                body,
                span: synth_span(),
            });
        }
        Expr::Match {
            scrutinee: Box::new(value.clone()),
            arms,
            span: synth_span(),
        }
    }
}

/// A baked string-literal `Expr` (one literal part) — the byte-identical case: all three backends
/// emit the same string, so PHP's erasure is irrelevant.
fn lit(s: &str) -> Expr {
    Expr::Str(vec![StrPart::Literal(s.to_string())], synth_span())
}

/// `<qual>.<name>(value)` — a synthesized Reflect native call (`className`/`kind`). `qual` is the
/// qualifier the user imported `Reflect` as, so every backend resolves it identically (the transpiler
/// keys the import map by the written qualifier; the interpreter/compiler resolve by module leaf).
fn reflect_call(qual: &str, name: &str, value: Expr) -> Expr {
    Expr::Call {
        callee: Box::new(Expr::Member {
            object: Box::new(Expr::Ident(qual.to_string(), synth_span())),
            name: name.to_string(),
            safe: false,
            sep: crate::ast::MemberSep::Dot,
            span: synth_span(),
        }),
        args: vec![value],
        type_args: Vec::new(),
        span: synth_span(),
    }
}
