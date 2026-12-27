//! A library module and a type of the program under one name in one file.

use super::*;
use crate::ast::{Item, PerFile, Program};
use std::collections::HashSet;

impl Checker {
    /// `import Core.Math;` beside a class `Math`: `Math.abs(x)` would be the module's function and
    /// `Math.of(x)` the class's method, and nothing would say which. The file has to name one of them
    /// otherwise.
    pub(in crate::checker) fn check_module_import_clashes(&mut self, program: &Program) {
        // `Acme\\Shop` for every package that declares something, less what is a type's own name.
        let mut packages: HashSet<&str> = HashSet::new();
        for it in &program.items {
            let name = match it {
                Item::Function(f) => Some(f.name.as_str()),
                Item::TypeAlias { name, .. } => Some(name.as_str()),
                _ => it.type_name(),
            };
            packages.extend(name.and_then(|n| Some(n.rsplit_once('\\')?.0)));
        }
        for it in &program.items {
            packages.remove(it.type_name().unwrap_or_default());
        }
        let clashes: PerFile<Vec<_>> = PerFile::of_imports(program, |items| {
            let mut found: Vec<(Span, &str, &[String])> = Vec::new();
            for it in items {
                let Item::Import {
                    path, alias, span, ..
                } = it
                else {
                    continue;
                };
                let leaf = &path[path.len() - 1];
                let is_module = crate::cli::is_library_module(path)
                    || packages.contains(path.join("\\").as_str());
                if is_module && !span.is_injected() {
                    let bound = alias.as_ref().unwrap_or(leaf);
                    found.push((*span, bound, path));
                }
            }
            if !found.is_empty() {
                let types =
                    |library| resolve_variant_imports::own_type_names(program, items, library).0;
                let (own, all) = (types(false), types(true));
                // `import Core.Uri;` brings the module and the library's type `Uri`: one name for both.
                let brings_type =
                    |path: &[String]| crate::cli::core_module_of(&path[path.len() - 1]).is_some();
                found.retain(|(_, bound, path)| {
                    own.contains(bound) || (all.contains(bound) && !brings_type(path))
                });
            }
            let owned = |(span, bound, path): (Span, &str, &[String])| {
                (span, bound.to_string(), path.join("."))
            };
            found.into_iter().map(owned).collect()
        });
        let mut all: Vec<_> = clashes.each().flatten().collect();
        all.sort_by_key(|(span, ..)| span.start);
        for (span, bound, module) in all {
            self.err_coded(
                *span,
                format!("the module `{module}` is imported as `{bound}`, which names a type in this file"),
                "E-IMPORT-SHADOW",
                Some(format!(
                    "alias the module, `import {module} as {bound}Module;`, or rename the type"
                )),
            );
        }
    }
}
