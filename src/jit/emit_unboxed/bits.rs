//! The bit operations of `int`: `&`, `|`, `^`, `~`, `<<` and `>>`. The rules are those of the kernels
//! `value::int_shl` and `value::int_shr`: a negative count faults, and a count of 64 or more gives 0 to
//! the left and the sign to the right, where the machine would take the count modulo 64.

use super::*;

/// `Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr`. `count` is the shift count when the op before is
/// its constant and nothing jumps in between.
pub(super) fn arm_bits(
    b: &mut FunctionBuilder,
    ec: &Ec,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    op: &Op,
    count: Option<i64>,
) -> Result<(), JitError> {
    let (bv, _) = ub_pop(b, vars, fvars, kinds)?;
    let (av, _) = ub_pop(b, vars, fvars, kinds)?;
    let res = match op {
        Op::BitAnd => b.ins().band(av, bv),
        Op::BitOr => b.ins().bor(av, bv),
        Op::BitXor => b.ins().bxor(av, bv),
        Op::Shl | Op::Shr => shift(b, ec, av, bv, matches!(op, Op::Shl), count),
        other => {
            return Err(JitError::Codegen(format!(
                "unboxed: {other:?} is not a bit operation"
            )))
        }
    };
    ub_push(b, vars, fvars, kinds, res, Kind::Int)
}

/// `Op::BitNot`.
pub(super) fn arm_bit_not(
    b: &mut FunctionBuilder,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
) -> Result<(), JitError> {
    let (av, _) = ub_pop(b, vars, fvars, kinds)?;
    let res = b.ins().bnot(av);
    ub_push(b, vars, fvars, kinds, res, Kind::Int)
}

fn shift(
    b: &mut FunctionBuilder,
    ec: &Ec,
    v: ClValue,
    by: ClValue,
    left: bool,
    count: Option<i64>,
) -> ClValue {
    match count {
        Some(n) if (0..64).contains(&n) => {
            return if left {
                b.ins().ishl(v, by)
            } else {
                b.ins().sshr(v, by)
            };
        }
        // 64 or more, known here.
        Some(n) if n >= 64 => {
            return if left {
                b.ins().iconst(types::I64, 0)
            } else {
                b.ins().sshr_imm_u(v, 63)
            };
        }
        // A negative constant takes the way of a count that is not known, and faults.
        _ => {}
    }
    let negative = b.ins().icmp_imm_s(IntCC::SignedLessThan, by, 0);
    ec.fault_if(b, negative, 5);
    if left {
        let zero = b.ins().iconst(types::I64, 0);
        let small = b.ins().icmp_imm_s(IntCC::SignedLessThan, by, 64);
        let shifted = b.ins().ishl(v, by);
        b.ins().select(small, shifted, zero)
    } else {
        let most = b.ins().iconst(types::I64, 63);
        let by = b.ins().umin(by, most);
        b.ins().sshr(v, by)
    }
}
