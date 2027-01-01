//! `value instanceof T` / `value is T`: which runtime type tests every leg answers alike.

use super::*;
use crate::checker::dump_witness::unclear::unclear;

impl Checker {
    /// `value instanceof TypeName` (M-RT S1): a runtime type test that always yields `bool`. The
    /// right operand must name a known class **or interface** (M-RT S2); the left operand must be a
    /// class instance (a `Ty::Named`). The smart-cast that narrows the operand inside an `if`
    /// then-block lives in `check_stmt`'s `Stmt::If` arm (it needs the surrounding block), not here.
    pub(in crate::checker) fn check_instanceof(
        &mut self,
        value: &crate::ast::Expr,
        type_name: &str,
        span: Span,
    ) -> Ty {
        let v = self.check_expr(value);
        // Slice 3 (DEC-184): `is`/`instanceof` test a discriminable PRIMITIVE (`x is int`) as well as
        // a class/interface. A primitive RHS is a runtime `Value`-variant test (interpreter/VM) →
        // `is_int`/`is_float`/`is_string`/`is_bool`/`is_null` in the transpiled leg — byte-identical,
        // and it accepts any left operand (a primitive value flows in), so it returns before the
        // class-operand check below.
        if let Some(prim) = prim_pat_ty(type_name) {
            self.record_empty_null_test(&v, &prim, span);
            if matches!(prim, Ty::String) {
                self.refuse_unclear_string_test(&v, "type test", span);
            }
            return Ty::Bool;
        }
        // decimal/bytes/html/attr erase to a PHP `string`, so a runtime test can't be byte-identical
        // (LADDER-forced reject, mirroring E-MATCH-TYPE-ERASED for `match` type-patterns).
        if matches!(type_name, "decimal" | "bytes" | "html" | "attr") {
            return self.err_coded(
                span,
                format!("type test `{type_name}` can't be runtime-discriminated — it erases to a PHP string; only int/float/string/bool/null and classes/interfaces can be tested"),
                "E-MATCH-TYPE-ERASED",
                Some("test its wrapping form, or use a class/interface".into()),
            );
        }
        // M-RT S8: a trait is reuse, not a type — it cannot be an `instanceof` target (it is collected
        // into `classes` for member lookup, so this explicit guard is needed before the class check).
        if self.traits.contains(type_name) {
            return self.err_coded(
                span,
                format!("`{type_name}` is a trait, not a type"),
                "E-INSTANCEOF-TYPE",
                Some("a trait is reuse, not a type; test against a class or interface".into()),
            );
        }
        if !self.classes.contains_key(type_name) && !self.interfaces.contains_key(type_name) {
            return self.err_coded(
                span,
                format!(
                    "type test requires a class, interface, or discriminable primitive (int/float/string/bool/null) on the right, found `{type_name}`"
                ),
                "E-INSTANCEOF-TYPE",
                Some("only a declared class/interface or a discriminable primitive can be tested with `is`/`instanceof`".into()),
            );
        }
        match &v {
            // A poisoned operand already reported its own error; still type the test as `bool`.
            Ty::Error => {}
            // A class instance — or a union (M-RT S4) / intersection (M-RT S5) of them — is the
            // meaningful left operand.
            Ty::Named(..) | Ty::Union(..) | Ty::Intersection(..) => {}
            other => {
                self.err_coded(
                    span,
                    format!("`instanceof` left operand must be a class instance, found `{other}`"),
                    "E-INSTANCEOF-TYPE",
                    Some("`instanceof` tests whether a class instance is of a given class".into()),
                );
            }
        }
        Ty::Bool
    }

    /// What the legs must know of the literal pattern `lit` for a value of type `v`.
    pub(in crate::checker) fn judge_literal(&mut self, v: &Ty, lit: &Ty, span: Span) {
        match lit {
            Ty::String | Ty::Decimal => self.refuse_unclear_literal(v, lit, span),
            Ty::Int if matches!(v, Ty::Union(of) if of.contains(&Ty::Decimal)) => {
                self.reified_operands.int_arms.insert(span.start);
            }
            _ => {}
        }
    }

    /// Refuse a text or decimal literal as a pattern for a value that may be either (DEC-913): PHP holds both as a
    /// string, so `"1.50"` would match `1.50d`.
    fn refuse_unclear_literal(&mut self, v: &Ty, lit: &Ty, span: Span) {
        if unclear(v) {
            self.err_coded(
                span,
                format!(
                    "a `{lit}` literal is ambiguous here: a value of type `{v}` may be text, a `decimal` or \
                     `bytes`, which are all strings in the generated PHP"
                ),
                "E-MATCH-ERASED-AMBIG",
                Some("split the type, or match on the other members and use `default` for these".into()),
            );
        }
    }

    /// Refuse a test for `string` on a value PHP may not tell from one (`E-MATCH-ERASED-AMBIG`).
    pub(in crate::checker) fn refuse_unclear_string_test(
        &mut self,
        v: &Ty,
        what: &str,
        span: Span,
    ) {
        if string_test_unclear(v) {
            self.err_coded(
                span,
                format!(
                    "{what} `string` is ambiguous here: a value of type `{v}` may be a `decimal`, \
                     `bytes`, `Html` or `Attr`, which is a string too in the generated PHP"
                ),
                "E-MATCH-ERASED-AMBIG",
                Some(
                    "split the type, or test for a more specific one; for a type parameter, let the \
                     caller say what it passes"
                        .into(),
                ),
            );
        }
    }
}
