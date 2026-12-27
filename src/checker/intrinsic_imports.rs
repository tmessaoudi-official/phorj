//! DEC-196 Q3 — fault-intrinsic import discipline (`Core.Assert` / `Core.Abort`).
//!
//! The four fault intrinsics are no longer import-free. They live in two reserved language-core
//! modules — `Core.Assert` = { `assert` } (the conditional check) and `Core.Abort` =
//! { `panic`, `todo`, `unreachable` } (the unconditional aborts) — and follow the SAME two-mode
//! discipline as types/variants (the developer's ruled model, 2026-07-05):
//!
//!   * **whole-module import → QUALIFIED call:** `import Core.Assert;` ⇒ `Assert.assert(x)`;
//!     `import Core.Abort;` ⇒ `Abort.panic("m")` / `Abort.todo()` / `Abort.unreachable()`.
//!   * **member import → BARE call:** `import Core.Abort.panic;` ⇒ `panic("m")`; grouped
//!     `import Core.Abort.{ panic, todo };` (DEC-186 group syntax) ⇒ bare `panic`/`todo`.
//!
//! Any intrinsic call not covered by the matching import is **`E-UNIMPORTED`** — this is the
//! "nothing in the wind" principle honored: a bare intrinsic requires an explicit member import that
//! names it; the module import gives the attributed qualified form.
//!
//! [`resolve_intrinsic_imports`] runs on the RAW program at the top of
//! [`crate::cli::check_and_expand_reified`] (before any prelude injection / qualifier collapse, so
//! bare-vs-qualified is still distinguishable). In ONE `&mut` traversal it BOTH (a) validates
//! coverage — accumulating `E-UNIMPORTED` diagnostics — AND (b) normalizes every valid QUALIFIED
//! call (`Assert.assert(x)`) down to the bare intrinsic (`assert(x)`) the rest of the pipeline and
//! every backend already lower. Backends are therefore UNCHANGED and byte-identity is preserved.
//! A no-op (no rewrite, no error) unless the program uses an intrinsic. The `Core.Assert`/`Core.Abort`
//! module qualifiers themselves are treated as intrinsic ONLY when their module is imported, so a
//! user class named `Assert`/`Abort` is never hijacked.

use super::rewrite_pipe::walk::visit_exprs_mut;
use crate::ast::{Expr, Item, PerFile, Program};
use crate::checker::common::intrinsic_module_of;
use crate::diagnostic::{Diagnostic, Stage};
use crate::token::Span;
use std::collections::HashSet;

/// What the imports of one file enable, per the two-mode model.
#[derive(Default)]
struct Enabled {
    /// Intrinsic modules imported whole (`Core.Assert`, `Core.Abort`) — enable the QUALIFIED form.
    modules: HashSet<&'static str>,
    /// Intrinsic leaf names member-imported (`import Core.Abort.panic;`) — enable the BARE form.
    bare: HashSet<String>,
}

/// The module qualifier leaf (`Assert`/`Abort`) for a reserved intrinsic module path segment.
fn intrinsic_module_leaf(seg: &str) -> Option<&'static str> {
    match seg {
        "Assert" => Some("Core.Assert"),
        "Abort" => Some("Core.Abort"),
        _ => None,
    }
}

/// Scan imports → what's enabled, plus any import-shape errors (a member import naming a non-intrinsic
/// leaf, an intrinsic import carrying an unsupported `as` alias).
fn collect_enabled(items: &[&Item]) -> (Enabled, Vec<Diagnostic>) {
    let mut en = Enabled::default();
    let mut errs = Vec::new();
    for it in items {
        let Item::Import {
            path, alias, span, ..
        } = it
        else {
            continue;
        };
        if path.first().map(String::as_str) != Some("Core") {
            continue;
        }
        // Whole-module import: `import Core.Assert;` / `import Core.Abort;`.
        if path.len() == 2 {
            if let Some(module) = intrinsic_module_leaf(&path[1]) {
                if alias.is_some() {
                    errs.push(alias_unsupported(module, *span));
                    continue;
                }
                en.modules.insert(module);
            }
            continue;
        }
        // Member import: `import Core.Abort.panic;` (grouped forms are pre-desugared to one each).
        if path.len() == 3 {
            let Some(module) = intrinsic_module_leaf(&path[1]) else {
                continue;
            };
            let leaf = &path[2];
            if intrinsic_module_of(leaf) != Some(module) {
                errs.push(
                    Diagnostic::new(
                        Stage::Type,
                        format!("`{module}` has no intrinsic `{leaf}`"),
                        span.line,
                        span.col,
                    )
                    .with_code("E-IMPORT-UNKNOWN")
                    .with_hint(intrinsic_menu()),
                );
                continue;
            }
            if alias.is_some() {
                errs.push(alias_unsupported(module, *span));
                continue;
            }
            en.bare.insert(leaf.clone());
        }
    }
    (en, errs)
}

