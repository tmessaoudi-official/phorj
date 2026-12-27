//! Wave B B-2c part 2 (DEC-186) — resolve **imported injected-enum variants** to their qualified form
//! BEFORE the checker runs, so a bare (or `as`-aliased) variant brought in by `import Core.Result.Success;`
//! / `import Core.Option.None as Nothing;` / a group `import Core.Result.{ Success, Failure as Xzs };`
//! becomes the ordinary qualified `Enum.Variant` the rest of the pipeline already handles byte-identically.
//!
//! **Why rewrite to qualified rather than teach the resolver a third form:** the qualified construction
//! (`new Result.Success(v)`) and qualified pattern (`Result.Success(v) =>`) paths are already proven and
//! byte-identical across interp/VM/PHP (variant-qualification A2/B). Rewriting every imported use into that
//! form means we reuse them wholesale — no new resolution site, no bespoke bare-Ident→variant backend
//! rename, and `unwrap_new` still collapses the `Enum.Variant` callee to the bare variant for the backend.
//!
//! Two positions carry a variant name:
//!   * construction — `new X(args)` is `Expr::New(Call { callee: Ident(x), .. })`; when `x` is imported,
//!     the callee `Ident` becomes `Member { Ident(enum), realvariant }` (the qualified form).
//!   * `match` pattern — `Pattern::Variant { name: x, enum_qualifier: None, .. }` (the PARENS form
//!     `X(..)` / `X()`); when `x` is imported it gains `enum_qualifier = Some(enum)` and `name` becomes the
//!     real variant. A BARE zero-payload identifier `X =>` (no parens) parses as `Pattern::Binding` (a
//!     catch-all) — the existing zero-payload-needs-parens rule, identical for user/qualified/imported
//!     variants — so it is deliberately left untouched.
//!
//! Runs in [`crate::cli::check_and_expand_reified`] after prelude injection + qualifier collapse and before
//! `check_resolutions` — the single chokepoint every vm-compile path shares (Invariant 6). An import counts
//! in its own file, so each file has its own names.

use super::rewrite_pipe::walk::visit_exprs_mut;
use crate::ast::{Expr, Item, MemberSep, Pattern, PerFile, Program};
use crate::token::Span;
use std::collections::{HashMap, HashSet};

/// One `import Core.<Enum>.<Variant> [as A];` that names a variant of an enum of the program.
pub(crate) struct VariantImport {
    /// The name it gives the variant in its file: the alias, else the variant's own.
    pub bound: String,
    pub enum_name: String,
    pub variant: String,
    pub span: Span,
    /// Why the name is not free. Such an import is an error and qualifies nothing.
    pub clash: Option<Clash>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Clash {
    /// A type the file declares, imports, or has from its own package.
    Type,
    /// A variant of such an enum: its bare construction and patterns would name another enum's variant.
    Variant,
    /// Another variant import of the file.
    Import,
}

/// The variant imports of each file. The rewrite here and the checker's report read the same list.
pub(crate) fn variant_imports(program: &Program) -> PerFile<Vec<VariantImport>> {
    let enums: HashMap<&str, &crate::ast::EnumDecl> = program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Enum(e) => Some((e.name.as_str(), e)),
            _ => None,
        })
        .collect();
    PerFile::of_imports(program, |items| {
        let mut found: Vec<VariantImport> = Vec::new();
        for it in items {
            let Item::Import {
                path, alias, span, ..
            } = it
            else {
                continue;
            };
            let [core, enum_name, variant] = &path[..] else {
                continue;
            };
            let declares =
                |e: &&crate::ast::EnumDecl| e.variants.iter().any(|v| v.name == *variant);
            if core != "Core" || !enums.get(enum_name.as_str()).is_some_and(declares) {
                continue;
            }
            found.push(VariantImport {
                bound: alias.as_ref().unwrap_or(variant).clone(),
                enum_name: enum_name.clone(),
                variant: variant.clone(),
                span: *span,
                clash: None,
            });
        }
        if found.is_empty() {
            return found;
        }
        let (types, variants) = own_type_names(program, items, true);
        let mut seen: HashMap<String, u32> = HashMap::new();
        for i in &found {
            *seen.entry(i.bound.clone()).or_default() += 1;
        }
        for i in &mut found {
            i.clash = if types.contains(i.bound.as_str()) {
                Some(Clash::Type)
            } else if variants.contains(i.bound.as_str()) {
                Some(Clash::Variant)
            } else {
                (seen[&i.bound] > 1).then_some(Clash::Import)
            };
        }
        found
    })
}

