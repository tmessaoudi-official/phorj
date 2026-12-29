//! What compiled code takes of `Core.Set` beside `of` and `contains` (`natives.rs`): `union`, `difference`,
//! `intersection` and `size`, over `Set<int>` ([`Kind::IntSet`]); and which copy of a set or of a list of sets
//! ([`Kind::SetList`]) needs no owner of its own.

use super::*;

/// The operation of native-registry entry `id`, as [`rt_u_set_op`] numbers them, if it is one.
pub(crate) fn unboxed_native_set_op(id: usize) -> Option<i64> {
    let nf = crate::native::registry().get(id)?;
    match nf.name {
        _ if nf.module != "Core.Set" || !nf.pure => None,
        "difference" => Some(SET_DIFFERENCE),
        "union" => Some(SET_UNION),
        "intersection" => Some(SET_INTERSECTION),
        _ => None,
    }
}

/// Is native-registry entry `id` `Core.Set.size`?
pub(crate) fn unboxed_native_is_set_size(id: usize) -> bool {
    crate::native::registry()
        .get(id)
        .is_some_and(|nf| nf.module == "Core.Set" && nf.name == "size" && nf.pure)
}

/// Whether the copy the `GetLocal` at `ip` makes is only looked at: the op that takes it asks the set or the list
/// something, stands in the same basic block, and nothing between them can end the local's value. Such a copy is
/// BORROWED and has no count. Every other copy of a set is an owner. `analyze` and the emitter both ask here.
pub(in crate::jit) fn query_copy(
    program: &BytecodeProgram,
    code: &[Op],
    is_leader: &[bool],
    ip: usize,
) -> bool {
    // How many values lie above the copy.
    let mut above = 0usize;
    for (at, op) in code.iter().enumerate().skip(ip + 1) {
        if is_leader.get(at).copied().unwrap_or(true) {
            return false;
        }
        let taken = match op {
            Op::Const(_) | Op::GetLocal(_) => 0,
            Op::Neg | Op::Not | Op::BitNot | Op::GetField(_) => 1,
            Op::AddI | Op::SubI | Op::MulI | Op::DivI | Op::RemI => 2,
            Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr => 2,
            Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::Index => 2,
            Op::MakeList(n) | Op::CallNative(_, n) => *n,
            Op::Call(f) => program.functions[*f].arity,
            _ => return false,
        };
        if taken > above {
            return match op {
                // The list, not the subscript.
                Op::Index => above == 1,
                Op::CallNative(id, _) => {
                    unboxed_native_set_op(*id).is_some()
                        || unboxed_native_is_set_size(*id)
                        || unboxed_native_is_set_contains(*id)
                }
                _ => false,
            };
        }
        above = above - taken + 1;
    }
    false
}

/// What a `GetLocal` pushes for a set or a list of sets of kind `k`: a borrowed copy for a query, else an owner.
pub(in crate::jit) fn set_copy(k: Kind, query: bool) -> Kind {
    match k {
        _ if query => borrowed_copy(k),
        Kind::SetList(_) => Kind::SetList(Own::Owned),
        _ => Kind::IntSet(Own::Owned),
    }
}

/// Admit a set operation: pop two `IntSet` operands, push the result, a new block with one owner.
pub(crate) fn admit_set_op(kinds: &mut Vec<Kind>) -> Result<(), JitError> {
    for side in ["second", "first"] {
        match kinds.pop() {
            Some(Kind::IntSet(_)) => {}
            other => {
                return Err(JitError::Unsupported(format!(
                    "unboxed Set op {side} operand kind {other:?}"
                )))
            }
        }
    }
    kinds.push(Kind::IntSet(Own::Owned));
    Ok(())
}

/// Admit `Set.size(s)`: pop the `IntSet` receiver (a QUERY), push `Int`.
pub(crate) fn admit_set_size(kinds: &mut Vec<Kind>) -> Result<(), JitError> {
    match kinds.pop() {
        Some(Kind::IntSet(_)) => {}
        other => {
            return Err(JitError::Unsupported(format!(
                "unboxed Set.size receiver kind {other:?}"
            )))
        }
    }
    kinds.push(Kind::Int);
    Ok(())
}
