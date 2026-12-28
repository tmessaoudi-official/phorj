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
/// The cost, in rounds, from which an entry must prove itself, and the most doublings of its wait.
const DEAR: u32 = 8;
const DEAR_MOST: u32 = 4;
/// Places the table starts with, a power of two.
const PLACES: usize = 64;

/// The rounds of one loop since it last ran natively.
#[derive(Clone, Copy)]
struct Rounds {
    func: usize,
    head: usize,
    count: u32,
    at: u32,
    /// How often in a row a dear entry was not worth it: each time doubles the wait for the next one.
    dear: u32,
}

/// No loop starts here.
const NONE: Rounds = Rounds {
    func: usize::MAX,
    head: 0,
    count: 0,
    at: 0,
    dear: 0,
};

/// The rounds of every loop met so far, by open addressing. A loop keeps its place for good: where one could
/// take another's, two of them reset each other's count for ever and neither ran natively.
pub(super) struct LoopRounds {
    places: Vec<Rounds>,
    used: usize,
}

impl LoopRounds {
    pub(super) fn new() -> LoopRounds {
        LoopRounds {
            places: vec![NONE; PLACES],
            used: 0,
        }
    }

    /// The place of the loop, or the free one it would take.
    #[inline]
    fn find(places: &[Rounds], func: usize, head: usize) -> usize {
        let mask = places.len() - 1;
        let mut at = func.wrapping_mul(31).wrapping_add(head) & mask;
        // Ends: the table is never more than half full.
        while !(places[at].func == func && places[at].head == head) && places[at].func != NONE.func
        {
            at = (at + 1) & mask;
        }
        at
    }

    /// One more round of the loop: its place, and whether it is due.
    #[inline]
    fn round(&mut self, func: usize, head: usize) -> (usize, bool) {
        let mut at = LoopRounds::find(&self.places, func, head);
        if self.places[at].func == NONE.func {
            at = self.add(func, head);
        }
        let rounds = &mut self.places[at];
        rounds.count = rounds.count.saturating_add(1);
        (at, rounds.count >= rounds.at)
    }

    #[cold]
    fn add(&mut self, func: usize, head: usize) -> usize {
        self.used += 1;
        if self.used * 2 > self.places.len() {
            let mut larger = vec![NONE; self.places.len() * 2];
            for r in self.places.iter().filter(|r| r.func != NONE.func) {
                let at = LoopRounds::find(&larger, r.func, r.head);
                larger[at] = *r;
            }
            self.places = larger;
        }
        let at = LoopRounds::find(&self.places, func, head);
        self.places[at] = Rounds {
            func,
            head,
            count: 0,
            at: COMPILE_AT,
            dear: 0,
        };
        at
    }
}

impl Vm<'_> {
    /// The frame `fr` jumps back to `head`: where the loop ended when native code finished it, else
    /// `None` and the VM runs the next round.
    #[inline]
    pub(super) fn loop_round(&mut self, func: usize, head: usize, fr: usize) -> Option<usize> {
        let (at, due) = self.loop_rounds.as_mut()?.round(func, head);
        if !due {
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
            self.loop_rounds.as_mut()?.places[at].at = u32::MAX;
            return None;
        };
        // An entry copies what it takes, so it waits for rounds that cost as much. When the loop ends soon
        // after it, all of that is lost: a wait that keeps falling there would double the time.
        let cost = code.entry_cost(&self.stack[base..]);
        let rounds = &mut self.loop_rounds.as_mut()?.places[at];
        rounds.at = ENTER_AT.saturating_add(cost.saturating_mul(1 << rounds.dear));
        if rounds.count < rounds.at {
            return None;
        }
        rounds.count = 0;
        let outs = code.run(&self.stack[base..], self.frames.len());
        let mut cache = cache.borrow_mut();
        let Some((outs, worth)) = outs else {
            // Stopped before the end, or entered with other types: it is not tried again.
            let cause = code.stop_cause(&self.stack[base..]);
            cache.loop_redone(self.program, (func, head), cause);
            self.loop_rounds.as_mut()?.places[at].at = u32::MAX;
            return None;
        };
        cache.loop_runs += 1;
        if cost >= DEAR {
            let rounds = &mut self.loop_rounds.as_mut()?.places[at];
            rounds.dear = match worth {
                true => 0,
                false => (rounds.dear + 1).min(DEAR_MOST),
            };
        }
        for (slot, v) in outs {
            let idx = self.frame_slot(base, slot);
            let _: Value = std::mem::replace(&mut self.stack[idx], v);
        }
        Some(code.exit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// However many loops there are, and however their places collide, each keeps its own count.
    #[test]
    fn every_loop_keeps_its_count() {
        let mut table = LoopRounds::new();
        // `31 * func + head` is the same for 40 of them, and as many more follow one another.
        let same = (0..40).map(|f| (f, 31 * (40 - f)));
        let loops: Vec<(usize, usize)> = same.chain((0..200).map(|h| (50, h))).collect();
        for round in 1..COMPILE_AT {
            for &(func, head) in &loops {
                let (at, due) = table.round(func, head);
                assert_eq!((table.places[at].count, due), (round, false));
            }
        }
        for &(func, head) in &loops {
            assert!(table.round(func, head).1, "loop {func} {head} is due");
        }
        assert_eq!(table.used, loops.len());
        assert!(
            table.places.len() < loops.len() * 5,
            "the table stays small"
        );
    }
}
