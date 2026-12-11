//! `match` exhaustiveness reporting over union-shaped scrutinees: the missing-member diagnostic
//! and the closed member set of a `sealed` base (split out of `matches.rs`, Invariant 13).

use super::*;

impl Checker {
    /// Emit the non-exhaustiveness diagnostic for a union-shaped scrutinee: which discriminable
    /// members (a primitive type, or a class/interface reached by a covering supertype) are left
    /// uncovered by the arms. A member reachable only through a `when`-guarded arm upgrades the
    /// message to `E-MATCH-GUARD-EXHAUST`. Shared by the `Ty::Union` and `Ty::Optional` scrutinee
    /// arms (Wave A) — the `Optional` caller appends a synthetic `null` member.
    pub(super) fn report_union_nonexhaustive(
        &mut self,
        members: &[Ty],
        covered_types: &[String],
        guarded_shapes: &[String],
        span: Span,
    ) {
        let mut missing: Vec<String> = members
            .iter()
            .filter(|m| match m {
                Ty::Named(n, _) => !covered_types
                    .iter()
                    .any(|t| t == n || self.is_subtype(n, t)),
                _ => match prim_ty_name(m) {
                    Some(name) => !covered_types.iter().any(|t| t == name),
                    None => true,
                },
            })
            .map(std::string::ToString::to_string)
            .collect();
        missing.sort();
        if missing.is_empty() {
            return;
        }
        if missing.iter().any(|m| guarded_shapes.contains(m)) {
            self.err_coded(
                span,
                format!(
                    "non-exhaustive match: missing {} (covered only by guarded arms)",
                    missing.join(", ")
                ),
                "E-MATCH-GUARD-EXHAUST",
                Some(
                    "a `when`-guarded arm may fall through; add an unguarded arm for that shape"
                        .into(),
                ),
            );
        } else {
            self.err(
                span,
                format!("non-exhaustive match: missing {}", missing.join(", ")),
            );
        }
    }

    /// The permitted concrete subtypes of a `sealed` base (W5-3), each as a `Ty::Named` "member" a
    /// `match` must cover — every non-abstract class that is a subtype of `base`, plus `base` itself
    /// when it is a concrete (instantiable) class (a value can then be exactly the base). Whole-program:
    /// the compilation IS the closed set. Coverage reuses the union rule (a type-pattern naming a
    /// subtype, or a covering supertype, discharges it), so an intermediate `open` subtype covers its
    /// own descendants and Java-style `permits`/`non-sealed` transitivity is unnecessary.
    pub(super) fn sealed_permitted_subtypes(&self, base: &str) -> Vec<Ty> {
        let mut out: Vec<Ty> = self
            .classes
            .iter()
            .filter(|(name, info)| {
                !info.is_abstract && name.as_str() != base && self.is_subtype(name, base)
            })
            .map(|(name, _)| Ty::Named(name.clone(), Vec::new()))
            .collect();
        if self.classes.get(base).is_some_and(|info| !info.is_abstract) {
            out.push(Ty::Named(base.to_string(), Vec::new()));
        }
        out
    }
}

/// The discriminable primitive's name, for exhaustiveness coverage of a union member (inverse of
/// `prim_pat_ty` in `common.rs`). A non-discriminable `Ty` returns `None` (still needs a `_`).
fn prim_ty_name(ty: &Ty) -> Option<&'static str> {
    match ty {
        Ty::Int => Some("int"),
        Ty::Float => Some("float"),
        Ty::String => Some("string"),
        Ty::Bool => Some("bool"),
        Ty::Null => Some("null"),
        _ => None,
    }
}
