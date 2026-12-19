//! DEC-697 (a) (CONDITIONAL-FORWARD-LEAVES-ANCESTOR-UNSET): a constructor that forwards with
//! `parent.constructor(…)` must reach a forward on every path that returns. A forward runs the
//! initializers of the ancestors it targets and skips, so on a path that never reaches one those
//! fields were never set and the first read faulted on every leg (`no field`; PHP: "must not be
//! accessed before initialization").
//!
//! The walk follows the body in statement order: both arms of an `if`/`else` must forward, a loop
//! body never counts (it may run zero times), a `try` forwards when its body and every `catch` do (or
//! its `finally` does), a `using` body runs once. A path that throws ends without constructing, so it
//! needs no forward; a `return` before a forward, or the end of the body, is the error.

use super::*;
use crate::ast::{body_forwards, Expr, Stmt};

/// One path's state at a point of the body.
#[derive(Clone, Copy, PartialEq)]
enum At {
    /// A forward has run on every path reaching here.
    Forwarded,
    /// Some path reaching here has not forwarded yet.
    NotYet,
    /// No path reaches here (every one threw, returned, broke or continued).
    Gone,
}

fn join(a: At, b: At) -> At {
    match (a, b) {
        (At::Gone, x) | (x, At::Gone) => x,
        (At::Forwarded, At::Forwarded) => At::Forwarded,
        _ => At::NotYet,
    }
}

/// Walks a constructor body; `early` records whether a `return` was reached before a forward.
struct Walk {
    early: bool,
}

impl Walk {
    fn seq(&mut self, body: &[Stmt], mut at: At) -> At {
        for s in body {
            if at == At::Gone {
                break;
            }
            at = self.stmt(s, at);
        }
        at
    }

    fn stmt(&mut self, s: &Stmt, at: At) -> At {
        match s {
            Stmt::Expr(Expr::ParentCall { method, .. }, _)
            | Stmt::Discard(Expr::ParentCall { method, .. }, _)
                if method == "constructor" =>
            {
                At::Forwarded
            }
            Stmt::Return { .. } => {
                if at == At::NotYet {
                    self.early = true;
                }
                At::Gone
            }
            Stmt::Throw { .. } | Stmt::Break(..) | Stmt::Continue(..) => At::Gone,
            Stmt::Block(b, _) | Stmt::Using { body: b, .. } => self.seq(b, at),
            Stmt::If {
                then_block,
                else_block,
                ..
            } => {
                let t = self.seq(then_block, at);
                let e = match else_block {
                    Some(e) => self.seq(e, at),
                    None => at,
                };
                join(t, e)
            }
            // A loop body may run zero times: walked for its `return`s, never counted.
            Stmt::For { body, .. } | Stmt::While { body, .. } | Stmt::CFor { body, .. } => {
                self.seq(body, at);
                at
            }
            Stmt::Try {
                body,
                catches,
                finally_block,
                ..
            } => {
                let mut out = self.seq(body, at);
                for c in catches {
                    out = join(out, self.seq(&c.body, at));
                }
                match finally_block {
                    Some(f) if self.seq(f, at) == At::Forwarded => At::Forwarded,
                    _ => out,
                }
            }
            _ => at,
        }
    }
}

impl Checker {
    /// Refuse a forwarding constructor of `type_name` that can return without forwarding.
    pub(in crate::checker) fn check_ctor_forward_path(
        &mut self,
        type_name: &str,
        members: &[crate::ast::ClassMember],
    ) {
        for m in members {
            let crate::ast::ClassMember::Constructor { body, span, .. } = m else {
                continue;
            };
            if !body_forwards(body) {
                continue;
            }
            let mut w = Walk { early: false };
            let end = w.seq(body, At::NotYet);
            if w.early || end == At::NotYet {
                let class = type_name.rsplit('.').next().unwrap_or(type_name);
                self.err_coded(
                    *span,
                    format!(
                        "the constructor of `{class}` forwards with `parent.constructor(…)`, but can \
                         return without reaching it; the parent's fields would never be set"
                    ),
                    "E-PARENT-CTOR-PATH",
                    Some(
                        "reach `parent.constructor(…)` on every path: in both arms of an `if`, \
                         not only in a loop, and before any `return`"
                            .into(),
                    ),
                );
            }
        }
    }
}
