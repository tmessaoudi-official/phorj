//! The read-only class facts `parent.constructor(…)` inlining needs (split from `mod.rs`, Invariant 13):
//! each class's constructor and initializer sets, snapshotted before any body is rewritten, and the
//! walks over them (the constructor plan's owners follow every parent).

use crate::ast::{
    init_chain_classes, own_field_initializers_with_traits, ClassMember, CtorParam, Expr, Item,
    Program, Stmt,
};
use std::collections::HashMap;

/// Read-only per-class facts the inline needs while ctor bodies are mutated in place.
pub(super) struct ClassSnap {
    /// Direct parents (`extends` order).
    pub(super) extends: Vec<String>,
    /// This class's constructor (params, body): its own, else a composed trait's (`ast::ctor_plan`'s
    /// order, M-RT S8), so forwarding into a trait-constructed parent runs that constructor.
    pub(super) own_ctor: Option<(Vec<CtorParam>, Vec<Stmt>)>,
    /// This class's own expression field initializers: its traits', then its own (declaration order).
    pub(super) field_inits: Vec<(String, Expr)>,
    /// Whose initializer sets a forwarding call into this class runs, in order: `ast::init_chain_classes`
    /// (its chain, base-first, stopping at a class whose own constructor forwards; DEC-575, DEC-585,
    /// DEC-586). Each set runs in its own class's scope (`__phorj_ctorinit_<Class>`).
    pub(super) init_chain: Vec<String>,
}

pub(super) type Snap = HashMap<String, ClassSnap>;

/// Snapshot the read-only class facts before any in-place mutation (avoids a program-wide borrow
/// conflict while a single class's ctor body is rewritten).
pub(super) fn snapshot(program: &Program) -> Snap {
    let mut snap = Snap::new();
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
                    field_inits: own_field_initializers_with_traits(program, c),
                    init_chain: init_chain_classes(program, &c.name),
                },
            );
        }
    }
    snap
}

/// The parent class `parent.constructor` (written in `lexical`) targets: the named `ancestor`, else the
/// single direct parent. `None` only for a parentless class (checker `E-PARENT-NO-PARENT`).
pub(super) fn resolve_target(lexical: &str, ancestor: Option<&str>, snap: &Snap) -> Option<String> {
    match ancestor {
        Some(a) => Some(a.to_string()),
        None => snap.get(lexical).and_then(|c| c.extends.first().cloned()),
    }
}

/// The ancestors whose initializers the forwards of one constructor (written in `lexical`, to
/// `targets`) must run besides each target's own chain, base-first in `extends` order: every ancestor of
/// `lexical` that no target's construction initializes (a target and all of its ancestors). A
/// named-ancestor forward skips the constructors it passes, never their initializers (DEC-575); under
/// multiple inheritance that takes in a skipped class's other branches, and a direct parent no forward
/// names. Empty when the forwards cover every ancestor (one direct parent; each parent of a
/// multi-parent class forwarded to in turn).
pub(super) fn skipped_inits(lexical: &str, targets: &[String], snap: &Snap) -> Vec<String> {
    let covered: Vec<String> = targets
        .iter()
        .flat_map(|t| ancestors(t, snap).into_iter().chain([t.clone()]))
        .collect();
    let mut out = ancestors(lexical, snap);
    out.retain(|c| !covered.contains(c));
    out
}

/// Every ancestor of `class`, base-first in `extends` order (a post-order walk), each once.
fn ancestors(class: &str, snap: &Snap) -> Vec<String> {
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
pub(super) fn plan_owners(target: &str, snap: &Snap) -> Vec<String> {
    let Some(c) = snap.get(target) else {
        return Vec::new();
    };
    if c.own_ctor.is_some() {
        return vec![target.to_string()];
    }
    c.extends
        .iter()
        .flat_map(|p| plan_owners(p, snap))
        .collect()
}
