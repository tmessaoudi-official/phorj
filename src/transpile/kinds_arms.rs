//! Transpiler — the operand kind of an `if`/`match` VALUE (UNTYPED-CHECKED-OPERAND,
//! UNTYPED-DECIMAL-OPERAND).
//!
//! Split out of `kinds_calls.rs` (Invariant 13). The kind of a `match` value is the kind its arms
//! agree on. An arm that binds names is judged with those binders typed exactly as the arm's own
//! emission types them (`classify_pattern` and the two emitters in `matches.rs`), through an
//! arm-local scope (`Transpiler::arm_kinds`), because the join runs OUTSIDE the arm, where its names
//! are not declared. An arm with a binder whose kind is not a fact is left out of the join: a name
//! read untyped makes `k + 1` borrow its one typed operand and read as `Int`, and a WRONG kind is
//! worse than a missing one (a `decimal` sent through `__phorj_checked_mul` throws on PHP).

use super::kinds_calls::known;
use super::*;

impl Transpiler {
    /// The kind of an `if`/`match` VALUE, the kind every branch agrees on. A `throw` branch (typed
    /// `never`) is skipped; `Other` when the branches differ or none remain.
    pub(super) fn branches_kind<'e>(&self, branches: impl IntoIterator<Item = &'e Expr>) -> OpKind {
        agreed(
            branches
                .into_iter()
                .filter(|e| !matches!(e, Expr::Throw { .. }))
                .map(|e| self.expr_kind(e)),
        )
    }

    /// The kind of a `match` value: [`Self::branches_kind`] over the arms whose binders all have a
    /// known kind, each body judged with its binders in scope. The checker makes every arm's type
    /// agree, so any typed arm decides it; none left gives `Other` (the untyped helper path).
    pub(super) fn branches_kind_of_arms(&self, scrutinee: &Expr, arms: &[MatchArm]) -> OpKind {
        let subj = self.expr_kind(scrutinee);
        let mut kinds = Vec::new();
        for arm in arms {
            if matches!(arm.body, Expr::Throw { .. }) {
                continue;
            }
            let mut binders = Vec::new();
            if !self.binder_kinds(&arm.pattern, &subj, &mut binders) {
                continue;
            }
            if binders.is_empty() {
                kinds.push(self.expr_kind(&arm.body));
                continue;
            }
            // The scope is pushed and popped around the read; no borrow is held across `expr_kind`.
            self.arm_kinds
                .borrow_mut()
                .push(binders.into_iter().collect());
            let k = self.expr_kind(&arm.body);
            self.arm_kinds.borrow_mut().pop();
            kinds.push(k);
        }
        agreed(kinds)
    }

    /// Collect the binders of `pat` with the kinds the arm's emission gives them, `subj` being the
    /// kind of the value `pat` is matched against. `false` when a binder's kind is not a fact (the
    /// caller then leaves the arm out). Mirrors `classify_pattern`: a top-level catch-all takes the
    /// scrutinee's kind; a variant payload binder its declared field kind (a nested pattern recurses
    /// with that kind); a struct field binder the class field's kind; a type-pattern binder the
    /// tested type. A generic payload or field takes the scrutinee's type argument (`payload_kind`,
    /// `struct_field_kind`, shared with `classify_pattern`); one that cannot is `Other`, its arm left out.
    fn binder_kinds(&self, pat: &Pattern, subj: &OpKind, out: &mut Vec<(String, OpKind)>) -> bool {
        match pat {
            Pattern::Wildcard(_)
            | Pattern::Int(..)
            | Pattern::Float(..)
            | Pattern::Decimal { .. }
            | Pattern::Str(..)
            | Pattern::Bool(..)
            | Pattern::Null(_) => true,
            Pattern::Binding { name, .. } => self.push_known(name, subj.clone(), out),
            Pattern::Type {
                type_name, binding, ..
            } => match binding {
                None => true,
                Some(name) => {
                    let k = match type_name.as_str() {
                        "int" => OpKind::Int,
                        "float" => OpKind::Float,
                        "string" => OpKind::Str,
                        "bool" => OpKind::Bool,
                        // `classify_pattern` gives any other name `Class(name)`; only a declared
                        // class or enum is a fact here (`self.classes` holds classes only).
                        n if self.classes.contains(n) || self.enums.contains(n) => {
                            OpKind::Class(n.to_string())
                        }
                        _ => OpKind::Other,
                    };
                    self.push_known(name, k, out)
                }
            },
            Pattern::Variant {
                name: vname,
                fields,
                enum_qualifier,
                ..
            } => {
                let en = enum_qualifier
                    .clone()
                    .or_else(|| self.variant_owner.get(vname).cloned())
                    .unwrap_or_default();
                fields.iter().enumerate().all(|(i, fp)| {
                    let k = self.payload_kind(&en, vname, i, subj);
                    self.binder_kinds(fp, &k, out)
                })
            }
            Pattern::Struct {
                type_name, fields, ..
            } => fields.iter().all(|fp| {
                let k = self.struct_field_kind(type_name, &fp.field, subj);
                self.binder_kinds(&fp.pat, &k, out)
            }),
        }
    }

    /// Record `name` with kind `k` when `k` is a fact (not `Other`, not an erased member).
    fn push_known(&self, name: &str, k: OpKind, out: &mut Vec<(String, OpKind)>) -> bool {
        match known(k) {
            OpKind::Other => false,
            k => {
                out.push((name.to_string(), k));
                true
            }
        }
    }
}

/// The kind every element agrees on; `Other` when they differ or there are none.
fn agreed(kinds: impl IntoIterator<Item = OpKind>) -> OpKind {
    let mut kinds = kinds.into_iter();
    match kinds.next() {
        Some(first) if kinds.all(|k| k == first) => first,
        _ => OpKind::Other,
    }
}
