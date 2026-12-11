//! Program pass — a static initializer may not read a static that is not set yet (STATIC-INIT-CROSS-
//! CLASS-ORDER).
//!
//! Statics are set once before `main`: a literal one at load, every other one by its initializer, in
//! the one order [`crate::ast::static_runtime_inits`] gives every backend (class by class in program
//! order; a class's traits' statics, then its own in declaration order). An initializer that reads
//! `C.f` directly, where `C.f`'s slot is set by that initializer or a later one, read the placeholder:
//! both native legs printed `unit` and PHP faulted. Such a read is `E-FIELD-INIT-FORWARD-REF`, the
//! static half of the instance-field rule. A read reached only through a function, a method, a
//! called lambda or a construction is not seen here: it faults at run time on every leg
//! (STATIC-INIT-INDIRECT-READ, `faults::static_unset`).

use super::walk::init_time_read;
use super::*;

impl Checker {
    pub(in crate::checker) fn check_static_forward_reads(&mut self, program: &crate::ast::Program) {
        use crate::ast::Expr;
        let inits = crate::ast::static_runtime_inits(program);
        if inits.is_empty() {
            return;
        }
        let owners = crate::ast::static_field_owners(program);
        // The statics each class declares itself (the rest of its slots come from its traits).
        let own: std::collections::HashSet<(&str, &str)> = program
            .items
            .iter()
            .filter_map(|it| match it {
                crate::ast::Item::Class(c) => Some(c),
                _ => None,
            })
            .flat_map(|c| {
                c.members.iter().filter_map(move |m| match m {
                    crate::ast::ClassMember::Field {
                        modifiers, name, ..
                    } if modifiers.contains(&crate::ast::Modifier::Static) => {
                        Some((c.name.as_str(), name.as_str()))
                    }
                    _ => None,
                })
            })
            .collect();
        // The position at which each slot is set; a slot set at load is absent (always readable).
        let at: std::collections::HashMap<(&str, &str), usize> = inits
            .iter()
            .enumerate()
            .map(|(i, (c, f, _))| ((c.as_str(), f.as_str()), i))
            .collect();
        // A trait's initializer is listed once per using class (the same expression each time):
        // report its read once. Keyed on the initializer itself, since a span names no file.
        let mut seen = std::collections::HashSet::new();
        for (i, (class, field, e)) in inits.iter().enumerate() {
            let hit = init_time_read(e, &mut |x| {
                let Expr::Member {
                    object,
                    name,
                    safe: false,
                    ..
                } = x
                else {
                    return None;
                };
                let Expr::Ident(cls, _) = &**object else {
                    return None;
                };
                let owner = owners.get(&(cls.clone(), name.clone()))?;
                let j = *at.get(&(owner.as_str(), name.as_str()))?;
                (j >= i).then(|| (Self::expr_span(x), cls.clone(), name.clone(), owner.clone()))
            });
            let Some((span, cls, name, owner)) = hit else {
                continue;
            };
            if !seen.insert((std::ptr::from_ref::<Expr>(e) as usize, span.line, span.col)) {
                continue;
            }
            let hint = if owner == *class && name == *field {
                "a static cannot read its own value while it is being initialized".to_string()
            } else if owner == *class
                && !own.contains(&(class.as_str(), field.as_str()))
                && own.contains(&(owner.as_str(), name.as_str()))
            {
                format!(
                    "a used trait's statics are set before the class's own, so `{field}` cannot read `{owner}.{name}`"
                )
            } else if owner == *class && !own.contains(&(class.as_str(), field.as_str())) {
                format!(
                    "a class's traits' statics are set in the order the class uses them, each trait's in declaration order: `{name}` is set after `{field}`"
                )
            } else if owner == *class {
                format!("declare `{name}` before `{field}`")
            } else {
                format!("statics are set in program order, class by class: declare `{owner}` before `{class}`")
            };
            self.err_coded(
                span,
                format!(
                    "static field `{class}.{field}` reads `{cls}.{name}` before its initializer runs"
                ),
                "E-FIELD-INIT-FORWARD-REF",
                Some(hint),
            );
        }
    }
}
