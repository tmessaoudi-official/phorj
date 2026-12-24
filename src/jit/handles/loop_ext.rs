//! The run context of a loop compiled on its own ([`crate::jit::loops`]): its arguments in, its
//! assigned locals out.

use super::*;

/// How [`rt_u_loop_out`] reads the word it is given.
pub(in crate::jit) const LOOP_INT: i64 = 0;
pub(in crate::jit) const LOOP_BOOL: i64 = 1;
pub(in crate::jit) const LOOP_STR: i64 = 2;
pub(in crate::jit) const LOOP_FLOAT: i64 = 3;

impl UbCtx {
    /// The word of an argument. A list of integers is copied into a record, which the code reads with
    /// one load per element; `SHARED` keeps a release from recycling it.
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
            other => self.alloc(other.clone()),
        }
    }

    /// The locals handed back, once the code has returned; `None` when one could not be read.
    pub(in crate::jit) fn end_loop(&mut self) -> Option<Vec<Value>> {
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
