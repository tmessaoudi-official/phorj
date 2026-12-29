//! What a local may hold when a round of a loop starts. The walk reads a loop body once, so a read placed
//! before the write sees a value of the round before: at the top of a loop each local the body writes holds
//! the join of its start and of all that a round leaves in it. The walk is repeated until that join stands
//! still; only the last walk, which changed nothing, proves anything.

use super::*;

/// The local at frame position `s`: the entry locals first, then those the body has pushed.
pub(super) fn cell<'a>(
    env: &'a mut [AbsVal],
    st: &'a mut [AbsVal],
    s: usize,
) -> Option<&'a mut AbsVal> {
    let known = env.len();
    if s < known {
        env.get_mut(s)
    } else {
        st.get_mut(s - known)
    }
}

pub(super) struct Carried {
    /// (loop header, slot, value at the top of a round), for the locals written in that loop.
    tops: Vec<(usize, usize, AbsVal)>,
    /// Every reachable `SetLocal` of the function: (ip, slot).
    writes: Vec<(usize, usize)>,
    moved: bool,
    grow: Grow,
}

/// How a value at the top of a loop takes in another one.
#[derive(Clone, Copy, PartialEq)]
enum Grow {
    /// The interval that holds both.
    Hull,
    /// Unknown, if the interval would have to grow.
    Widen,
    /// Unknown.
    Nothing,
}

/// Walks with each way to grow, before the next one.
const PATIENCE: usize = 4;

impl Carried {
    /// Repeat `walk` until the values at the top of every loop stand still; its last result.
    pub(super) fn settle<T>(
        code: &[Op],
        reach: &[bool],
        mut walk: impl FnMut(&mut Carried) -> Option<T>,
    ) -> Option<T> {
        let writes: Vec<(usize, usize)> = code
            .iter()
            .enumerate()
            .filter(|&(ip, _)| reach[ip])
            .filter_map(|(ip, op)| match op {
                Op::SetLocal(s) => Some((ip, *s)),
                _ => None,
            })
            .collect();
        let mut carried = Carried {
            tops: Vec::new(),
            writes,
            moved: false,
            grow: Grow::Hull,
        };
        // The first walk that knows nothing may still move values, the one after it cannot.
        for round in 0..2 * PATIENCE + 2 {
            carried.moved = false;
            carried.grow = match round / PATIENCE {
                0 => Grow::Hull,
                1 => Grow::Widen,
                _ => Grow::Nothing,
            };
            let out = walk(&mut carried)?;
            if !carried.moved {
                return Some(out);
            }
        }
        None
    }

    /// The top of the loop `[h, e]`: set what the body writes, but for the slots `apart` that the
    /// analysis bounds by itself (counters, accumulators).
    pub(super) fn enter(
        &mut self,
        (h, e): (usize, usize),
        env: &mut [AbsVal],
        st: &mut [AbsVal],
        apart: impl Fn(usize) -> bool,
    ) {
        for i in 0..self.writes.len() {
            let (ip, s) = self.writes[i];
            if !(h..=e).contains(&ip) || apart(s) {
                continue;
            }
            // A slot that is no local yet belongs to a declaration inside the body.
            let Some(v) = cell(env, st, s) else {
                continue;
            };
            *v = self.join(h, s, *v, true);
        }
    }

    /// The end of a round of the loop at `h`. The loop is left at its top, where the guard is, so what comes
    /// after it finds the values of the top: the start, when no round ran.
    pub(super) fn leave(&mut self, h: usize, env: &mut [AbsVal], st: &mut [AbsVal]) {
        for i in 0..self.tops.len() {
            let (top, s, _) = self.tops[i];
            if top != h {
                continue;
            }
            let left = cell(env, st, s).map_or_else(AbsVal::none, |v| *v);
            let joined = self.join(h, s, left, false);
            if let Some(v) = cell(env, st, s) {
                *v = joined;
            }
        }
    }

    fn join(&mut self, h: usize, s: usize, v: AbsVal, first: bool) -> AbsVal {
        let plain = if self.grow == Grow::Nothing {
            AbsVal::none()
        } else {
            AbsVal {
                acc_src: None,
                growth: None,
                ..v
            }
        };
        let Some((_, _, top)) = self
            .tops
            .iter_mut()
            .find(|(top, slot, _)| (*top, *slot) == (h, s))
        else {
            if first {
                self.tops.push((h, s, plain));
            }
            return plain;
        };
        let iv = match (top.iv, plain.iv) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            _ => None,
        };
        let iv = iv.filter(|_| self.grow == Grow::Hull || iv == top.iv);
        let coll = top.coll.filter(|_| top.coll == plain.coll);
        let next = AbsVal { iv, coll, ..plain };
        self.moved |= next != *top;
        *top = next;
        next
    }
}
