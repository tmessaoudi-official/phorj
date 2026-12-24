//! The head of an iteration loop, shared by the block printer (`stmts.rs`) and the one-line printer of
//! a statement-body lambda (`stmts_inline.rs`). One definition, because the two copies had drifted: the
//! one-line copy knew only the single-binding form and dropped the value binding of a map loop.

use super::*;

impl Printer<'_> {
    /// The loop's head text and the statements its printed body holds — the whole body, or, for a tuple
    /// loop put back into its `for ((a, b) in iter)` surface, the body without the lowered destructure.
    pub(super) fn for_head<'s>(
        &self,
        t: &Type,
        name: &str,
        val: Option<&(Type, String)>,
        iter: &Expr,
        body: &'s [Stmt],
    ) -> Result<(String, &'s [Stmt]), String> {
        // DEC-288: re-collapse a parser-lowered tuple loop — `for (var __fortup_N in iter) {
        // var (a, b) = __fortup_N; <rest> }` — back to its `for ((a, b) in iter) { <rest> }`
        // surface, so the sugar round-trips through the formatter (and the synthetic binder
        // never leaks). Meaning-preserving: the collapsed form re-lowers to the same AST.
        if val.is_none() && matches!(t, Type::Infer(_)) && name.starts_with("__fortup_") {
            if let Some((
                Stmt::Destructure {
                    pat: DestructurePat::Tuple { binders, .. },
                    init: Expr::Ident(dn, _),
                    ..
                },
                rest,
            )) = body.split_first()
            {
                if dn == name {
                    // Preserve each binder's surface — `int n` (explicit) or `n` (inferred) —
                    // so both `for ((int n, …))` and `for ((n, …))` round-trip.
                    let parts: Result<Vec<String>, String> = binders
                        .iter()
                        .map(|(ty_opt, n, _)| match ty_opt {
                            Some(t) => Ok(format!("{} {n}", ty(t)?)),
                            None => Ok(n.clone()),
                        })
                        .collect();
                    let head = format!("for (({}) in {})", parts?.join(", "), self.expr(iter)?);
                    return Ok((head, rest));
                }
            }
        }
        // An inferred-element for-in prints as the idiomatic `foreach (iter as name)`
        // (A-6); an explicit element type keeps the typed `for (T name in iter)` form; a
        // fully-typed two-binding Map form prints `for (K k, V v in iter)` (B1).
        // DEC-280: a two-binding form with ANY inferred binding has no `for` spelling —
        // it prints the foreach form, each binding bare-or-typed as declared.
        let head = if let Some((vt, vname)) = val {
            if matches!(t, Type::Infer(_)) || matches!(vt, Type::Infer(_)) {
                let k = if matches!(t, Type::Infer(_)) {
                    name.to_string()
                } else {
                    format!("{} {name}", ty(t)?)
                };
                let v = if matches!(vt, Type::Infer(_)) {
                    vname.clone()
                } else {
                    format!("{} {vname}", ty(vt)?)
                };
                format!("foreach ({} as {k} => {v})", self.expr(iter)?)
            } else {
                format!(
                    "for ({} {name}, {} {vname} in {})",
                    ty(t)?,
                    ty(vt)?,
                    self.expr(iter)?
                )
            }
        } else if matches!(t, Type::Infer(_)) {
            format!("foreach ({} as {name})", self.expr(iter)?)
        } else {
            format!("for ({} {name} in {})", ty(t)?, self.expr(iter)?)
        };
        Ok((head, body))
    }
}
