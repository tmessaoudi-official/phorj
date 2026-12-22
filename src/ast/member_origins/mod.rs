//! Member origins (M-RT S6b, split out of `class_hierarchy.rs` 2026-11-17): for each `(class, member)`
//! the class whose body runs — methods ([`class_method_origins`]) and property-hook accessors
//! ([`class_hook_origins`], DEC-572). One resolver, so override, multi-parent composition and the
//! diamond merge are the same for both, and the same for every backend.

use super::*;

mod clause_faults;
mod ctx;
pub use clause_faults::{class_clause_faults, ClauseFault, ClauseFaultKind};
use ctx::Ctx;

/// `(class, member) -> (declaring class, member)`, plus every unresolved cross-parent collision as
/// `(class, member, class span)`.
pub type MemberOrigins = (
    std::collections::BTreeMap<(String, String), (String, String)>,
    Vec<(String, String, Span)>,
);

/// The fully-resolved method-dispatch table for every class (M-RT S6b): for each `(class, name)` it
/// gives the `(declaring_class, declaring_method)` a call of `name` on an instance of `class` runs.
/// This is the **single source of dispatch** for *both* backends — the interpreter looks up the
/// origin and the compiler aliases the bytecode method-table entry to it — so multi-parent dispatch
/// (including resolution clauses and renamed aliases) can never diverge between the interpreter and the VM.
///
/// Composition: a class's own methods map to itself (override); each direct parent contributes its
/// own resolved table; a diamond shared base auto-merges (both arms reach the *same* declaring
/// method). Resolution clauses (`use`/`rename`/`exclude`) are applied before finalizing. The second
/// return value lists every **unresolved** cross-parent collision as `(class, name, class_span)` —
/// the checker reports each as `E-MI-CONFLICT`. On a conflict the table still records a deterministic
/// pick so a backend never panics (the checker fails the build first).
pub fn class_method_origins(program: &Program) -> MemberOrigins {
    member_origins(program, Members::Methods)
}

/// DEC-572 (row 4e): the hook twin of [`class_method_origins`] — for each `(class, <name>$get|$set)` the
/// class whose hook body runs, inherited PER ACCESSOR as in PHP. A `use`d trait's hook is the using
/// class's own (where the compiler registers it); an own stored field shadows an inherited hook until
/// DEC-852 refuses the shape, so an origin with no such hook means "the slot". Kept apart from the method table, which the
/// transpiler reads as PHP method names. Two parents bringing a property with different declarations
/// leave a slot marker (origin = the class itself), so the class and its subclasses keep the pre-DEC-572
/// behaviour; the collision is listed, unreported (DEC-852 refuses it, not built yet).
pub fn class_hook_origins(program: &Program) -> MemberOrigins {
    member_origins(program, Members::Hooks)
}

/// Which member names [`member_origins`] resolves.
#[derive(Clone, Copy, PartialEq)]
enum Members {
    Methods,
    Hooks,
}

fn member_origins(program: &Program, kind: Members) -> MemberOrigins {
    let ctx = resolve_all(program, kind);
    let mut out = std::collections::BTreeMap::new();
    for (c, m) in &ctx.memo {
        for (name, origin) in m {
            out.insert((c.clone(), name.clone()), origin.clone());
        }
    }
    (out, ctx.conflicts)
}

/// Every class of `program` resolved for one kind of member.
fn resolve_all(program: &Program, kind: Members) -> Ctx {
    use std::collections::{BTreeMap, BTreeSet};

    let mut ctx = Ctx {
        decl: BTreeMap::new(),
        extends: BTreeMap::new(),
        uses: BTreeMap::new(),
        trait_decl: BTreeMap::new(),
        resolutions: BTreeMap::new(),
        spans: BTreeMap::new(),
        memo: BTreeMap::new(),
        conflicts: Vec::new(),
        clause_faults: Vec::new(),
        in_progress: BTreeSet::new(),
        hooks: kind == Members::Hooks,
        via_trait: BTreeMap::new(),
    };
    let traits: BTreeMap<&str, &[ClassMember]> = program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Trait(t) => Some((t.name.as_str(), t.members.as_slice())),
            _ => None,
        })
        .collect();
    for item in &program.items {
        match item {
            // Hooks: fold each used trait's hooks and storage (`traits`, by name) into its user.
            Item::Class(c) if kind == Members::Hooks => {
                let mut ms = BTreeSet::new();
                let used = c
                    .uses
                    .iter()
                    .filter_map(|u| Some((Some(&u.name), *traits.get(u.name.as_str())?)));
                for (from, members) in std::iter::once((None, c.members.as_slice())).chain(used) {
                    let mut own = BTreeSet::new();
                    hook_accessors(members, &mut own);
                    // An own stored field shadows an inherited hook of its name until DEC-852 is built.
                    for f in own_storage_fields(members) {
                        own.insert(format!("{f}$get"));
                        own.insert(format!("{f}$set"));
                    }
                    for a in own {
                        // An accessor the class declares itself stays the class's own declaration.
                        if let Some(t) = from.filter(|_| !ms.contains(&a)) {
                            ctx.via_trait.insert((c.name.clone(), a.clone()), t.clone());
                        }
                        ms.insert(a);
                    }
                }
                ctx.decl.insert(c.name.clone(), ms);
                ctx.extends.insert(c.name.clone(), c.extends.clone());
                ctx.spans.insert(c.name.clone(), c.span);
            }
            Item::Class(c) => {
                let mut ms = BTreeSet::new();
                for m in &c.members {
                    if let ClassMember::Method(f) = m {
                        ms.insert(f.name.clone());
                    }
                }
                ctx.decl.insert(c.name.clone(), ms);
                ctx.extends.insert(c.name.clone(), c.extends.clone());
                ctx.uses.insert(
                    c.name.clone(),
                    c.uses.iter().map(|u| u.name.clone()).collect(),
                );
                ctx.resolutions
                    .insert(c.name.clone(), c.resolutions.clone());
                ctx.spans.insert(c.name.clone(), c.span);
            }
            Item::Trait(t) if kind == Members::Methods => {
                let mut ms = BTreeSet::new();
                for m in &t.members {
                    if let ClassMember::Method(f) = m {
                        ms.insert(f.name.clone());
                    }
                }
                ctx.trait_decl.insert(t.name.clone(), ms);
            }
            _ => {}
        }
    }
    let names: Vec<String> = ctx.extends.keys().cloned().collect();
    for n in &names {
        ctx.resolve(n);
    }
    ctx
}
