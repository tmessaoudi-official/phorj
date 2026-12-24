//! The walk that records where a function body writes and reads each variable. Total over the PHP AST
//! (Invariant 3): a variant it skipped would be a write or a read nobody saw.

use super::*;

/// Every sighting in `body`, the names in the order they are first seen, and the names a closure inside cannot
/// have declared for it either.
pub(super) fn sightings_in(
    body: &[php::PhpStmt],
    params: &[String],
) -> (Sightings, Vec<String>, Vec<String>) {
    let (mut sightings, mut order) = (HashMap::new(), Vec::new());
    let mut ctx = Ctx {
        path: Vec::new(),
        next_block: 0,
        bound: params.to_vec(),
        blocked: Vec::new(),
    };
    walk_block(body, &mut ctx, &mut sightings, &mut order);
    (sightings, order, ctx.blocked)
}

struct Ctx {
    path: Vec<Block>,
    next_block: usize,
    /// Names bound by a construct rather than an assignment (params, `foreach` bindings, `catch`
    /// vars). Never hoisted: the binding already declares them.
    bound: Vec<String>,
    /// What a closure of the body could not have declared.
    blocked: Vec<String>,
}

impl Ctx {
    /// Record a sighting at the current position.
    fn see(
        &self,
        name: &str,
        (literal_write, kind): (Option<php::PhpExpr>, Option<Kind>),
        (is_write, reads): (bool, bool),
        sightings: &mut Sightings,
        order: &mut Vec<String>,
    ) {
        if self.bound.iter().any(|b| b == name) {
            return;
        }
        let entry = sightings.entry(name.to_string()).or_default();
        if entry.is_empty() {
            order.push(name.to_string());
        }
        entry.push(Sighting {
            literal_write,
            kind,
            is_write,
            reads,
            joined: false,
            path: self.path.clone(),
        });
    }

    /// Note the end of `s`, every way through which wrote some variables.
    fn join(&self, s: &php::PhpStmt, sightings: &mut Sightings) {
        for name in definite::written(std::slice::from_ref(s)).unwrap_or_default() {
            if let Some(seen) = sightings
                .get_mut(&name)
                .filter(|_| !self.bound.contains(&name))
            {
                seen.push(Sighting {
                    literal_write: None,
                    kind: None,
                    is_write: true,
                    reads: false,
                    joined: true,
                    path: self.path.clone(),
                });
            }
        }
    }
}

/// Descend into a nested block, marking whether it always executes.
fn nested(ctx: &mut Ctx, always: bool, f: &mut impl FnMut(&mut Ctx)) {
    let id = ctx.next_block;
    ctx.next_block += 1;
    ctx.path.push((id, always));
    f(ctx);
    ctx.path.pop();
}

/// True for a condition phorj can prove always holds — a literal `true`. Anything else is treated as
/// conditional, deliberately: guessing wrong here is the unsound direction.
fn is_literal_true(cond: &php::PhpExpr) -> bool {
    matches!(cond, php::PhpExpr::Bool(true))
}

/// A value for the declaration at the top of the function, of the type the right-hand side has: a plain literal,
/// or `""` for a text put together at run time (each way to a read writes the variable first). Anything else (a
/// call, `new`, another variable) has a type nothing here says.
fn literal_rhs(e: &php::PhpExpr) -> Option<php::PhpExpr> {
    // A `@var` above the assignment (row 5d) wraps the literal; a scalar literal carries no shape, so
    // the hoisted declaration loses nothing by taking the bare value. The hoist path never calls
    // `declare_local_type`, so a SHAPED value must never become hoistable here.
    if let php::PhpExpr::Declared { value, .. } = e {
        return literal_rhs(value);
    }
    if let php::PhpExpr::Unary {
        op: php::PhpUnOp::Neg,
        expr,
    } = e
    {
        let number = matches!(**expr, php::PhpExpr::Int(_) | php::PhpExpr::Float(_));
        return number.then(|| e.clone());
    }
    let text = matches!(
        e,
        php::PhpExpr::Interp(_)
            | php::PhpExpr::Binary {
                op: php::PhpBinOp::Concat,
                ..
            }
    );
    if text {
        return Some(php::PhpExpr::Str(String::new()));
    }
    matches!(
        e,
        php::PhpExpr::Int(_)
            | php::PhpExpr::Float(_)
            | php::PhpExpr::Str(_)
            | php::PhpExpr::Bool(_)
    )
    .then(|| e.clone())
}

fn kind_of(e: &php::PhpExpr) -> Option<Kind> {
    use php::{PhpBinOp as B, PhpExpr as E, PhpUnOp as U};
    Some(match e {
        E::Declared { value, .. } => return kind_of(value),
        E::Unary { op: U::Neg, expr } => return kind_of(expr),
        E::Int(_) => Kind::Int,
        E::Float(_) | E::Binary { op: B::Div, .. } => Kind::Float,
        E::Str(_) | E::Interp(_) | E::Binary { op: B::Concat, .. } => Kind::Text,
        E::Bool(_) => Kind::Bool,
        E::Null => Kind::Null,
        _ => return None,
    })
}

