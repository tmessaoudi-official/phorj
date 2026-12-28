//! `Core.Set` in compiled code: the literal, the operations, `size`, `contains`, and reading a list of sets
//! ([`Kind::SetList`]). Also the count of owners each block has (`handles/sets_region.rs`): a copy that is an owner
//! adds one ([`emit_set_retain`]), and where an OWNED word ends one goes ([`emit_set_release`]). A query of a
//! borrowed copy (`query_copy`) does neither.

use super::*;

/// The address of the count of the block `word` names, a set or a list of sets.
fn count_addr(b: &mut FunctionBuilder, ec: &Ec, word: ClValue) -> ClValue {
    let counts = b.ins().load(types::I64, ec.stable, ec.ctx, 56);
    let base = b.ins().band_imm_s(word, UB_IDX_MASK);
    let at = b.ins().iadd_imm_s(base, -UB_SET_FIRST);
    let off = b.ins().ishl_imm_s(at, 2);
    b.ins().iadd(counts, off)
}

/// One owner more for the set or the list of sets `word`.
pub(super) fn emit_set_retain(b: &mut FunctionBuilder, ec: &Ec, word: ClValue) {
    let addr = count_addr(b, ec, word);
    let count = b.ins().uload32(MemFlagsData::new(), addr, 0);
    let more = b.ins().iadd_imm_s(count, 1);
    b.ins().istore32(MemFlagsData::new(), more, addr, 0);
}

/// One owner less for the word `v` of kind `k`, `IntSet` or `SetList`: the helper frees what nobody owns.
pub(super) fn emit_set_release(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    v: ClValue,
    k: Kind,
) {
    let cont = b.create_block();
    if matches!(k, Kind::IntSet(_)) {
        // Another owner stays: count down here.
        let addr = count_addr(b, ec, v);
        let count = b.ins().uload32(MemFlagsData::new(), addr, 0);
        let last = b.ins().icmp_imm_s(IntCC::UnsignedLessThan, count, 2);
        let (free, less) = (b.create_block(), b.create_block());
        b.ins().brif(last, free, &[], less, &[]);
        b.switch_to_block(less);
        let fewer = b.ins().iadd_imm_s(count, -1);
        b.ins().istore32(MemFlagsData::new(), fewer, addr, 0);
        b.ins().jump(cont, &[]);
        b.switch_to_block(free);
    }
    b.ins().call(h.set_release, &[ec.ctx, v]);
    b.ins().jump(cont, &[]);
    b.switch_to_block(cont);
}

/// `Op::CallNative(Core.Set.{difference,union,intersection}, 2)`: the helper builds a new block. -1 (too many
/// elements, no room) → code 5, the VM redo.
pub(super) fn arm_set_op(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    id: usize,
) -> Result<(), JitError> {
    let (bv, bk) = ub_pop(b, vars, fvars, kinds)?;
    let (av, ak) = ub_pop(b, vars, fvars, kinds)?;
    let (Kind::IntSet(_), Kind::IntSet(_), Some(op)) = (ak, bk, unboxed_native_set_op(id)) else {
        return Err(JitError::Unsupported(format!(
            "unboxed Set op operand kinds ({ak:?}, {bk:?})"
        )));
    };
    let how = op | ((ak.is_owned_handle() as i64) << 2) | ((bk.is_owned_handle() as i64) << 3);
    let howv = b.ins().iconst(types::I64, how);
    let call = b.ins().call(h.set_op, &[ec.ctx, av, bv, howv]);
    let res = b.inst_results(call)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, res, 0);
    ec.fault_if(b, bad, 5);
    ub_push(b, vars, fvars, kinds, res, Kind::IntSet(Own::Owned))
}