/// The names of the types a file with these imports can write bare, other than through a variant import,
/// and of the variants of the program's own enums among them. `library`: with the
/// library's types.
pub(in crate::checker) fn own_type_names<'a>(
    program: &'a Program,
    imports: &[&'a Item],
    library: bool,
) -> (HashSet<&'a str>, HashSet<&'a str>) {
    let Some(Item::Import { span, .. }) = imports.first() else {
        return Default::default();
    };
    let file = program.files.file_of(*span);
    let package = |name: &'a str| name.rsplit_once('\\').map_or("", |(p, _)| p);
    let here = program
        .items
        .iter()
        .filter(|it| program.files.file_of(it.span()) == file)
        .find_map(|it| match it {
            Item::Function(f) => Some(package(&f.name)),
            Item::TypeAlias { name, .. } => Some(package(name)),
            _ => it.type_name().map(package),
        })
        .unwrap_or("");
    let mut bound: HashMap<String, &str> = HashMap::new();
    for it in imports {
        if let Item::Import { path, alias, .. } = it {
            if let Some(leaf) = path.last() {
                bound.insert(path.join("\\"), alias.as_ref().unwrap_or(leaf));
                if path[0] == "Core" && crate::cli::core_module_of(leaf).is_some() {
                    bound.insert(leaf.clone(), alias.as_ref().unwrap_or(leaf));
                }
            }
        }
    }
    let (mut types, mut variants) = (HashSet::new(), HashSet::new());
    for it in &program.items {
        let alias = |it: &'a Item| match it {
            Item::TypeAlias { name, .. } => Some(name.as_str()),
            _ => None,
        };
        let Some(name) = it.type_name().or_else(|| alias(it)) else {
            continue;
        };
        if !library && it.span().is_injected() {
            continue;
        }
        let name = match bound.get(name) {
            Some(as_name) => as_name,
            None if package(name) == here
                && !it.span().is_injected()
                && (!is_private(it) || program.files.file_of(it.span()) == file) =>
            {
                name.rsplit('\\').next().unwrap_or(name)
            }
            None => continue,
        };
        types.insert(name);
        if let Item::Enum(e) = it {
            if !e.injected {
                variants.extend(e.variants.iter().map(|v| v.name.as_str()));
            }
        }
    }
    (types, variants)
}

/// A private type is a name in its own file only.
fn is_private(it: &Item) -> bool {
    let vis = match it {
        Item::Class(c) => c.vis,
        Item::Enum(e) => e.vis,
        Item::Interface(i) => i.vis,
        // A trait and an alias have no visibility of their own.
        Item::Trait(_)
        | Item::TypeAlias { .. }
        | Item::Function(_)
        | Item::Import { .. }
        | Item::Test { .. } => return false,
    };
    vis == crate::ast::Visibility::Private
}

/// Rewrite every imported-variant use to its qualified form. A no-op when no variant imports are present.
pub fn resolve_variant_imports(mut program: Program) -> Program {
    let imports = variant_imports(&program);
    if imports.each().all(Vec::is_empty) {
        return program;
    }
    let find = |bound: &str, at: Span| -> Option<(String, String)> {
        let own = imports.at(at)?;
        let i = own.iter().find(|i| i.bound == bound && i.clash.is_none())?;
        Some((i.enum_name.clone(), i.variant.clone()))
    };
    visit_exprs_mut(&mut program, &mut |e| {
        if let Expr::Match { arms, .. } = e {
            for arm in arms {
                qualify_pattern(&mut arm.pattern, &find);
            }
            return;
        }
        // `new X(args)` → `new Enum.Variant(args)`; the `New` survives (the checker needs it;
        // `unwrap_new` strips it post-check).
        let Expr::New(inner, _) = e else { return };
        let Expr::Call { callee, .. } = &mut **inner else {
            return;
        };
        let Expr::Ident(name, at) = &**callee else {
            return;
        };
        if let Some((enum_name, name)) = find(name, *at) {
            let span = *at;
            **callee = Expr::Member {
                object: Box::new(Expr::Ident(enum_name, span)),
                name,
                safe: false,
                sep: MemberSep::Dot,
                span,
            };
        }
    });
    program
}

/// Qualify the imported variants a pattern names, at any depth.
fn qualify_pattern(p: &mut Pattern, find: &impl Fn(&str, Span) -> Option<(String, String)>) {
    match p {
        Pattern::Variant {
            name,
            fields,
            enum_qualifier,
            span,
        } => {
            for f in fields {
                qualify_pattern(f, find);
            }
            if enum_qualifier.is_none() {
                if let Some((enum_name, real)) = find(name, *span) {
                    *name = real;
                    *enum_qualifier = Some(enum_name);
                }
            }
        }
        Pattern::Struct { fields, .. } => {
            for f in fields {
                qualify_pattern(&mut f.pat, find);
            }
        }
        // A bare `X =>` is a catch-all binding, not a variant (the zero-payload rule).
        crate::pattern_leaves!() | Pattern::Binding { .. } | Pattern::Type { .. } => {}
    }
}
