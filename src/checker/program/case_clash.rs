//! `E-CASE-ONLY-NAME-CLASH` (CASE-ONLY-NAME-CLASH, DEC-648 (a)): two declarations whose names
//! differ only in letter case are refused.
//!
//! Phorj names are case-sensitive; PHP's class, function and method names are not (ASCII letters
//! only, probed on PHP 8.6; Phorj identifiers are ASCII), so `class Foo` beside `class FOO`
//! transpiled to a file PHP refuses to load. The tables are the ones PHP keeps: the types of a
//! package (classes, enums, interfaces, traits together), its functions, the methods of one type
//! (static and instance together) and the variants of one enum (each a PHP class `Enum_Variant`).
//! A name spelled the same twice is an overload set or a duplicate another rule reports, never this
//! one. Fields and constants are case-sensitive in PHP and are not compared.

use super::*;
use crate::ast::{ClassMember, Item};
use std::collections::HashMap;

impl Checker {
    pub(in crate::checker) fn check_case_only_name_clashes(&mut self, program: &Program) {
        let mut types: HashMap<String, String> = HashMap::new();
        let mut functions: HashMap<String, String> = HashMap::new();
        for item in &program.items {
            match item {
                Item::Class(c) => {
                    self.claim_case(&mut types, &c.name, c.span, "type");
                    self.check_member_cases(&c.members);
                }
                Item::Trait(t) => {
                    self.claim_case(&mut types, &t.name, t.span, "type");
                    self.check_member_cases(&t.members);
                }
                Item::Interface(i) => {
                    self.claim_case(&mut types, &i.name, i.span, "type");
                    let mut methods = HashMap::new();
                    for m in &i.methods {
                        self.claim_case(&mut methods, &m.name, m.span, "method");
                    }
                }
                Item::Enum(e) => {
                    self.claim_case(&mut types, &e.name, e.span, "type");
                    let mut variants = HashMap::new();
                    for v in &e.variants {
                        self.claim_case(&mut variants, &v.name, v.span, "variant");
                    }
                }
                Item::Function(f) => self.claim_case(&mut functions, &f.name, f.span, "function"),
                _ => {}
            }
        }
    }

    fn check_member_cases(&mut self, members: &[ClassMember]) {
        let mut methods = HashMap::new();
        for m in members {
            if let ClassMember::Method(f) = m {
                self.claim_case(&mut methods, &f.name, f.span, "method");
            }
        }
    }

    /// Record `name` in `table` under its ASCII-folded key; report it when the table already holds a
    /// different spelling of the same key.
    fn claim_case(
        &mut self,
        table: &mut HashMap<String, String>,
        name: &str,
        span: Span,
        what: &str,
    ) {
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
