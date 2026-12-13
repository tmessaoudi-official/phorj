//! The type names a `match` pattern carries, resolved like every other type reference of the file.
//!
//! A pattern names a type in three places: a qualified variant `Tenure.Lease()` (its enum), a type
//! pattern `Box b` and a struct pattern `Box { size }`. The loader passed patterns through untouched,
//! so outside a single-file `Main` the name stayed as written while the checker keyed the type by its
//! package (`Shop\Tenure`): a qualified variant failed `E-VARIANT-QUALIFIER`, a type or struct
//! pattern "must name a class", in a library package and in `Main` through an import alike. The walk
//! is total over `Pattern` (Invariant 3): leaves come from `pattern_leaves!`, no catch-all.

use super::resolve::resolve_type_ref;
use super::*;
use crate::ast::{FieldPat, Pattern};

/// `pattern` with every type name it carries resolved against `ctx` (an import, a sibling type of the
/// package); a name that is neither (a core type, an unknown name the checker reports) is kept.
pub(super) fn resolve_pattern(pattern: Pattern, ctx: &ResolveCtx) -> Pattern {
    let name = |n: String| resolve_type_ref(&n, ctx).unwrap_or(n);
    match pattern {
        Pattern::Variant {
            name: variant,
            fields,
            enum_qualifier,
            span,
        } => Pattern::Variant {
            name: variant,
            fields: fields
                .into_iter()
                .map(|f| resolve_pattern(f, ctx))
                .collect(),
            enum_qualifier: enum_qualifier.map(name),
            span,
        },
        Pattern::Type {
            type_name,
            binding,
            span,
        } => Pattern::Type {
            type_name: name(type_name),
            binding,
            span,
        },
        Pattern::Struct {
            type_name,
            fields,
            span,
        } => Pattern::Struct {
            type_name: name(type_name),
            fields: fields
                .into_iter()
                .map(|f| FieldPat {
                    field: f.field,
                    pat: resolve_pattern(f.pat, ctx),
                })
                .collect(),
            span,
        },
        p @ (crate::pattern_leaves!() | Pattern::Binding { .. }) => p,
    }
}
