//! A module and something else, a type or another module, under one name in one file.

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
        // Each: the import, its name, its module, and the module that has the name (or a type does).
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
            let taken_by = |span: Span, bound: &str| {
                let first = found.iter().find(|(_, name, _)| *name == bound);
                first.filter(|f| f.0 != span).map(|f| f.2.join("."))
            };
            let mut twice: Vec<(Span, String, String, Option<String>)> = Vec::new();
            for (span, bound, path) in &found {
                if let Some(other) = taken_by(*span, bound) {
                    twice.push((*span, bound.to_string(), path.join("."), Some(other)));
                }
            }
            if !found.is_empty() {
                let types =
                    |library| resolve_variant_imports::own_type_names(program, items, library).0;
                let (own, all) = (types(false), types(true));
                // `import Core.Uri;` brings the module and the library's type `Uri`: one name for both.
                // Unless another import gives that name to something else.
                let is_type = |leaf: &str| crate::cli::core_module_of(leaf).is_some();
                let brings_type = |bound: &str, path: &[String]| {
                    let leaf = &path[path.len() - 1];
                    let another = |it: &&Item| match it {
                        Item::Import { path, alias, .. } => path.last().is_some_and(|other| {
                            alias.as_ref().unwrap_or(other) == bound && other != leaf
                        }),
                        _ => false,
                    };
                    is_type(leaf) && !items.iter().any(another)
                };
                found.retain(|(_, bound, path)| {
                    own.contains(bound) || (all.contains(bound) && !brings_type(bound, path))
                });
            }
            found.retain(|(_, bound, _)| twice.iter().all(|(_, name, ..)| name != bound));
            let owned = |(span, bound, path): (Span, &str, &[String])| {
                (span, bound.to_string(), path.join("."), None)
            };
            twice.extend(found.into_iter().map(owned));
            twice
        });
        let mut all: Vec<_> = clashes.each().flatten().collect();
        all.sort_by_key(|(span, ..)| span.start);
        for (span, bound, module, other) in all {
            if let Some(other) = other {
                // The one of the two that takes an alias.
                let named = own_name_only(module).map_or(module, |_| other);
                let leaf = named.rsplit('.').next().unwrap_or(named);
                self.err_coded(
                    *span,
                    format!(
                        "`{bound}` is imported as a module more than once: `{other}` has the name"
                    ),
                    "E-IMPORT-CONFLICT",
                    Some(format!(
                        "give one of them another name, `import {named} as {leaf}Module;`"
                    )),
                );
                continue;
            }
            self.err_coded(
                *span,
                format!("the module `{module}` is imported as `{bound}`, which names a type in this file"),
                "E-IMPORT-SHADOW",
                Some(match own_name_only(module) {
                    Some(member) => format!(
                        "import what you use of the module, `import {module}.{member};`, or rename the type"
                    ),
                    None => format!(
                        "alias the module, `import {module} as {bound}Module;`, or rename the type"
                    ),
                }),
            );
        }
    }
}

/// A member of a module that keeps its own name: the intrinsics take no alias, and an attribute is
/// written under the name of its module.
fn own_name_only(module: &str) -> Option<&str> {
    match module {
        "Core.Abort" => Some("panic"),
        "Core.Assert" => Some("assert"),
        _ => crate::ast::BUILTIN_ATTRIBUTE_PATHS
            .iter()
            .find_map(|(path, _)| path.strip_prefix(module)?.strip_prefix('.')),
    }
}
