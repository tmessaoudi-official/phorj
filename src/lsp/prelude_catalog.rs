//! The PRELUDE half of the completion catalog — the stdlib classes injected by `cli::preludes`
//! rather than declared in the user's buffer, enumerated by parsing the `CORE_MODULES` registry's
//! own source on demand.
//!
//! Split out of `catalog.rs` at Invariant 13's soft cap when S3.3e added instance members: the two
//! halves answer the same questions from different worlds (`catalog` reads the parsed USER program,
//! this file reads the registry), and only this one has to know that a prelude is a `&'static str`.
//!
//! Nothing here consults imports. That is deliberate and matches `module_members`: a receiver only
//! resolves to a stdlib type when the buffer DECLARES that type, which in a real program already
//! required the member import ("nothing in the wind" is enforced by the checker, not by completion).
use super::symbols::{first_piece, Piece};
use crate::ast::{ClassMember, Item, Modifier};

/// The PUBLIC static methods of the prelude class named `qualifier`, if some `CORE_MODULES` row
/// injects such a class. `private` statics are omitted: they are internals (`FileSystem.acquireLock`
/// is the `using` subject behind `withLock`), and offering them would advertise the very shape the
/// DEC-348 ruling rejected. Parsed from the registry's own prelude source, so a new prelude static is
/// completable the moment it is written — no LSP edit, which is what Invariant 17 requires.
pub(super) fn prelude_class_statics(qualifier: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    each_prelude_decl(qualifier, |it, _| {
        let Item::Class(c) = it else { return };
        for m in &c.members {
            if let ClassMember::Method(f) = m {
                if has_mod(&f.modifiers, Modifier::Static)
                    && !has_mod(&f.modifiers, Modifier::Private)
                {
                    out.push(f.name.clone());
                }
            }
        }
    });
    out
}

/// The declaration of the public static method `callee` names (`Process.runWith`), or of the constructor
/// of the prelude class it names (`Request`, `Http.Request`), as written in the prelude, with its doc
/// comment. Only where `text` imports the name: without that it is the program's own, or a mistake. The
/// compiler does not say which class an instance call's receiver has here, so those have no answer.
pub(super) fn prelude_signature(text: &str, callee: &str) -> Option<(String, Option<String>)> {
    let (first, rest) = match callee.split_once('.') {
        Some((first, rest)) => (first, Some(rest)),
        None => (callee, None),
    };
    if !imports_from_core(text, first) {
        return None;
    }
    declared_as(first, rest).or_else(|| declared_as(rest?, None))
}

/// Whether an `import Core.…;` of the buffer names `name`. Lexical, since the buffer rarely parses while
/// a call is being typed.
fn imports_from_core(text: &str, name: &str) -> bool {
    // What a comment or a string holds imports nothing.
    let (mut code, mut rest) = (String::new(), text);
    while !rest.is_empty() {
        let (piece, after) = first_piece(rest);
        code.push_str(if let Piece::Code(s) = piece { s } else { " " });
        rest = after;
    }
    code.split("import ").skip(1).any(|rest| {
        let path = rest.split(';').next().unwrap_or(rest).trim_start();
        let word = |c: char| c.is_alphanumeric() || c == '_';
        path.starts_with("Core.") && path.split(|c| !word(c)).any(|part| part == name)
    })
}

fn declared_as(class: &str, method: Option<&str>) -> Option<(String, Option<String>)> {
    let mut out = None;
    each_prelude_decl(class, |it, text| {
        let Item::Class(c) = it else { return };
        for m in &c.members {
            let span = match (m, method) {
                (ClassMember::Method(f), Some(name))
                    if f.name == name
                        && has_mod(&f.modifiers, Modifier::Static)
                        && is_visible(&f.modifiers) =>
                {
                    f.span
                }
                (ClassMember::Constructor { span, .. }, None) => *span,
                _ => continue,
            };
            out.get_or_insert_with(|| {
                (
                    super::symbols::signature_text(text, span),
                    crate::doc_comment::doc_markdown_before(text, span.start),
                )
            });
        }
    });
    out
}

