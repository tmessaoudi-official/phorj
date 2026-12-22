//! The limit on the size of one type ([`MAX_TYPE_PARTS`]). A type can double at each step of a program
//! (a pair of the previous pair), written through aliases or inferred through calls, so its size grows
//! as a power of the program's length: a few dozen lines would take all memory.

use super::*;
use crate::limits::MAX_TYPE_PARTS;

/// Whether `ty` has more than `left` parts; counts `left` down and stops at the limit.
fn over(ty: &Ty, left: &mut usize) -> bool {
    if *left == 0 {
        return true;
    }
    *left -= 1;
    match ty {
        Ty::List(e) | Ty::Set(e) | Ty::Optional(e) | Ty::FixedList(e, _) => over(e, left),
        Ty::Map(k, v) => over(k, left) || over(v, left),
        Ty::Function(ps, r, es) => ps.iter().chain(es).any(|t| over(t, left)) || over(r, left),
        Ty::Named(_, ts) | Ty::Tuple(ts, _) | Ty::Union(ts) | Ty::Intersection(ts) => {
            ts.iter().any(|t| over(t, left))
        }
        Ty::Int
        | Ty::Float
        | Ty::Decimal
        | Ty::Bool
        | Ty::String
        | Ty::Bytes
        | Ty::Html
        | Ty::Attr
        | Ty::Null
        | Ty::Void
        | Ty::Empty
        | Ty::Never
        | Ty::Error
        | Ty::Unknown
        | Ty::Param(_) => false,
    }
}

const CODE: &str = "E-TYPE-TOO-LARGE";

impl Checker {
    /// `ty`, or the poison type after an error when it is over the limit. One error is enough: what
    /// follows is built from the refused type.
    pub(in crate::checker) fn within_type_size(&mut self, ty: Ty, span: Span) -> Ty {
        let mut left = MAX_TYPE_PARTS;
        if !over(&ty, &mut left) {
            return ty;
        }
        if self.errors.iter().any(|e| e.code == Some(CODE)) {
            return Ty::Error;
        }
        self.err_coded(
            span,
            format!("this type is too large (limit {MAX_TYPE_PARTS} parts)"),
            CODE,
            Some("name the inner part with a class, so that each type stays small".into()),
        )
    }
}
