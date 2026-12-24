//! The per-instance initializer guard (DEC-674 (a), DIAMOND-INIT-LOSES-WRITE): a class's field
//! initializers run at most once per construction, even when two `parent.constructor(…)` forwards
//! both reach it (the two arms of a diamond). Which initializers the prelude runs is static
//! ([`init_chain_classes`]); which a forward runs depends on the constructor bodies, so a class a
//! forward can initialize carries a hidden `bool` field, written by the lowering
//! (`checker::inline_parent_ctors`): its `__phorj_ctorinit_<C>` method runs only while the field is
//! `false` and sets it. Every construction gives the guards of its lineage a value before anything else
//! runs: `true` for a class its own prelude initializes, `false` for one only a forward does.

use super::*;

/// The name the guard field of `class` starts with. It also starts with the lowering's own prefix
/// (`checker::CTOR_LOWERING_PREFIX`), which reflection, dumps and equality skip.
pub const CTOR_GUARD_PREFIX: &str = "__phorj_ctorinited_";

/// The field of the `Core.Deque` prelude that says where its `items` begin: the elements before it were
/// taken. No program can write the name, and every surface that shows or compares an instance reads
/// `items` from there ([`crate::value::Instance::own_fields`]; `__phorj_own_fields` in PHP).
pub const ITEMS_FROM_FIELD: &str = "__phorj_from";

/// Whether an instance field is the toolchain's, never the program's: reflection, dumps, the
/// inspector and structural `==` skip it on every leg.
pub fn is_hidden_field(name: &str) -> bool {
    name.starts_with(CTOR_GUARD_PREFIX) || name == ITEMS_FROM_FIELD
}

/// The guard field of `class`, its qualified name spelled with `_`.
pub fn ctor_guard_field(class: &str) -> String {
    let safe: String = class
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("{CTOR_GUARD_PREFIX}{safe}")
}

/// The guards a construction of `class` sets first, each with its starting value: one per class of
/// `class`'s lineage (itself and every ancestor, once) that declares its guard field, `true` when
/// `class`'s own prelude runs that class's initializers. Empty for a program with no guard.
pub fn ctor_guard_inits(program: &Program, class: &str) -> Vec<(String, bool)> {
    fn lineage<'p>(program: &'p Program, class: &str, out: &mut Vec<&'p ClassDecl>) {
        let Some(decl) = program.items.iter().find_map(|it| match it {
            Item::Class(c) if c.name == class => Some(c),
            _ => None,
        }) else {
            return;
        };
        if out.iter().any(|d| d.name == decl.name) {
            return;
        }
        out.push(decl);
        for p in &decl.extends {
            lineage(program, p, out);
        }
    }
    let mut decls = Vec::new();
    lineage(program, class, &mut decls);
    let guarded: Vec<(&ClassDecl, String)> = decls
        .into_iter()
        .map(|d| (d, ctor_guard_field(&d.name)))
        .filter(|(d, g)| {
            d.members
                .iter()
                .any(|m| matches!(m, ClassMember::Field { name, .. } if name == g))
        })
        .collect();
    if guarded.is_empty() {
        return Vec::new();
    }
    let prelude = init_chain_classes(program, class);
    guarded
        .into_iter()
        .map(|(d, g)| (g, prelude.contains(&d.name)))
        .collect()
}
