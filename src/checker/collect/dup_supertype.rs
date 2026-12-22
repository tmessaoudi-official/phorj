//! `E-DUP-SUPERTYPE`: one type named twice in an `implements` or `extends` list. A class cannot be both
//! a `Source<int>` and a `Source<string>`, and PHP refuses to load a class that names one twice.

use super::*;
use crate::ast::{Item, Program};
use std::collections::BTreeSet;

impl Checker {
    pub(super) fn check_dup_supertypes(&mut self, program: &Program) {
        for item in &program.items {
            let (name, span, lists) = match item {
                Item::Class(c) => (&c.name, c.span, [&c.implements[..], &c.extends[..]]),
                Item::Interface(i) => (&i.name, i.span, [&i.extends[..], &[]]),
                _ => continue,
            };
            for list in lists {
                let mut seen = BTreeSet::new();
                for (at, sup) in list.iter().enumerate() {
                    if seen.insert(sup) || list[..at].iter().filter(|s| *s == sup).count() > 1 {
                        continue;
                    }
                    self.err_coded(
                        span,
                        format!("`{name}` names `{sup}` twice as a supertype"),
                        "E-DUP-SUPERTYPE",
                        Some(format!("name `{sup}` once")),
                    );
                }
            }
        }
    }
}
