//! What a throw does to the frame: the edge into the `catch`, and who owns the thrown value.

use super::*;

/// The `catch` a throw at each ip enters (`None`: it leaves the function), found by following the code's
/// own paths: a `return`, `break` or `continue` inside a `try` closes it on its way out, while the lines
/// after it are still inside. A `catch` is outside its own `try`. `None` as a whole: two paths meet with
/// different handlers open, which the compiler never writes.
pub(in crate::jit) fn handler_ranges(code: &[Op]) -> Option<Vec<Option<usize>>> {
    // A handler is named by the ip of its `PushHandler`; `outer` is the one it was opened in.
    let mut open: Vec<Option<Option<usize>>> = vec![None; code.len()];
    let mut outer: Vec<Option<usize>> = vec![None; code.len()];
    let mut work = vec![(0, None)];
    while let Some((ip, now)) = work.pop() {
        let Some(seen) = open.get_mut(ip) else {
            continue;
        };
        match seen {
            Some(before) if *before == now => continue,
            Some(_) => return None,
            None => *seen = Some(now),
        }
        match &code[ip] {
            Op::Return | Op::Fault(_) | Op::Throw => {}
            Op::Jump(t) => work.push((*t, now)),
            Op::JumpIfFalse(t) => work.extend([(*t, now), (ip + 1, now)]),
            Op::PushHandler(t) => {
                outer[ip] = now;
                work.extend([(*t, now), (ip + 1, Some(ip))]);
            }
            Op::PopHandler => work.push((ip + 1, outer[now?])),
            _ => work.push((ip + 1, now)),
        }
    }
    let pad = |push: usize| match code[push] {
        Op::PushHandler(t) => Some(t),
        _ => None,
    };
    Some(open.iter().map(|o| o.flatten().and_then(pad)).collect())
}

/// Why a function whose [`handler_ranges`] are unknown is declined.
pub(in crate::jit) fn unknown_handler() -> JitError {
    JitError::Unsupported("unboxed: paths meet under different handlers".to_string())
}

/// The stack a `catch` is entered with by a throw from here: the cells below the `try`, of the kind they
/// have NOW, and the thrown value. (Not the kinds of the start of the `try`: a local may hold another
/// kind of word since, or none.)
pub(super) fn catch_entry(kinds: &[Kind], below: usize, thrown: usize) -> Vec<Kind> {
    let mut entry = kinds[..below].to_vec();
    entry.push(Kind::Inst(thrown, Own::Owned));
    entry
}

/// The local whose value the `Throw` at `ip` takes away, for `thrown` just popped off `kinds`. The
/// `catch` owns what it is given, and leaving the `try` frees every local above `below`: `throw x;` of
/// such a local moves its word out, so the slot must be voided first. A new value has no local
/// (`None`). Anything else would be freed under the `catch` or by it, and is declined.
pub(in crate::jit) fn thrown_local(
    code: &[Op],
    is_leader: &[bool],
    ip: usize,
    kinds: &[Kind],
    below: usize,
    thrown: Kind,
) -> Result<Option<usize>, JitError> {
    if matches!(thrown, Kind::Inst(_, Own::Owned)) {
        return Ok(None);
    }
    if let (Kind::Inst(..), Some(Op::GetLocal(slot)), false) =
        (thrown, ip.checked_sub(1).map(|p| &code[p]), is_leader[ip])
    {
        if *slot >= below && matches!(kinds.get(*slot), Some(Kind::Inst(_, Own::Owned))) {
            return Ok(Some(*slot));
        }
    }
    Err(JitError::Unsupported(format!(
        "unboxed: Throw of {thrown:?} that something else owns (deferred)"
    )))
}
