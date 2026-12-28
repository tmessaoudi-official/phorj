//! What native code frees when a frame-stack cell ends: at a `Return`, when a throw passes, and when a local is
//! overwritten. A read of a union moves it out of its cell, so one that is still there is freed here.

use super::*;

/// The tag of a union cell that holds a string (`Kind::Dyn`: its word is a handle).
pub(super) const DYN_TAG_STR: i64 = 3;

/// Release every OWNED cell in `kinds[from..]` (kind-directed — instances free their string
/// fields too): the VM's unwind/frame-teardown drops these values; the arena must recycle
/// them or leak. The cells' words are read from their depth-indexed Variables: `(vars, evars)`,
/// the word and, for a union, its tag.
#[allow(clippy::too_many_arguments)] // emit plumbing
pub(super) fn emit_unwind_releases(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    (vars, evars): (&[Variable], &[Variable]),
    kinds: &[Kind],
    from: usize,
    program: &BytecodeProgram,
    info: &UbGraphInfo,
) {
    for (d, k) in kinds.iter().enumerate().skip(from) {
        release_cell(b, ec, h, (vars[d], evars[d]), *k, program, info);
    }
}

/// Free what one frame-stack cell of kind `k` owns, its word and tag read from `(var, evar)`: nothing, a
/// handle, or a union's string.
pub(super) fn release_cell(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    (var, evar): (Variable, Variable),
    k: Kind,
    program: &BytecodeProgram,
    info: &UbGraphInfo,
) {
    if k == Kind::Dyn {
        release_union(b, ec, h, (var, evar));
    } else if k.is_owned_handle() {
        let w = b.use_var(var);
        release_kinded(b, ec, h, w, k, program, info, None);
    }
}

/// The teardown of a `Return` that hands `returned` to the caller (its word is off the stack, and a
/// borrowed string or list was cloned before). A BORROWED instance takes its one backing cell along, so
/// only the unions are freed then. A graph without helpers holds no string: there is nothing to free.
#[allow(clippy::too_many_arguments)] // emit plumbing
pub(super) fn emit_return_releases(
    b: &mut FunctionBuilder,
    ec: &Ec,
    ub: Option<&UbHelperRefs>,
    (vars, evars): (&[Variable], &[Variable]),
    kinds: &[Kind],
    returned: Kind,
    program: &BytecodeProgram,
    info: &UbGraphInfo,
) -> Result<(), JitError> {
    let handed_over = matches!(returned, Kind::Inst(_, Own::Borrowed));
    for (d, k) in kinds.iter().enumerate() {
        if handed_over && *k != Kind::Dyn {
            continue;
        }
        if let Some(h) = helpers_for(ub, *k, "Return(frame teardown)")? {
            release_cell(b, ec, h, (vars[d], evars[d]), *k, program, info);
        }
    }
    Ok(())
}

/// The helpers that free a cell of kind `k`, if it can hold something to free. A graph without helpers holds no
/// string, so a union there is a number; an owned handle there is a mistake of ours.
pub(super) fn helpers_for<'a>(
    ub: Option<&'a UbHelperRefs>,
    k: Kind,
    what: &str,
) -> Result<Option<&'a UbHelperRefs>, JitError> {
    if k.is_owned_handle() {
        return ub_ref(ub, what).map(Some);
    }
    Ok(ub.filter(|_| k == Kind::Dyn))
}

/// Free a union's payload when its tag says string. The word of any other member is a number.
fn release_union(
    b: &mut FunctionBuilder,
    ec: &Ec,
    h: &UbHelperRefs,
    (var, evar): (Variable, Variable),
) {
    let tag = b.use_var(evar);
    let is_string = b.ins().icmp_imm_s(IntCC::Equal, tag, DYN_TAG_STR);
    let free_blk = b.create_block();
    let cont = b.create_block();
    b.ins().brif(is_string, free_blk, &[], cont, &[]);
    b.switch_to_block(free_blk);
    let word = b.use_var(var);
    emit_release(b, ec, h, word);
    b.ins().jump(cont, &[]);
    b.switch_to_block(cont);
}
