//! The types inside a type.

use super::Ty;

impl Ty {
    /// Whether `is` holds for this type or for one inside it. Exhaustive, so that a new container cannot
    /// fall through unnoticed.
    pub(crate) fn any(&self, is: &impl Fn(&Ty) -> bool) -> bool {
        let one_of = |ts: &[Ty]| ts.iter().any(|t| t.any(is));
        is(self)
            || match self {
                Ty::List(e) | Ty::Set(e) | Ty::Optional(e) | Ty::FixedList(e, _) => e.any(is),
                Ty::Map(k, v) => k.any(is) || v.any(is),
                Ty::Function(ps, r, es) => one_of(ps) || r.any(is) || one_of(es),
                Ty::Named(_, ts) | Ty::Tuple(ts, _) | Ty::Union(ts) | Ty::Intersection(ts) => {
                    one_of(ts)
                }
                Ty::Int
                | Ty::Float
                | Ty::Decimal
                | Ty::Bool
                | Ty::String
                | Ty::Bytes
                | Ty::Html
                | Ty::Attr
                | Ty::Void
                | Ty::Empty
                | Ty::Never
                | Ty::Null
                | Ty::Param(_)
                | Ty::Error
                | Ty::Unknown => false,
            }
    }
}
