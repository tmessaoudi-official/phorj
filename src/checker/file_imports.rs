//! What each file imported: its module names, and its bare function names.
//!
//! An import reaches the file that writes it and no other, so every lookup carries the offset of the name
//! it asks about. The checker is the only stage that reads imports: it writes the module's full path
//! (`Core.List`) into each call it resolves ([`Checker::qualified_native`]), and the backends and the
//! transpiler read that path. A path holds a dot, which no name a user writes can.

use super::*;
use crate::ast::{FileId, FileWindows, Item};

#[derive(Debug, Default)]
pub(in crate::checker) struct FileImports {
    files: FileWindows,
    /// `(file, name)` to the full path of the module or type it was imported as.
    modules: HashMap<FileId, HashMap<String, String>>,
    /// DEC-197: `(file, bare name)` to the native function it was imported as, `(module, function)`.
    functions: HashMap<FileId, HashMap<String, (String, String)>>,
}

impl FileImports {
    pub(in crate::checker) fn of(program: &Program) -> Self {
        let files = program.files.clone();
        let mut by_file: HashMap<FileId, Vec<Item>> = HashMap::new();
        for it in &program.items {
            if let Item::Import { span, .. } = it {
                by_file
                    .entry(files.file_of(*span))
                    .or_default()
                    .push(it.clone());
            }
        }
        let mut modules = HashMap::new();
        let mut functions = HashMap::new();
        for (file, items) in by_file {
            modules.insert(file, crate::native::import_map(&items));
            // The last one wins on a name bound twice, which `E-IMPORT-CONFLICT` reports.
            let bound = function_imports::function_import_bindings(&items)
                .into_iter()
                .map(|(bound, module, real, _)| (bound, (module, real)))
                .collect();
            functions.insert(file, bound);
        }
        FileImports {
            files,
            modules,
            functions,
        }
    }

    /// What `name`, written at `at`, was imported as in its file. A full path, which only code the
    /// compiler wrote can hold, names itself.
    pub(in crate::checker) fn module<'a>(&'a self, name: &'a str, at: Span) -> Option<&'a str> {
        if name.contains('.') {
            return Some(name);
        }
        let own = self.modules.get(&self.files.file_of(at))?;
        own.get(name).map(String::as_str)
    }

    /// Whether the file of `at` imports `module`, under any name.
    pub(in crate::checker) fn has_module(&self, module: &str, at: Span) -> bool {
        let own = self.modules.get(&self.files.file_of(at));
        own.is_some_and(|names| names.values().any(|m| m == module))
    }

    /// Whether any file of the program, or a prelude, imports `module` or a member of it.
    pub(in crate::checker) fn program_has_module(&self, module: &str) -> bool {
        let is_in = |m: &String| {
            m.strip_prefix(module)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        self.modules.values().any(|names| names.values().any(is_in))
    }

    /// The native function the bare `name`, written at `at`, was imported as in its file.
    pub(in crate::checker) fn function(&self, name: &str, at: Span) -> Option<&(String, String)> {
        self.functions.get(&self.files.file_of(at))?.get(name)
    }
}

impl Checker {
    /// The native function `q.name` calls, `q` written at `at`; `q` is then written as its module's
    /// full path for every backend.
    pub(in crate::checker) fn qualified_native(
        &mut self,
        q: &str,
        at: Span,
        name: &str,
    ) -> Option<usize> {
        let module = self.imports.module(q, at)?;
        let idx = crate::native::index_of(module, name)?;
        if q != module {
            let path = module.to_string();
            self.module_paths.insert((at.start, q.to_string()), path);
        }
        Some(idx)
    }
}

/// A parsed program with each module name written as its full path, for the tests that run a backend on
/// a program no checker saw. One file, and no variable may have the name of a module.
#[cfg(test)]
pub(crate) fn with_module_paths(mut program: Program) -> Program {
    use crate::ast::Expr;
    let imports = FileImports::of(&program);
    rewrite_pipe::walk::visit_exprs_mut(&mut program, &mut |e| {
        if let Expr::Member { object, .. } = e {
            if let Expr::Ident(q, at) = &mut **object {
                if let Some(path) = imports.module(q, *at).map(String::from) {
                    *q = path;
                }
            }
        }
    });
    program
}
