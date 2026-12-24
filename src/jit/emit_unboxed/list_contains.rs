//! `Core.List.contains` unboxed vertical — split out of the grandfathered `verticals.rs`
//! (Invariant 13). Future flat-int-list membership/scan verticals belong here beside it.

use super::*;

/// `Core.List.contains(xs, needle)` — the listcontains vertical: an inline LINEAR scan of the flat
/// int block (`count<<40 | base`, 64-byte slot stride — the same element layout `arm_index_int_list`
/// reads) or of a list record (consecutive words), byte-identical to the interpreter's
/// `list_contains` over `Vec<Value::Int>`. A HIT yields `1` (true), an exhausted scan a clean `0`
/// (false), never a fault. A boxed int list — which, unlike an always-flat `IntSet`, CAN occur —
/// punts to a code-5 VM redo (byte-identical).
pub(super) fn arm_listcontains(
    b: &mut FunctionBuilder,
    ec: &Ec,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
) -> Result<(), JitError> {
    let (needle, nk) = ub_pop(b, vars, fvars, kinds)?;
    let (lv, lk) = ub_pop(b, vars, fvars, kinds)?;
    if nk != Kind::Int || !matches!(lk, Kind::IntList(_)) {
        return Err(JitError::Unsupported(format!(
            "unboxed List.contains operand kinds ({lk:?}, {nk:?})"
        )));
    }
    let merge = b.create_block();
    b.append_block_param(merge, types::I64); // 1 = present, 0 = absent
    let walk = b.create_block(); // first element, end, bytes per element
    for _ in 0..3 {
        b.append_block_param(walk, types::I64);
    }
    let (flat_blk, other_blk) = (b.create_block(), b.create_block());
    let (record_blk, slow_blk) = (b.create_block(), b.create_block());
    let flat_bit = b.ins().band_imm_s(lv, UB_TAG_FLAT);
    b.ins().brif(flat_bit, flat_blk, &[], other_blk, &[]);
    // A flat list: `cnt` slots from `buf[base * 64]`, the value in each slot's first word.
    b.switch_to_block(flat_blk);
    let buf = b.ins().load(types::I64, ec.stable, ec.ctx, 0);
    let base = b.ins().band_imm_s(lv, UB_IDX_MASK);
    let cnt_raw = b.ins().ushr_imm_s(lv, 40);
    let cnt = b.ins().band_imm_s(cnt_raw, 0xFFFFF);
    let first = b.ins().ishl_imm_s(base, 6);
    let first = b.ins().iadd(buf, first);
    let bytes = b.ins().ishl_imm_s(cnt, 6);
    let end = b.ins().iadd(first, bytes);
    let stride = b.ins().iconst(types::I64, UB_SLOT_SIZE as i64);
    b.ins()
        .jump(walk, &[first.into(), end.into(), stride.into()]);
    // A record: consecutive words.
    b.switch_to_block(other_blk);
    let record_bit = b.ins().band_imm_s(lv, UB_TAG_ACL);
    b.ins().brif(record_bit, record_blk, &[], slow_blk, &[]);
    b.switch_to_block(record_blk);
    let table = b.ins().load(types::I64, ec.stable, ec.ctx, 40);
    let idx = b.ins().band_imm_s(lv, UB_IDX_MASK);
    let at = b.ins().imul_imm_s(idx, 24);
    let rec = b.ins().iadd(table, at);
    let first = b.ins().load(types::I64, MemFlagsData::new(), rec, 0);
    let bytes = b.ins().load(types::I64, MemFlagsData::new(), rec, 8);
    let end = b.ins().iadd(first, bytes);
    let stride = b.ins().iconst(types::I64, 8);
    b.ins()
        .jump(walk, &[first.into(), end.into(), stride.into()]);
    // The walk, tested at the bottom: a load, a compare and an add per element.
    b.switch_to_block(walk);
    let [first, end, stride] = *b.block_params(walk) else {
        unreachable!("three parameters were appended")
    };
    let body = b.create_block();
    b.append_block_param(body, types::I64);
    let step = b.create_block();
    let absent = b.ins().iconst(types::I64, 0);
    let present = b.ins().iconst(types::I64, 1);
    let any = b.ins().icmp(IntCC::NotEqual, first, end);
    b.ins()
        .brif(any, body, &[first.into()], merge, &[absent.into()]);
    b.switch_to_block(body);
    let at = b.block_params(body)[0];
    let elem = b.ins().load(types::I64, MemFlagsData::new(), at, 0);
    let hit = b.ins().icmp(IntCC::Equal, elem, needle);
    b.ins().brif(hit, merge, &[present.into()], step, &[]);
    b.switch_to_block(step);
    let next = b.ins().iadd(at, stride);
    let more = b.ins().icmp(IntCC::NotEqual, next, end);
    b.ins()
        .brif(more, body, &[next.into()], merge, &[absent.into()]);
    // SLOW (boxed int list): redo the whole call on the VM byte-identically (code 5).
    b.switch_to_block(slow_blk);
    let always = b.ins().iconst(types::I64, 1);
    ec.fault_if(b, always, 5);
    let unreach = b.ins().iconst(types::I64, 0);
    b.ins().jump(merge, &[unreach.into()]); // unreachable terminator (fault_if diverges)
    b.switch_to_block(merge);
    let res = b.block_params(merge)[0];
    ub_push(b, vars, fvars, kinds, res, Kind::Bool)
}
