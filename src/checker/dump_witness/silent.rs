//! The types whose type arguments say nothing of an instance behind them, which then says itself what its
//! own are.

use crate::ast::{instanceof_table, Item, Program};
use std::collections::{HashMap, HashSet};

/// The interfaces of `program`, whose type arguments are in no order a class repeats, and the generic
/// classes with an heir that has one of its type parameters where they have another.
pub(in crate::checker) fn silent_types(program: &Program) -> HashSet<String> {
    let mut silent = HashSet::new();
    let mut params: HashMap<&str, &[String]> = HashMap::new();
    for item in &program.items {
        match item {
            Item::Interface(i) => drop(silent.insert(i.name.clone())),
            Item::Class(c) if !c.type_params.is_empty() => {
                params.insert(&c.name, &c.type_params);
            }
            _ => {}
        }
    }
    if params.len() < 2 {
        return silent;
    }
    for (class, above) in instanceof_table(program) {
        let Some(own) = params.get(&*class) else {
            continue;
        };
        let turned = |up: &String| {
            let theirs = params.get(&**up).copied().unwrap_or_default();
            own.iter().zip(theirs).any(|(a, b)| a != b)
        };
        silent.extend(above.into_iter().filter(turned));
    }
    silent
}
