//! What the name in front of a `.` holds: its declared type, and the members a completion offers for it.

use super::catalog;
use super::scope::{enclosing_item, enclosing_member};
use crate::ast::{class_supertypes, ClassMember, FunctionDecl, Item, Param, Program, Stmt, Type};
use crate::token::Span;

/// The members `receiver.` completes to at `offset`, each with its kind; none when its type is not written
/// (`var x = …`) or is no class's: a wrong member list is worse than none. `at` is the class or trait the
/// cursor stands in.
pub(super) fn members(
    program: &Program,
    offset: usize,
    receiver: &str,
    at: Option<&str>,
) -> Vec<(String, u32)> {
    if receiver == "this" {
        return match enclosing_item(program, offset) {
            Some(Item::Class(c)) => of_name(program, &c.name, at),
            _ => Vec::new(),
        };
    }
    declared_type(program, offset, receiver).map_or(Vec::new(), |ty| of_type(program, ty, at))
}

fn of_type(program: &Program, ty: &Type, at: Option<&str>) -> Vec<(String, u32)> {
    match ty {
        Type::Named { name, .. } => of_name(program, name, at),
        Type::Optional { inner, .. } => of_type(program, inner, at),
        Type::Intersection(types, _) => {
            let mut all: Vec<_> = types.iter().flat_map(|t| of_type(program, t, at)).collect();
            all.sort();
            all.dedup();
            all
        }
        // What the members of a union share is their `message` when each one is an error.
        Type::Union(types, _) => {
            let error = |t: &Type| matches!(t, Type::Named { name, .. } if catalog::is_error(program, name));
            if types.iter().all(error) {
                vec![catalog::error_message()]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

/// The program's own type of that name first, then the standard library's: a project's `class Response`
/// shadows the library's, as it does for the compiler. A class of the program may extend one of the library's.
fn of_name(program: &Program, name: &str, at: Option<&str>) -> Vec<(String, u32)> {
    let mut all = catalog::class_members(program, name, at);
    let above = class_supertypes(program).remove(name).unwrap_or_default();
    for name in std::iter::once(name).chain(above.iter().map(String::as_str)) {
        if !program.items.iter().any(|it| it.type_name() == Some(name)) {
            all.extend(super::prelude_catalog::prelude_class_members(name));
        }
    }
    all.sort();
    all.dedup();
    all
}

/// The type `receiver` is declared with where the cursor stands.
fn declared_type<'a>(program: &'a Program, offset: usize, receiver: &str) -> Option<&'a Type> {
    match enclosing_item(program, offset)? {
        Item::Function(f) => in_function(f, offset, receiver),
        Item::Test { body, .. } => in_body(body, offset, receiver),
        Item::Class(c) => in_class(&c.members, offset, receiver),
        Item::Trait(t) => in_class(&t.members, offset, receiver),
        _ => None,
    }
}

fn in_function<'a>(f: &'a FunctionDecl, offset: usize, receiver: &str) -> Option<&'a Type> {
    in_body(&f.body, offset, receiver).or_else(|| of_param(&f.params, receiver))
}

fn of_param<'a>(params: &'a [Param], receiver: &str) -> Option<&'a Type> {
    params.iter().find(|p| p.name == receiver).map(|p| &p.ty)
}

/// What `body` declares `receiver` as: the last time before the cursor, else the first time.
fn in_body<'a>(body: &'a [Stmt], offset: usize, receiver: &str) -> Option<&'a Type> {
    let mut all = Vec::new();
    typed_bindings(body, &mut all);
    all.retain(|(name, ..)| *name == receiver);
    let before = all.iter().rfind(|(_, span, _)| span.start <= offset);
    before.or(all.first()).map(|(.., ty)| *ty)
}

