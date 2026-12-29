//! String-SCAN emit arms (the DEC-332 stringcontains/isemail/isurl flips): thin call arms over
//! the dedicated zero-alloc helpers in `handles/strings_ext.rs` — the win over the generic
//! bridge2 route is skipping the two boxed `Value`/`PhStr` materializations per call. The
//! validators and the trims are the natives' own; the search of `contains` is native code's
//! (`handles/text_search.rs`), which a test holds to the library's. Sibling of `verticals.rs`
//! (Invariant 13).

use super::*;

/// The call of one of the helpers of `handles/strings_ext.rs`; its `-1` (no string) is code 5, VM redo.
fn emit_scan_call(
    b: &mut FunctionBuilder,
    ec: &Ec,
    helper: FuncRef,
    args: [ClValue; 3],
) -> ClValue {
    let call = b.ins().call(helper, &[ec.ctx, args[0], args[1], args[2]]);
    let r = b.inst_results(call)[0];
    let bad = b.ins().icmp_imm_s(IntCC::SignedLessThan, r, 0);
    ec.fault_if(b, bad, 5);
    r
}

/// `Op::CallNative(Core.String.contains, 2)` — pop needle then hay (both `Str`), push the 0/1
/// word as `Bool`.
pub(super) fn arm_str_contains(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
) -> Result<(), JitError> {
    let (nv, nk) = ub_pop(b, vars, fvars, kinds)?;
    let (hv, hk) = ub_pop(b, vars, fvars, kinds)?;
    if !matches!(hk, Kind::Str(_)) || !matches!(nk, Kind::Str(_)) {
        return Err(JitError::Unsupported(format!(
            "unboxed String.contains operand kinds ({hk:?}, {nk:?})"
        )));
    }
    let mask = (hk.is_owned_handle() as i64) | ((nk.is_owned_handle() as i64) << 1);
    let maskv = b.ins().iconst(types::I64, mask);
    let r = emit_scan_call(b, ec, h.str_contains, [hv, nv, maskv]);
    ub_push(b, vars, fvars, kinds, r, Kind::Bool)
}

/// `Op::CallNative(Core.Validation.{isEmail,isUrl}, 1)` — pop the `Str` operand, push the 0/1 word as `Bool`.
pub(super) fn arm_validate(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    which: i64,
) -> Result<(), JitError> {
    let (sv, sk) = ub_pop(b, vars, fvars, kinds)?;
    if !matches!(sk, Kind::Str(_)) {
        return Err(JitError::Unsupported(format!(
            "unboxed Validation operand kind {sk:?}"
        )));
    }
    let whichv = b.ins().iconst(types::I64, which);
    let freev = b.ins().iconst(types::I64, sk.is_owned_handle() as i64);
    let r = emit_scan_call(b, ec, h.validate, [sv, whichv, freev]);
    ub_push(b, vars, fvars, kinds, r, Kind::Bool)
}

/// `Core.String.{trimAscii,trim,trimStart,trimEnd}` — pop the `Str` operand, push the trimmed string.
pub(super) fn arm_trim(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    vars: &[Variable],
    fvars: &[Variable],
    kinds: &mut Vec<Kind>,
    which: i64,
) -> Result<(), JitError> {
    let (sv, sk) = ub_pop(b, vars, fvars, kinds)?;
    if !matches!(sk, Kind::Str(_)) {
        return Err(JitError::Unsupported(format!(
            "unboxed String.trim operand kind {sk:?}"
        )));
    }
    let whichv = b.ins().iconst(types::I64, which);
    let freev = b.ins().iconst(types::I64, sk.is_owned_handle() as i64);
    let r = emit_scan_call(b, ec, h.trim, [sv, whichv, freev]);
    ub_push(b, vars, fvars, kinds, r, Kind::Str(Own::Owned))
}
