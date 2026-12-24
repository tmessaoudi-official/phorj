//! The bounds on what a program's text makes the checker and every backend write more than once: the
//! members a class takes from its parents and traits, and the defaults a call leaves to its function.
//! Each is a product of two parts of the program, so a short file would take all memory.

use super::*;
use crate::ast::{ClassMember, Item};
use crate::limits::{MAX_DEFAULT_COPIES, MAX_INHERITED_MEMBERS};
use std::collections::{HashMap, HashSet};

/// A type as far as its members are counted: how many it declares, and the types it takes others from.
struct Source<'a> {
    members: usize,
    from: Vec<&'a str>,
    /// How many of `from` are parents, the first ones.
    parents: usize,
    /// The parameters of the constructor it declares, at least one.
    constructor: Option<usize>,
    span: Span,
}

/// How many constructor parameters creating a `name` runs through: those of the constructor it has or
/// takes from a trait, else those of every parent, a shared one once for each way up (`ast::ctor_plan`).
fn constructed<'a>(
    name: &'a str,
    types: &HashMap<&'a str, &Source<'a>>,
    known: &mut HashMap<&'a str, usize>,
) -> usize {
    if let Some(n) = known.get(name) {
        return *n;
    }
    // A cycle is refused later; here it ends.
    known.insert(name, 0);
    let Some(source) = types.get(name) else {
        return 0;
    };
    let (parents, traits) = source.from.split_at(source.parents);
    let of_trait = |t: &&str| types.get(t).and_then(|s| s.constructor);
    let own = source
        .constructor
        .or_else(|| traits.iter().find_map(of_trait));
    let n = own.unwrap_or_else(|| {
        let up = parents.iter().map(|p| constructed(p, types, known));
        up.fold(0, usize::saturating_add)
    });
    known.insert(name, n);
    n
}

/// Every class, trait and interface of the program, in order.
fn sources(program: &Program) -> Vec<(&str, Source<'_>)> {
    let size = |members: &[ClassMember]| {
        let one = |m: &ClassMember| match m {
            ClassMember::Constructor { params, .. } => params.len().max(1),
            _ => 1,
        };
        members.iter().map(one).sum::<usize>().max(1)
    };
    let constructor = |members: &[ClassMember]| {
        members.iter().find_map(|m| match m {
            ClassMember::Constructor { params, .. } => Some(params.len().max(1)),
            _ => None,
        })
    };
    let mut out = Vec::new();
    for item in &program.items {
        let (name, source) = match item {
            Item::Class(c) => {
                let traits = c.uses.iter().map(|u| u.name.as_str());
                let from = c.extends.iter().map(String::as_str).chain(traits).collect();
                let members = size(&c.members);
                (
                    &c.name,
                    Source {
                        members,
                        from,
                        parents: c.extends.len(),
                        constructor: constructor(&c.members),
                        span: c.span,
                    },
                )
            }
            Item::Trait(t) => {
                let from = Vec::new();
                (
                    &t.name,
                    Source {
                        members: size(&t.members),
                        from,
                        parents: 0,
                        constructor: constructor(&t.members),
                        span: t.span,
                    },
                )
            }
            Item::Interface(i) => {
                let from = i.extends.iter().map(String::as_str).collect();
                (
                    &i.name,
                    Source {
                        members: i.methods.len().max(1),
                        from,
                        parents: 0,
                        constructor: None,
                        span: i.span,
                    },
                )
            }
            _ => continue,
        };
        out.push((name.as_str(), source));
    }
    out
}

impl Checker {
    /// Whether the types of the program take more members from others than the limit, each counted once
    /// for every type that takes it. Reported here: nothing after it may run, since the first tables the
    /// checker builds are already that large.
    pub(in crate::checker) fn inherits_too_much(&mut self, program: &Program) -> bool {
        let types = sources(program);
        let by_name: HashMap<&str, &Source> = types.iter().map(|(n, s)| (*n, s)).collect();
        let mut total = 0usize;
        let mut known = HashMap::new();
        for (name, source) in &types {
            if source.parents > 1 {
                total = total.saturating_add(constructed(name, &by_name, &mut known));
            }
            let mut seen: HashSet<&str> = HashSet::new();
            let mut next: Vec<&str> = source.from.clone();
            while let Some(name) = next.pop() {
                let Some(from) = by_name.get(name).filter(|_| seen.insert(name)) else {
                    continue;
                };
                total = total.saturating_add(from.members);
                if total > MAX_INHERITED_MEMBERS {
                    self.err_coded(
                        source.span,
                        "the types of this program inherit too many members",
                        "E-INHERIT-SIZE",
                        Some(format!(
                            "every type holds what its parents and traits declare, and together they may \
                             hold {MAX_INHERITED_MEMBERS} members; hold the large class in a field instead \
                             of extending it"
                        )),
                    );
                    return true;
                }
                next.extend(&from.from);
            }
        }
        false
    }

    /// The defaults a call at `span` leaves out, one copy each, or `None` past the limit, after one error.
    pub(in crate::checker) fn filled<'a>(
        &mut self,
        defaults: impl Iterator<Item = &'a crate::ast::Expr>,
        span: Span,
    ) -> Option<Vec<crate::ast::Expr>> {
        let mut out = Vec::new();
        for d in defaults {
            let before = self.default_copies;
            self.default_copies = before.saturating_add(1 + text_len(d) / 16);
            if self.default_copies > MAX_DEFAULT_COPIES {
                if before <= MAX_DEFAULT_COPIES {
                    self.err_coded(
                        span,
                        "the calls of this program copy too many default values",
                        "E-DEFAULT-SIZE",
                        Some(
                            "a call gets its own copy of every default it leaves out; put a long text in \
                             a constant, or give the parameters as one object"
                                .into(),
                        ),
                    );
                }
                return None;
            }
            out.push(d.clone());
        }
        Some(out)
    }
}

/// The bytes of text the literal `d` holds.
fn text_len(d: &crate::ast::Expr) -> usize {
    use crate::ast::{Expr, StrPart};
    match d {
        Expr::Str(parts, _) => parts
            .iter()
            .map(|p| match p {
                StrPart::Literal(s) => s.len(),
                StrPart::Expr(_) => 0,
            })
            .sum(),
        Expr::Bytes(b, _) => b.len(),
        _ => 0,
    }
}
