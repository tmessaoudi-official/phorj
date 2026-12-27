//! The recognizers behind the declared-param-type stamps on
//! [`Function`](crate::chunk::Function): `dyn_params`, `str_params` and `param_scalars`. Each reads
//! a param's DECLARED type for the unboxed JIT, which has no call site to prove a graph root's param
//! kinds from. Moved out of `mod.rs` on 2026-12-09 (Invariant 13: `param_scalars` would have pushed
//! it past the 500-line hard cap).

use crate::ast::Type;

/// W7 (JIT union params): is `ty` a scalar-only union (members ⊆ {`int`, `float`, `bool`,
/// `string`})? The single recognizer behind `Function::dyn_params` — the checker already
/// validated the union's members; this only classifies the scalar-family subset the unboxed
/// JIT can carry as a tagged two-word Dyn cell.
pub(super) fn is_scalar_union(ty: &Type) -> bool {
    match ty {
        Type::Union(members, _) => members.iter().all(|m| {
            matches!(
                m,
                Type::Named { name, args, .. }
                    if args.is_empty()
                        && matches!(name.as_str(), "int" | "float" | "bool" | "string")
            )
        }),
        _ => false,
    }
}

/// The type a value of `ty` has when it is there: `T` for `T?`. Native code is never entered with a
/// `null` (`Compiled::run_unboxed`), so a `T?` param holds a `T` in it.
fn when_present(ty: &Type) -> &Type {
    match ty {
        Type::Optional { inner, .. } => when_present(inner),
        _ => ty,
    }
}

/// DEC-333: is this param's DECLARED type exactly `string` or `string?`? The recognizer behind
/// `Function::str_params` — the entry-str-param seed the Json-ADT JIT reads for the graph root
/// (a root has no call site to prove its param kinds). Sibling of [`is_scalar_union`].
pub(super) fn is_string_type(ty: &Type) -> bool {
    matches!(when_present(ty), Type::Named { name, args, .. } if args.is_empty() && name.as_str() == "string")
}

/// The param's DECLARED type when it is `int`, `float` or `bool`, or the optional of one: the recognizer
/// behind `Function::param_scalars`, which types the param for the unboxed JIT. Sibling of
/// [`is_string_type`].
pub(super) fn decl_scalar(ty: &Type) -> Option<crate::chunk::DeclScalar> {
    match when_present(ty) {
        Type::Named { name, args, .. } if args.is_empty() => match name.as_str() {
            "int" => Some(crate::chunk::DeclScalar::Int),
            "float" => Some(crate::chunk::DeclScalar::Float),
            "bool" => Some(crate::chunk::DeclScalar::Bool),
            _ => None,
        },
        _ => None,
    }
}
