//! A compound assignment keeps how it was written (`Stmt::Assign::compound`, DEC-643), beside the
//! `x = x op e` desugar every analysis reads; a plain assignment carries none.

use super::support::*;
use crate::ast::{BinaryOp, CompoundOp};

#[test]
fn a_compound_assignment_records_its_written_form() {
    for (src, want) in [
        ("a[i()] += 1;", CompoundOp::Op(BinaryOp::Add)),
        ("x -= 1;", CompoundOp::Op(BinaryOp::Sub)),
        ("o.f ??= 0;", CompoundOp::Op(BinaryOp::Coalesce)),
        ("a[i()]++;", CompoundOp::Inc),
        ("x--;", CompoundOp::Dec),
    ] {
        match stmt(src) {
            Stmt::Assign { compound, .. } => assert_eq!(compound, Some(want), "{src}"),
            other => panic!("{src}: expected Assign, got {other:?}"),
        }
    }
    assert!(matches!(
        stmt("x = x + 1;"),
        Stmt::Assign { compound: None, .. }
    ));
}
