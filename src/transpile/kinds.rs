//! Transpiler — PHP-side kind inference (`OpKind` of locals/methods/fields/exprs).

use super::kinds_calls::{coalesce_kind, known, unwrap_optional};
use super::*;

impl Transpiler {
    /// Record a local/param/loop-var's scalar [`OpKind`] in the current scope (T6). Only called where
    /// the declared type is statically known; names without a kind resolve to `Other` (helper path).
    pub(super) fn declare_kind(&mut self, name: &str, kind: OpKind) {
        if kind != OpKind::Other {
            if let Some(s) = self.local_kinds.last_mut() {
                s.insert(name.to_string(), kind);
            }
        }
    }
    /// Resolve a name's [`OpKind`] from the innermost scope outward; `Other` if unknown.
    pub(super) fn local_kind(&self, name: &str) -> OpKind {
        // An arm-local binder (`branches_kind_of_arms`) shadows every enclosing scope.
        if let Some(k) = self
            .arm_kinds
            .borrow()
            .iter()
            .rev()
            .find_map(|s| s.get(name))
        {
            return k.clone();
        }
        self.local_kinds
            .iter()
            .rev()
            .find_map(|s| s.get(name).cloned())
            .unwrap_or(OpKind::Other)
    }

    /// The return [`OpKind`] of `class.method` — own method else walk `extends` parents (T6c).
    pub(super) fn lookup_method_ret_kind(&self, class: &str, method: &str) -> OpKind {
        if let Some(k) = self
            .method_ret_kinds
            .get(&(class.to_string(), method.to_string()))
        {
            return k.clone();
        }
        if let Some(parents) = self.class_parents.get(class) {
            for p in parents {
                let k = self.lookup_method_ret_kind(p, method);
                if k != OpKind::Other {
                    return k;
                }
            }
        }
        OpKind::Other
    }

    /// The [`OpKind`] of `class.field` — the field's own kind, else walk `extends` parents (T6b).
    /// `Other` if the class/field is unknown (→ helper fallback).
    pub(super) fn lookup_field_kind(&self, class: &str, field: &str) -> OpKind {
        if let Some(k) = self.class_field_kinds.get(class).and_then(|m| m.get(field)) {
            return k.clone();
        }
        if let Some(parents) = self.class_parents.get(class) {
            for p in parents {
                let k = self.lookup_field_kind(p, field);
                if k != OpKind::Other {
                    return k;
                }
            }
        }
        OpKind::Other
    }

