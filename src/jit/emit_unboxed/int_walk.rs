//! A walk over a list of integers in any of its forms: the one place that knows how each lies in memory.

use super::*;

/// Where a walk starts and ends, how many elements it has and the bytes from one to the next. An element is
/// the `i64` at the address.
#[derive(Clone, Copy)]
pub(super) struct IntWalk {
    pub(super) first: ClValue,
    pub(super) end: ClValue,
    pub(super) count: ClValue,
    pub(super) step: ClValue,
}

/// The walk of the list `list`, whose storage must stay as it is until the walk ends.
pub(super) fn int_walk(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    list: ClValue,
) -> IntWalk {
    let walk = b.create_block();
    for _ in 0..4 {
        b.append_block_param(walk, types::I64);
    }
    let (flat, other) = (b.create_block(), b.create_block());
    let (record, boxed) = (b.create_block(), b.create_block());
    let is_flat = b.ins().band_imm_s(list, UB_TAG_FLAT);
    b.ins().brif(is_flat, flat, &[], other, &[]);
    // Flat: a slot per element, the value in its first word.
    b.switch_to_block(flat);
    let slots = b.ins().load(types::I64, ec.stable, ec.ctx, 0);
    let base = b.ins().band_imm_s(list, UB_IDX_MASK);
    let base = b.ins().ishl_imm_s(base, 6);
    let first = b.ins().iadd(slots, base);
    let count = b.ins().ushr_imm_s(list, 40);
    let count = b.ins().band_imm_s(count, 0xFFFFF);
    let bytes = b.ins().ishl_imm_s(count, 6);
    let end = b.ins().iadd(first, bytes);
    let step = b.ins().iconst(types::I64, UB_SLOT_SIZE as i64);
    b.ins()
        .jump(walk, &[first.into(), end.into(), count.into(), step.into()]);
    b.switch_to_block(other);
    let is_record = b.ins().band_imm_s(list, UB_TAG_ACL);
    b.ins().brif(is_record, record, &[], boxed, &[]);
    // A record: consecutive words.
    b.switch_to_block(record);
    let table = b.ins().load(types::I64, ec.stable, ec.ctx, 40);
    let idx = b.ins().band_imm_s(list, UB_IDX_MASK);
    let at = b.ins().imul_imm_s(idx, 24);
    let rec = b.ins().iadd(table, at);
    let first = b.ins().load(types::I64, MemFlagsData::new(), rec, 0);
    let bytes = b.ins().load(types::I64, MemFlagsData::new(), rec, 8);
    let end = b.ins().iadd(first, bytes);
    let count = b.ins().ushr_imm_s(bytes, 3);
    let step = b.ins().iconst(types::I64, 8);
    b.ins()
        .jump(walk, &[first.into(), end.into(), count.into(), step.into()]);
    // Boxed: the integer inside each `Value`.
    b.switch_to_block(boxed);
    let call = b.ins().call(h.int_walk, &[ec.ctx, list]);
    let (first, end) = (b.inst_results(call)[0], b.inst_results(call)[1]);
    let none = b.ins().icmp_imm_s(IntCC::Equal, first, 0);
    ec.fault_if(b, none, 5);
    let bytes = b.ins().isub(end, first);
    let step = b.ins().iconst(types::I64, BOXED_STEP);
    let count = b.ins().udiv(bytes, step);
    b.ins()
        .jump(walk, &[first.into(), end.into(), count.into(), step.into()]);
    b.switch_to_block(walk);
    let [first, end, count, step] = *b.block_params(walk) else {
        unreachable!("four parameters were appended")
    };
    IntWalk {
        first,
        end,
        count,
        step,
    }
}

/// `Op::IterElems` and the `Const(0)` after it, on a list of integers: the end of the walk and its cursor.
/// The other ops of a `for` then cost one instruction each: `Len` none, `Lt` a compare, `Index` a load,
/// `j + 1` an add of the step, which lies in the tag cell beside the cursor. Nothing writes the list while it
/// is walked (`collect_unboxed`, `analyze/borrows.rs`).
pub(super) fn arm_iter_ptr_init(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    evars: &[Variable],
    kinds: &mut Vec<Kind>,
) -> Result<(), JitError> {
    let (list, kind) = ub_pop(b, vars, fvars, kinds)?;
    if kind != Kind::IntList(Own::Borrowed) {
        return Err(JitError::Unsupported(format!(
            "unboxed iter-ptr init operand kind {kind:?}"
        )));
    }
    let walk = int_walk(b, ec, h, list);
    ub_push(b, vars, fvars, kinds, walk.end, Kind::IterEnd)?;
    b.def_var(evars[kinds.len()], walk.step);
    ub_push(b, vars, fvars, kinds, walk.first, Kind::IterPtr)
}
