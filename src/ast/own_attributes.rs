//! Which attributes name a class of the program (DEC-846): `#[Config(3)]` beside a class `Config` marked
//! `#[Attribute]` is that class, not the built-in of the same last name.

use super::*;
use std::collections::HashSet;

/// The attribute classes `items` declares.
pub fn attribute_classes(items: &[Item]) -> HashSet<String> {
    let of = |i: &Item| match i {
        Item::Class(c) if c.attrs.iter().any(Attribute::is_attribute_marker) => {
            Some(c.name.clone())
        }
        _ => None,
    };
    items.iter().filter_map(of).collect()
}

/// Mark every attribute of `items` whose name `own` holds. No class may be named `Attribute`
/// (`E-RESERVED-NAME`), so the marker of an attribute class stays the built-in.
pub fn mark_own_attributes(items: &mut [Item], own: &HashSet<String>) {
    if own.is_empty() {
        return;
    }
    let mark = |attrs: &mut Vec<Attribute>| {
        for a in attrs {
            a.own |= own.contains(&a.name);
        }
    };
    let members = |ms: &mut Vec<ClassMember>| {
        for m in ms {
            if let ClassMember::Method(f) = m {
                mark(&mut f.attrs);
            }
        }
    };
    for item in items {
        match item {
            Item::Function(f) => mark(&mut f.attrs),
            Item::Class(c) => {
                mark(&mut c.attrs);
                members(&mut c.members);
            }
            Item::Trait(t) => members(&mut t.members),
            // An interface method takes no attribute.
            Item::Interface(_)
            | Item::Enum(_)
            | Item::Import { .. }
            | Item::TypeAlias { .. }
            | Item::Test { .. } => {}
        }
    }
}