    /// Statically resolve an expression's operand [`OpKind`] for native-operator selection (T6).
    /// Covers the scalar surface — literals, typed locals/params/loop-vars, nested arithmetic/unary,
    /// `instanceof` (bool), and `inner!` (the inner's kind). Field reads, calls and `this` resolve
    /// through the collected class/function tables (`kinds_calls.rs` for calls); what stays `Other`
    /// goes to the runtime helper, which is correct for everything except a `decimal` (a PHP string).
    pub(super) fn expr_kind(&self, e: &Expr) -> OpKind {
        match e {
            Expr::Int(..) => OpKind::Int,
            Expr::Float(..) => OpKind::Float,
            Expr::Decimal { .. } => OpKind::Decimal,
            Expr::Str(..) => OpKind::Str,
            Expr::Bool(..) => OpKind::Bool,
            Expr::Ident(name, _) => {
                // T6d: a bare class-name ident (only ever the object of a static/const access
                // `ClassName::FIELD`) resolves to that class, so the enclosing `Member` arm can look
                // up the const/static field's kind. A real local shadows (checked first).
                let k = self.local_kind(name);
                if k == OpKind::Other && self.classes.contains(name) {
                    OpKind::Class(name.clone())
                } else {
                    k
                }
            }
            Expr::Unary { op, expr, .. } => match op {
                UnaryOp::Neg => self.operand_kind(expr),
                UnaryOp::Not => OpKind::Bool,
                UnaryOp::BitNot => OpKind::Int,
            },
            Expr::Binary { op, lhs, rhs, .. } => match op {
                // Arithmetic: result kind follows the operands (the checker guarantees they agree).
                // `+` over strings is concatenation → `Str`; otherwise numeric (Float dominates Int).
                // `**` too (R9-AE-1): without it `(b ** 62) * 4` skipped `__phorj_checked_mul`.
                BinaryOp::Add
                | BinaryOp::Sub
                | BinaryOp::Mul
                | BinaryOp::Div
                | BinaryOp::Rem
                | BinaryOp::Pow => {
                    let (l, r) = (self.operand_kind(lhs), self.operand_kind(rhs));
                    if matches!(op, BinaryOp::Add) && (l == OpKind::Str || r == OpKind::Str) {
                        OpKind::Str
                    } else if l == OpKind::Decimal || r == OpKind::Decimal {
                        // `decimal ⊕ {decimal,int}` stays decimal (M-NUM S1); the PHP carrier is a
                        // string, but the operand *kind* is `Decimal` so a nested `(a * b) + c`
                        // routes every level through the `__phorj_dec_*` helpers.
                        OpKind::Decimal
                    } else if l == OpKind::Float || r == OpKind::Float {
                        OpKind::Float
                    } else if l == OpKind::Int || r == OpKind::Int {
                        OpKind::Int
                    } else {
                        OpKind::Other
                    }
                }
                // Comparisons / logical / bitwise-on-bool produce a bool.
                BinaryOp::Eq
                | BinaryOp::NotEq
                | BinaryOp::Lt
                | BinaryOp::Le
                | BinaryOp::Gt
                | BinaryOp::Ge
                | BinaryOp::And
                | BinaryOp::Or => OpKind::Bool,
                // Bitwise ops are int-only (primitives P2) → an int operand for any enclosing `+`.
                BinaryOp::BitAnd
                | BinaryOp::BitOr
                | BinaryOp::BitXor
                | BinaryOp::Shl
                | BinaryOp::Shr => OpKind::Int,
                // `<=>` is the one comparison that yields an INT, so it must be an int operand for
                // any enclosing arithmetic. The `_` arm below would silently make it `Other` and
                // mis-route `(a <=> b) + 1`; rustc cannot flag that, so this arm is load-bearing.
                BinaryOp::Spaceship => OpKind::Int,
                // `a ?? b` (DEC-557 round 5; optional unless `b` is provably non-null — audit F1).
                BinaryOp::Coalesce => coalesce_kind(
                    self.expr_kind(lhs),
                    self.expr_kind(rhs),
                    matches!(**rhs, Expr::Null(..)),
                ),
                _ => OpKind::Other,
            },
            Expr::InstanceOf { .. } => OpKind::Bool,
            Expr::Force { inner, .. } => unwrap_optional(self.expr_kind(inner)),
            // T6d: `xs[i]` → element kind; `m[k]` → value kind; `t[k]` → position `k`'s own kind.
            Expr::Index { object, index, .. } => {
                // A CONSTANT index into a list LITERAL reads that element's kind directly, rather
                // than through the first-element approximation below. Exact for a real list
                // (`[1,2,3][0]`), and it is the whole answer for a tuple literal field read: an
                // erased `(source: "x", bp: 3).bp` arrives here as `List(["x", 3])[1]`, where the
                // first-element rule would say `Str` and mis-emit the enclosing `+` as `.`.
                if let (Expr::List(elems, _), Expr::Int(i, _)) = (object.as_ref(), index.as_ref()) {
                    if let Some(el) = usize::try_from(*i).ok().and_then(|i| elems.get(i)) {
                        return self.expr_kind(el);
                    }
                }
                match self.expr_kind(object) {
                    OpKind::List(elem) => *elem,
                    OpKind::Map(_, val) => *val,
                    // DEC-504: a tuple's positions have DIFFERENT kinds, so the index selects one.
                    // The index is always a literal here — a named field read (`t.bp`) is rewritten
                    // to `t[<position>]` by `rewrite_tuple_fields` and a computed index into a tuple
                    // is refused by the checker — so a non-literal stays checker-unreachable.
                    OpKind::Tuple(ks) => match index.as_ref() {
                        Expr::Int(i, _) => usize::try_from(*i)
                            .ok()
                            .and_then(|i| ks.get(i).cloned())
                            .unwrap_or(OpKind::Other),
                        _ => OpKind::Other,
                    },
                    _ => OpKind::Other,
                }
            }
            // A list/map literal carries its element kind from the first item, so `[1,2,3][0]`
            // resolves (M3 S1.1 analog).
            Expr::List(items, _) => {
                let ks: Vec<OpKind> = items.iter().map(|e| self.expr_kind(e)).collect();
                // An erased TUPLE literal `(1, 1.50d)` is a list with differing position kinds; a real
                // list is homogeneous. Type it per position only when a decimal is among them (DEC-557).
                if ks.contains(&OpKind::Decimal) && ks.windows(2).any(|w| w[0] != w[1]) {
                    OpKind::Tuple(ks)
                } else {
                    OpKind::List(Box::new(ks.into_iter().next().unwrap_or(OpKind::Other)))
                }
            }
            Expr::Map(pairs, _) => OpKind::Map(
                Box::new(
                    pairs
                        .first()
                        .map_or(OpKind::Other, |(k, _)| self.expr_kind(k)),
                ),
                Box::new(
                    pairs
                        .first()
                        .map_or(OpKind::Other, |(_, v)| self.expr_kind(v)),
                ),
            ),
            // T6b: `this` is the enclosing class; a field read resolves through the class tables.
            Expr::This(_) => self
                .cur_class
                .as_ref()
                .map_or(OpKind::Other, |c| OpKind::Class(c.clone())),
            // A field read `obj.f` (instance or `this`): resolve `obj`'s class, then look up `f`.
            // A safe read `obj?.f` is `T?` (an optional) → not a scalar operand → `Other`.
            Expr::Member {
                object,
                name,
                safe: false,
                ..
            } => match self.expr_kind(object) {
                OpKind::Class(c) => known(self.lookup_field_kind(&c, name)),
                // A read off `Box<decimal>`: the field's own kind, else (erased `T`) the type arguments.
                k @ OpKind::Wrapped(_) => {
                    self.generic_member_kind(&k, |c| self.lookup_field_kind(c, name))
                }
                _ => OpKind::Other,
            },
            // A call result (T6c) — see `kinds_calls.rs`.
            Expr::Call { callee, args, .. } => self.call_kind(callee, args),
            // UNTYPED-CHECKED-OPERAND: an `if`/`match` value has the kind its branches agree on.
            Expr::If {
                then_expr,
                else_expr,
                ..
            } => self.branches_kind([&**then_expr, &**else_expr]),
            Expr::Match {
                scrutinee, arms, ..
            } => self.branches_kind_of_arms(scrutinee, arms),
            _ => OpKind::Other,
        }
    }

