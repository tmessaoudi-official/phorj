//! What may stand before the binder of an iteration loop: any type, a parenthesized one included.

use super::support::*;
use crate::ast::{Stmt, Type};

fn head(src: &str) -> (Type, String, Option<(Type, String)>, usize) {
    match stmt(src) {
        Stmt::For {
            ty,
            name,
            val,
            body,
            ..
        } => (ty, name, val, body.len()),
        other => panic!("not a loop: {other:?}"),
    }
}

#[test]
fn a_loop_binder_may_have_a_function_or_a_tuple_type() {
    let (ty, name, val, _) = head("for ((int) => int f in fs) { }");
    assert!(matches!(ty, Type::Function { .. }), "{ty:?}");
    assert!(name == "f" && val.is_none());
    let (ty, name, ..) = head("for ((int, string) p in ps) { }");
    assert!(matches!(ty, Type::Tuple(..)) && name == "p", "{ty:?}");
    let (ty, _, val, _) = head("for ((int, int) k, (int) => int f in m) { }");
    assert!(matches!(ty, Type::Tuple(..)), "{ty:?}");
    assert!(matches!(val, Some((Type::Function { .. }, _))), "{val:?}");
    let (ty, name, ..) = head("foreach (fs as () => void f) { }");
    assert!(matches!(ty, Type::Function { .. }) && name == "f", "{ty:?}");
}

/// The destructuring head still wins when no name follows the parenthesis.
#[test]
fn a_tuple_loop_pattern_is_still_a_pattern() {
    for src in [
        "for ((a, b) in ps) { }",
        "for ((int a, b) in ps) { }",
        "for ((int a, (int) => int f) in ps) { }",
    ] {
        let (ty, name, _, stmts) = head(src);
        assert!(matches!(ty, Type::Infer(_)), "{src}: {ty:?}");
        assert!(name.starts_with("__fortup_") && stmts == 1, "{src}");
    }
}
