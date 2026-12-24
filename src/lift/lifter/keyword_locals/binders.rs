//! A `foreach` or `catch` variable that is more than the binder of its block.
//!
//! In PHP the variable is an ordinary local of the function: it may be a parameter or a local that
//! already holds something, the body may assign it, and it keeps its last value after the loop. In
//! phorj a binder is a new, read-only name inside its block, and may not repeat a live one
//! (`E-SHADOW-LOCAL`). So:
//!
//! * a binder that only repeats a live name is renamed inside its block (`$x` → `$xItem`);
//! * one that is assigned in the block and not read after it is copied there, as a reassigned parameter
//!   is (`copies.rs`): `foreach ($xs as $x) { $xLocal = $x; … }`, and the block uses the copy;
//! * one that is read after the block becomes a fresh binder whose value the block stores in the variable
//!   on its first line: `foreach ($xs as $xItem) { $x = $xItem; … }`.
//!
//! Every other binder, two loops in a row over one name included, stays as written. Closures are done
//! as they are parsed ([`super::copy_closure_writes`]), so a walk never enters one here.

use super::reads::{names, read_next, writes, Rest};
use super::walk::walk_stmts;
use super::Site;
use crate::lift::ast as php;
use php::PhpStmt as S;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq)]
enum Change {
    /// The name is new inside the block.
    Rename,
    /// The block works on a copy; the binder itself is renamed too when its name is live.
    Copy { live: bool },
    /// The block stores the fresh binder in the variable.
    Store,
}

/// Separate the binders of one function body. `live` holds its parameters and captures.
pub(super) fn separate(live: &[String], body: &mut Vec<php::PhpStmt>) {
    let mut plan = Plan {
        live: vec![live.iter().cloned().collect()],
        changes: Vec::new(),
        left: Vec::new(),
    };
    plan.block(body, None);
    if plan.changes.iter().all(Vec::is_empty) {
        return;
    }
    let mut taken: BTreeSet<String> = live.iter().cloned().collect();
    walk_stmts(body, &mut |n: &mut String, site: Site| {
        if matches!(site, Site::Var | Site::Write) {
            taken.insert(n.clone());
        }
    });
    let mut apply = Apply {
        changes: plan.changes.into_iter(),
        taken,
    };
    apply.block(body);
}

struct Plan {
    /// The names declared around the statement being read, one set per block.
    live: Vec<BTreeSet<String>>,
    /// One entry per `foreach` and per `catch`, in source order: the binders to change.
    changes: Vec<Vec<(String, Change)>>,
    /// For each `try` around the statement being read, the names its handlers read: a loop left by a
    /// `throw` or a `return` goes there and not to what follows it.
    left: Vec<BTreeSet<String>>,
}

impl Plan {
    fn block(&mut self, stmts: &[php::PhpStmt], then: Option<&Rest>) {
        self.live.push(BTreeSet::new());
        for (i, s) in stmts.iter().enumerate() {
            let rest = Rest {
                stmts: &stmts[i + 1..],
                then,
            };
            self.stmt(s, &rest);
        }
        self.live.pop();
    }

    fn declare(&mut self, name: &str) {
        if let Some(block) = self.live.last_mut() {
            block.insert(name.to_string());
        }
    }

    fn stmt(&mut self, s: &php::PhpStmt, rest: &Rest) {
        // A loop runs its own text again before what follows it.
        let again = Rest {
            stmts: std::slice::from_ref(s),
            then: Some(rest),
        };
        match s {
            S::Expr(e) => self.assigned(e),
            S::Return(_) | S::Throw(_) | S::Echo(_) | S::Break | S::Continue => {}
            S::If {
                then, elifs, els, ..
            } => {
                self.block(then, Some(rest));
                for (_, b) in elifs {
                    self.block(b, Some(rest));
                }
                if let Some(b) = els {
                    self.block(b, Some(rest));
                }
            }
            S::While { body, .. } => self.block(body, Some(&again)),
            S::For { init, body, .. } => {
                self.live.push(BTreeSet::new());
                if let Some(e) = init {
                    self.assigned(e);
                }
                self.block(body, Some(&again));
                self.live.pop();
            }
            S::Foreach {
                key, value, body, ..
            } => {
                let again = Rest {
                    stmts: body,
                    then: Some(rest),
                };
                let mut names: Vec<&String> = key.iter().collect();
                match value {
                    php::PhpForeachValue::Var(v) => names.push(v),
                    php::PhpForeachValue::Tuple(vs) => names.extend(vs),
                }
                self.binders(&names, body, rest, &again);
            }
            S::Block(b) => self.block(b, Some(rest)),
            S::Try {
                body,
                catches,
                finally_block,
            } => {
                let last = Rest {
                    stmts: finally_block.as_deref().unwrap_or_default(),
                    then: Some(rest),
                };
                let mut handlers = vec![(None, &last)];
                let bodies: Vec<_> = catches
                    .iter()
                    .map(|c| {
                        let stmts = &c.body[..];
                        (
                            c.var.as_deref(),
                            Rest {
                                stmts,
                                then: Some(&last),
                            },
                        )
                    })
                    .collect();
                handlers.extend(bodies.iter().map(|(v, r)| (*v, r)));
                self.guarded(body, &handlers);
                self.block(body, Some(&last));
                self.left.pop();
                for c in catches {
                    self.guarded(&c.body, &handlers[..1]);
                    let names: Vec<&String> = c.var.iter().collect();
                    self.binders(&names, &c.body, &last, &last);
                    self.left.pop();
                }
                if let Some(b) = finally_block {
                    self.block(b, Some(rest));
                }
            }
        }
    }

