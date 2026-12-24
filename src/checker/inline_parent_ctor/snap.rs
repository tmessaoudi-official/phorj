//! The read-only class facts `parent.constructor(…)` inlining needs (split from `mod.rs`, Invariant 13):
//! each class's constructor and initializer sets, snapshotted before any body is rewritten, and the
//! walks over them (the constructor plan's owners follow every parent).

use crate::ast::{
    computed_initializers, init_chain_classes, ClassMember, CtorParam, Expr, FieldInitPlan, Item,
    Program, Stmt,
};
use std::collections::{HashMap, HashSet};

/// Read-only per-class facts the inline needs while ctor bodies are mutated in place.
pub(in crate::checker) struct ClassSnap {
    /// Direct parents (`extends` order).
    pub(in crate::checker) extends: Vec<String>,
    /// This class's constructor (params, body): its own, else a composed trait's (`ast::ctor_plan`'s
    /// order, M-RT S8), so forwarding into a trait-constructed parent runs that constructor.
    pub(in crate::checker) own_ctor: Option<(Vec<CtorParam>, Vec<Stmt>)>,
    /// The fields set before any constructor runs: the constants of the whole chain (DEC-834).
    pub(in crate::checker) constants: Vec<String>,
    /// This class's own expression field initializers: its traits', then its own (declaration order),
    /// those constants apart.
    pub(in crate::checker) field_inits: Vec<(String, Expr)>,
    /// Whose initializer sets a forwarding call into this class runs, in order: `ast::init_chain_classes`
    /// (its chain, base-first, stopping at a class whose own constructor forwards; DEC-575, DEC-585,
    /// DEC-674: a diamond-shared base once). Each set runs in its own class's scope (`__phorj_ctorinit_<Class>`).
    pub(in crate::checker) init_chain: Vec<String>,
}

pub(in crate::checker) type Snap = HashMap<String, ClassSnap>;

/// Snapshot the read-only class facts before any in-place mutation (avoids a program-wide borrow
/// conflict while a single class's ctor body is rewritten).
pub(in crate::checker) fn snapshot(program: &Program) -> Snap {
    let mut snap = Snap::new();
    let plan = FieldInitPlan::new(program);
    for item in &program.items {
        if let Item::Class(c) = item {
            let ctor_of = |members: &[ClassMember]| {
                members.iter().find_map(|m| match m {
                    ClassMember::Constructor { params, body, .. } => {
                        Some((params.clone(), body.clone()))
                    }
                    _ => None,
                })
            };
            let own_ctor = ctor_of(&c.members).or_else(|| {
                c.uses.iter().find_map(|u| {
                    program.items.iter().find_map(|it| match it {
                        Item::Trait(t) if t.name == u.name => ctor_of(&t.members),
                        _ => None,
                    })
                })
            });
            snap.insert(
                c.name.clone(),
                ClassSnap {
                    extends: c.extends.clone(),
                    own_ctor,
                    // The owner's set includes its traits' initializers (plan row 4c item 4).
                    field_inits: computed_initializers(program, &plan, c),
                    constants: plan
                        .constants(program, &c.name)
                        .into_iter()
                        .map(|(f, _)| f)
                        .collect(),
                    init_chain: init_chain_classes(program, &c.name),
                },
            );
        }
    }
    snap
}

/// The parent class `parent.constructor` (written in `lexical`) targets: the named `ancestor`, else the
/// single direct parent. `None` only for a parentless class (checker `E-PARENT-NO-PARENT`).
pub(in crate::checker) fn resolve_target(
    lexical: &str,
    ancestor: Option<&str>,
    snap: &Snap,
) -> Option<String> {
    match ancestor {
        Some(a) => Some(a.to_string()),
        None => snap.get(lexical).and_then(|c| c.extends.first().cloned()),
    }
}

/// For each forward of one constructor written in `lexical` (its target, and whether it is a direct
/// statement of the constructor body, so certain to run), in source order: the ancestors whose
/// initializers it runs besides its target's own chain, base-first in `extends` order. A
/// named-ancestor forward skips the constructors it passes, never their initializers (DEC-575); under
/// multiple inheritance that takes in a skipped class's other branches and a direct parent no forward
/// names. A forward leaves out what its own target's construction initializes (the target and its
/// ancestors), what any OTHER direct forward's target initializes, and what an earlier direct forward
/// already ran; a forward that may not run (inside `if`, a loop or `try`) is never counted on.
pub(in crate::checker) fn skipped_inits(
    lexical: &str,
    forwards: &[(String, bool)],
    snap: &Snap,
) -> Vec<Vec<String>> {
    let covers = |t: &str| ancestors(t, snap).into_iter().chain([t.to_string()]);
    let mut ran: Vec<String> = Vec::new();
    let mut sets = Vec::new();
    for (i, (target, direct)) in forwards.iter().enumerate() {
        let mut minus: Vec<String> = covers(target).collect();
        for (j, (other, other_direct)) in forwards.iter().enumerate() {
            if j != i && *other_direct {
                minus.extend(covers(other));
            }
        }
        let mut set = ancestors(lexical, snap);
        set.retain(|c| !minus.contains(c) && !ran.contains(c));
        if *direct {
            ran.extend(set.iter().cloned());
        }
        sets.extend([set]);
    }
    sets
}

/// Every ancestor of `class`, base-first in `extends` order (a post-order walk), each once.
pub(in crate::checker) fn ancestors(class: &str, snap: &Snap) -> Vec<String> {
    fn walk(class: &str, snap: &Snap, out: &mut Vec<String>) {
        for p in snap
            .get(class)
            .map(|c| c.extends.as_slice())
            .unwrap_or_default()
        {
            if !out.contains(p) {
                walk(p, snap, out);
                out.extend([p.clone()]);
            }
        }
    }
    let mut out = Vec::new();
    walk(class, snap, &mut out);
    out
}

/// The classes whose constructor bodies a construction of `target` runs, in order: the same walk as
/// `ast::ctor_plan` over the snapshot (its own constructor, else a composed trait's, else every parent
/// in `extends` order, each recursively), keeping each entry's OWNER class. Empty when no constructor
/// exists on the way. A single-parent chain gives the nearest class with a constructor, the one PHP's
/// inherited `__construct` would invoke.
pub(in crate::checker) fn plan_owners(target: &str, snap: &Snap) -> Vec<String> {
    // `none`: the classes known to run no constructor, walked once.
    fn walk<'s>(
        class: &'s str,
        snap: &'s Snap,
        none: &mut HashSet<&'s str>,
        out: &mut Vec<String>,
    ) {
        let Some(c) = snap.get(class).filter(|_| !none.contains(class)) else {
            return;
        };
        if c.own_ctor.is_some() {
            return out.push(class.to_string());
        }
        let before = out.len();
        for p in &c.extends {
            walk(p, snap, none, out);
        }
        if out.len() == before {
            none.insert(class);
        }
    }
    let mut out = Vec::new();
    walk(target, snap, &mut HashSet::new(), &mut out);
    out
}
