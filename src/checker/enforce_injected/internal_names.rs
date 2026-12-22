//! A declared name that holds the mark of the compiler's own names (`__phorj`) is refused: the
//! toolchain gives such names to what it adds, and takes them out again in messages and dumps.

use crate::ast::{ClassMember, Item, Modifier, Program};
use crate::diagnostic::{Diagnostic, Stage};
use crate::token::Span;

const MARK: &str = "__phorj";

fn check(name: &str, span: Span, errs: &mut Vec<Diagnostic>) {
    if name.to_ascii_lowercase().contains(MARK) {
        errs.push(
            Diagnostic::new(
                Stage::Type,
                format!("`{name}` is a name kept for the compiler"),
                span.line,
                span.col,
            )
            .with_code("E-RESERVED-NAME")
            .with_hint(format!("choose a name without `{MARK}` in it")),
        );
    }
}

fn check_members(members: &[ClassMember], errs: &mut Vec<Diagnostic>) {
    for m in members {
        match m {
            ClassMember::Field { name, span, .. } | ClassMember::Hook { name, span, .. } => {
                check(name, *span, errs);
            }
            ClassMember::Method(f) => check(&f.name, f.span, errs),
            ClassMember::Constructor { params, .. } => {
                for p in params {
                    if p.modifiers.iter().any(Modifier::is_member_visibility) {
                        check(&p.name, p.span, errs);
                    }
                }
            }
        }
    }
}

pub(super) fn check_program(prog: &Program, errs: &mut Vec<Diagnostic>) {
    for item in &prog.items {
        match item {
            Item::Function(f) => check(&f.name, f.span, errs),
            Item::Class(c) => {
                check(&c.name, c.span, errs);
                check_members(&c.members, errs);
            }
            Item::Trait(t) => {
                check(&t.name, t.span, errs);
                check_members(&t.members, errs);
            }
            Item::Interface(i) => {
                check(&i.name, i.span, errs);
                i.methods.iter().for_each(|m| check(&m.name, m.span, errs));
            }
            Item::Enum(e) => {
                check(&e.name, e.span, errs);
                e.variants.iter().for_each(|v| check(&v.name, v.span, errs));
            }
            Item::TypeAlias { name, span, .. } => check(name, *span, errs),
            Item::Import { .. } | Item::Test { .. } => {}
        }
    }
}
