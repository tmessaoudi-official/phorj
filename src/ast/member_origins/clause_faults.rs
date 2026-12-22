//! `use`/`rename`/`exclude` clauses that name nothing, or that leave a method with no source
//! (DEC-780, DEC-823). The clause resolver records them; the checker reports them.

use super::ctx::{Ctx, Sources};
use super::*;
use std::collections::BTreeMap;

/// A clause of class `class` that cannot mean anything.
#[derive(Debug, Clone, PartialEq)]
pub struct ClauseFault {
    pub class: String,
    pub span: Span,
    pub kind: ClauseFaultKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClauseFaultKind {
    /// The named type is neither a direct parent nor a used trait of the class.
    NotASource { source: String },
    /// The named parent or trait has no such method.
    NoSuchMethod { source: String, method: String },
    /// The clauses together leave the method with no source.
    NoSourceLeft { method: String },
}

/// Every faulty clause of `program`, in class-name order, then source order.
pub fn class_clause_faults(program: &Program) -> Vec<ClauseFault> {
    resolve_all(program, Members::Methods).clause_faults
}

fn parts(r: &Resolution) -> (&String, &String, Span) {
    match r {
        Resolution::Use {
            parent,
            method,
            span,
        }
        | Resolution::Rename {
            parent,
            method,
            span,
            ..
        }
        | Resolution::Exclude {
            parent,
            method,
            span,
        } => (parent, method, *span),
    }
}

impl Ctx {
    /// Record the faults of `c`'s clauses, given the sources `before` and `after` they ran and the
    /// class's `own` methods. A clause on an undeclared type stays silent here when `extends` or
    /// `use` already names it (reported there).
    pub(super) fn check_clauses(
        &mut self,
        c: &str,
        clauses: &[Resolution],
        before: &Sources,
        after: &Sources,
        own: &BTreeMap<String, (String, String)>,
    ) {
        let mut emptied: BTreeMap<String, Span> = BTreeMap::new();
        for r in clauses {
            let (source, method, span) = parts(r);
            let named = [&self.extends, &self.uses]
                .iter()
                .any(|m| m.get(c).is_some_and(|v| v.contains(source)));
            let declared = self.decl.contains_key(source) || self.trait_decl.contains_key(source);
            let kind = if !named {
                ClauseFaultKind::NotASource {
                    source: source.clone(),
                }
            } else if !declared {
                continue;
            } else if !before
                .get(method)
                .is_some_and(|v| v.iter().any(|(s, _)| s == source))
            {
                ClauseFaultKind::NoSuchMethod {
                    source: source.clone(),
                    method: method.clone(),
                }
            } else {
                let left = after.get(method).is_some_and(|v| !v.is_empty());
                if !left && !own.contains_key(method) && !matches!(r, Resolution::Rename { .. }) {
                    emptied.insert(method.clone(), span);
                }
                continue;
            };
            self.clause_faults.push(ClauseFault {
                class: c.to_string(),
                span,
                kind,
            });
        }
        for (method, span) in emptied {
            self.clause_faults.push(ClauseFault {
                class: c.to_string(),
                span,
                kind: ClauseFaultKind::NoSourceLeft { method },
            });
        }
    }
}
