//! The run context of a loop compiled on its own ([`crate::jit::loops`]): its arguments in, its
//! assigned locals out.

use super::*;
use crate::value::HKey;

/// How [`rt_u_loop_out`] reads the word it is given.
pub(in crate::jit) const LOOP_INT: i64 = 0;
pub(in crate::jit) const LOOP_BOOL: i64 = 1;
pub(in crate::jit) const LOOP_STR: i64 = 2;
pub(in crate::jit) const LOOP_FLOAT: i64 = 3;

#[cfg(test)]
thread_local! {
    /// The most values a loop or a function of this thread still held at its end, its arguments among them.
    static MOST_HELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// What this thread did in a helper although native code can do it inline: a list of keys or values made for no
    /// memo to keep, a lookup, and a write to a map.
    pub(super) static SLOW_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The texts of a boxed list this thread read in the helper.
    pub(super) static LIST_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The most values a loop or a function left behind since the last call: a leak changes no output.
#[cfg(test)]
pub(in crate::jit) fn take_most_held() -> usize {
    MOST_HELD.with(std::cell::Cell::take)
}

/// The reads and writes of a map that native code did not do inline, since the last call.
#[cfg(test)]
pub(in crate::jit) fn take_slow_calls() -> usize {
    SLOW_CALLS.with(std::cell::Cell::take)
}

/// The texts read by [`rt_u_index`] since the last call.
#[cfg(test)]
pub(in crate::jit) fn take_list_reads() -> usize {
    LIST_READS.with(std::cell::Cell::take)
}

impl UbCtx {
    /// The word of an argument. A list of integers is copied into a record, which the code reads with
    /// one load per element; `SHARED` keeps a release from recycling it. A small map with short keys is
    /// copied into the arena, where the code looks keys up itself.
    pub(in crate::jit) fn loop_arg(&mut self, v: &Value) -> i64 {
        match v {
            Value::Int(n) => *n,
            Value::Bool(b) => i64::from(*b),
            Value::Float(f) => f.to_bits() as i64,
            Value::List(xs) if matches!(xs.first(), Some(Value::Int(_))) => {
                let Some(idx) = self.acc_take_record() else {
                    return self.alloc(v.clone());
                };
                self.acc_grow_to(idx, xs.len() * 8);
                self.acc_recs[idx].len = 0;
                for x in xs.iter() {
                    let Value::Int(n) = x else {
                        unreachable!("the loop entry took a list of integers")
                    };
                    self.acc_push(idx, &n.to_le_bytes());
                }
                UB_TAG_ACL | UB_TAG_SHARED | idx as i64
            }
            Value::Map(m) => self
                .flat_loop_map(m)
                .unwrap_or_else(|| self.alloc(v.clone())),
            other => self.alloc(other.clone()),
        }
    }

    /// The map in the arena; `None` when a key is too long for a slot, or it would take much of the
    /// arena the loop itself needs.
    fn flat_loop_map(&mut self, m: &crate::value::ValueMap<Value>) -> Option<i64> {
        // Two slots for a pair, and at most one for its buckets.
        if m.len() as u64 * 3 > UB_SEALED_SLOTS / 4 {
            return None;
        }
        let pair = |(k, v): &(HKey, Value)| match (k, v) {
            (HKey::Str(s), Value::Int(n)) if s.len() <= crate::phstr::INLINE_CAP => {
                Some((s.as_bytes().to_vec(), s.cached_hash(), *n))
            }
            _ => None,
        };
        let pairs: Vec<_> = m.iter().map(pair).collect::<Option<_>>()?;
        seal_flat_entries(self, &pairs)
    }

    /// Counts what native code still holds at its end ([`take_most_held`]).
    #[cfg(test)]
    pub(in crate::jit) fn note_held(&self) {
        let boxed = self.handles.len() - self.n_pinned - self.free.len();
        let records = self.acc_next as usize - self.acc_free.len() - self.memo_records;
        let held = boxed + records + self.sets.held() + self.small_maps.held();
        MOST_HELD.with(|most| most.set(most.get().max(held)));
    }

    /// The locals handed back, once the code has returned; `None` when one could not be read.
    pub(in crate::jit) fn end_loop(&mut self) -> Option<Vec<Value>> {
        #[cfg(test)]
        self.note_held();
        self.handles.truncate(self.n_pinned);
        self.free.clear();
        self.loop_outs.drain(..).collect()
    }
}

/// A local the loop assigned, at its end.
pub(in crate::jit) extern "C" fn rt_u_loop_out(ctx: *mut UbCtx, word: i64, repr: i64) {
    let ctx = unsafe { &mut *ctx };
    let out = match repr {
        LOOP_INT => Some(Value::Int(word)),
        LOOP_BOOL => Some(Value::Bool(word != 0)),
        LOOP_FLOAT => Some(Value::Float(f64::from_bits(word as u64))),
        LOOP_STR => ctx.materialize(word, 2),
        _ => None,
    };
    ctx.loop_outs.push(out);
}
