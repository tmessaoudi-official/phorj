//! Program pass — `E-INIT-READ-BEFORE-SET` (INIT-READ-BEFORE-SET, DEC-587; the code's name is
//! DEC-610): an instance initializer that reads `this.f` at a point of some class's construction where
//! `f` is not set yet. The run faults there on every leg (`no field`; PHP: "must not be accessed before
//! initialization"), so the checker rejects it instead.
//!
//! The pass replays each concrete class's construction the way the lowering runs it, on the lowering's
//! own facts (`inline_parent_ctor::snap`, [`body_forwards_of`]): the plan's promoted parameters, the
//! class's initializer chain, then each plan body in order, where a `parent.constructor(…)` promotes
//! its target's parameters, runs the target's chain and the ancestors it skips, then the target's
//! bodies. A field counts as set from the statement that names it as `this.f` (an over-approximation,
//! so a read the run might allow is never rejected). A forward nested in a branch may not run: the
//! replay keeps what it sets, so no read after it is rejected.
//!
//! Code that runs with `this` may set a `mutable` field too, from the statement where it runs (before
//! the forwards inside it, whose arguments run first). A call on `this` and a hook are followed and
//! count what they set for certain; code nobody can follow counts every mutable field ([`called`],
//! DEC-633). That code is reached through: a method call on `this` or `parent.m()`; `this` itself
//! passed, stored or returned; a hooked name read or written, or written by construction through its set
//! hook (DEC-571). Nothing else reaches it: a lambda in an initializer cannot capture `this` (a check error), a lambda in a
//! constructor body is walked with its statement (its `this.f` names and calls count there, never later
//! than a call to it), and `this.m` is never a method value. An immutable field is assigned only in its
//! own class's constructor (DEC-524, pinned by `an_escape_cannot_set_an_immutable_field`), so a read
//! of it is still judged. A read inside the called code stays a run-time fault, as DEC-587 scoped it
//! (`this.f` only).
//!
//! It runs after the whole program checked clean, on a copy with aliases expanded and the optional
//! fields' `= null` initializers injected, as the backends see it.

mod called;
mod replay;

use super::*;
use crate::ast::{any_expr_in, ClassDecl, ClassMember, Expr, Item, Modifier};
use crate::checker::inline_parent_ctor::mark_ctor_forwards;
use crate::checker::inline_parent_ctor::snap::{ancestors, snapshot};
use crate::checker::inline_parent_ctor::synth::is_promoted;
use replay::{Lineage, Sim};
use std::collections::{BTreeSet, HashSet};

impl Checker {
    /// Reject every initializer read of a field not yet set when a class is constructed.
    pub(in crate::checker) fn check_init_read_order(&mut self, program: &Program) {
        if !program.items.iter().any(|it| {
            type_members(it)
                .is_some_and(|ms| ms.iter().any(|m| initializer(m).is_some_and(reads_this)))
        }) {
            return;
        }
        let mut p =
            crate::checker::inject_optional_field_defaults(crate::checker::expand_aliases(program));
        mark_ctor_forwards(&mut p);
        let snap = snapshot(&p);
        let methods = crate::ast::class_method_origins(&p).0;
        let accessors = crate::ast::class_hook_origins(&p).0;
        let mut reported = BTreeSet::new();
        for item in &p.items {
            let Item::Class(c) = item else { continue };
            let lineage: Vec<String> = ancestors(&c.name, &snap)
                .into_iter()
                .chain([c.name.clone()])
                .collect();
            // An abstract or foreign class is never constructed; a class whose plan has an overloaded
            // constructor is left to the run (which overload a forward takes is not modelled here).
            if c.is_abstract || c.foreign || lineage.iter().any(|k| ctor_count(&p, k) > 1) {
                continue;
            }
            let mut lin = lineage_fields(&p, &lineage);
            lin.called = called_code(&p, &c.name, &methods, &accessors);
            // A concrete construction: `this` is exactly `c`, so no subclass pattern can match.
            lin.this_types = self.this_pattern_types(&c.name, false);
            let hits = Sim::new(&snap, &lin).run(&c.name);
            for h in hits {
                let own = (h.owner == c.name)
                    .then(|| field_span(c, &h.field))
                    .flatten();
                let span = own.unwrap_or(c.span);
                if !reported.insert((span.start, h.owner.clone(), h.field.clone(), h.read.clone()))
                {
                    continue;
                }
                let class = leaf_ident(&c.name);
                let (field, read) = (&h.field, &h.read);
                let msg = if own.is_some() {
                    format!("the initializer of `{field}` reads `{read}`, which is not set yet when `{class}` is constructed")
                } else {
                    format!(
                        "constructing `{class}` runs the initializer of `{}`'s `{field}`, which reads `{read}` before it is set",
                        leaf_ident(&h.owner)
                    )
                };
                self.err_coded(
                    span,
                    msg,
                    "E-INIT-READ-BEFORE-SET",
                    Some(format!(
                        "a class's initializers run before its constructor body, so `{read}` is set only later by a forwarding `parent.constructor(…)`, or never when a constructor replaces the one that promotes it: set `{field}` in a constructor body instead, after `{read}` is set"
                    )),
                );
            }
        }
    }
}

/// Whether an initializer names `this` at all (the pass has nothing to do otherwise).
fn reads_this(e: &Expr) -> bool {
    any_expr_in(e, &|x| matches!(x, Expr::This(_)))
}

