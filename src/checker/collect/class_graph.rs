//! Collection pass — class `extends` graph and multiple-inheritance conflicts.

use super::*;

impl Checker {
    /// Class `extends` targets must be `open` classes; detect cycles (M-RT S6).
    pub(in crate::checker) fn check_class_extends(&mut self, program: &crate::ast::Program) {
        use crate::ast::Item;
        let class_open: std::collections::HashMap<&str, bool> = program
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Class(c) => Some((c.name.as_str(), c.open)),
                _ => None,
            })
            .collect();
        for item in &program.items {
            if let Item::Class(c) = item {
                if self
                    .class_supertypes
                    .get(&c.name)
                    .is_some_and(|s| s.contains(&c.name))
                {
                    self.err_coded(
                        c.span,
                        format!("class `{}` is part of an `extends` cycle", c.name),
                        "E-MI-CYCLE",
                        Some("a class may not extend itself transitively".into()),
                    );
                    continue; // skip per-parent checks for a cyclic class (avoids noise)
                }
                for parent in &c.extends {
                    if !self.classes.contains_key(parent) {
                        self.err_coded(
                            c.span,
                            format!(
                                "class `{}` extends `{parent}`, which is not a class",
                                c.name
                            ),
                            "E-EXTEND-UNKNOWN",
                            Some(
                                "`extends` lists parent classes; use `implements` for interfaces"
                                    .into(),
                            ),
                        );
                    } else if !class_open.get(parent.as_str()).copied().unwrap_or(false) {
                        self.err_coded(
                            c.span,
                            format!(
                                "class `{}` cannot extend `{parent}`, which is not `open`",
                                c.name
                            ),
                            "E-EXTEND-FINAL",
                            Some(format!(
                                "mark the parent `open class {parent}` to allow extension"
                            )),
                        );
                    }
                }
            }
        }
    }

    /// M-RT S6b: an unresolved cross-parent method collision is `E-MI-CONFLICT`. The shared origin
    /// resolver returns every name a class inherits from ≥2 distinct parents without a `use`/
    /// `exclude` clause (or own override) to disambiguate. A clean program produces an
    /// empty list; the backends then dispatch through the same resolved table.
    pub(in crate::checker) fn check_mi_method_conflicts(&mut self, program: &crate::ast::Program) {
        let (_, conflicts) = crate::ast::class_method_origins(program);
        for (class, name, span) in conflicts {
            self.err_coded(
                span,
                format!(
                    "method `{name}` is inherited from more than one parent of class `{class}`"
                ),
                "E-MI-CONFLICT",
                Some(format!(
                    "resolve it: `use P.{name}` to pick a source, `exclude P.{name}` to drop one, or \
                     declare `function {name}(…)` in `{class}`; add `rename P.{name} as <new>` to keep \
                     the other one under a second name"
                )),
            );
        }
    }

    /// M-RT S6c.1: a same-named instance field inherited from ≥2 distinct parents is
    /// `E-MI-FIELD-CONFLICT`. PHP has no `insteadof` for properties, so unlike a method collision
    /// it can be resolved *only* by the child redeclaring the field (or renaming it in a parent).
    /// A diamond-shared field (both arms reach the same declaring class) auto-merges, like methods.
    pub(in crate::checker) fn check_mi_field_conflicts(&mut self, program: &crate::ast::Program) {
        for (class, name, span) in crate::ast::class_field_conflicts(program) {
            self.err_coded(
                span,
                format!("field `{name}` is inherited from more than one parent of class `{class}`"),
                "E-MI-FIELD-CONFLICT",
                Some(format!(
                    "PHP has no `insteadof` for properties — redeclare `{name}` in `{class}` (or \
                     rename it in a parent) to resolve the collision"
                )),
            );
        }
    }
}
