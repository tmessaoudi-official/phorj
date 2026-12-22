//! Which classes transpile to a PHP exception (TRANSPILE-ERROR-SUBCLASS).
//!
//! A class whose ancestry reaches the built-in `Error` marker extends `\Exception` on PHP, directly
//! or through a throwable parent class. Both the `extends` clause and the members that collide with
//! `\Exception`'s own properties depend on it, so it is decided here once, from the whole ancestry:
//! a class that inherits `Error` from a parent class (or an interface) is as throwable as one that
//! names it.

use std::collections::HashSet;

use super::*;

impl Transpiler {
    /// Whether `class` reaches the `Error` marker through its parent classes, its interfaces or
    /// their parent interfaces.
    pub(super) fn reaches_error(&self, class: &str) -> bool {
        let mut seen = HashSet::new();
        let mut todo = vec![class.to_string()];
        while let Some(t) = todo.pop() {
            if !seen.insert(t.clone()) {
                continue;
            }
            let parents = self.class_parents.get(&t).into_iter().flatten();
            let supers = self.method_supers.get(&t).into_iter().flatten();
            for s in parents.chain(supers) {
                if last_segment(s) == "Error" {
                    return true;
                }
                todo.push(s.clone());
            }
        }
        false
    }

    /// The `extends` clause of a multi-inheritance class (`emit_multi_class`, and the concrete
    /// class of `emit_decomposed_class`): its parents are traits there, so a throwable one extends
    /// `\Exception` itself.
    pub(super) fn exception_extends(&self, c: &ClassDecl) -> &'static str {
        if self.reaches_error(&c.name) {
            " extends \\Exception"
        } else {
            ""
        }
    }
}