fn walk_block(
    stmts: &[php::PhpStmt],
    ctx: &mut Ctx,
    sightings: &mut Sightings,
    order: &mut Vec<String>,
) {
    for s in stmts {
        walk_stmt(s, ctx, sightings, order);
    }
}

fn walk_stmt(s: &php::PhpStmt, ctx: &mut Ctx, sightings: &mut Sightings, order: &mut Vec<String>) {
    use php::PhpStmt as S;
    match s {
        // It lifts to an `if` (`ternary_stmt`).
        S::Expr(php::PhpExpr::Ternary {
            cond,
            then: Some(then),
            els,
        }) => {
            walk_expr(cond, ctx, sightings, order);
            for arm in [then, els] {
                nested(ctx, false, &mut |c| walk_expr(arm, c, sightings, order));
            }
        }
        S::Return(Some(e)) | S::Throw(e) | S::Expr(e) => walk_expr(e, ctx, sightings, order),
        S::Return(None) | S::Break | S::Continue => {}
        S::Echo(es) => {
            for e in es {
                walk_expr(e, ctx, sightings, order);
            }
        }
        S::Block(b) => nested(ctx, true, &mut |c| walk_block(b, c, sightings, order)),
        S::If {
            cond,
            then,
            elifs,
            els,
        } => {
            walk_expr(cond, ctx, sightings, order);
            // A literal-true `if` with no other arm is the one conditional shape that always runs.
            let always = is_literal_true(cond) && elifs.is_empty() && els.is_none();
            nested(ctx, always, &mut |c| walk_block(then, c, sightings, order));
            for (c_expr, body) in elifs {
                walk_expr(c_expr, ctx, sightings, order);
                nested(ctx, false, &mut |c| walk_block(body, c, sightings, order));
            }
            if let Some(body) = els {
                nested(ctx, false, &mut |c| walk_block(body, c, sightings, order));
            }
            ctx.join(s, sightings);
        }
        S::While { cond, body } => {
            walk_expr(cond, ctx, sightings, order);
            nested(ctx, false, &mut |c| walk_block(body, c, sightings, order));
        }
        S::For {
            init,
            cond,
            step,
            body,
        } => {
            // The clauses share a scope of their own; the first one always runs.
            nested(ctx, true, &mut |c| {
                for e in [init, cond, step].into_iter().flatten() {
                    walk_expr(e, c, sightings, order);
                }
                nested(c, false, &mut |c| walk_block(body, c, sightings, order));
            });
        }
        S::Foreach {
            array,
            key,
            value,
            body,
        } => {
            walk_expr(array, ctx, sightings, order);
            // The loop bindings are declared BY the `foreach`, so they must never be hoisted.
            let restore = ctx.bound.clone();
            match value {
                php::PhpForeachValue::Var(v) => ctx.bound.push(v.clone()),
                php::PhpForeachValue::Tuple(bs) => ctx.bound.extend(bs.iter().cloned()),
            }
            if let Some(k) = key {
                ctx.bound.push(k.clone());
            }
            nested(ctx, false, &mut |c| walk_block(body, c, sightings, order));
            ctx.bound = restore;
        }
        S::Try {
            body,
            catches,
            finally_block,
        } => {
            // A `try` body can throw part-way through, so nothing inside it is unconditional.
            nested(ctx, false, &mut |c| walk_block(body, c, sightings, order));
            for cat in catches {
                let restore = ctx.bound.clone();
                if let Some(v) = &cat.var {
                    ctx.bound.push(v.clone());
                }
                nested(ctx, false, &mut |c| {
                    walk_block(&cat.body, c, sightings, order)
                });
                ctx.bound = restore;
            }
            if let Some(body) = finally_block {
                nested(ctx, false, &mut |c| walk_block(body, c, sightings, order));
            }
            ctx.join(s, sightings);
        }
    }
}

