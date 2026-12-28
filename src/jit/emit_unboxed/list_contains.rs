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
    // Tested at the bottom: a load, a compare and an add per element.
    let body = b.create_block();
    b.append_block_param(body, types::I64);
    let next_blk = b.create_block();
    let absent = b.ins().iconst(types::I64, 0);
    let present = b.ins().iconst(types::I64, 1);
    let any = b.ins().icmp(IntCC::NotEqual, first, end);
    b.ins()
        .brif(any, body, &[first.into()], merge, &[absent.into()]);
    b.switch_to_block(body);
    let at = b.block_params(body)[0];
    let elem = b.ins().load(types::I64, MemFlagsData::new(), at, 0);
    let hit = b.ins().icmp(IntCC::Equal, elem, needle);
    b.ins().brif(hit, merge, &[present.into()], next_blk, &[]);
    b.switch_to_block(next_blk);
    let next = b.ins().iadd(at, step);
    let more = b.ins().icmp(IntCC::NotEqual, next, end);
    b.ins()
        .brif(more, body, &[next.into()], merge, &[absent.into()]);
    b.switch_to_block(merge);
    let res = b.block_params(merge)[0];
    ub_push(b, vars, fvars, kinds, res, Kind::Bool)
}