/// The completable INSTANCE members of the PRELUDE class named `class_name` — the stdlib half of
/// [`class_members`], which only ever sees the user's own program. Without this, a receiver whose
/// declared type is a stdlib class (`ServeConfig cfg` → `cfg.`, and equally `Request`/`Response`/
/// `Date`/`Instant`/`Uri`/`Session`) completed to NOTHING: the compiler knew `cfg.port`, the editor
/// did not, which Invariant 17's 100% rule counts as an incomplete feature.
///
/// `class_name` may arrive in either spelling — bare `ServeConfig` or qualified `Http.ServeConfig`
/// (D4's own §1 surface writes the latter) — so the LEAF is what names the class.
///
/// Filters, both load-bearing on `Request`: `private`/`protected` members are internals (its wire
/// fields `rawTarget`/`rawHeaderLines` are private PROMOTED ctor params, i.e. real members
/// a naive walk would offer), and `static` methods are not instance surface (`req.parse(…)` is not a
/// call anyone can write). Same reasoning [`prelude_class_statics`] applies in the other direction.
///
/// What the class inherits is offered too (`FileSystemNotFoundError` has the fields of `FileSystemError`).
pub(super) fn prelude_class_members(class_name: &str) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = Vec::new();
    let mut todo = vec![leaf(class_name).to_string()];
    let mut seen = std::collections::HashSet::new();
    while let Some(name) = todo.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        each_prelude_decl(&name, |it, _| match it {
            Item::Class(c) => out.extend(public_instance_members(&c.members)),
            Item::Trait(t) => out.extend(public_instance_members(&t.members)),
            Item::Interface(i) => out.extend(i.methods.iter().map(|m| (m.name.clone(), 2))),
            _ => {}
        });
        todo.extend(prelude_parents(&name));
    }
    out.sort();
    out.dedup();
    out
}

fn leaf(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The types the library's `class_name` extends or implements, as its source names them.
pub(super) fn prelude_parents(class_name: &str) -> Vec<String> {
    let mut out = Vec::new();
    each_prelude_decl(leaf(class_name), |it, _| match it {
        Item::Class(c) => out.extend(c.extends.iter().chain(&c.implements).cloned()),
        Item::Interface(i) => out.extend(i.extends.iter().cloned()),
        _ => {}
    });
    out
}

/// [`collect_members`] restricted to the members a receiver of that type can actually reach: no
/// `private`/`protected`, no `static`. Hooks carry no modifiers in the AST, so they are always
/// instance-visible read/write surface.
fn public_instance_members(members: &[ClassMember]) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = Vec::new();
    for m in members {
        match m {
            ClassMember::Method(f)
                if !has_mod(&f.modifiers, Modifier::Static) && is_visible(&f.modifiers) =>
            {
                out.push((f.name.clone(), 2))
            }
            ClassMember::Field {
                modifiers, name, ..
            } if !has_mod(modifiers, Modifier::Static) && is_visible(modifiers) => {
                out.push((name.clone(), 5))
            }
            ClassMember::Hook { name, .. } => out.push((name.clone(), 5)),
            ClassMember::Constructor { params, .. } => {
                for p in params {
                    // Promotion (a visibility modifier) is what makes a ctor param a member — the
                    // same single-sourced rule `collect_members` applies.
                    if p.modifiers.iter().any(|m| m.is_member_visibility())
                        && is_visible(&p.modifiers)
                    {
                        out.push((p.name.clone(), 5));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn has_mod(modifiers: &[Modifier], want: Modifier) -> bool {
    modifiers.contains(&want)
}

/// Reachable from OUTSIDE the declaring class: everything except `private`/`protected`. (`internal`
/// is package-visible and the preludes are injected INTO the user's `Main` package, so it stays.)
fn is_visible(modifiers: &[Modifier]) -> bool {
    !modifiers
        .iter()
        .any(|m| matches!(m, Modifier::Private | Modifier::Protected))
}

/// Run `visit` on every prelude declaration named `leaf`, across every `CORE_MODULES` row whose
/// prelude declares it. Parsed from the registry's own source on demand, so a new prelude declaration is
/// completable the moment it is written — no LSP edit, which is what Invariant 17 requires.
///
/// Keyed on what a prelude DECLARES, not on the row's `bare_types`: that list is the import-gating set,
/// deliberately narrower than the declarations (`Core.Regex` gates none, yet declares `RegexMatch`, the
/// type `Regex.first` returns), so keying on it left such a receiver completing to nothing. The text
/// test is only a cheap pre-filter; the exact name match is on the parsed items below.
fn each_prelude_decl(leaf: &str, mut visit: impl FnMut(&Item, &str)) {
    for vm in crate::cli::preludes::CORE_MODULES {
        if !vm.bare_types.contains(&leaf) && !vm.srcs.iter().any(|s| s.contains(leaf)) {
            continue;
        }
        for src in vm.srcs {
            let text = format!("package Main;\n{src}\n");
            let Ok(prog) = crate::cli::parse_program(&text) else {
                continue; // unreachable: registry preludes parse
            };
            for it in &prog.items {
                let named = match it {
                    Item::Class(c) => c.name == leaf,
                    Item::Trait(t) => t.name == leaf,
                    Item::Interface(i) => i.name == leaf,
                    _ => false,
                };
                if named {
                    visit(it, &text);
                }
            }
        }
    }
}
