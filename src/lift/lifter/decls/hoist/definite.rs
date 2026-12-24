//! The variables a run of statements has written whenever control reaches its end.

use crate::lift::ast as php;
use php::{PhpExpr as E, PhpStmt as S};
use std::collections::BTreeSet;

/// `None` when control never gets to the end: the code left by a `return`, a `throw`, a `break` or a `continue`.
pub(super) fn written(stmts: &[php::PhpStmt]) -> Option<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for s in stmts {
        match s {
            S::Return(_) | S::Throw(_) | S::Break | S::Continue => return None,
            S::Expr(e) => assigned(e, &mut out),
            S::Block(body) => out.extend(written(body)?),
            S::If {
                cond,
                then,
                elifs,
                els,
            } => {
                if let Some(els) = els {
                    let arms = [then, els].into_iter().chain(elifs.iter().map(|(_, b)| b));
                    out.extend(every(arms.map(|b| written(b)))?);
                } else if elifs.is_empty() && matches!(cond, E::Bool(true)) {
                    out.extend(written(then)?);
                }
            }
            S::For { init: Some(e), .. } => assigned(e, &mut out),
            // A loop may not run, and its `break` ends the loop only.
            S::For { init: None, .. } | S::While { .. } | S::Foreach { .. } | S::Echo(_) => {}
            S::Try {
                body,
                catches,
                finally_block,
            } => {
                let last = written(finally_block.as_deref().unwrap_or_default())?;
                let ways = [body].into_iter().chain(catches.iter().map(|c| &c.body));
                out.extend(every(ways.map(|b| written(b)))?);
                out.extend(last);
            }
        }
    }
    Some(out)
}

/// What each of the ways that end writes; `None` when none ends.
fn every(ways: impl Iterator<Item = Option<BTreeSet<String>>>) -> Option<BTreeSet<String>> {
    ways.flatten().reduce(|a, b| &a & &b)
}

fn assigned(e: &E, out: &mut BTreeSet<String>) {
    match e {
        E::Assign { target, value } => {
            assigned(value, out);
            if let E::Var(name) = &**target {
                out.insert(name.clone());
            }
        }
        E::Destructure { binders, .. } => out.extend(binders.iter().cloned()),
        // Any other write reads the variable first or sits where it may not run.
        // catch-all exempt (CD-32): a variant left out writes less than it could, which only refuses more.
        _ => {}
    }
}
