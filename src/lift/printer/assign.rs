//! An assignment as the lift prints it: `t = v`, or the compound form a lift chose (`t op= e`,
//! `t++`, `t--`) for a place that runs code (DEC-643, LIFT-COMPOUND-TARGET-TWICE).

use super::exprs::binary_op;
use super::*;
use crate::ast::CompoundOp;

impl Printer {
    /// One assignment without its `;`: `t = v`, or the compound form a lift chose (`t op= e`,
    /// `t++`, `t--`, LIFT-COMPOUND-TARGET-TWICE), whose right operand is the desugar's.
    pub(super) fn assign_text(
        &self,
        target: &Expr,
        value: &Expr,
        compound: Option<CompoundOp>,
    ) -> Result<String, String> {
        let t = self.expr(target)?;
        Ok(match (compound, value) {
            (Some(CompoundOp::Inc), _) => format!("{t}++"),
            (Some(CompoundOp::Dec), _) => format!("{t}--"),
            (Some(CompoundOp::Op(op)), Expr::Binary { op: b, rhs, .. }) if *b == op => {
                format!("{t} {}= {}", binary_op(op), self.expr(rhs)?)
            }
            _ => format!("{t} = {}", self.expr(value)?),
        })
    }
}