    /// The kind of an `/` or `%` result for native-operator selection (T6): `Float` if either operand
    /// is float, `Int` if either is int, else `Other` (→ runtime helper). The checker guarantees both
    /// operands share a numeric type, so resolving either suffices.
    pub(super) fn arith_kind(&self, lhs: &Expr, rhs: &Expr) -> OpKind {
        match (self.operand_kind(lhs), self.operand_kind(rhs)) {
            (OpKind::Float, _) | (_, OpKind::Float) => OpKind::Float,
            (OpKind::Int, _) | (_, OpKind::Int) => OpKind::Int,
            _ => OpKind::Other,
        }
    }
}

/// Map a checker [`Ty`] (a native's declared return type) to its [`OpKind`] (T6d), so a native-call
/// result (`Text.upper(s)`, `List.length(xs)`) resolves as an operand. Mirrors [`kind_of_type`] over
/// the `Ty` representation; anything non-scalar/non-container is `Other` (→ helper fallback).
pub(super) fn opkind_of_ty(ty: &crate::types::Ty) -> OpKind {
    use crate::types::Ty;
    match ty {
        Ty::Int => OpKind::Int,
        Ty::Float => OpKind::Float,
        Ty::Decimal => OpKind::Decimal,
        Ty::String => OpKind::Str,
        Ty::Bool => OpKind::Bool,
        Ty::List(e) => OpKind::List(Box::new(opkind_of_ty(e))),
        Ty::Map(k, v) => OpKind::Map(Box::new(opkind_of_ty(k)), Box::new(opkind_of_ty(v))),
        Ty::Named(name, args) if args.is_empty() => OpKind::Class(name.clone()),
        Ty::Named(name, args) => {
            let mut parts = vec![OpKind::Class(name.clone())];
            parts.extend(args.iter().map(opkind_of_ty));
            OpKind::Wrapped(parts)
        }
        Ty::Optional(e) => OpKind::Wrapped(vec![opkind_of_ty(e)]),
        // DEC-504: per-position kinds, so an indexed read of a tuple-returning native resolves as
        // an operand. No native returns a tuple today; the arm exists so adding one cannot silently
        // re-open the Invariant-7 trap by collapsing to `Other`.
        Ty::Tuple(ts, _) => OpKind::Tuple(ts.iter().map(opkind_of_ty).collect()),
        _ => OpKind::Other,
    }
}

