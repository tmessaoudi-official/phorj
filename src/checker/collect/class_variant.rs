//! DEC-737 (a), reading (i), ruled 2026-12-12: a class and an enum variant of one package may not
//! share a name. Phorj has no package-qualified class name, so a bare `new Point(…)` beside
//! `enum Shape { Point(…) }` could mean either. Before the ruling `Main` took the variant (a type
//! error when the class was meant, a silent variant build when the payload fitted) while a library
//! package took the class (its key is package-qualified, a variant's name is bare). A class imported
//! from ANOTHER package beside a local variant of its name is not covered (PENDING, DEC-740), nor is an
//! injected enum's variant, which is never constructed bare (VARIANT-SHADOWS-CLASS).

use super::*;

/// A declaration key split into its package prefix (`""` for `Main`) and its leaf name.
fn split_key(key: &str) -> (&str, &str) {
    key.rsplit_once('\\').unwrap_or(("", key))
}

impl Checker {
    /// Reports each variant that shares its name with a class of its own package, once, at the
    /// variant, and records the name so the construction site does not cascade a second error.
    pub(in crate::checker) fn check_class_variant_names(&mut self, program: &Program) {
        use crate::ast::Item;
        let user = |span: crate::token::Span| span.start < crate::token::INJECTED_SPAN_BASE;
        let classes: Vec<(&str, &str)> = program
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Class(c) if user(c.span) => Some(split_key(&c.name)),
                _ => None,
            })
            .collect();
        if classes.is_empty() {
            return;
        }
        for it in &program.items {
            let Item::Enum(e) = it else { continue };
            if !user(e.span) {
                continue;
            }
            let (pkg, enum_leaf) = split_key(&e.name);
            for v in &e.variants {
                if !classes.iter().any(|(cp, cl)| *cp == pkg && *cl == v.name) {
                    continue;
                }
                self.err_coded(
                    v.span,
                    format!(
                        "`{}` is both a class and a variant of `{enum_leaf}` in this package",
                        v.name
                    ),
                    "E-VARIANT-AMBIGUOUS",
                    Some(format!(
                        "rename the class or the variant: a bare `new {0}(…)` could mean either, and a \
                         class has no qualified form (the variant has: `new {enum_leaf}.{0}(…)`)",
                        v.name
                    )),
                );
                self.class_variant_clashes.insert(v.name.clone());
            }
        }
    }

    /// A bare construction of a name whose declarations were already refused has no reading: its
    /// arguments are checked and it is typed with the poison `Ty::Error`, so the one declaration error
    /// does not cascade into a second at the use (an assignment, a field read, a return). `None` for
    /// every other name.
    pub(in crate::checker) fn refused_class_variant_call(
        &mut self,
        name: &str,
        args: &[crate::ast::Expr],
        class_exists: bool,
    ) -> Option<Ty> {
        if !(class_exists && self.class_variant_clashes.contains(name)) {
            return None;
        }
        for a in args {
            self.check_expr(a);
        }
        Some(Ty::Error)
    }
}
