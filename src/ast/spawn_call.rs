//! How `spawn <call>` splits: what the spawning task runs now, and what the task runs later.
//!
//! The receiver (or the called value) and the arguments are the OPERANDS: the spawning task evaluates
//! them, in the order they are written. What is left is the same call over their values, each named
//! [`spawn_operand`]`(i)`; the task runs that. Both engines take this one split, so they defer the same
//! part of every form of call (SPAWN-METHOD-RUNS-INLINE).

use super::*;

/// The two halves of a spawned call.
pub struct SpawnSplit<'e> {
    /// What the spawning task evaluates, in order.
    pub operands: Vec<&'e Expr>,
    /// The call over the operands' values, which the task runs.
    pub call: Expr,
    /// Operand 0 is the receiver of a `?.` call: when it is `null` nothing else runs, and the task
    /// ends with `null`.
    pub null_skips: bool,
    /// The call is `parent.m(…)`: the task needs the spawning method's `this` and class.
    pub needs_this: bool,
}

/// The name operand `i` has inside the deferred call. No source name can hold a `$`.
pub fn spawn_operand(i: usize) -> String {
    format!("$spawn{i}")
}

/// Split the call of a `spawn`. `is_function` and `is_value` tell what a bare name is in the spawning
/// scope: a free function (which wins, as in a call), or a local or `match` binding. A name that is
/// neither heads a static call, a native or an enum, and stays in the call. `None` when the front end
/// already turned the call into something else, which has nothing left to defer.
pub fn split_spawn<'e>(
    call: &'e Expr,
    is_function: &dyn Fn(&str) -> bool,
    is_value: &dyn Fn(&str) -> bool,
) -> Option<SpawnSplit<'e>> {
    if let Expr::ParentCall {
        ancestor,
        method,
        args,
        span,
    } = call
    {
        let mut split = SpawnSplit::new(*span);
        split.needs_this = true;
        split.call = Expr::ParentCall {
            ancestor: ancestor.clone(),
            method: method.clone(),
            args: split.args(args, *span),
            span: *span,
        };
        return Some(split);
    }
    let Expr::Call {
        callee,
        args,
        type_args,
        span,
    } = call
    else {
        return None;
    };
    let mut split = SpawnSplit::new(*span);
    let callee = if let Expr::Member {
        object,
        name,
        safe,
        sep,
        span,
    } = &**callee
    {
        split.null_skips = *safe;
        let heads_a_name = !*safe && matches!(&**object, Expr::Ident(q, _) if !is_value(q));
        let object = if heads_a_name {
            (**object).clone()
        } else {
            split.operand(object, *span)
        };
        Expr::Member {
            object: Box::new(object),
            name: name.clone(),
            safe: *safe,
            sep: *sep,
            span: *span,
        }
    } else if matches!(&**callee, Expr::Ident(name, _) if is_function(name) || !is_value(name)) {
        (**callee).clone()
    } else {
        split.operand(callee, *span)
    };
    split.call = Expr::Call {
        callee: Box::new(callee),
        args: split.args(args, *span),
        type_args: type_args.clone(),
        span: *span,
    };
    Some(split)
}

impl<'e> SpawnSplit<'e> {
    fn new(span: Span) -> Self {
        SpawnSplit {
            operands: Vec::new(),
            call: Expr::Null(span),
            null_skips: false,
            needs_this: false,
        }
    }

    /// Take `e` as the next operand and give the name that stands for it.
    fn operand(&mut self, e: &'e Expr, span: Span) -> Expr {
        self.operands.push(e);
        Expr::Ident(spawn_operand(self.operands.len() - 1), span)
    }

    /// Take the arguments as written, and list their names by parameter (DEC-643).
    fn args(&mut self, args: &'e [Expr], span: Span) -> Vec<Expr> {
        let names = args
            .iter()
            .map(|a| self.operand(arg_value(a), span))
            .collect();
        into_slot_order(args, names)
    }
}