/// `Op::CallNative(Core.Set.size, 1)`: the count field of the word (two ops); a word that is no flat set → code 5.
pub(super) fn arm_set_size(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
) -> Result<(), JitError> {
    let (sv, sk) = ub_pop(b, vars, fvars, kinds)?;
    if !matches!(sk, Kind::IntSet(_)) {
        return Err(JitError::Unsupported(format!(
            "unboxed Set.size receiver kind {sk:?}"
        )));
    }
    let tag = b.ins().band_imm_s(sv, UB_TAG_FLAT_SET);
    let not_flat = b.ins().icmp_imm_s(IntCC::NotEqual, tag, UB_TAG_FLAT_SET);
    ec.fault_if(b, not_flat, 5);
    let cnt_raw = b.ins().ushr_imm_s(sv, UB_MAP_CNT_SHIFT);
    let cnt = b.ins().band_imm_s(cnt_raw, 0xFFF);
    if sk.is_owned_handle() {
        emit_set_release(b, ec, h, sv, sk);
    }
    ub_push(b, vars, fvars, kinds, cnt, Kind::Int)
}

/// `Op::MakeList(n)` over sets: a block of `n` slots, one word in each. The owner each element had is the list's
/// now. -1 (no room) → code 5.
pub(super) fn arm_make_set_list(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    n: usize,
) -> Result<(), JitError> {
    let from = kinds.len() - n;
    if !kinds[from..].iter().all(|k| *k == Kind::IntSet(Own::Owned)) {
        return Err(JitError::Codegen(
            "unboxed: a list of sets takes a set it does not own".to_string(),
        ));
    }
    let len = b.ins().iconst(types::I64, n as i64);
    let call = b.ins().call(h.set_list, &[ec.ctx, len]);
    let list = b.inst_results(call)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, list, 0);
    ec.fault_if(b, bad, 5);
    let buf = b.ins().load(types::I64, ec.stable, ec.ctx, 0);
    let base = b.ins().band_imm_s(list, UB_IDX_MASK);
    let off = b.ins().ishl_imm_s(base, 6);
    let first = b.ins().iadd(buf, off);
    for (i, var) in vars[from..from + n].iter().enumerate() {
        let word = b.use_var(*var);
        let at = b.ins().iadd_imm_s(first, (i * UB_SLOT_SIZE) as i64);
        b.ins().store(MemFlagsData::new(), word, at, 0);
    }
    kinds.truncate(from);
    ub_push(b, vars, fvars, kinds, list, Kind::SetList(Own::Owned))
}

/// Whether the `MakeList(n)` at `ip` only feeds a `Set.of`: up to [`SET_LITERAL_MAX`] integers.
pub(super) fn set_literal(code: &[Op], is_leader: &[bool], ip: usize, kinds: &[Kind]) -> bool {
    let (Op::MakeList(n), Some(Op::CallNative(id, 1))) = (&code[ip], code.get(ip + 1)) else {
        return false;
    };
    (1..=SET_LITERAL_MAX.min(kinds.len())).contains(n)
        && !is_leader.get(ip + 1).copied().unwrap_or(true)
        && unboxed_native_is_set_of(*id)
        && kinds[kinds.len() - n..].iter().all(|k| *k == Kind::Int)
}

/// `Set.of([a, b, …])` without the list: the `n` integers go to the frame, the helper puts them into the block.
pub(super) fn arm_set_literal(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    n: usize,
) -> Result<(), JitError> {
    let from = kinds.len() - n;
    let bytes = (8 * n) as u32;
    let ss = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, bytes, 3));
    let keys = b.ins().stack_addr(types::I64, ss, 0);
    for (i, var) in vars[from..from + n].iter().enumerate() {
        let key = b.use_var(*var);
        b.ins()
            .store(MemFlagsData::new(), key, keys, (8 * i) as i32);
    }
    let len = b.ins().iconst(types::I64, n as i64);
    let call = b.ins().call(h.set_build, &[ec.ctx, keys, len]);
    let set = b.inst_results(call)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, set, 0);
    ec.fault_if(b, bad, 5);
    kinds.truncate(from);
    ub_push(b, vars, fvars, kinds, set, Kind::IntSet(Own::Owned))
}

