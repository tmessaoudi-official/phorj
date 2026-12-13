//! DEC-686 (a), ruled 2026-12-12: a type the program declares with the name of a type an imported
//! `Core` module brings in is `E-DUP-TYPE`, whatever its kind (class, enum, interface, trait, alias).
//!
//! The injected types share `Main`'s type namespace (a library package's types live under their
//! package's name and clash with nothing). Before the ruling a user type of the SAME kind replaced the
//! injected one, for every package of the program and for the natives that name it
//! (NATIVE-ARG-ACCEPTS-SHADOWING-CLASS, INJECTED-TYPE-CAPTURED-ACROSS-PACKAGES), while one of another
//! kind collided at the checker with errors at prelude lines. [`super::preludes::inject_core_modules`]
//! now injects a type whatever the user declares, and this pass, run right after it on both the CLI
//! and the LSP paths, reports each clash ONCE, at the user's declaration, before the checker can
//! cascade.

use std::collections::HashSet;

use crate::ast::{Item, Program};
use crate::diagnostic::{Diagnostic, Stage};
use crate::token::{Span, INJECTED_SPAN_BASE};

/// A type declaration's name and span: the five kinds that name a type.
pub(super) fn type_item(it: &Item) -> Option<(&str, Span)> {
    match it {
        Item::Class(c) => Some((&c.name, c.span)),
        Item::Enum(e) => Some((&e.name, e.span)),
        Item::Interface(i) => Some((&i.name, i.span)),
        Item::Trait(t) => Some((&t.name, t.span)),
        Item::TypeAlias { name, span, .. } => Some((name, *span)),
        _ => None,
    }
}

fn is_injected(span: Span) -> bool {
    span.start >= INJECTED_SPAN_BASE
}

/// Every user type that takes the name of an injected type, in program order.
pub(super) fn injected_type_clashes(prog: &Program) -> Vec<Diagnostic> {
    let injected: HashSet<&str> = prog
        .items
        .iter()
        .filter_map(type_item)
        .filter(|(_, span)| is_injected(*span))
        .map(|(name, _)| name)
        .collect();
    if injected.is_empty() {
        return Vec::new();
    }
    prog.items
        .iter()
        .filter_map(type_item)
        .filter(|(name, span)| !is_injected(*span) && injected.contains(name))
        .map(|(name, span)| {
            let module = declaring_module(name);
            Diagnostic::new(
                Stage::Type,
                format!("type `{name}` is already defined by `{module}`, which this program imports"),
                span.line,
                span.col,
            )
            .with_code("E-DUP-TYPE")
            .with_hint(format!(
                "rename your `{name}`: a program's type may not take the name of a type an imported \
                 `Core` module declares; `{module}` may be imported for you by another `Core` \
                 module you import"
            ))
        })
        .collect()
}

/// The `Core` module whose prelude declares `name` (the first in registry order). Only reached on a
/// clash, so re-parsing the fragments costs nothing on a program that checks.
fn declaring_module(name: &str) -> String {
    for m in super::preludes::CORE_MODULES {
        for src in m.srcs {
            let Ok(parsed) = super::prelude_spans::lex_parse_injected(src, 0) else {
                continue; // unreachable: `every_registry_prelude_fragment_parses` keeps every fragment valid
            };
            if parsed
                .items
                .iter()
                .filter_map(type_item)
                .any(|(n, _)| n == name)
            {
                return m.module.join(".");
            }
        }
    }
    "a Core module".to_string()
}