fn walk_expr(e: &php::PhpExpr, ctx: &mut Ctx, sightings: &mut Sightings, order: &mut Vec<String>) {
    use php::PhpExpr as E;
    match e {
        // A plain `$x = <rhs>` is the only WRITE shape that can seed a declaration. The rhs is walked
        // FIRST so `$b = $b + 1` records the read before the write (source order within the statement).
        E::Assign { target, value } => {
            walk_expr(value, ctx, sightings, order);
            if let E::Var(name) = target.as_ref() {
                let written = (literal_rhs(value), kind_of(value));
                ctx.see(name, written, (true, false), sightings, order);
            } else {
                walk_expr(target, ctx, sightings, order);
            }
        }
        // `$x += 1` / `$x++` READ before they write, so they can never be a variable's first sighting
        // in a way that makes hoisting safe — recorded as a write with no literal.
        E::CompoundAssign { target, value, .. } => {
            walk_expr(value, ctx, sightings, order);
            if let E::Var(name) = target.as_ref() {
                ctx.see(name, (None, None), (true, true), sightings, order);
            } else {
                walk_expr(target, ctx, sightings, order);
            }
        }
        E::IncDec { target, .. } => {
            if let E::Var(name) = target.as_ref() {
                ctx.see(name, (None, None), (true, true), sightings, order);
            } else {
                walk_expr(target, ctx, sightings, order);
            }
        }
        E::Var(name) => ctx.see(name, (None, None), (false, true), sightings, order),
        // A named argument is a wrapper: its VALUE is an ordinary expression and can read a variable
        // (`f(limit: $n)`), so the walk must descend. Named args only reach a function BODY once the
        // expression parser admits them (attribute arg lists are outside every body) — recursing now
        // means that slice cannot silently skip a sighting and mis-hoist.
        E::NamedArg { value, .. } | E::Spread(value) => walk_expr(value, ctx, sightings, order),
        // An arrow closure captures by value: its body READS enclosing locals (walk them) and its
        // parameters are its own (never a hoist candidate for the enclosing function).
        E::Closure { params, body, .. } => {
            let outer = ctx.bound.clone();
            ctx.bound.extend(params.iter().map(|p| p.name.clone()));
            walk_expr(body, ctx, sightings, order);
            ctx.bound = outer;
        }
        // A destructure WRITES each binder and READS its initializer. Recorded as writes with no
        // literal, so a binder can never look like a hoistable constant.
        E::Destructure { binders, value } => {
            walk_expr(value, ctx, sightings, order);
            for b in binders {
                ctx.see(b, (None, None), (true, false), sightings, order);
            }
        }
        // A block closure's variables are its own, planned when it is lifted; one it reads before any write
        // of its own is captured, so that is a read here.
        E::BlockClosure { params, body, .. } => {
            let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
            // One walk: closures nest, and a second one here would double the work at each level.
            let (inner, seen, blocked) = sightings_in(body, &names);
            for name in seen.iter().filter(|n| !inner[*n][0].is_write) {
                ctx.see(name, (None, None), (false, true), sightings, order);
            }
            ctx.blocked.extend(planned(&inner, seen, blocked).blocked);
        }
        E::Int(_)
        | E::Float(_)
        | E::Str(_)
        | E::Bool(_)
        | E::Null
        | E::Name(_)
        | E::CallableRef(_) => {}
        E::Interp(parts) => {
            for p in parts {
                if let php::PhpStrPart::Expr(inner) = p {
                    walk_expr(inner, ctx, sightings, order);
                }
            }
        }
        E::Array(elems) => {
            for el in elems {
                if let Some(k) = &el.key {
                    walk_expr(k, ctx, sightings, order);
                }
                walk_expr(&el.value, ctx, sightings, order);
            }
        }
        E::Unary { expr, .. } => walk_expr(expr, ctx, sightings, order),
        E::Binary { left, right, .. } => {
            walk_expr(left, ctx, sightings, order);
            walk_expr(right, ctx, sightings, order);
        }
        E::InstanceOf { value, .. } => walk_expr(value, ctx, sightings, order),
        E::Throw(value) => walk_expr(value, ctx, sightings, order),
        E::Ternary { cond, then, els } => {
            walk_expr(cond, ctx, sightings, order);
            if let Some(t) = then {
                walk_expr(t, ctx, sightings, order);
            }
            walk_expr(els, ctx, sightings, order);
        }
        E::Call { callee, args } => {
            walk_expr(callee, ctx, sightings, order);
            for a in args {
                walk_expr(a, ctx, sightings, order);
            }
        }
        E::New { args, .. } => {
            for a in args {
                walk_expr(a, ctx, sightings, order);
            }
        }
        E::MethodCall { recv, args, .. } => {
            walk_expr(recv, ctx, sightings, order);
            for a in args {
                walk_expr(a, ctx, sightings, order);
            }
        }
        E::Member { recv, .. } => walk_expr(recv, ctx, sightings, order),
        E::StaticCall { args, .. } => {
            for a in args {
                walk_expr(a, ctx, sightings, order);
            }
        }
        E::EmptyColl(_) => {}
        E::AppendSlot(inner) | E::Cast { value: inner, .. } | E::Declared { value: inner, .. } => {
            walk_expr(inner, ctx, sightings, order);
        }
        E::Index { base, index } => {
            walk_expr(base, ctx, sightings, order);
            walk_expr(index, ctx, sightings, order);
        }
        E::Match { subject, arms } => {
            walk_expr(subject, ctx, sightings, order);
            for arm in arms {
                for c in arm.conds.iter().flatten() {
                    walk_expr(c, ctx, sightings, order);
                }
                walk_expr(&arm.body, ctx, sightings, order);
            }
        }
        E::ClassConst { .. } | E::StaticProp { .. } => {}
    }
}
