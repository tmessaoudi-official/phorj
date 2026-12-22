//! `E-CASE-ONLY-NAME-CLASH` (CASE-ONLY-NAME-CLASH, DEC-648 (a)): two declarations whose names
//! differ only in letter case are refused.
//!
//! Phorj names are case-sensitive; PHP's class, function and method names are not (ASCII letters
//! only, probed on PHP 8.6; Phorj identifiers are ASCII), so `class Foo` beside `class FOO`
//! transpiled to a file PHP refuses to load. The tables are the ones PHP keeps: the types of a
//! package (classes, enums, interfaces, traits together), its functions, the methods of one type
//! (static and instance together) and the variants of one enum (each a PHP class `Enum_Variant`).
//! A class also holds the methods it inherits, takes from an interface or a trait and names in a
//! `rename` clause (DEC-791): a second spelling there is a second method in Phorj and an override in
//! PHP. A parent's private methods are its own and are not compared.
//! A name spelled the same twice is an overload set or a duplicate another rule reports, never this
//! one. Fields and constants are case-sensitive in PHP and are not compared.

use super::*;
use crate::ast::{ClassDecl, ClassMember, Item, Modifier, Resolution};
use std::collections::HashMap;

/// Folded name → the spelling met first; ordered, so reports come in one order.
type CaseTable = std::collections::BTreeMap<String, String>;

/// The methods of a class or trait text, each with whether it is private.
fn methods(members: &[ClassMember]) -> impl Iterator<Item = (&str, bool)> {
    members.iter().filter_map(|m| match m {
        ClassMember::Method(f) => Some((f.name.as_str(), f.modifiers.contains(&Modifier::Private))),
        _ => None,
    })
}

impl Checker {
    pub(in crate::checker) fn check_case_only_name_clashes(&mut self, program: &Program) {
        let mut types: CaseTable = CaseTable::new();
        let mut functions: CaseTable = CaseTable::new();
        for item in &program.items {
            match item {
                Item::Class(c) => {
                    self.claim_case(&mut types, &c.name, c.span, "type");
                }
                Item::Trait(t) => {
                    self.claim_case(&mut types, &t.name, t.span, "type");
                    self.check_member_cases(&t.members);
                }
                Item::Interface(i) => {
                    self.claim_case(&mut types, &i.name, i.span, "type");
                }
                Item::Enum(e) => {
                    self.claim_case(&mut types, &e.name, e.span, "type");
                    let mut variants = CaseTable::new();
                    for v in &e.variants {
                        self.claim_case(&mut variants, &v.name, v.span, "variant");
                    }
                }
                Item::Function(f) => self.claim_case(&mut functions, &f.name, f.span, "function"),
                _ => {}
            }
        }
        let mut done = HashMap::new();
        for item in &program.items {
            match item {
                Item::Class(c) => {
                    self.class_case_table(c, program, &mut done);
                }
                Item::Interface(i) => {
                    self.interface_case_table(i, program, &mut done);
                }
                _ => {}
            }
        }
    }

    /// The methods `c` holds, by folded name, checking those that meet in `c` on the way.
    fn class_case_table(
        &mut self,
        c: &ClassDecl,
        program: &Program,
        done: &mut HashMap<String, CaseTable>,
    ) -> CaseTable {
        if let Some(t) = done.get(&c.name) {
            return t.clone();
        }
        done.insert(c.name.clone(), CaseTable::new()); // ends an `extends` cycle
        let mut table = CaseTable::new();
        for up in c.extends.iter().chain(&c.implements) {
            for name in self.case_table_of(up, program, done).into_values() {
                self.claim_case(&mut table, &name, c.span, "method");
            }
        }
        let mut below = table.clone();
        // A subclass does not meet a private method.
        let mut hidden: Vec<String> = Vec::new();
        for u in &c.uses {
            for it in &program.items {
                let Item::Trait(t) = it else { continue };
                // Two spellings inside the trait are reported there.
                let mut one = CaseTable::new();
                for (name, private) in methods(&t.members).filter(|_| t.name == u.name) {
                    let key = name.to_ascii_lowercase();
                    if private {
                        hidden.push(key.clone());
                    }
                    one.entry(key).or_insert_with(|| name.to_string());
                }
                for name in one.values() {
                    self.claim_case(&mut table, name, u.span, "method");
                }
            }
        }
        for r in &c.resolutions {
            if let Resolution::Rename { as_name, span, .. } = r {
                self.claim_case(&mut table, as_name, *span, "method");
            }
        }
        for m in &c.members {
            if let ClassMember::Method(f) = m {
                self.claim_case(&mut table, &f.name, f.span, "method");
                if f.modifiers.contains(&Modifier::Private) {
                    hidden.push(f.name.to_ascii_lowercase());
                }
            }
        }
        for (key, name) in table {
            if !hidden.contains(&key) {
                below.insert(key, name);
            }
        }
        done.insert(c.name.clone(), below.clone());
        below
    }

    fn interface_case_table(
        &mut self,
        i: &crate::ast::InterfaceDecl,
        program: &Program,
        done: &mut HashMap<String, CaseTable>,
    ) -> CaseTable {
        if let Some(t) = done.get(&i.name) {
            return t.clone();
        }
        done.insert(i.name.clone(), CaseTable::new()); // ends an `extends` cycle
        let mut table = CaseTable::new();
        for up in &i.extends {
            for name in self.case_table_of(up, program, done).into_values() {
                self.claim_case(&mut table, &name, i.span, "method");
            }
        }
        for m in &i.methods {
            self.claim_case(&mut table, &m.name, m.span, "method");
        }
        done.insert(i.name.clone(), table.clone());
        table
    }

    fn case_table_of(
        &mut self,
        name: &str,
        program: &Program,
        done: &mut HashMap<String, CaseTable>,
    ) -> CaseTable {
        for it in &program.items {
            match it {
                Item::Class(c) if c.name == name => return self.class_case_table(c, program, done),
                Item::Interface(i) if i.name == name => {
                    return self.interface_case_table(i, program, done)
                }
                _ => {}
            }
        }
        CaseTable::new()
    }

    fn check_member_cases(&mut self, members: &[ClassMember]) {
        let mut methods = CaseTable::new();
        for m in members {
            if let ClassMember::Method(f) = m {
                self.claim_case(&mut methods, &f.name, f.span, "method");
            }
        }
    }

    /// Record `name` in `table` under its ASCII-folded key; report it when the table already holds a
    /// different spelling of the same key.
    fn claim_case(&mut self, table: &mut CaseTable, name: &str, span: Span, what: &str) {
        let key = name.to_ascii_lowercase();
        match table.get(&key) {
            Some(first) if first != name => {
                // A package-qualified name (`App\Util\Foo`) is shown by its last segment, unless
                // only the package path differs in case: then the dotted path is shown.
                let leaf = |n: &str| n.rsplit('\\').next().unwrap_or(n).to_string();
                let (first, name) = if leaf(first) == leaf(name) {
                    (first.replace('\\', "."), name.replace('\\', "."))
                } else {
                    (leaf(first), leaf(name))
                };
                self.err_coded(
                    span,
                    format!(
                        "{what} `{name}` differs from `{first}` only in letter case; the PHP leg \
                         treats them as one name"
                    ),
                    "E-CASE-ONLY-NAME-CLASH",
                    Some("rename one of them".into()),
                );
            }
            Some(_) => {}
            None => {
                table.insert(key, name.to_string());
            }
        }
    }
}