/// `Op::Index` over a [`Kind::SetList`]: bounds check, one load of the set's word, one owner more for it, then one
/// less for a list that was only made to be read.
#[allow(clippy::too_many_arguments)] // emit plumbing
pub(super) fn arm_index_set_list(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    proven: bool,
) -> Result<(), JitError> {
    let (iv, ik) = ub_pop(b, vars, fvars, kinds)?;
    let (lv, lk) = ub_pop(b, vars, fvars, kinds)?;
    if ik != Kind::Int || !matches!(lk, Kind::SetList(_)) {
        return Err(JitError::Unsupported(format!(
            "unboxed Index operand kinds ({lk:?}[{ik:?}])"
        )));
    }
    let flat_bit = b.ins().band_imm_s(lv, UB_TAG_FLAT);
    let not_flat = b.ins().icmp_imm_s(IntCC::Equal, flat_bit, 0);
    ec.fault_if(b, not_flat, 5); // boxed set-list scratch → VM redo
    if !proven {
        let cnt_raw = b.ins().ushr_imm_s(lv, 40);
        let cnt = b.ins().band_imm_s(cnt_raw, 0xFFFFF);
        let oob = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, iv, cnt);
        ec.fault_if(b, oob, 5);
    }
    let buf = b.ins().load(types::I64, ec.stable, ec.ctx, 0);
    let base = b.ins().band_imm_s(lv, UB_IDX_MASK);
    let slot = b.ins().iadd(base, iv);
    let soff = b.ins().ishl_imm_s(slot, 6);
    let addr = b.ins().iadd(buf, soff);
    let word = b.ins().load(types::I64, MemFlagsData::new(), addr, 0);
    let wtag = b.ins().band_imm_s(word, UB_TAG_FLAT_SET);
    let wbad = b.ins().icmp_imm_s(IntCC::NotEqual, wtag, UB_TAG_FLAT_SET);
    ec.fault_if(b, wbad, 5);
    emit_set_retain(b, ec, word);
    if lk.is_owned_handle() {
        emit_set_release(b, ec, h, lv, lk);
    }
    ub_push(b, vars, fvars, kinds, word, Kind::IntSet(Own::Owned))
}

/// `Core.Set.of(List<int>)` over a list that is not a literal: [`rt_u_set_seal`] builds the table from the list's
/// integers. Only an OWNED list: a borrowed one has a local that still names it (`analyze` declines it, so the
/// error here is a guard). -1 (an element that is no integer, too many, no room) → code 5, the VM redo.
pub(super) fn arm_set_of(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
) -> Result<(), JitError> {
    let (v, k) = ub_pop(b, vars, fvars, kinds)?;
    if !matches!(k, Kind::IntList(Own::Owned)) {
        return Err(JitError::Unsupported(format!(
            "unboxed Set.of operand kind {k:?} (only a fresh Owned IntList)"
        )));
    }
    let call = b.ins().call(h.set_seal, &[ec.ctx, v]);
    let sealed = b.inst_results(call)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, sealed, 0);
    ec.fault_if(b, bad, 5);
    ub_push(b, vars, fvars, kinds, sealed, Kind::IntSet(Own::Owned))
}