fn alias_unsupported(module: &str, span: Span) -> Diagnostic {
    Diagnostic::new(
        Stage::Type,
        format!("an `{module}` intrinsic import cannot be aliased with `as`"),
        span.line,
        span.col,
    )
    .with_code("E-IMPORT-CONFLICT")
    .with_hint("import it without `as` — intrinsics keep their canonical name".to_string())
}

fn intrinsic_menu() -> String {
    "the fault intrinsics are `Core.Assert.assert` and `Core.Abort.{ panic, todo, unreachable }`"
        .to_string()
}

/// `E-UNIMPORTED` for a BARE intrinsic call with no covering member import.
fn bare_unimported(name: &str, module: &str, span: Span) -> Diagnostic {
    let qual = module.strip_prefix("Core.").unwrap_or(module);
    Diagnostic::new(
        Stage::Type,
        format!("`{name}` is a fault intrinsic and needs an import to be called"),
        span.line,
        span.col,
    )
    .with_code("E-UNIMPORTED")
    .with_hint(format!(
        "member-import it for the bare form — `import {module}.{name};` — or import the module \
         `import {module};` and call it qualified as `{qual}.{name}(…)`"
    ))
}

/// `E-UNIMPORTED` for a QUALIFIED intrinsic call whose module was not imported.
fn qualified_unimported(qual: &str, name: &str, module: &str, span: Span) -> Diagnostic {
    Diagnostic::new(
        Stage::Type,
        format!("`{qual}.{name}` uses the `{module}` intrinsic module without importing it"),
        span.line,
        span.col,
    )
    .with_code("E-UNIMPORTED")
    .with_hint(format!(
        "add `import {module};` to call `{qual}.{name}(…)` qualified"
    ))
}

/// Validate coverage and normalize qualified intrinsic calls to their bare form, in one pass on the
/// raw program. `Ok` carries the rewritten program (qualified → bare); `Err` carries every
/// `E-UNIMPORTED` / import-shape diagnostic found. A no-op unless an intrinsic module is touched.
pub fn resolve_intrinsic_imports(mut program: Program) -> Result<Program, Vec<Diagnostic>> {
    let mut errs = Vec::new();
    let enabled = PerFile::of_imports(&program, |items| {
        let (enabled, wrong) = collect_enabled(items);
        errs.extend(wrong);
        enabled
    });
    let own: HashSet<String> = program
        .items
        .iter()
        .filter_map(Item::type_name)
        .map(str::to_string)
        .collect();
    visit_exprs_mut(&mut program, &mut |e| {
        if let Expr::Call { callee, span, .. } = e {
            resolve_call(callee, *span, &enabled, &own, &mut errs);
        }
    });
    if errs.is_empty() {
        Ok(program)
    } else {
        Err(errs)
    }
}

/// Check one call of a fault intrinsic, and write a qualified one bare. `own` holds the names of the
/// program's types: a class `Assert` of the program is not the module.
fn resolve_call(
    callee: &mut Expr,
    span: Span,
    enabled: &PerFile<Enabled>,
    own: &HashSet<String>,
    errs: &mut Vec<Diagnostic>,
) {
    let nothing = Enabled::default();
    let en = enabled.at(span).unwrap_or(&nothing);
    match callee {
        // BARE form — `assert(x)` / `panic("m")`. Valid only if member-imported.
        Expr::Ident(name, _) => {
            if let Some(module) = intrinsic_module_of(name) {
                if !en.bare.contains(name) {
                    errs.push(bare_unimported(name, module, span));
                }
            }
        }
        // QUALIFIED form — `Assert.assert(x)` / `Abort.panic("m")`, written bare: the form every
        // backend lowers.
        Expr::Member {
            object,
            name: member,
            safe: false,
            ..
        } => {
            let Expr::Ident(qual, _) = &**object else {
                return;
            };
            let Some(module) = intrinsic_module_leaf(qual) else {
                return;
            };
            let is_member_of_module = intrinsic_module_of(member) == Some(module);
            if !en.modules.contains(module) {
                if is_member_of_module && !own.contains(qual) {
                    errs.push(qualified_unimported(qual, member, module, span));
                }
            } else if is_member_of_module {
                *callee = Expr::Ident(std::mem::take(member), span);
            } else {
                errs.push(
                    Diagnostic::new(
                        Stage::Type,
                        format!("`{module}` has no intrinsic `{member}`"),
                        span.line,
                        span.col,
                    )
                    .with_code("E-IMPORT-UNKNOWN")
                    .with_hint(intrinsic_menu()),
                );
            }
        }
        _ => {}
    }
}