/// Every name `body` declares with a type, in source order, nested blocks included.
fn typed_bindings<'a>(body: &'a [Stmt], out: &mut Vec<(&'a str, Span, &'a Type)>) {
    for s in body {
        match s {
            Stmt::VarDecl { ty, name, span, .. } => out.push((name, *span, ty)),
            Stmt::For {
                ty,
                name,
                val,
                body,
                span,
                ..
            } => {
                out.push((name, *span, ty));
                if let Some((ty, name)) = val {
                    out.push((name, *span, ty));
                }
                typed_bindings(body, out);
            }
            Stmt::Using {
                ty,
                name,
                body,
                span,
                ..
            } => {
                out.push((name, *span, ty));
                typed_bindings(body, out);
            }
            Stmt::If {
                then_block,
                else_block,
                ..
            } => {
                typed_bindings(then_block, out);
                typed_bindings(else_block.as_deref().unwrap_or(&[]), out);
            }
            Stmt::While { body, .. } => typed_bindings(body, out),
            Stmt::CFor {
                init, step, body, ..
            } => {
                for s in init.iter().chain(step) {
                    typed_bindings(std::slice::from_ref(&**s), out);
                }
                typed_bindings(body, out);
            }
            Stmt::Block(body, _) => typed_bindings(body, out),
            Stmt::Try {
                body,
                catches,
                finally_block,
                ..
            } => {
                typed_bindings(body, out);
                for c in catches {
                    out.push((&c.name, c.span, &c.ty));
                    typed_bindings(&c.body, out);
                }
                typed_bindings(finally_block.as_deref().unwrap_or(&[]), out);
            }
            Stmt::Destructure { .. }
            | Stmt::Assign { .. }
            | Stmt::Return { .. }
            | Stmt::Expr(..)
            | Stmt::Discard(..)
            | Stmt::Throw { .. }
            | crate::stmt_leaves!() => {}
        }
    }
}

/// The declared type of `receiver` seen from inside a class: a local or parameter of the method the cursor
/// is in, else a field or a promoted constructor parameter.
fn in_class<'a>(members: &'a [ClassMember], offset: usize, receiver: &str) -> Option<&'a Type> {
    let local = match enclosing_member(members, offset) {
        Some(ClassMember::Method(f)) => in_function(f, offset, receiver),
        Some(ClassMember::Constructor { params, body, .. }) => in_body(body, offset, receiver)
            .or_else(|| {
                let p = params.iter().find(|p| p.name == receiver)?;
                Some(&p.ty)
            }),
        _ => None,
    };
    local.or_else(|| {
        members.iter().find_map(|m| match m {
            ClassMember::Field { name, ty, .. } if name == receiver => Some(ty),
            ClassMember::Constructor { params, .. } => {
                params.iter().find(|p| p.name == receiver).map(|p| &p.ty)
            }
            _ => None,
        })
    })
}

/// The FIELDS of a NAMED-TUPLE receiver — `(field name, rendered type)` in position order, or
/// `None` when the receiver is not one (DEC-504).
///
/// A named tuple is the one receiver whose members are not a class's: there is no nominal type
/// to list, so `t.` would offer nothing at all without this. A POSITIONAL
/// tuple correctly yields `None` — it has positions, not names, and there is nothing to complete.
pub(super) fn receiver_tuple_fields(
    program: &Program,
    offset: usize,
    receiver: &str,
) -> Option<Vec<(String, String)>> {
    tuple_fields(declared_type(program, offset, receiver)?)
}

/// The labelled fields of `ty`, unwrapping a top-level `T?` as [`of_type`] does.
fn tuple_fields(ty: &Type) -> Option<Vec<(String, String)>> {
    match ty {
        Type::Tuple(members, Some(labels), _) => Some(
            labels
                .iter()
                .zip(members)
                .map(|(l, m)| {
                    (
                        l.name.clone(),
                        crate::format::printer::atoms::ty(m).unwrap_or_else(|_| "?".into()),
                    )
                })
                .collect(),
        ),
        Type::Optional { inner, .. } => tuple_fields(inner),
        _ => None,
    }
}
