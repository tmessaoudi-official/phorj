//! The type questions of `variance.rs`: which names a type is written with, what fits what, and the one
//! PHP type that fits several overridden ones.

use super::variance::NO_SPAN;
use super::*;

/// The names of a type PHP writes as a name or a union of names; none for one it sees as `mixed`,
/// `array` or `\Closure`.
pub(super) fn names_of(t: &Type) -> Vec<&str> {
    match t {
        Type::Named { name, .. } => vec![name],
        Type::Union(ms, _) | Type::Intersection(ms, _) => ms.iter().flat_map(names_of).collect(),
        // Only a nullable union is written out (`emit_type`).
        Type::Optional { inner, .. } if matches!(**inner, Type::Union(..)) => names_of(inner),
        Type::Optional { .. }
        | Type::Infer(_)
        | Type::Function { .. }
        | Type::FixedList { .. }
        | Type::Tuple(..)
        | Type::Erased(..) => Vec::new(),
    }
}

/// The ways a value can be of type `t`, each the names it has to be of all at once.
pub(super) fn alternatives(t: &Type) -> Vec<Vec<&str>> {
    match t {
        Type::Union(ms, _) => ms.iter().flat_map(alternatives).collect(),
        Type::Optional { inner, .. } if matches!(**inner, Type::Union(..)) => alternatives(inner),
        Type::Intersection(..) => vec![names_of(t)],
        _ => names_of(t).into_iter().map(|n| vec![n]).collect(),
    }
}

impl Transpiler {
    /// `ret`, the return type of `owner.name`, with a single `X?` written out as `X|null` when it
    /// overrides a type PHP does not see as `mixed`: PHP sees a lone `X?` as `mixed`, wider than any.
    pub(super) fn written_out(&self, owner: &str, name: &str, ret: &Option<Type>) -> Option<Type> {
        let Some(Type::Optional { inner, span }) = ret else {
            return ret.clone();
        };
        if matches!(**inner, Type::Union(..)) || self.emit_type(inner) == "mixed" {
            return ret.clone();
        }
        let narrow = self.checked_pairs(owner, name).iter().any(|(_, up)| {
            let over = self.said_ret(up).map(|t| self.emit_type(&t));
            over.is_some_and(|t| t != "mixed")
        });
        if !narrow {
            return ret.clone();
        }
        Some(Type::Optional {
            inner: Box::new(Type::Union(vec![(**inner).clone()], *span)),
            span: *span,
        })
    }

    /// Whether every value of `sub` is one of `sup`, for the shapes an override's return can take.
    pub(super) fn type_fits(&self, sub: &Type, sup: &Type) -> bool {
        let (subs, sups) = (alternatives(sub), alternatives(sup));
        let nullable = |t: &Type| matches!(t, Type::Optional { .. });
        let fits = |way: &Vec<&str>| sups.iter().any(|up| self.way_fits(way, up));
        (!nullable(sub) || nullable(sup) || names_of(sup).contains(&"null"))
            && !subs.is_empty()
            && subs.iter().all(fits)
    }

    /// Whether what is of all the names `way` is of all the names `up`.
    fn way_fits(&self, way: &[&str], up: &[&str]) -> bool {
        up.iter()
            .all(|p| way.iter().any(|n| n == p || self.is_below(n, p)))
    }

    /// A type that covers `own` and that PHP sees to fit every one of `wider` without a lookup: for each
    /// member of `own`, what each of them has for it, met. `L` over `X | K` and `Y | K`, with `L` below `K`,
    /// is `K`; below `X` and `Y`, it is `X & Y`.
    pub(super) fn meet(&self, own: &Type, wider: &[Type]) -> Option<Type> {
        let mut terms: Vec<Vec<&str>> = Vec::new();
        for own_way in alternatives(own) {
            let mut term: Vec<&str> = Vec::new();
            for w in wider {
                let ways = alternatives(w);
                let holds = |way: &&Vec<&str>| self.way_fits(&own_way, way);
                let exact = ways.iter().find(|way| **way == own_way);
                for p in exact.or_else(|| ways.iter().find(holds))? {
                    if !term.contains(p) {
                        term.push(p);
                    }
                }
            }
            terms.push(term);
        }
        // PHP refuses `K|(K&X)`: the wider term says it all.
        let said = |i: usize| {
            terms.iter().enumerate().any(|(j, u)| {
                i != j
                    && u.iter().all(|p| terms[i].contains(p))
                    && (u.len() < terms[i].len() || j < i)
            })
        };
        let named = |n: &&str| Type::Named {
            name: n.to_string(),
            args: Vec::new(),
            span: NO_SPAN,
        };
        let mut members: Vec<Type> = (0..terms.len())
            .filter(|&i| !said(i))
            .map(|i| match terms[i].as_slice() {
                [n] => named(n),
                many => Type::Intersection(many.iter().map(named).collect(), NO_SPAN),
            })
            .collect();
        let nullable = matches!(own, Type::Optional { .. });
        match members.len() {
            0 => None,
            1 if !nullable => members.pop(),
            _ if nullable => Some(Type::Optional {
                inner: Box::new(Type::Union(members, NO_SPAN)),
                span: NO_SPAN,
            }),
            _ => Some(Type::Union(members, NO_SPAN)),
        }
    }

    /// Whether type `a` has `b` above it.
    pub(super) fn is_below(&self, a: &str, b: &str) -> bool {
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = self.supers_of(a);
        while let Some(t) = stack.pop() {
            if t == b {
                return true;
            }
            if seen.insert(t.clone()) {
                stack.extend(self.supers_of(&t));
            }
        }
        false
    }
}
