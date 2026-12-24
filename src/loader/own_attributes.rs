//! A file's attributes that name an attribute class of its own package or one it imports (DEC-846), unless
//! the file imports the built-in of that name. The parser marks those of a class in the same file.

use crate::ast::{attribute_classes, mark_own_attributes, Item, Program, BUILTIN_ATTRIBUTE_PATHS};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub(super) fn mark(parsed: &mut [(PathBuf, Program)]) {
    let mut classes: HashMap<String, HashSet<String>> = HashMap::new();
    for (_, prog) in parsed.iter() {
        let of = classes.entry(prog.package.join(".")).or_default();
        of.extend(attribute_classes(&prog.items));
    }
    for (_, prog) in parsed.iter_mut() {
        let mut own = classes[&prog.package.join(".")].clone();
        for item in &prog.items {
            let Item::Import { path, alias, .. } = item else {
                continue;
            };
            let Some((leaf, package)) = path.split_last() else {
                continue;
            };
            // Under an alias, the last name is not the imported one.
            if alias.as_ref().is_some_and(|a| a != leaf) {
                continue;
            }
            let whole = path.join(".");
            if BUILTIN_ATTRIBUTE_PATHS.iter().any(|(p, _)| *p == whole) {
                own.remove(leaf);
            } else if classes
                .get(&package.join("."))
                .is_some_and(|c| c.contains(leaf))
            {
                own.insert(leaf.clone());
            }
        }
        mark_own_attributes(&mut prog.items, &own);
    }
}
