//! A private member belongs to the class that holds it (DEC-818, DEC-827): a subclass, or another
//! parent of one object, may declare the name again. [`split_private_names`] runs before the check
//! and gives such a private member an internal name, so every table below it, the engines and the
//! PHP output see two names for two members. A name no other declaration meets is left alone.
//!
//! Uses whose class the text shows (`this.x`, `Q.x`, a pattern `Q { x }`) are renamed here. The
//! checker records the others by the type it finds ([`Checker::member_key`]) and
//! [`apply_member_uses`] renames them once the program has checked.
//!
//! A trait whose body names one of its own statics (`T.s`) is copied for each class that uses it too:
//! the name means the using class's own copy there (DEC-612), and [`apply_member_uses`] writes it.

use super::*;
use crate::ast::{
    private_name, private_source, source_name, trait_copy_name, trait_copy_source, ClassDecl,
    ClassMember, CtorParam, Expr, Item, Modifier, Resolution, TraitDecl,
};
use std::collections::BTreeMap;
use std::collections::BTreeSet;

mod apply;
mod lookup;
mod rename;

pub use apply::{apply_member_uses, MemberUses};
pub(in crate::checker) use lookup::MemberKind;
use rename::Names;

/// A field or property hook, or a method: two name spaces.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
enum Space {
    Field,
    Method,
}

/// One name a class holds, and whether only that class sees it.
struct Held {
    space: Space,
    /// Method names compare without case, because PHP's do.
    key: String,
    name: String,
    private: bool,
    /// The trait it comes from.
    from: Option<String>,
}

fn key_of(space: Space, name: &str) -> String {
    match space {
        Space::Field => name.to_string(),
        Space::Method => name.to_lowercase(),
    }
}

fn is_private(mods: &[Modifier]) -> bool {
    mods.contains(&Modifier::Private)
}

fn promoted(p: &CtorParam) -> bool {
    p.modifiers.iter().any(Modifier::is_member_visibility)
}

/// The names `members` declare. An `abstract` method asks for one and holds nothing.
fn held_by(members: &[ClassMember]) -> Vec<Held> {
    let mut out: Vec<Held> = Vec::new();
    let mut add = |space, name: &str, private| {
        let key = key_of(space, name);
        // One overload set is one name: private only when no member of it is visible.
        match out.iter_mut().find(|h| h.space == space && h.key == key) {
            Some(h) => h.private &= private,
            None => out.push(Held {
                space,
                key,
                name: name.to_string(),
                private,
                from: None,
            }),
        }
    };
    for m in members {
        match m {
            ClassMember::Field {
                modifiers, name, ..
            } if !modifiers.contains(&Modifier::Const) => {
                add(Space::Field, name, is_private(modifiers));
            }
            ClassMember::Method(f) if !f.modifiers.contains(&Modifier::Abstract) => {
                add(Space::Method, &f.name, is_private(&f.modifiers));
            }
            ClassMember::Hook { name, .. } => add(Space::Field, name, false),
            ClassMember::Constructor { params, .. } => {
                for p in params.iter().filter(|p| promoted(p)) {
                    add(Space::Field, &p.name, is_private(&p.modifiers));
                }
            }
            ClassMember::Field { .. } | ClassMember::Method(_) => {}
        }
    }
    out
}

/// What class `c` holds: its own members, then those of the traits it uses after its clauses. A
/// trait's private member is the using class's.
fn held(c: &ClassDecl, traits: &HashMap<&str, &TraitDecl>) -> Vec<Held> {
    let mut out = held_by(&c.members);
    let own = out.len();
    let mut add = |h: Held| match out
        .iter_mut()
        .position(|o| o.space == h.space && o.key == h.key)
    {
        Some(i) if i < own => {}
        Some(i) => out[i].private &= h.private,
        None => out.push(h),
    };
    for t in &c.uses {
        let Some(t) = traits.get(t.name.as_str()) else {
            continue;
        };
        for mut h in held_by(&t.members) {
            h.from = Some(t.name.clone());
            let dropped = h.space == Space::Method
                && c.resolutions.iter().any(|r| match r {
                    Resolution::Exclude { parent, method, .. } => {
                        *parent == t.name && *method == h.name
                    }
                    Resolution::Use { parent, method, .. } => {
                        *parent != t.name && *method == h.name
                    }
                    Resolution::Rename { .. } => false,
                });
            for r in &c.resolutions {
                if let Resolution::Rename {
                    parent,
                    method,
                    as_name,
                    ..
                } = r
                {
                    if h.space == Space::Method && *parent == t.name && *method == h.name {
                        add(Held {
                            space: Space::Method,
                            key: key_of(Space::Method, as_name),
                            name: as_name.clone(),
                            private: h.private,
                            from: h.from.clone(),
                        });
                    }
                }
            }
            if !dropped {
                add(h);
            }
        }
    }
    out
}

/// Whether the trait's own body names one of its statics (`T.s`, `T.MAX`, `T.m()`).
fn names_itself(t: &TraitDecl) -> bool {
    crate::ast::any_expr_in_members(&t.members, &|e| {
        matches!(e, Expr::Member { object, .. }
            if matches!(&**object, Expr::Ident(n, _) if *n == t.name))
    })
}

