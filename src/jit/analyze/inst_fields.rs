//! The fields of an instance as native code counts them: those `MakeInstance` takes from the stack first, in
//! its order, then the others in the order of the layout. Native code reads a field without asking whether it
//! was ever written, so each of the others must get its constant (DEC-834) before anything else runs.

use super::*;
use crate::chunk::ClassDesc;

/// The most fields native code makes room for: 0 to 6 in the first slot, 7 to 14 in the second.
const MOST: usize = 15;

/// The names, numbered as the kinds of [`UbGraphInfo::field_kind`] are.
pub(in crate::jit) fn inst_fields(desc: &ClassDesc) -> impl Iterator<Item = &String> {
    let others = desc.layout.names().iter();
    desc.fields
        .iter()
        .chain(others.filter(|n| !desc.fields.contains(n)))
}

/// The number of the field `name`.
pub(in crate::jit) fn inst_field(desc: &ClassDesc, name: &str) -> Option<usize> {
    inst_fields(desc).position(|n| n == name)
}

/// The kinds of the fields the `MakeInstance` at `ip` does not take from the stack, from the constants
/// written to the new instance, the local `this`, straight after it. A field that gets none there has no
/// value yet, or one that code makes.
pub(in crate::jit) fn constant_fields(
    program: &BytecodeProgram,
    func: &crate::chunk::Function,
    is_leader: &[bool],
    (ip, this): (usize, usize),
    desc: &ClassDesc,
) -> Result<Vec<Kind>, JitError> {
    if desc.layout.len() > MOST {
        return Err(JitError::Unsupported(
            "unboxed: MakeInstance with more than 15 fields (deferred)".to_string(),
        ));
    }
    // Where two parents share a base, `fields` names what the base takes twice and the layout has it once.
    if inst_fields(desc).count() != desc.layout.len() {
        return Err(JitError::Unsupported(
            "unboxed: MakeInstance of a class that takes a field twice (deferred)".to_string(),
        ));
    }
    let taken = desc.fields.len();
    let mut kinds: Vec<Option<Kind>> = vec![None; desc.layout.len() - taken];
    let code = &func.chunk.code;
    let mut at = ip + 1;
    while let [Op::GetLocal(s), Op::Const(c), rest @ ..] = &code[at..] {
        let negated = usize::from(matches!(rest, [Op::Neg, ..]));
        let Some(Op::SetField(name)) = rest.get(negated) else {
            break;
        };
        let end = at + 3 + negated;
        if *s != this || is_leader[at..end].contains(&true) {
            break;
        }
        let kind = match func.chunk.consts.get(*c) {
            Some(Value::Int(_)) => Kind::Int,
            Some(Value::Str(_)) if negated == 0 => Kind::Str(Own::Owned),
            _ => break,
        };
        if let Some(j) = inst_field(desc, &program.names[*name]).filter(|j| *j >= taken) {
            kinds[j - taken] = Some(kind);
        }
        at = end;
    }
    kinds
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            JitError::Unsupported(
            "unboxed: MakeInstance with a field that starts without an int or a string (deferred)"
                .to_string(),
        )
        })
}
