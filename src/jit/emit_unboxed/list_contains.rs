//! `Core.List.contains` unboxed vertical — split out of the grandfathered `verticals.rs`
//! (Invariant 13). Future flat-int-list membership/scan verticals belong here beside it.

use super::*;

/// `Core.List.contains(xs, needle)` — the listcontains vertical: an inline LINEAR scan ([`int_walk`]),
/// byte-identical to the interpreter's `list_contains` over `Vec<Value::Int>`. A HIT yields `1` (true), an
/// exhausted scan a clean `0` (false), never a fault.
pub(super) fn arm_listcontains(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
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
    // 1 = present, 0 = absent.
    b.append_block_param(merge, types::I64);
    // A boxed list is searched by a call: a walk looks at every element before it starts.
    let (boxed, plain) = (b.create_block(), b.create_block());
    let forms = b.ins().band_imm_s(lv, UB_TAG_FLAT | UB_TAG_ACL);
    b.ins().brif(forms, plain, &[], boxed, &[]);
    b.switch_to_block(boxed);
    let call = b.ins().call(h.boxed_contains, &[ec.ctx, lv, needle]);
    let found = b.inst_results(call)[0];
    let other = b.ins().icmp_imm_s(IntCC::SignedLessThan, found, 0);
    ec.fault_if(b, other, 5);
    b.ins().jump(merge, &[found.into()]);
    b.switch_to_block(plain);
    let IntWalk {
        first, end, step, ..
    } = int_walk(b, ec, h, lv);
    // Four elements a turn, then what is left one by one; the answer is made after the search, not in it.
    let (hit, miss) = (b.create_block(), b.create_block());
    let (fours, four, rest, one) = (
        b.create_block(),
        b.create_block(),
        b.create_block(),
        b.create_block(),
    );
    for head in [fours, four, rest, one] {
        b.append_block_param(head, types::I64);
    }
    let twice = b.ins().ishl_imm_u(step, 1);
    let thrice = b.ins().iadd(twice, step);
    let turn = b.ins().ishl_imm_u(step, 2);
    b.ins().jump(fours, &[first.into()]);

    b.switch_to_block(fours);
    let at = b.block_params(fours)[0];
    let left = b.ins().isub(end, at);
    let room = b.ins().icmp(IntCC::UnsignedGreaterThanOrEqual, left, turn);
    b.ins().brif(room, four, &[at.into()], rest, &[at.into()]);

    b.switch_to_block(four);
    let at = b.block_params(four)[0];
    for ahead in [None, Some(step), Some(twice), Some(thrice)] {
        let place = ahead.map_or(at, |ahead| b.ins().iadd(at, ahead));
        search_one(b, place, needle, hit);
    }
    let next = b.ins().iadd(at, turn);
    b.ins().jump(fours, &[next.into()]);

    b.switch_to_block(rest);
    let at = b.block_params(rest)[0];
    let more = b.ins().icmp(IntCC::NotEqual, at, end);
    b.ins().brif(more, one, &[at.into()], miss, &[]);

    b.switch_to_block(one);
    let at = b.block_params(one)[0];
    search_one(b, at, needle, hit);
    let next = b.ins().iadd(at, step);
    b.ins().jump(rest, &[next.into()]);

    for (end, found) in [(hit, 1), (miss, 0)] {
        b.switch_to_block(end);
        let found = b.ins().iconst(types::I64, found);
        b.ins().jump(merge, &[found.into()]);
    }
    b.switch_to_block(merge);
    let res = b.block_params(merge)[0];
    ub_push(b, vars, fvars, kinds, res, Kind::Bool)
}

/// Goes to `hit` when the number at `place` is `needle`, else on in a new block.
fn search_one(b: &mut FunctionBuilder, place: ClValue, needle: ClValue, hit: Block) {
    let elem = b.ins().load(types::I64, MemFlagsData::new(), place, 0);
    let same = b.ins().icmp(IntCC::Equal, elem, needle);
    let on = b.create_block();
    b.ins().brif(same, hit, &[], on, &[]);
    b.switch_to_block(on);
}
