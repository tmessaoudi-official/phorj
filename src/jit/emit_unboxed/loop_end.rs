//! The end of a loop compiled on its own ([`crate::jit::loops`]).

use super::*;

/// Hand the locals `outs` back to the VM through the run context.
pub(super) fn hand_back(
    b: &mut FunctionBuilder,
    ec: &Ec,
    refs: Option<&UbHelperRefs>,
    (vars, fvars): (&[Variable], &[Variable]),
    kinds: &[Kind],
    outs: &[usize],
) -> Result<(), JitError> {
    for &out in outs {
        let h = ub_ref(refs, "loop end")?;
        let (word, repr) = match kinds.get(out) {
            Some(Kind::Int) => (b.use_var(vars[out]), LOOP_INT),
            Some(Kind::Bool) => (b.use_var(vars[out]), LOOP_BOOL),
            Some(Kind::Str(_)) => (b.use_var(vars[out]), LOOP_STR),
            Some(Kind::Float) => {
                let f = b.use_var(fvars[out]);
                let bits = b.ins().bitcast(types::I64, MemFlagsData::new(), f);
                (bits, LOOP_FLOAT)
            }
            other => {
                return Err(JitError::Unsupported(format!(
                    "loop: a local of kind {other:?} at its end"
                )))
            }
        };
        let repr = b.ins().iconst(types::I64, repr);
        b.ins().call(h.loop_out, &[ec.ctx, word, repr]);
    }
    Ok(())
}
