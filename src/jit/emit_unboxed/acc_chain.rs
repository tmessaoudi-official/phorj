//! `s = s + A + B + …`: every part goes onto the string `s` holds, in place. A later part may call code
//! that throws, when `s` must still be what it was: such a chain is OPENED before its first append, and a
//! throw cuts the string back ([`OpenChain`]).

use super::*;

/// A chain with a call still to come. `slot` owns its string all the way, the stack cell only names it.
#[derive(Clone, Copy)]
pub(super) struct OpenChain {
    slot: usize,
    /// The length `s` had, in bytes.
    len: ClValue,
}

impl OpenChain {
    /// On the path of a throw: `s` is again what it was.
    pub(super) fn undo(
        self,
        b: &mut FunctionBuilder,
        ec: &Ec,
        h: &UbHelperRefs,
        vars: &[Variable],
    ) {
        let word = b.use_var(vars[self.slot]);
        b.ins().call(h.acc_undo, &[ec.ctx, word, self.len]);
    }
}

/// The string `word` as one to append to, and its length (`rt_u_acc_open`). `keep`: `word` stays as it is.
fn open_word(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    word: ClValue,
    keep: bool,
) -> (ClValue, ClValue) {
    let keep = b.ins().iconst(types::I64, i64::from(keep));
    let call = b.ins().call(h.acc_open, &[ec.ctx, word, keep]);
    let (opened, len) = (b.inst_results(call)[0], b.inst_results(call)[1]);
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, opened, 0);
    ec.fault_if(b, bad, 5);
    (opened, len)
}

/// Opens the chain of the owned local `slot`, whose word is `word`: the word to append to, and how to
/// undo it. After the first round the word is a record already, and this is one test and one load.
fn open_chain(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    slot: usize,
    word: ClValue,
) -> (ClValue, OpenChain) {
    let (record, other, ready) = (b.create_block(), b.create_block(), b.create_block());
    b.append_block_param(ready, types::I64); // the word
    b.append_block_param(ready, types::I64); // its length
    let is_record = b.ins().band_imm_s(word, UB_TAG_ACC);
    b.ins().brif(is_record, record, &[], other, &[]);
    b.switch_to_block(record);
    let base = b.ins().load(types::I64, ec.stable, ec.ctx, 40);
    let idx = b.ins().band_imm_s(word, UB_IDX_MASK);
    let off = b.ins().imul_imm_s(idx, 24);
    let rec = b.ins().iadd(base, off);
    let len = b.ins().load(types::I64, MemFlagsData::new(), rec, 8);
    b.ins().jump(ready, &[word.into(), len.into()]);
    b.switch_to_block(other);
    let (opened, len) = open_word(b, ec, h, word, false);
    b.ins().jump(ready, &[opened.into(), len.into()]);
    b.switch_to_block(ready);
    let (word, len) = (b.block_params(ready)[0], b.block_params(ready)[1]);
    b.def_var(vars[slot], word);
    (word, OpenChain { slot, len })
}

/// One link of a proven accumulator chain at `ip` (see `accumulator_chain`): the right operand goes onto
/// the accumulator in place. The first link consumes the slot's borrow, a middle one carries the record as
/// an owned operand (as a borrow of the slot's while the chain is `open`), the last one stores straight
/// into the slot. An interpolation as right operand (`Concat(n)` directly before the link) is fused with
/// it. Returns the ip up to which everything is emitted, or `None` when `ip` is no such link.
///
/// Every kind that analyze admits for a concat operand is handled, so a partial fusion (one link in
/// place, a later one boxed: a double free of the slot's old value) cannot happen.
#[allow(clippy::too_many_arguments)] // emit plumbing
pub(super) fn arm_acc_link(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    (code, depth_at, is_leader): (&[Op], &[Option<usize>], &[bool]),
    open: &mut Option<OpenChain>,
    throws: bool,
    ip: usize,
) -> Result<Option<usize>, JitError> {
    let chain = |at: usize| accumulator_chain(code, depth_at, is_leader, at);
    let (n, link) = match code[ip] {
        Op::Concat(2) if chain(ip).is_some() => (1, ip),
        Op::Concat(n) if n <= 6 && !is_leader.get(ip + 1).copied().unwrap_or(true) => (n, ip + 1),
        _ => return Ok(None),
    };
    let Some((s, last)) = chain(link) else {
        return Ok(None);
    };
    let mut parts: Vec<(ClValue, Kind)> = Vec::with_capacity(n);
    for _ in 0..n {
        parts.push(ub_pop(b, vars, fvars, kinds)?);
    }
    parts.reverse();
    let (mut av, ak) = ub_pop(b, vars, fvars, kinds)?;
    if !matches!(ak, Kind::Str(_)) {
        // Analyze admits only Str|Int concat operands and the chain's left side is a string slot's
        // borrow or the previous link's record: anything else is drift between the two.
        return Err(JitError::Codegen(format!(
            "unboxed chain-accumulator lhs kind {ak:?}"
        )));
    }
    // The first link still has the slot's borrow. (A parameter moved out of its slot is owned by the cell
    // alone: a throw frees it, and nothing reads the slot again.)
    let first = open.is_none() && !ak.is_owned_handle();
    if first && throws && code_runs_before_store(code, link, s) {
        if matches!(kinds[s], Kind::Str(Own::Owned)) {
            let (word, chain) = open_chain(b, ec, h, vars, s, av);
            av = word;
            *open = Some(chain);
        } else {
            // The slot does not own its string: the chain appends to a copy, which is the cell's.
            av = open_word(b, ec, h, av, true).0;
        }
    }
    let res = match parts[..] {
        [(bv, Kind::Int)] => {
            let call = b.ins().call(h.int_to_str, &[ec.ctx, bv]);
            let rv = b.inst_results(call)[0];
            let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, rv, 0);
            ec.fault_if(b, bad, 5);
            concat_acc(b, ec, h, av, rv, Kind::Str(Own::Owned))?
        }
        [(bv, bk)] => concat_acc(b, ec, h, av, bv, bk)?,
        _ => concat_mix_n(b, ec, h, &parts, Some(av))?,
    };
    if !last {
        let own = if open.is_some() {
            // The same word today: no callee frees a record of its caller, the only way to move there.
            // Followed all the same: a slot left behind would free its string twice.
            b.def_var(vars[s], res);
            Own::Borrowed
        } else {
            Own::Owned
        };
        ub_push(b, vars, fvars, kinds, res, Kind::Str(own))?;
        return Ok(Some(link));
    }
    *open = None;
    b.def_var(vars[s], res);
    kinds[s] = Kind::Str(Own::Owned);
    Ok(Some(link + 1))
}
