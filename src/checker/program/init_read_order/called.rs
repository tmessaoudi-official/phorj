//! What the code an initializer or a constructor statement calls on `this` sets for certain (DEC-633).
//!
//! A call of a method no class can override, and a hook, are followed: only the fields that code assigns
//! on every path that comes back count as set. Whatever cannot be followed counts every `mutable` field:
//! an `open` or overloaded method, `parent.m()`, `this` handed on, a lambda that captures it, a call that
//! is already being followed. Inside one expression every call counts, run or not, so a read the run might
//! allow is not rejected for a call the walk could not order.

use super::replay::{escapes, Lineage};
use crate::ast::{any_expr_in, any_expr_in_stmts, Expr, Stmt};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

type Fields = HashSet<String>;

/// The code a member name runs on the constructed class.
pub(super) enum Code {
    /// A method's body, or a `set` hook's block.
    Body(Vec<Stmt>),
    /// A `get` hook's expression.
    Value(Expr),
}

/// Every followed name of the constructed class; a called name that is not here is unknown.
pub(super) type Called = HashMap<String, Vec<Code>>;

/// Follows calls for one lineage.
pub(super) struct Follow<'a> {
    lin: &'a Lineage,
    running: RefCell<Vec<String>>,
}

/// What a walk over some statements has seen so far.
#[derive(Default)]
struct Returns(Option<Fields>);

impl Returns {
    fn add(&mut self, set: Fields) {
        self.0 = Some(match self.0.take() {
            Some(old) => &old & &set,
            None => set,
        });
    }
}

impl<'a> Follow<'a> {
    pub(super) fn new(lin: &'a Lineage) -> Self {
        Follow {
            lin,
            running: RefCell::new(Vec::new()),
        }
    }

    /// What running `e` sets for certain.
    pub(super) fn expr(&self, e: &Expr) -> Fields {
        self.walked(&|pred: &dyn Fn(&Expr) -> bool| any_expr_in(e, pred))
    }

    /// What the calls of these statements set, wherever they stand in them.
    pub(super) fn anywhere(&self, stmts: &[Stmt]) -> Fields {
        self.walked(&|pred: &dyn Fn(&Expr) -> bool| any_expr_in_stmts(stmts, pred))
    }

    fn walked(&self, walk: super::replay::Walk) -> Fields {
        let Some(names) = escapes(walk, &self.lin.hooks) else {
            return self.lin.mutable.clone();
        };
        names.iter().flat_map(|n| self.name(n)).collect()
    }

    /// What the code behind `name` (a method or a hook) sets for certain.
    pub(super) fn name(&self, name: &str) -> Fields {
        let Some(code) = self.lin.called.get(name) else {
            return self.lin.mutable.clone();
        };
        if self.running.borrow().iter().any(|n| n == name) {
            return self.lin.mutable.clone();
        }
        self.running.borrow_mut().push(name.to_string());
        let mut out = Fields::new();
        for c in code {
            out.extend(match c {
                Code::Value(e) => self.expr(e),
                Code::Body(stmts) => self.body(stmts),
            });
        }
        self.running.borrow_mut().pop();
        out
    }

    /// The fields set on every path that comes back from `stmts`; all of them when none does.
    fn body(&self, stmts: &[Stmt]) -> Fields {
        let mut returns = Returns::default();
        if let Some(end) = self.block(stmts, Fields::new(), &mut returns) {
            returns.add(end);
        }
        returns.0.unwrap_or_else(|| self.lin.mutable.clone())
    }

    /// Walk `stmts` from `set`; `None` when no path runs off their end.
    fn block(&self, stmts: &[Stmt], mut set: Fields, returns: &mut Returns) -> Option<Fields> {
        for s in stmts {
            set = self.stmt(s, set, returns)?;
        }
        Some(set)
    }

