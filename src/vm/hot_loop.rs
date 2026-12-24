//! When a loop leaves the interpreter: the VM counts the jumps back to each loop head and hands a hot
//! one to native code ([`crate::jit::LoopCode`]). A function the JIT took whole never comes here.

use super::Vm;
use crate::jit::LoopCode;
use crate::value::Value;
use std::rc::Rc;

/// Rounds a loop runs on the VM before it is compiled: about what the compile itself costs.
const COMPILE_AT: u32 = 4096;
/// Rounds the VM runs before each native entry, so a loop of a few rounds inside another one does not
/// pay an entry every time.
const ENTER_AT: u32 = 32;
/// Loops counted at the same time; two that meet in one entry take it from each other.
const TRACKED: usize = 64;

/// The rounds of one loop since it last ran natively.
#[derive(Clone, Copy)]
pub(super) struct Rounds {
    func: usize,
    head: usize,
    count: u32,
    at: u32,
}

impl Rounds {
    /// No loop starts here.
    const NONE: Rounds = Rounds {
        func: usize::MAX,
        head: 0,
        count: 0,
        at: 0,
    };

    pub(super) fn table() -> Vec<Rounds> {
        vec![Rounds::NONE; TRACKED]
    }
}

impl Vm<'_> {
    /// The frame `fr` jumps back to `head`: where the loop ended when native code finished it, else
    /// `None` and the VM runs the next round.
    #[inline]
    pub(super) fn loop_round(&mut self, func: usize, head: usize, fr: usize) -> Option<usize> {
        let at = (func.wrapping_mul(31) + head) % TRACKED;
        let rounds = self.loop_rounds.get_mut(at)?;
        if rounds.func != func || rounds.head != head {
            *rounds = Rounds {
                func,
                head,
                count: 0,
                at: COMPILE_AT,
            };
        }
        rounds.count = rounds.count.saturating_add(1);
        if rounds.count < rounds.at {
            return None;
        }
        self.enter_loop(func, head, fr, at)
    }

    #[cold]
    fn enter_loop(&mut self, func: usize, head: usize, fr: usize, at: usize) -> Option<usize> {
        let cache = self.jit.clone()?;
        let base = self.frames[fr].slot_base;
        let known = cache.borrow().loops.get(&(func, head)).cloned();
        let code = match known {
            Some(code) => code,
            None => {
                let code =
                    LoopCode::compile_or_explain(self.program, func, head, &self.stack[base..]);
                let code = code.map(Rc::new);
                cache.borrow_mut().loops.insert((func, head), code.clone());
                code
            }
        };
        let Some(code) = code else {
            self.loop_rounds[at].at = u32::MAX;
            return None;
        };
        // An entry copies what it takes, so it waits for rounds that cost as much.
        let wait = ENTER_AT.saturating_add(code.entry_cost(&self.stack[base..]));
        self.loop_rounds[at].at = wait;
        if self.loop_rounds[at].count < wait {
            return None;
        }
        self.loop_rounds[at].count = 0;
        let outs = code.run(&self.stack[base..], self.frames.len());
        let mut cache = cache.borrow_mut();
        let Some(outs) = outs else {
            // Stopped before the end, or entered with other types: it is not tried again.
            cache.loop_redos += 1;
            cache.loops.insert((func, head), None);
            self.loop_rounds[at].at = u32::MAX;
            return None;
        };
        cache.loop_runs += 1;
        for (slot, v) in outs {
            let idx = self.frame_slot(base, slot);
            let _: Value = std::mem::replace(&mut self.stack[idx], v);
        }
        Some(code.exit)
    }
}