/// `Core.Set.contains(Set<int>, int)`: an inline probe of the set's table. As [`arm_maphas`], but keyed by an `i64`
/// beside a word that says whether the bucket is used: 0 is a valid member, so the probe reads that word first. An
/// empty bucket means no; it is never a fault. A set only this call was given is freed at the end.
///
/// SAFETY: the table is `1 << log2` buckets of 16 bytes from the block's first slot, written whole before the word
/// for it exists and never changed while the set has an owner; the probe index is masked to the table, so no read
/// leaves the block.
pub(super) fn arm_setcontains(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
) -> Result<(), JitError> {
    let (needle, nk) = ub_pop(b, vars, fvars, kinds)?;
    let (sv, sk) = ub_pop(b, vars, fvars, kinds)?;
    if nk != Kind::Int || !matches!(sk, Kind::IntSet(_)) {
        return Err(JitError::Unsupported(format!(
            "unboxed Set.contains operand kinds ({sk:?}, {nk:?})"
        )));
    }
    let merge = b.create_block();
    b.append_block_param(merge, types::I64); // 1 = present, 0 = absent
    let flat_blk = b.create_block();
    let slow_blk = b.create_block();
    // Every set is a table; a word without the bit would be a fault of the emitter, and leaves by code 5.
    let flat_bit = b.ins().band_imm_s(sv, UB_TAG_FLAT);
    b.ins().brif(flat_bit, flat_blk, &[], slow_blk, &[]);
    // FAST: O(1) packed-bucket probe. `base` (low 40) is the table start; `log2` (bits 52..57) sizes
    // it. fibonacci high bits pick the first bucket; the walk terminates on an empty bucket (load
    // factor ≤ 1/2 guarantees one exists). Each 16-byte bucket is `{occupied: u64, key: i64}`.
    b.switch_to_block(flat_blk);
    let buf = b.ins().load(types::I64, ec.stable, ec.ctx, 0);
    let base = b.ins().band_imm_s(sv, UB_IDX_MASK);
    let boff = b.ins().ishl_imm_s(base, 6);
    let tbase = b.ins().iadd(buf, boff);
    let lg_raw = b.ins().ushr_imm_s(sv, UB_MAP_LOG_SHIFT);
    let lg = b.ins().band_imm_s(lg_raw, 0x1F);
    let one = b.ins().iconst(types::I64, 1);
    let tsize = b.ins().ishl(one, lg);
    let mask = b.ins().iadd_imm_s(tsize, -1);
    // fibonacci high bits: t0 = (needle · MULT) >>u (64 − log2). Identical bits to the seal's build
    // (i64 imul low-64 == u64 wrapping_mul; ushr == logical shift).
    let hprod = b.ins().imul_imm_s(needle, UB_SET_HASH_MULT);
    let c64 = b.ins().iconst(types::I64, 64);
    let sh = b.ins().isub(c64, lg); // 64 − log2
    let t0 = b.ins().ushr(hprod, sh);
    let head = b.create_block();
    b.append_block_param(head, types::I64); // bucket index
    let cont = b.create_block();
    let step = b.create_block();
    b.ins().jump(head, &[t0.into()]);
    b.switch_to_block(head);
    let t = b.block_params(head)[0];
    let btoff = b.ins().ishl_imm_s(t, 4);
    let baddr = b.ins().iadd(tbase, btoff);
    // OCCUPANCY FIRST: an empty bucket (occupied 0) is a genuine ABSENT (clean false, never a fault),
    // and its key word is 0 — testing occupancy before the key is what stops a needle of 0
    // false-hitting an empty bucket.
    let occ = b.ins().load(types::I64, MemFlagsData::new(), baddr, 0);
    let zerov = b.ins().iconst(types::I64, 0);
    b.ins().brif(occ, cont, &[], merge, &[zerov.into()]);
    b.switch_to_block(cont);
    let key = b.ins().load(types::I64, MemFlagsData::new(), baddr, 8);
    let eq = b.ins().icmp(IntCC::Equal, key, needle);
    let onev = b.ins().iconst(types::I64, 1);
    b.ins().brif(eq, merge, &[onev.into()], step, &[]);
    b.switch_to_block(step);
    let t1 = b.ins().iadd_imm_s(t, 1);
    let tw = b.ins().band(t1, mask);
    b.ins().jump(head, &[tw.into()]);
    // Never taken: no helper returns a set in another form.
    b.switch_to_block(slow_blk);
    let always = b.ins().iconst(types::I64, 1);
    ec.fault_if(b, always, 5);
    let unreach = b.ins().iconst(types::I64, 0);
    b.ins().jump(merge, &[unreach.into()]); // unreachable terminator (fault_if diverges)
    b.switch_to_block(merge);
    let res = b.block_params(merge)[0];
    if sk.is_owned_handle() {
        emit_set_release(b, ec, h, sv, sk);
    }
    ub_push(b, vars, fvars, kinds, res, Kind::Bool)
}