    fn stmt(&self, s: &Stmt, mut set: Fields, returns: &mut Returns) -> Option<Fields> {
        match s {
            Stmt::VarDecl { init: e, .. } | Stmt::Expr(e, _) | Stmt::Discard(e, _) => {
                set.extend(self.expr(e));
                Some(set)
            }
            Stmt::Assign { target, value, .. } => {
                set.extend(self.expr(value));
                set.extend(self.expr(target));
                if let Expr::Member { object, name, .. } = target {
                    if matches!(**object, Expr::This(_)) {
                        set.insert(name.clone());
                    }
                }
                Some(set)
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    set.extend(self.expr(v));
                }
                returns.add(set);
                None
            }
            Stmt::Throw { .. } | Stmt::Break(_) | Stmt::Continue(_) => None,
            Stmt::If {
                cond,
                guard,
                then_block,
                else_block,
                ..
            } => {
                set.extend(self.expr(cond));
                if let Some(g) = guard {
                    set.extend(self.expr(g));
                }
                let then = self.block(then_block, set.clone(), returns);
                let other = match else_block {
                    Some(b) => self.block(b, set, returns),
                    None => Some(set),
                };
                both(then, other)
            }
            Stmt::While {
                cond,
                body,
                post_cond,
                ..
            } => {
                set.extend(self.expr(cond));
                let once = self.block(body, set.clone(), returns);
                let endless = matches!(cond, Expr::Bool(true, _)) && !leaves(body);
                match (endless, post_cond) {
                    (true, _) => None,
                    (false, true) => Some(once.unwrap_or(set)),
                    (false, false) => Some(set),
                }
            }
            Stmt::For { iter, body, .. } => {
                set.extend(self.expr(iter));
                self.block(body, set.clone(), returns);
                Some(set)
            }
            Stmt::CFor {
                init, cond, body, ..
            } => {
                if let Some(i) = init {
                    set = self.stmt(i, set, returns)?;
                }
                if let Some(c) = cond {
                    set.extend(self.expr(c));
                }
                self.block(body, set.clone(), returns);
                (cond.is_some() || leaves(body)).then_some(set)
            }
            Stmt::Block(b, _) => self.block(b, set, returns),
            Stmt::Using { init, body, .. } => {
                set.extend(self.expr(init));
                self.block(body, set, returns)
            }
            Stmt::Destructure {
                init, else_block, ..
            } => {
                set.extend(self.expr(init));
                if let Some(b) = else_block {
                    self.block(b, set.clone(), returns);
                }
                Some(set)
            }
            // A catch may start anywhere in the body, so only what came before counts there.
            Stmt::Try {
                body,
                catches,
                finally_block,
                ..
            } => {
                let mut inner = Returns::default();
                let mut out = self.block(body, set.clone(), &mut inner);
                for c in catches {
                    out = both(out, self.block(&c.body, set.clone(), &mut inner));
                }
                let last = match finally_block {
                    Some(f) => self.block(f, set, returns)?,
                    None => Fields::new(),
                };
                if let Some(r) = inner.0 {
                    returns.add(&r | &last);
                }
                out.map(|o| &o | &last)
            }
        }
    }
}

/// Join two paths: one that does not come out adds nothing.
fn both(a: Option<Fields>, b: Option<Fields>) -> Option<Fields> {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(a), Some(b)) => Some(&a & &b),
    }
}

/// Whether a loop body can leave its loop by a `break` of its own.
fn leaves(body: &[Stmt]) -> bool {
    body.iter().any(|s| match s {
        Stmt::Break(_) => true,
        Stmt::If {
            then_block,
            else_block,
            ..
        } => leaves(then_block) || else_block.as_deref().is_some_and(leaves),
        Stmt::Block(b, _) | Stmt::Using { body: b, .. } => leaves(b),
        Stmt::Try {
            body,
            catches,
            finally_block,
            ..
        } => {
            leaves(body)
                || catches.iter().any(|c| leaves(&c.body))
                || finally_block.as_deref().is_some_and(leaves)
        }
        Stmt::Destructure { else_block, .. } => else_block.as_deref().is_some_and(leaves),
        Stmt::VarDecl { .. }
        | Stmt::Assign { .. }
        | Stmt::Return { .. }
        | Stmt::For { .. }
        | Stmt::While { .. }
        | Stmt::CFor { .. }
        | Stmt::Continue(_)
        | Stmt::Expr(..)
        | Stmt::Discard(..)
        | Stmt::Throw { .. } => false,
    })
}
