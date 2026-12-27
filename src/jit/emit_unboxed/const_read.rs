//! Reading a constant map or list by a key: the code of [`crate::jit::const_tables`].

use super::*;

/// Look `key` up in table `t`: the block a hit continues in, whose parameter is the element, and the block
/// a missing key continues in.
fn probe(
    b: &mut FunctionBuilder,
    pool: &ConstPool,
    t: TableRef,
    key: ClValue,
) -> Result<(Block, Block), JitError> {
    let (layout, words) = pool.table(t)?;
    let ty = match t.elem {
        Elem::Float => types::F64,
        _ => types::I64,
    };
    let (hit, miss) = (b.create_block(), b.create_block());
    b.append_block_param(hit, ty);
    let base = b.ins().iconst(types::I64, words);
    let flags = MemFlagsData::trusted().with_readonly(true);
    match layout {
        Layout::Dense { min, len } => {
            let off = b.ins().iadd_imm_s(key, min.wrapping_neg());
            let there = b.ins().icmp_imm_u(IntCC::UnsignedLessThan, off, len);
            let read = b.create_block();
            b.ins().brif(there, read, &[], miss, &[]);
            b.switch_to_block(read);
            let bytes = b.ins().ishl_imm_s(off, 3);
            let addr = b.ins().iadd(base, bytes);
            let v = b.ins().load(ty, flags, addr, 0);
            b.ins().jump(hit, &[v.into()]);
        }
        Layout::Probed { empty, shift } => {
            let (head, read, next) = (b.create_block(), b.create_block(), b.create_block());
            b.append_block_param(head, types::I64);
            let mixed = b.ins().imul_imm_s(key, MIX);
            let first = b.ins().ushr_imm_s(mixed, i64::from(shift));
            // The mark of an unused pair is a key the map has not, so it must not be found in one.
            let unused = b.ins().icmp_imm_s(IntCC::Equal, key, empty);
            b.ins().brif(unused, miss, &[], head, &[first.into()]);
            b.switch_to_block(head);
            let at = b.block_params(head)[0];
            let bytes = b.ins().ishl_imm_s(at, 4);
            let addr = b.ins().iadd(base, bytes);
            let found = b.ins().load(types::I64, flags, addr, 0);
            let same = b.ins().icmp(IntCC::Equal, found, key);
            b.ins().brif(same, read, &[], next, &[]);
            b.switch_to_block(read);
            let v = b.ins().load(ty, flags, addr, 8);
            b.ins().jump(hit, &[v.into()]);
            b.switch_to_block(next);
            let ends = b.ins().icmp_imm_s(IntCC::Equal, found, empty);
            let after = b.ins().iadd_imm_s(at, 1);
            let after = b.ins().band_imm_s(after, (1 << (64 - shift)) - 1);
            b.ins().brif(ends, miss, &[], head, &[after.into()]);
        }
    }
    Ok((hit, miss))
}

/// The [`text_word`] of string `key`, or 0 when it is no constant; the string is consumed.
fn key_word(b: &mut FunctionBuilder, ec: &Ec, h: &UbHelperRefs, key: ClValue, k: Kind) -> ClValue {
    let (slot, known, call, done) = (
        b.create_block(),
        b.create_block(),
        b.create_block(),
        b.create_block(),
    );
    b.append_block_param(done, types::I64);
    let in_slot = b.ins().band_imm_s(key, UB_TAG_SLOT);
    b.ins().brif(in_slot, slot, &[], call, &[]);
    b.switch_to_block(slot);
    let slots = b.ins().load(types::I64, ec.stable, ec.ctx, 0);
    let at = b.ins().band_imm_s(key, UB_IDX_MASK);
    let at = b.ins().ishl_imm_s(at, 6);
    let at = b.ins().iadd(slots, at);
    let flags = MemFlagsData::new();
    let canon = b
        .ins()
        .load(types::I64, flags, at, UB_SLOT_CANON_OFF as i32);
    b.ins().brif(canon, known, &[], call, &[]);
    b.switch_to_block(known);
    if k.is_owned_handle() {
        ec.slot_free_if_owned(b, key);
    }
    b.ins().jump(done, &[canon.into()]);
    b.switch_to_block(call);
    let free = b.ins().iconst(types::I64, i64::from(k.is_owned_handle()));
    let found = b.ins().call(h.text_word, &[ec.ctx, key, free]);
    let found = b.inst_results(found)[0];
    b.ins().jump(done, &[found.into()]);
    b.switch_to_block(done);
    b.block_params(done)[0]
}

/// The code of what [`admit_const_read`] admits.
pub(super) fn emit_const_read(
    b: &mut FunctionBuilder,
    ec: &Ec,
    (vars, fvars): (&[Variable], &[Variable]),
    kinds: &mut Vec<Kind>,
    (pool, h): (&ConstPool, Option<&UbHelperRefs>),
    has: bool,
) -> Result<bool, JitError> {
    let Some(t) = operands(kinds) else {
        return Ok(false);
    };
    let (mut key, k) = ub_pop(b, vars, fvars, kinds)?;
    ub_pop(b, vars, fvars, kinds)?;
    if t.by_text {
        key = key_word(b, ec, ub_ref(h, "constant map")?, key, k);
    }
    let (hit, miss) = probe(b, pool, t, key)?;
    let (v, kind) = if has {
        let done = b.create_block();
        b.append_block_param(done, types::I64);
        for (block, found) in [(miss, 0), (hit, 1)] {
            b.switch_to_block(block);
            let found = b.ins().iconst(types::I64, found);
            b.ins().jump(done, &[found.into()]);
        }
        b.switch_to_block(done);
        (b.block_params(done)[0], Kind::Bool)
    } else {
        b.switch_to_block(miss);
        let code = b.ins().iconst(types::I64, 5);
        b.ins().jump(ec.fault_exit, &[code.into()]);
        b.switch_to_block(hit);
        (b.block_params(hit)[0], t.elem.kind())
    };
    ub_push(b, vars, fvars, kinds, v, kind)?;
    Ok(true)
}
