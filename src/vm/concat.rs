//! `Op::Concat` — string concatenation and interpolation, split out of `exec.rs` (Invariant 13) when
//! the DEC-431 B accumulator peephole made the arm the largest in the dispatch match.

use super::Vm;
use crate::value::{alloc, faults::FAULT_OUT_OF_MEMORY, Value};

impl Vm<'_> {
    /// The body of the `Op::Concat(n)` arm.
    ///
    /// The ACCUMULATOR (DEC-431 B), `s = s + x` and `s = "{s}…"`: the bytecode is `<read s>; <x>;
    /// Concat; <store s>`, so here the accumulator is held twice, by its place and by the stack copy,
    /// and joining would copy the whole string every iteration: quadratic. The store overwrites the
    /// place anyway, so the place is released now (see [`super::reuse`], which finds it: a local, a
    /// field, a static, an element) and the string grows in place, amortised O(1), as PHP's `.=` does.
    ///
    /// The parts are already evaluated and on the stack: a self-reference (`s = s + s`) holds a third
    /// reference, so the string is not free and is copied; and nothing runs between here and the
    /// store, so the placeholder is never seen.
    pub(super) fn exec_concat(
        &mut self,
        n: usize,
        (func, fr): (usize, usize),
    ) -> Result<(), String> {
        let mut parts = self.split_off(n);
        if let Some(id) = parts.first().and_then(Value::storage_id) {
            let start = self.stack.len();
            let mut released = None;
            if !parts[0].storage_is_unique() {
                if let Some(at) = self.store_after(func, fr) {
                    let same = self.with_place(at, start, (func, fr), |place| {
                        let same = place.storage_id() == Some(id);
                        if same {
                            *place = Value::Unit;
                        }
                        same
                    });
                    released = same.then_some(at);
                }
            }
            let free = parts[0].storage_is_unique();
            if let (false, Some(at)) = (free, released) {
                // A third binding holds it: it is copied below, and the copy may be refused.
                let held = parts[0].clone();
                self.with_place(at, start, (func, fr), |place| {
                    *place = held;
                    true
                });
            }
            if let ([Value::Str(acc), rest @ ..], true) = (parts.as_mut_slice(), free) {
                let before = acc.len();
                let grown = rest.iter().try_for_each(|v| {
                    let fits = match v {
                        Value::Str(t) => acc.append_in_place(t.as_bytes()),
                        v => acc.append_in_place(display(v)?.as_bytes()),
                    };
                    // Held once, and the text is UTF-8: only the memory can refuse.
                    fits.then_some(())
                        .ok_or_else(|| FAULT_OUT_OF_MEMORY.to_string())
                });
                if let Err(msg) = grown {
                    // A `finally` may still read the place: it holds what it held.
                    acc.truncate_in_place(before);
                    let old = parts.swap_remove(0);
                    if let Some(at) = released {
                        self.with_place(at, start, (func, fr), |place| {
                            *place = old;
                            true
                        });
                    }
                    return Err(msg);
                }
                self.concat_in_place += 1;
                self.stack.push(parts.swap_remove(0));
                return Ok(());
            }
        }
        // Two-`Str` fast path (`a + b`, the dominant concat shape): the single-sourced
        // `PhStr::concat` kernel — short results stay inline, no display round-trip.
        if let [Value::Str(a), Value::Str(b)] = parts.as_slice() {
            let joined = crate::phstr::PhStr::concat(a, b)?;
            self.stack.push(Value::Str(joined));
        } else {
            let mut s = String::new();
            for v in &parts {
                match v {
                    Value::Str(t) => alloc::push_str(&mut s, t)?, // no copy of a text that may be large
                    v => alloc::push_str(&mut s, &display(v)?)?,
                }
            }
            self.stack.push(Value::Str(s.into()));
        }
        Ok(())
    }
}

/// The text `v` has inside an interpolation.
fn display(v: &Value) -> Result<String, String> {
    v.as_display()
        .ok_or_else(|| format!("cannot interpolate {} into a string", v.type_name()))
}
