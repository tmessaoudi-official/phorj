//! Parser tests — the if-let `when` guard (pattern cluster S5.3).

use super::support::*;

/// Every `Stmt::If` node in `s`, nested blocks included.
fn count_ifs(s: &Stmt) -> usize {
    match s {
        Stmt::If {
            then_block,
            else_block,
            ..
        } => {
            1 + then_block.iter().map(count_ifs).sum::<usize>()
                + else_block.iter().flatten().map(count_ifs).sum::<usize>()
        }
        _ => 0,
    }
}

/// IFLET-GUARD-EXPONENTIAL: a guarded `else if` chain of N links is N `if` nodes. The guard is a
/// field of the node, so the else branch is stored once, never copied per link.
#[test]
fn guarded_else_if_chain_is_linear() {
    let n = 12;
    let mut src = String::new();
    for i in 0..n {
        if i > 0 {
            src.push_str(" else ");
        }
        src.push_str(&format!(
            "if (var x{i} = v when x{i} > {i}) {{ return {i}; }}"
        ));
    }
    src.push_str(" else { return -1; }");
    assert_eq!(count_ifs(&stmt(&src)), n);
}

#[test]
fn parses_if_let_when_guard_into_the_guard_field() {
    // `if (var u = e when g) THEN else ELSE` keeps `g` as the node's `guard`: THEN and ELSE are
    // stored once, unchanged.
    match stmt("if (var u = lookup() when u.active) { return 1; } else { return 2; }") {
        Stmt::If {
            bind: Some(name),
            guard: Some(Expr::Member { .. }),
            then_block,
            else_block: Some(else_block),
            ..
        } => {
            assert_eq!(name, "u");
            assert!(matches!(then_block.as_slice(), [Stmt::Return { .. }]));
            assert!(matches!(else_block.as_slice(), [Stmt::Return { .. }]));
        }
        other => panic!("got {other:?}"),
    }
}

#[test]
fn while_let_guard_becomes_the_if_let_guard() {
    // `while (var x = e when g) BODY` is `while (true) { if (var x = e when g) BODY else break }`.
    match stmt("while (var x = next() when x > 0) { use(x); }") {
        Stmt::While { body, .. } => match body.as_slice() {
            [Stmt::If {
                bind: Some(_),
                guard: Some(_),
                then_block,
                else_block: Some(eb),
                ..
            }] => {
                assert_eq!(then_block.len(), 1);
                assert!(matches!(eb.as_slice(), [Stmt::Break(_)]));
            }
            other => panic!("got {other:?}"),
        },
        other => panic!("got {other:?}"),
    }
}
