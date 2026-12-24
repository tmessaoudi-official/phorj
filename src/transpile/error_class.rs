//! Which classes transpile to a PHP exception (TRANSPILE-ERROR-SUBCLASS).
//!
//! A class whose ancestry reaches the built-in `Error` marker extends `\Exception` on PHP, directly
//! or through a throwable parent class. Both the `extends` clause and the members that collide with
//! `\Exception`'s own properties depend on it, so it is decided here once, from the whole ancestry:
//! a class that inherits `Error` from a parent class (or an interface) is as throwable as one that
//! names it.

use std::collections::HashSet;

use super::*;

const ERROR_WITH: &str = r#"function __phorj_error_with($o, $set) {
    $k = new \ReflectionClass($o);
    $c = $k->newInstanceWithoutConstructor();
    $w = [];
    for (; $k; $k = $k->getParentClass()) {
        foreach ($k->getProperties() as $p) {
            if ($p->isStatic() || $p->class !== $k->name) { continue; }
            $w[$p->name] ??= $p;
            if (!$p->isVirtual() && $p->isInitialized($o)) { $p->setRawValue($c, $p->getRawValue($o)); }
        }
    }
    foreach ($set as $n => $v) { $w[$n]->setValue($c, $v); }
    return $c;
}"#;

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

    /// Whether the text of `owner`, a class or a trait, ends up in a class that extends `\Exception`.
    pub(super) fn text_in_error(&self, owner: &str) -> bool {
        self.composition.trait_names.contains(owner)
            && self
                .method_supers
                .iter()
                .any(|(c, s)| s.iter().any(|t| t == owner) && self.reaches_error(c))
            || self.reaches_error(owner)
    }

    /// The declared type of field `name` in `owner`, with the space after it, or nothing where
    /// `\Exception` declares the field without one: PHP then wants none here.
    pub(super) fn field_type(&self, owner: &str, name: &str, ty: &Type) -> String {
        if exception_reserved(name) && self.text_in_error(owner) {
            String::new()
        } else {
            format!("{} ", self.emit_type(ty))
        }
    }

    /// The visibility `v` of field `name` in `owner` without its `(set)` part where `\Exception`
    /// declares the field: PHP wants a type for it, and refuses a narrower one than its own. The
    /// checker has refused the writes.
    pub(super) fn error_field_vis(&self, owner: &str, name: &str, v: String) -> String {
        let declared = matches!(name, "message" | "code" | "file" | "line");
        match v.split_once(' ') {
            Some((read, _)) if declared && self.text_in_error(owner) => read.to_string(),
            _ => v,
        }
    }

    /// Whether `e` can hold an error object of a PHP class the program only declares.
    pub(super) fn may_be_foreign_error(&self, e: &Expr) -> bool {
        let of_the_program = match (e, self.operand_kind(e)) {
            (Expr::This(_), _) => true,
            (_, OpKind::Class(c)) => {
                self.classes.contains(&c) && !self.foreign_classes.contains(&c)
            }
            _ => false,
        };
        !of_the_program && self.foreign_classes.iter().any(|c| self.reaches_error(c))
    }

    /// Whether `e` can hold an object that extends `\Exception`, which PHP does not clone.
    pub(super) fn may_be_error(&self, e: &Expr) -> bool {
        match (e, self.operand_kind(e)) {
            (Expr::This(_), _) if self.cur_class.is_some() => self
                .cur_class
                .as_ref()
                .is_some_and(|c| self.text_in_error(c)),
            (_, OpKind::Class(c)) if self.classes.contains(&c) => self.reaches_error(&c),
            _ => self.classes.iter().any(|c| self.reaches_error(c)),
        }
    }

    /// `__phorj_error_with($o, $set)`: a copy of `$o` with the fields of `$set` changed. PHP refuses
    /// `clone` on an exception, so the copy is an object made without its constructor that takes every
    /// field `$o` has a value for, a parent's private ones included.
    pub(super) fn emit_error_with_helper(&mut self) {
        if self.gates.uses_error_with {
            for l in ERROR_WITH.lines() {
                self.line(l);
            }
        }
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
