//! Member-name collectors shared by the class-layout and member-origin analyses (split out of
//! `member_origins/`, 2026-11-17): a member list's own storage fields and its hook accessors.

use super::*;

/// A class's or trait's own per-instance storage fields: promoted constructor params and non-static,
/// non-const `Field` members. Shared by [`class_field_layout`] and [`class_hook_origins`].
pub(crate) fn own_storage_fields(members: &[ClassMember]) -> Vec<String> {
    let mut v = Vec::new();
    for m in members {
        match m {
            ClassMember::Field {
                name, modifiers, ..
            } if !modifiers.contains(&Modifier::Static)
                && !modifiers.contains(&Modifier::Const) =>
            {
                v.push(name.clone());
            }
            ClassMember::Constructor { params, .. } => {
                for p in params {
                    if p.modifiers.iter().any(|m| m.is_member_visibility()) {
                        v.push(p.name.clone());
                    }
                }
            }
            _ => {}
        }
    }
    v
}

/// The synthetic accessor names (`<name>$get` / `<name>$set`) of the hooks among `members`.
pub(crate) fn hook_accessors(
    members: &[ClassMember],
    out: &mut std::collections::BTreeSet<String>,
) {
    for m in members {
        if let ClassMember::Hook { name, get, set, .. } = m {
            if get.is_some() {
                out.insert(format!("{name}$get"));
            }
            if set.is_some() {
                out.insert(format!("{name}$set"));
            }
        }
    }
}

/// Whether `e` is `this.<name>`: inside `name`'s own hook, the property's stored value (DEC-608).
fn is_own_store(e: &super::Expr, name: &str) -> bool {
    matches!(e, super::Expr::Member { object, name: n, .. }
        if n == name && matches!(**object, super::Expr::This(_)))
}

/// Whether the hook `m` reads or writes its own stored value, per accessor: `(get, set)`.
pub(crate) fn hook_uses_store(m: &ClassMember) -> (bool, bool) {
    let ClassMember::Hook { name, get, set, .. } = m else {
        return (false, false);
    };
    let own = |e: &super::Expr| is_own_store(e, name);
    (
        get.as_ref()
            .is_some_and(|g| super::walk::any_expr_in(g, &own)),
        set.as_ref()
            .is_some_and(|(_, body)| super::walk::any_expr_in_stmts(body, &own)),
    )
}

/// The hooks among `members` that keep a stored value ([`hook_uses_store`]).
pub(crate) fn stored_hooks(members: &[ClassMember]) -> Vec<String> {
    let stored = |m: &ClassMember| match m {
        ClassMember::Hook { name, .. } if hook_uses_store(m) != (false, false) => {
            Some(name.clone())
        }
        _ => None,
    };
    members.iter().filter_map(stored).collect()
}
