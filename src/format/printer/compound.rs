//! A compound assignment prints as written (`Stmt::Assign::compound`): `x op= e`, `x++`, `x--`.
//! The parser keeps the desugar `x = x op e` in `value`; the right operand `e` of that binary is
//! the text written after `op=`.

use super::atoms::binary_op;
use crate::ast::{CompoundOp, Expr};

/// The operator text after the target and the operand to print after it, or `None` to print the
/// statement as a plain `target = value` (no compound form, or a desugar some pass replaced).
pub(super) fn compound_parts(
    compound: Option<CompoundOp>,
    value: &Expr,
) -> Option<(String, Option<&Expr>)> {
    match (compound?, value) {
        (CompoundOp::Inc, _) => Some(("++".into(), None)),
        (CompoundOp::Dec, _) => Some(("--".into(), None)),
        (CompoundOp::Op(op), Expr::Binary { op: b, rhs, .. }) if *b == op => {
            Some((format!(" {}= ", binary_op(op)), Some(&**rhs)))
        }
        (CompoundOp::Op(_), _) => None,
    }
}

impl super::Printer<'_> {
    /// One assignment on one line, without its `;`: `t = v`, `t op= e`, `t++` or `t--`.
    pub(super) fn inline_assign(
        &self,
        target: &Expr,
        value: &Expr,
        compound: Option<CompoundOp>,
    ) -> Result<String, String> {
        let t = self.expr(target)?;
        Ok(match compound_parts(compound, value) {
            Some((op, Some(rhs))) => format!("{t}{op}{}", self.expr(rhs)?),
            Some((op, None)) => format!("{t}{op}"),
            None => format!("{t} = {}", self.expr(value)?),
        })
    }
}