/// Map a (post-checker, resolved) type annotation to its scalar [`OpKind`]. Non-scalars (classes,
/// `void`, optionals, …) are `Other` — their values aren't the arithmetic/display operands T6
/// specializes, and the helper fallback covers any that slip through.
pub(super) fn kind_of_type(ty: &Type) -> OpKind {
    match ty {
        Type::Named { name, args, .. } => match name.as_str() {
            "int" => OpKind::Int,
            "float" => OpKind::Float,
            "decimal" => OpKind::Decimal,
            "string" => OpKind::Str,
            "bool" => OpKind::Bool,
            // Containers carry their element kinds so an index read resolves as an operand (T6d).
            "List" => OpKind::List(Box::new(args.first().map_or(OpKind::Other, kind_of_type))),
            "Map" => OpKind::Map(
                Box::new(args.first().map_or(OpKind::Other, kind_of_type)),
                Box::new(args.get(1).map_or(OpKind::Other, kind_of_type)),
            ),
            // Non-arithmetic primitives — no native operand specialization. `null` (a `T | null` member)
            // is `Other`, which `coalesce_kind` reads as may-be-null — never a class named `null`.
            "void" | "never" | "empty" | "bytes" | "Set" | "null" => OpKind::Other,
            // A user-defined class/enum/interface name → `Class`, so field reads on a value of this
            // type resolve through `class_field_kinds` (T6b).
            other if args.is_empty() => OpKind::Class(other.to_string()),
            // A generic INSTANTIATION (`Box<decimal>`, `Option<Money>`): keep the class AND its type
            // arguments, so `==` can see a decimal behind them (DEC-557). The `Class` head is first.
            other => {
                let mut parts = vec![OpKind::Class(other.to_string())];
                parts.extend(args.iter().map(kind_of_type));
                OpKind::Wrapped(parts)
            }
        },
        // `T?`, `A | B`, `A & B` wrap their components (DEC-557): no operator specialization, but a
        // decimal inside one must stay visible to `==`.
        Type::Optional { inner, .. } => OpKind::Wrapped(vec![kind_of_type(inner)]),
        Type::Union(ms, _) | Type::Intersection(ms, _) => {
            OpKind::Wrapped(ms.iter().map(kind_of_type).collect())
        }
        // DEC-504 / Invariant 7: a tuple annotation carries each position's own kind. This is the
        // arm that makes an ANNOTATED (or materialized) tuple local resolve `t.bp + 1` as int
        // arithmetic instead of falling through to the erased list literal's first element.
        Type::Tuple(members, ..) => OpKind::Tuple(members.iter().map(kind_of_type).collect()),
        _ => OpKind::Other,
    }
}