/// Whether [`split_private_names`] could change `program`: a trait that names itself, or a class with
/// a parent and a private member somewhere.
pub(in crate::checker) fn may_split(program: &Program) -> bool {
    let private = |members: &[ClassMember]| {
        members.iter().any(|m| match m {
            ClassMember::Field { modifiers, .. } => is_private(modifiers),
            ClassMember::Method(f) => is_private(&f.modifiers),
            ClassMember::Constructor { params, .. } => {
                params.iter().any(|p| is_private(&p.modifiers))
            }
            ClassMember::Hook { .. } => false,
        })
    };
    let mut child = false;
    let mut hidden = false;
    for item in &program.items {
        match item {
            Item::Class(c) => {
                child |= !c.extends.is_empty();
                hidden |= private(&c.members);
            }
            Item::Trait(t) if names_itself(t) => return true,
            Item::Trait(t) => hidden |= private(&t.members),
            _ => {}
        }
    }
    child && hidden
}

/// Rename every private member that shares its name with another declaration of one object.
/// Running it twice changes nothing more.
pub fn split_private_names(mut program: Program) -> Program {
    if !may_split(&program) {
        return program;
    }
    let traits: HashMap<&str, &TraitDecl> = program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Trait(t) => Some((t.name.as_str(), t)),
            _ => None,
        })
        .collect();
    let classes: Vec<&ClassDecl> = program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Class(c) => Some(c),
            _ => None,
        })
        .collect();
    let holds: HashMap<&str, Vec<Held>> = classes
        .iter()
        .filter(|c| !c.foreign)
        .map(|c| (c.name.as_str(), held(c, &traits)))
        .collect();
    let above = crate::ast::class_supertypes(&program);
    let is_class = |n: &str| holds.contains_key(n);
    // The class itself, then every ancestor class.
    let object = |c: &str| -> Vec<String> {
        let ups = above.get(c).into_iter().flatten();
        let ups = ups.filter(|s| s.as_str() != c && is_class(s)).cloned();
        std::iter::once(c.to_string()).chain(ups).collect()
    };
    let shows = |class: &str, space, key: &str| {
        holds[class]
            .iter()
            .any(|h| h.space == space && h.key == key && !h.private)
    };
    let mut split: BTreeMap<String, Names> = BTreeMap::new();
    for c in &classes {
        if c.foreign {
            continue;
        }
        let object_of = object(&c.name);
        let mut by_name: BTreeMap<(Space, &str), Vec<(&str, &Held)>> = BTreeMap::new();
        for holder in &object_of {
            for h in &holds[holder.as_str()] {
                let e = by_name.entry((h.space, h.key.as_str())).or_default();
                e.push((holder, h));
            }
        }
        for ((space, key), holders) in by_name {
            for &(holder, h) in &holders {
                // Two parents that use one trait bring one declaration of it, which their child
                // holds once. A class and its own ancestor hold one each.
                let once = |&(other, o): &(&str, &Held)| {
                    other == holder
                        || h.from.is_some()
                            && h.from == o.from
                            && !object(other).iter().any(|a| a == holder)
                            && !object(holder).iter().any(|a| a == other)
                };
                if holders.iter().all(once) {
                    continue;
                }
                // A private member under a visible one is a narrower override, refused as such.
                let narrows = object(holder)
                    .iter()
                    .any(|a| a != holder && shows(a, space, key));
                if h.private && !narrows {
                    split
                        .entry(holder.to_string())
                        .or_default()
                        .add(space, &h.name, holder);
                }
            }
        }
    }
    let own_statics: BTreeSet<&str> = traits
        .values()
        .filter(|t| names_itself(t))
        .map(|t| t.name.as_str())
        .collect();
    for c in &classes {
        if c.uses.iter().any(|t| own_statics.contains(t.name.as_str())) {
            split.entry(c.name.clone()).or_default();
        }
    }
    if split.is_empty() {
        return program;
    }
    let mut copies: Vec<(String, TraitDecl)> = Vec::new();
    for c in &classes {
        let Some(names) = split.get(&c.name) else {
            continue;
        };
        for t in &c.uses {
            if let Some(t) = traits.get(t.name.as_str()) {
                if names.touch(&t.members) || own_statics.contains(t.name.as_str()) {
                    let mut copy = (*t).clone();
                    copy.name = trait_copy_name(&t.name, &c.name);
                    names.in_type(&t.name, &mut copy.members);
                    copies.push((c.name.clone(), copy));
                }
            }
        }
    }
    for item in &mut program.items {
        if let Item::Class(c) = item {
            if let Some(names) = split.get(&c.name) {
                let name = c.name.clone();
                names.in_type(&name, &mut c.members);
                let copied: BTreeSet<String> = copies
                    .iter()
                    .filter(|(user, _)| *user == name)
                    .filter_map(|(_, t)| trait_copy_source(&t.name).map(|(n, _)| n.to_string()))
                    .collect();
                names.in_clauses(c, &copied);
            }
        }
    }
    program
        .items
        .extend(copies.into_iter().map(|(_, t)| Item::Trait(t)));
    program
}
