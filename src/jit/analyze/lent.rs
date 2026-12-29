//! Which list and map parameters are LENT: the function only reads them, so a call passes the caller's own
//! word, uncopied, and the caller still owns it afterwards. The VM shares the value by count; native code
//! has no counts, so whatever could keep, write or free the word makes the parameter an owned copy.

use super::*;

/// What one read of a parameter asks for.
enum Read {
    /// An op that only looks.
    Reader,
    /// A parameter of another function, which must be lent itself.
    Passed(usize, usize),
}

/// How many values `op` takes off the stack; each of these leaves one. `None`: not followed.
fn pops(program: &BytecodeProgram, op: &Op) -> Option<usize> {
    Some(match op {
        Op::Const(_) | Op::GetLocal(_) => 0,
        Op::Neg | Op::Not | Op::BitNot | Op::Len | Op::GetField(_) => 1,
        Op::AddI | Op::SubI | Op::MulI | Op::DivI | Op::RemI => 2,
        Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr => 2,
        Op::AddF | Op::SubF | Op::MulF | Op::DivF => 2,
        Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::Index => 2,
        Op::Concat(n) | Op::MakeList(n) | Op::CallNative(_, n) => *n,
        Op::MakeClosure(f) => program.functions[*f].n_captures,
        Op::Call(f) => program.functions[*f].arity,
        Op::CallMethod(_, argc) | Op::CallValue(argc) => argc + 1,
        _ => return None,
    })
}

/// Does this native only read the collection it is called on, its first argument?
fn native_reads(id: usize) -> bool {
    [
        unboxed_native_is_list_len,
        unboxed_native_is_list_contains,
        unboxed_native_is_list_map,
        unboxed_native_is_list_filter,
        unboxed_native_is_list_count,
        unboxed_native_is_list_sum_by,
        unboxed_native_is_list_max_by,
        unboxed_native_is_list_min_by,
        unboxed_native_is_list_reduce,
        unboxed_native_is_map_has,
        unboxed_native_is_map_size,
    ]
    .iter()
    .any(|is| is(id))
}

/// What takes the value the `GetLocal` at `ip` pushed, or `None` when that may be more than a reader or is
/// not in the same block.
fn taken_by(program: &BytecodeProgram, code: &[Op], is_leader: &[bool], ip: usize) -> Option<Read> {
    let mut above = 0; // values on the stack above it
    for (at, op) in code.iter().enumerate().skip(ip + 1) {
        if is_leader[at] {
            return None;
        }
        let n = pops(program, op)?;
        if n <= above {
            above = above - n + 1;
            continue;
        }
        let first = above + 1 == n; // it is the lowest of what the op takes
        return match op {
            Op::Len | Op::Index if first => Some(Read::Reader),
            Op::CallNative(id, _) if first && native_reads(*id) => Some(Read::Reader),
            Op::Call(f) => Some(Read::Passed(*f, n - 1 - above)),
            _ => None,
        };
    }
    None
}

/// For each parameter of `func`, the parameters it is passed on as; `None` when it is not only read.
fn uses(program: &BytecodeProgram, func: usize) -> Vec<Option<Vec<(usize, usize)>>> {
    let f = &program.functions[func];
    let code = &f.chunk.code;
    let reach = reachable(code);
    let is_leader = leaders(code, &reach, &f.chunk.consts);
    let mut uses = vec![Some(Vec::new()); f.arity];
    for (ip, op) in code.iter().enumerate().filter(|(ip, _)| reach[*ip]) {
        match op {
            Op::SetLocal(s) | Op::SetIndexLocal(s) | Op::SetPathLocal(s, _) if *s < f.arity => {
                uses[*s] = None;
            }
            Op::GetLocal(s) if *s < f.arity => {
                let walked = matches!(code.get(ip + 1), Some(Op::IterElems)) && !is_leader[ip + 1];
                if walked {
                    continue;
                }
                let read = taken_by(program, code, &is_leader, ip);
                uses[*s] = match (uses[*s].take(), read) {
                    (Some(all), Some(Read::Reader)) => Some(all),
                    (Some(mut all), Some(Read::Passed(g, p))) => {
                        all.push((g, p));
                        Some(all)
                    }
                    _ => None,
                };
            }
            _ => {}
        }
    }
    uses
}

impl UbGraphInfo {
    /// Is parameter `slot` of `func` lent?
    pub(in crate::jit) fn is_lent(&self, func: usize, slot: usize) -> bool {
        self.lent
            .get(func)
            .and_then(|slots| slots.as_ref()?.get(slot))
            .is_some_and(|lent| *lent)
    }

    /// Settles which parameters of `functions` are lent, for those not settled yet. Everything one of them
    /// calls is among them, so what is settled stays. The entry's arguments come from the VM.
    pub(in crate::jit) fn settle_lent(&mut self, program: &BytecodeProgram, functions: &[usize]) {
        let new: Vec<usize> = functions
            .iter()
            .copied()
            .filter(|&f| self.lent[f].is_none())
            .collect();
        let mut all = Vec::new();
        for &f in &new {
            let uses = uses(program, f);
            let lent = uses.iter().map(|u| u.is_some() && f != self.entry_idx);
            self.lent[f] = Some(lent.collect());
            for (slot, to) in uses.into_iter().enumerate() {
                all.extend(to.into_iter().flatten().map(|to| (f, slot, to)));
            }
        }
        // All that only pass it on to each other are lent together: drop until nothing changes.
        loop {
            let mut changed = false;
            for &(f, slot, (g, p)) in &all {
                if self.is_lent(f, slot) && !self.is_lent(g, p) {
                    if let Some(lent) = &mut self.lent[f] {
                        lent[slot] = false;
                    }
                    changed = true;
                }
            }
            if !changed {
                return;
            }
        }
    }
}
