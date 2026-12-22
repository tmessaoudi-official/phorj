//! Ordering and three-way comparison — `< > <= >=` and `<=>` (DEC-505, as amended by DEC-512).
//!
//! Split out of `operators.rs` (M-Decomp, Invariant 13) when `<=>` landed: that file was already at
//! the 500-line hard cap, and this cluster is genuinely cohesive — the relational operators and
//! `<=>` must admit *exactly* the same operand types or a program can order a pair it cannot spell
//! a `<=>` for. Keeping the two arms adjacent, sharing one leaf predicate and one refusal emitter,
//! is what makes that impossible rather than merely intended.

use super::*;

impl Checker {
    /// The first element type that makes `t` unorderable, or `None` when `t` is orderable. Returns the
    /// offending *leaf* so a diagnostic about `((int, string), int)` can name `string` instead of
    /// reprinting the whole shape.
    ///
    /// The admitted set is `int`, `float`, `decimal` (DEC-811) and a type parameter bounded `Ordered`
    /// (DEC-826), and tuples of those, recursively. PHP's own operators would compare two decimals, or
    /// two strings a parameter stands for, as floats: `record_order_operator` sends those to a helper.
    pub(in crate::checker) fn unorderable_leaf(&self, t: &Ty) -> Option<Ty> {
        match t {
            Ty::Int | Ty::Float | Ty::Decimal => None,
            Ty::Param(p) if self.param_is_ordered(p) => None,
            Ty::Tuple(elems, _) => elems.iter().find_map(|e| self.unorderable_leaf(e)),
            other => Some(other.clone()),
        }
    }

    /// The DEC-512 refusal, shared by `<=>` and by tuple `< > <= >=` so the two cannot drift. Each
    /// arm names the *ruling* rather than reporting a generic type mismatch — a bare "requires int
    /// or float" would send a reader looking for a missing cast when the real answer is that the
    /// operation is deliberately not offered.
    pub(in crate::checker) fn order_refusal(&mut self, span: Span, bad: &Ty, op: &str) -> Ty {
        match bad {
            Ty::List(_) => self.err_coded(
                span,
                format!("`{op}` is not available on `{bad}` — a list is not orderable"),
                "E-ORDER-LIST",
                Some(
                    "ordering is a TUPLE capability. A tuple's arity is static, so \
                     lexicographic order and PHP's count-first array rule provably coincide; a \
                     list's arity is not, and the two disagree — `[2] <=> [1, 1]` is `-1` in PHP \
                     and `+1` lexicographically. Use a tuple, or compare element by element."
                        .into(),
                ),
            ),
            Ty::Param(_) => self.not_ordered(bad, bad, false, span),
            _ => self.err_coded(
                span,
                format!(
                    "`{op}` requires `int`, `float`, `decimal`, or a tuple of those, found `{bad}`"
                ),
                "E-ORDER-OPERANDS",
                None,
            ),
        }
    }

    /// `< > <= >=`. Scalars keep their long-standing rule (int⊕int, float⊕float, and the decimal
    /// widen); tuples are new in DEC-512 and compare lexicographically.
    pub(in crate::checker) fn check_relational(
        &mut self,
        l: &Ty,
        r: &Ty,
        op: &str,
        span: Span,
    ) -> Ty {
        // `decimal` compares against `decimal` or `int` (numeric, scale-insensitive); same operand
        // rule as decimal arithmetic, a `float` mix is `E-DECIMAL-FLOAT-MIX`.
        let dec_ok = (*l == Ty::Decimal && (*r == Ty::Decimal || *r == Ty::Int))
            || (*r == Ty::Decimal && *l == Ty::Int);
        if (*l == Ty::Int && *r == Ty::Int) || (*l == Ty::Float && *r == Ty::Float) || dec_ok {
            return Ty::Bool;
        }
        // Tuple ordering (DEC-512): identical shape on both sides, orderable leaves. Requiring
        // `l == r` rather than element-wise assignability keeps `(int, int) < (int, float)` an
        // error — the same no-coercion stance the scalar rule takes for `1 < 2.0`.
        if matches!(l, Ty::Tuple(..)) || matches!(r, Ty::Tuple(..)) {
            if l != r {
                return self.err_coded(
                    span,
                    format!(
                        "`{op}` requires the same tuple shape on both sides, found `{l}` and `{r}`"
                    ),
                    "E-ORDER-TUPLE-SHAPE",
                    None,
                );
            }
            if let Some(bad) = self.unorderable_leaf(l) {
                return self.order_refusal(span, &bad, op);
            }
            self.record_order_operator(l, span);
            return Ty::Bool;
        }
        // Two values of one type parameter: ordered when its bound says so.
        if matches!(l, Ty::Param(_)) && l == r {
            if self.unorderable_leaf(l).is_some() {
                return self.order_refusal(span, l, op);
            }
            self.record_order_operator(l, span);
            return Ty::Bool;
        }
        // A list reaches the ruling-aware refusal rather than the generic numeric message.
        if matches!(l, Ty::List(_)) || matches!(r, Ty::List(_)) {
            let bad = if matches!(l, Ty::List(_)) { l } else { r };
            return self.order_refusal(span, &bad.clone(), op);
        }
        if *l == Ty::Decimal || *r == Ty::Decimal {
            return self.err_coded(
                span,
                format!(
                    "cannot compare `decimal` with `{}`",
                    if *l == Ty::Decimal { r } else { l }
                ),
                "E-DECIMAL-FLOAT-MIX",
                Some("compare a `decimal` only with another `decimal` or an `int`".into()),
            );
        }
        self.err(
            span,
            format!("comparison requires matching int or float operands, found `{l}` and `{r}`"),
        );
        Ty::Bool
    }

    /// `<=>`. Yields an `int` (`-1`/`0`/`1`) rather than a `bool`, which is what makes it a legal
    /// arithmetic operand and so obliges the compiler's `CTy` resolver to type it (Invariant 7).
    ///
    /// Its operand set is the one above, with both sides of ONE type (no `decimal`/`int` mix), and it always recovers as `Ty::Int` so a refusal reports one error rather than
    /// cascading through every enclosing expression.
    pub(in crate::checker) fn check_spaceship(&mut self, l: &Ty, r: &Ty, span: Span) -> Ty {
        if l != r {
            self.err_coded(
                span,
                format!("`<=>` requires matching operands, found `{l}` and `{r}`"),
                "E-SPACESHIP-OPERANDS",
                Some("compare two `int`s, two `float`s, two `decimal`s, or two tuples of the same shape".into()),
            );
        } else if let Some(bad) = self.unorderable_leaf(l) {
            self.order_refusal(span, &bad, "<=>");
        } else {
            self.record_order_operator(l, span);
        }
        Ty::Int
    }
}
