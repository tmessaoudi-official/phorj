//! What the rest of a function does with a variable: whether it reads the value a loop or a `catch` leaves
//! in it (`binders.rs`).

use super::walk::{walk_expr, walk_stmts};
use super::Site;
use crate::lift::ast as php;
use php::PhpStmt as S;
use std::collections::BTreeSet;

/// What runs after a statement: the rest of its block, then what may run after the block.
pub(super) struct Rest<'a> {
    pub(super) stmts: &'a [php::PhpStmt],
    pub(super) then: Vec<&'a Rest<'a>>,
    /// Where a `break` or a `continue` among `stmts` goes on.
    pub(super) jump: Vec<&'a Rest<'a>>,
    /// `stmts` is one loop, entered for another pass: the start of a `for` does not run again.
    pub(super) pass: bool,
}

/// Whether a `break` or a `continue` in `stmts` leaves them.
pub(super) fn jumps(stmts: &[php::PhpStmt]) -> bool {
    stmts.iter().any(|s| match s {
        S::Break | S::Continue => true,
        S::Block(b) => jumps(b),
        S::If {
            then, elifs, els, ..
        } => {
            jumps(then) || elifs.iter().any(|(_, b)| jumps(b)) || els.as_deref().is_some_and(jumps)
        }
        S::Try {
            body,
            catches,
            finally_block,
        } => {
            jumps(body)
                || catches.iter().any(|c| jumps(&c.body))
                || finally_block.as_deref().is_some_and(jumps)
        }
        // A loop keeps its own.
        S::While { .. } | S::For { .. } | S::Foreach { .. } => false,
        S::Expr(_) | S::Return(_) | S::Throw(_) | S::Echo(_) => false,
    })
}

/// Every variable `body` names.
pub(super) fn names(body: &[php::PhpStmt]) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    walk_stmts(&mut body.to_vec(), &mut |n: &mut String, site| {
        if matches!(site, Site::Var | Site::Write) {
            all.insert(n.clone());
        }
    });
    all
}

/// Whether `body` assigns `name` itself (a closure assigns its own copy).
pub(super) fn writes(body: &[php::PhpStmt], name: &str) -> bool {
    let (mut found, mut depth) = (false, 0usize);
    walk_stmts(&mut body.to_vec(), &mut |n: &mut String, site| match site {
        Site::ClosureIn => depth += 1,
        Site::ClosureOut => depth -= 1,
        Site::Write => found |= depth == 0 && n == name,
        Site::Var | Site::NamedArg(_) => {}
    });
    found
}

fn mentions(e: &php::PhpExpr, name: &str) -> bool {
    let mut found = false;
    walk_expr(&mut e.clone(), &mut |n: &mut String, site| {
        found |= matches!(site, Site::Var | Site::Write) && n == name;
    });
    found
}

/// Whether one of the ways on reads `name` before it assigns it.
pub(super) fn read_next(ways: &[&Rest], name: &str) -> bool {
    let mut open = ways.to_vec();
    let mut seen: Vec<*const Rest> = Vec::new();
    while let Some(r) = open.pop() {
        if seen.contains(&std::ptr::from_ref(r)) {
            continue;
        }
        seen.push(std::ptr::from_ref(r));
        let found = match r.stmts {
            [S::For {
                cond, step, body, ..
            }] if r.pass => another_pass(cond.as_ref(), step.as_ref(), body, name),
            stmts => first_use(stmts, name),
        };
        if found == Use::Read {
            return true;
        }
        if jumps(r.stmts) {
            open.extend(&r.jump);
        }
        if found == Use::None {
            open.extend(&r.then);
        }
    }
    false
}

/// What a `for` does with `name` once its start has run.
fn another_pass(
    cond: Option<&php::PhpExpr>,
    step: Option<&php::PhpExpr>,
    body: &[php::PhpStmt],
    name: &str,
) -> Use {
    let reads = |e: &php::PhpExpr| mentions(e, name);
    if cond.is_some_and(reads) || step.is_some_and(reads) || first_use(body, name) == Use::Read {
        Use::Read
    } else {
        Use::None
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Use {
    Read,
    /// Assigned on every way through that no jump leaves, or the function ends.
    Gone,
    None,
}

fn first_use(stmts: &[php::PhpStmt], name: &str) -> Use {
    for s in stmts {
        match use_of(s, name) {
            Use::None => {}
            found => return found,
        }
    }
    Use::None
}

fn use_of(s: &php::PhpStmt, name: &str) -> Use {
    let reads = |e: &php::PhpExpr| mentions(e, name);
    let read_in = |b: &[php::PhpStmt]| first_use(b, name) == Use::Read;
    let read = |yes: bool| if yes { Use::Read } else { Use::None };
    match s {
        S::Expr(php::PhpExpr::Assign { target, value }) => match &**target {
            php::PhpExpr::Var(v) if v == name && !reads(value) => Use::Gone,
            _ => read(reads(target) || reads(value)),
        },
        S::Expr(php::PhpExpr::Destructure { binders, value }) => {
            if reads(value) {
                Use::Read
            } else if binders.iter().any(|b| b == name) {
                Use::Gone
            } else {
                Use::None
            }
        }
        S::Expr(e) => read(reads(e)),
        S::Return(e) => match e {
            Some(e) if reads(e) => Use::Read,
            _ => Use::Gone,
        },
        S::Throw(e) => {
            if reads(e) {
                Use::Read
            } else {
                Use::Gone
            }
        }
        S::Echo(es) => read(es.iter().any(reads)),
        S::Break | S::Continue => Use::None,
        S::Block(b) => first_use(b, name),
        S::If {
            cond,
            then,
            elifs,
            els,
        } => {
            if reads(cond) || elifs.iter().any(|(c, _)| reads(c)) {
                return Use::Read;
            }
            let mut ways: Vec<Use> = vec![first_use(then, name)];
            ways.extend(elifs.iter().map(|(_, b)| first_use(b, name)));
            ways.push(els.as_ref().map_or(Use::None, |b| first_use(b, name)));
            if ways.contains(&Use::Read) {
                Use::Read
            } else if ways.iter().all(|w| *w == Use::Gone) {
                Use::Gone
            } else {
                Use::None
            }
        }
        S::While { cond, body } => read(reads(cond) || read_in(body)),
        S::For {
            init,
            cond,
            step,
            body,
        } => {
            if let Some(init) = init {
                match use_of(&S::Expr(init.clone()), name) {
                    Use::None => {}
                    found => return found,
                }
            }
            another_pass(cond.as_ref(), step.as_ref(), body, name)
        }
        S::Foreach {
            array,
            key,
            value,
            body,
        } => {
            let bound = key.as_deref() == Some(name)
                || match value {
                    php::PhpForeachValue::Var(v) => v == name,
                    php::PhpForeachValue::Tuple(vs) => vs.iter().any(|v| v == name),
                };
            if reads(array) {
                Use::Read
            } else {
                // A loop over nothing leaves the variable as it was.
                read(!bound && read_in(body))
            }
        }
        S::Try {
            body,
            catches,
            finally_block,
        } => {
            let caught = catches
                .iter()
                .any(|c| c.var.as_deref() != Some(name) && read_in(&c.body));
            if caught || finally_block.as_ref().is_some_and(|b| read_in(b)) {
                Use::Read
            } else {
                read(read_in(body))
            }
        }
    }
}