fn type_members(item: &Item) -> Option<&[ClassMember]> {
    match item {
        Item::Class(c) => Some(&c.members),
        Item::Trait(t) => Some(&t.members),
        _ => None,
    }
}

/// An instance field's initializer (`static` and `const` ones run once, not per construction).
fn initializer(m: &ClassMember) -> Option<&Expr> {
    match m {
        ClassMember::Field {
            modifiers,
            init: Some(e),
            ..
        } if !modifiers.contains(&Modifier::Static) && !modifiers.contains(&Modifier::Const) => {
            Some(e)
        }
        _ => None,
    }
}

/// `class`'s own members and those of each trait it uses.
fn members_with_traits<'p>(program: &'p Program, class: &str) -> Vec<&'p [ClassMember]> {
    let Some(c) = class_decl(program, class) else {
        return Vec::new();
    };
    let mut out: Vec<&[ClassMember]> = vec![&c.members];
    for u in &c.uses {
        out.extend(program.items.iter().filter_map(|it| match it {
            Item::Trait(t) if t.name == u.name => Some(t.members.as_slice()),
            _ => None,
        }));
    }
    out
}

fn class_decl<'p>(program: &'p Program, name: &str) -> Option<&'p ClassDecl> {
    program.items.iter().find_map(|it| match it {
        Item::Class(c) if c.name == name => Some(c),
        _ => None,
    })
}

fn ctor_count(program: &Program, class: &str) -> usize {
    members_with_traits(program, class)
        .iter()
        .flat_map(|ms| ms.iter())
        .filter(|m| matches!(m, ClassMember::Constructor { .. }))
        .count()
}

type Origins = std::collections::BTreeMap<(String, String), (String, String)>;

/// The code each method and hook of `class` runs, less what cannot be followed: an `open` or overloaded
/// method, one with no body here.
fn called_code(
    program: &Program,
    class: &str,
    methods: &Origins,
    accessors: &Origins,
) -> called::Called {
    use called::Code;
    let mut out = called::Called::new();
    for ((c, name), (origin, declared)) in methods {
        if c != class {
            continue;
        }
        let members = members_with_traits(program, origin);
        let mut found = members
            .iter()
            .flat_map(|ms| ms.iter())
            .filter_map(|m| match m {
                ClassMember::Method(f) if f.name == *declared => Some(f),
                _ => None,
            });
        if let (Some(f), None) = (found.next(), found.next()) {
            if !f.modifiers.contains(&Modifier::Open) && !f.modifiers.contains(&Modifier::Abstract)
            {
                out.insert(name.clone(), vec![Code::Body(f.body.clone())]);
            }
        }
    }
    for ((c, accessor), (origin, _)) in accessors {
        let (true, Some(name)) = (c == class, crate::chunk::hook_property(accessor)) else {
            continue;
        };
        let members = members_with_traits(program, origin);
        let hook = members
            .iter()
            .flat_map(|ms| ms.iter())
            .find_map(|m| match m {
                ClassMember::Hook {
                    name: n, get, set, ..
                } if n == name => Some((get, set)),
                _ => None,
            });
        let Some((get, set)) = hook else { continue };
        let code = if accessor.ends_with("$get") {
            get.clone().map(Code::Value)
        } else {
            set.clone().map(|(_, body)| Code::Body(body))
        };
        out.entry(name.to_string()).or_default().extend(code);
    }
    out
}

/// Every instance field of the lineage: declared fields, traits' fields and promoted constructor
/// parameters, less any name a property hook declares (reading one runs its `get`).
/// The lineage's stored instance fields, the `mutable` ones among them, and its hooked names.
fn lineage_fields(program: &Program, lineage: &[String]) -> Lineage {
    let mut fields = HashSet::new();
    let mut mutable = HashSet::new();
    let mut hooks = HashSet::new();
    for ms in lineage.iter().flat_map(|k| members_with_traits(program, k)) {
        for m in ms {
            match m {
                ClassMember::Field {
                    modifiers, name, ..
                } if !modifiers.contains(&Modifier::Static)
                    && !modifiers.contains(&Modifier::Const) =>
                {
                    fields.insert(name.clone());
                    if modifiers.contains(&Modifier::Mutable) {
                        mutable.insert(name.clone());
                    }
                }
                ClassMember::Constructor { params, .. } => {
                    for p in params.iter().filter(|p| is_promoted(p)) {
                        fields.insert(p.name.clone());
                        if p.modifiers.contains(&Modifier::Mutable) {
                            mutable.insert(p.name.clone());
                        }
                    }
                }
                ClassMember::Hook { name, .. } => {
                    hooks.insert(name.clone());
                }
                ClassMember::Field { .. } | ClassMember::Method(_) => {}
            }
        }
    }
    fields.retain(|f| !hooks.contains(f));
    mutable.retain(|f| fields.contains(f));
    Lineage {
        fields,
        mutable,
        hooks,
        called: called::Called::new(),
        this_types: HashSet::new(),
    }
}

fn field_span(c: &ClassDecl, field: &str) -> Option<crate::token::Span> {
    c.members.iter().find_map(|m| match m {
        ClassMember::Field { name, span, .. } if name == field => Some(*span),
        _ => None,
    })
}
