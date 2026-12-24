//! A PHP compound assignment (`$p op= e`, `$p++`, `$p--`) evaluates its place once (DEC-643;
//! LIFT-COMPOUND-TARGET-TWICE). Phorj's compound form does too (`ast::lower_compound`), so a place
//! that runs code is lifted to that form; a plain place keeps the desugar `p = p op e` the drafts
//! have always carried. `/=`, which the lifter turns into a float division of a cast operand, has
//! no compound form that keeps that meaning: over a place that runs code it is refused, because the
//! desugar would run that code twice.

use super::*;
use crate::ast::CompoundOp;

/// Whether evaluating `place` can run code (a call, a `new`, an assignment, …): only variables,
/// literals, constants, static properties, and member or index accesses over those are plain.
pub(super) fn runs_code(place: &php::PhpExpr) -> bool {
    use php::PhpExpr as P;
    match place {
        P::Var(_)
        | P::Int(_)
        | P::Float(_)
        | P::Str(_)
        | P::Bool(_)
        | P::Null
        | P::Name(_)
        | P::ClassConst { .. }
        | P::StaticProp { .. } => false,
        P::Member { recv, .. } => runs_code(recv),
        P::Index { base, index } => runs_code(base) || runs_code(index),
        P::Unary { expr, .. } => runs_code(expr),
        P::Binary { left, right, .. } => runs_code(left) || runs_code(right),
        _ => true,
    }
}

/// The phorj compound form of `op`, when phorj has one that keeps the lifter's meaning.
fn compound_form(op: php::PhpBinOp) -> Option<BinaryOp> {
    use php::PhpBinOp as P;
    match op {
        P::Add | P::Concat => Some(BinaryOp::Add),
        P::Sub => Some(BinaryOp::Sub),
        P::Mul => Some(BinaryOp::Mul),
        P::Rem => Some(BinaryOp::Rem),
        P::Coalesce => Some(BinaryOp::Coalesce),
        _ => None,
    }
}

/// `target op= value`.
pub(super) fn lift_compound_assign(
    target: &php::PhpExpr,
    op: php::PhpBinOp,
    value: &php::PhpExpr,
) -> Result<Stmt, String> {
    let calls = runs_code(target);
    let compound = match (calls, compound_form(op)) {
        (false, _) => None,
        (true, Some(b)) => Some(CompoundOp::Op(b)),
        (true, None) => return Err(
            "lift: a `/=` whose place calls code would run that code twice (the lift divides a \
                 float cast of the place); bind the index or receiver to a variable first"
                .into(),
        ),
    };
    // `x op= e` → `x = x op e`; `x /= e` is float division (row 5g, DEC-523/529).
    let t = lift_expr(target)?;
    let value = if op == php::PhpBinOp::Div {
        float_division(target, t, value, lift_expr(value)?)
    } else if op == php::PhpBinOp::Concat {
        // `.=` makes text of what it adds (DEC-511), and `+` on two strings adds in place.
        Expr::Binary {
            op: BinaryOp::Add,
            lhs: Box::new(t),
            rhs: Box::new(super::decls::statements::text_of(value)?),
            span: SP,
        }
    } else {
        Expr::Binary {
            op: lift_binop(op)?,
            lhs: Box::new(t),
            rhs: Box::new(lift_expr(value)?),
            span: SP,
        }
    };
    Ok(Stmt::Assign {
        target: lift_expr(target)?,
        value,
        compound,
        span: SP,
    })
}

/// `target++` / `target--` → `target = target +/- 1`, in the compound form when the place runs code.
pub(super) fn lift_inc_dec(target: &php::PhpExpr, inc: bool) -> Result<Stmt, String> {
    let compound = runs_code(target).then_some(if inc {
        CompoundOp::Inc
    } else {
        CompoundOp::Dec
    });
    let t = lift_expr(target)?;
    Ok(Stmt::Assign {
        target: lift_expr(target)?,
        value: Expr::Binary {
            op: if inc { BinaryOp::Add } else { BinaryOp::Sub },
            lhs: Box::new(t),
            rhs: Box::new(Expr::Int(1, SP)),
            span: SP,
        },
        compound,
        span: SP,
    })
}