    /// Note what `handlers` (the variable each binds, and what runs from it on) read of `body`'s names.
    fn guarded(&mut self, body: &[php::PhpStmt], handlers: &[(Option<&str>, &Rest)]) {
        let mut read = names(body);
        read.retain(|n| {
            handlers
                .iter()
                .any(|(var, rest)| *var != Some(n) && read_next(Some(rest), n))
        });
        self.left.push(read);
    }

    fn assigned(&mut self, e: &php::PhpExpr) {
        match e {
            php::PhpExpr::Assign { target, .. } => {
                if let php::PhpExpr::Var(v) = &**target {
                    self.declare(v);
                }
            }
            php::PhpExpr::Destructure { binders, .. } => {
                binders.iter().for_each(|b| self.declare(b));
            }
            _ => {}
        }
    }

    /// `after` runs with the binders' last values; `then` is what follows one pass over `body`.
    fn binders(&mut self, names: &[&String], body: &[php::PhpStmt], after: &Rest, then: &Rest) {
        let mut changes = Vec::new();
        for name in names {
            let live = self.live.iter().any(|b| b.contains(*name));
            if read_next(Some(after), name) || self.left.iter().any(|l| l.contains(*name)) {
                changes.push(((*name).clone(), Change::Store));
            } else if writes(body, name) {
                changes.push(((*name).clone(), Change::Copy { live }));
            } else if live {
                changes.push(((*name).clone(), Change::Rename));
            }
        }
        self.changes.push(changes);
        self.live.push(names.iter().map(|n| (*n).clone()).collect());
        self.block(body, Some(then));
        self.live.pop();
    }
}

struct Apply {
    changes: std::vec::IntoIter<Vec<(String, Change)>>,
    taken: BTreeSet<String>,
}

impl Apply {
    fn block(&mut self, stmts: &mut Vec<php::PhpStmt>) {
        for s in stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &mut php::PhpStmt) {
        match s {
            S::Expr(_) | S::Return(_) | S::Throw(_) | S::Echo(_) | S::Break | S::Continue => {}
            S::If {
                then, elifs, els, ..
            } => {
                self.block(then);
                for (_, b) in elifs {
                    self.block(b);
                }
                if let Some(b) = els {
                    self.block(b);
                }
            }
            S::While { body, .. } | S::For { body, .. } | S::Block(body) => self.block(body),
            S::Foreach {
                key, value, body, ..
            } => {
                let changes = self.changes.next().unwrap_or_default();
                self.block(body);
                let mut names: Vec<&mut String> = key.iter_mut().collect();
                match value {
                    php::PhpForeachValue::Var(v) => names.push(v),
                    php::PhpForeachValue::Tuple(vs) => names.extend(vs.iter_mut()),
                }
                self.binders(names, &changes, "Item", body);
            }
            S::Try {
                body,
                catches,
                finally_block,
            } => {
                self.block(body);
                for c in catches {
                    let changes = self.changes.next().unwrap_or_default();
                    self.block(&mut c.body);
                    let names = c.var.iter_mut().collect();
                    self.binders(names, &changes, "Caught", &mut c.body);
                }
                if let Some(b) = finally_block {
                    self.block(b);
                }
            }
        }
    }

    fn binders(
        &mut self,
        names: Vec<&mut String>,
        changes: &[(String, Change)],
        suffix: &str,
        body: &mut Vec<php::PhpStmt>,
    ) {
        let mut stores = Vec::new();
        for name in names {
            let Some((_, change)) = changes.iter().find(|(n, _)| n == name) else {
                continue;
            };
            let old = name.clone();
            if *change != (Change::Copy { live: false }) {
                *name = self.fresh(&old, suffix);
            }
            match change {
                Change::Rename => rename(body, &old, name),
                Change::Copy { .. } => {
                    let copy = self.fresh(&old, "Local");
                    rename(body, &old, &copy);
                    stores.push(assign(&copy, name));
                }
                Change::Store => stores.push(assign(&old, name)),
            }
        }
        body.splice(0..0, stores);
    }

    /// `$name` + `suffix`, numbered when the function uses that name already.
    fn fresh(&mut self, name: &str, suffix: &str) -> String {
        let base = format!("{name}{suffix}");
        let mut to = base.clone();
        let mut n = 2;
        while !self.taken.insert(to.clone()) {
            to = format!("{base}{n}");
            n += 1;
        }
        to
    }
}

fn rename(body: &mut [php::PhpStmt], from: &str, to: &str) {
    walk_stmts(body, &mut |n: &mut String, site: Site| {
        if matches!(site, Site::Var | Site::Write) && n == from {
            *n = to.to_string();
        }
    });
}

fn assign(target: &str, value: &str) -> php::PhpStmt {
    S::Expr(php::PhpExpr::Assign {
        target: Box::new(php::PhpExpr::Var(target.to_string())),
        value: Box::new(php::PhpExpr::Var(value.to_string())),
    })
}
