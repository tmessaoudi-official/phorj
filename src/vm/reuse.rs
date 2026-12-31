//! `NativeEval::Update` calls: `xs = List.append(xs, v)` reuses the storage of `xs`
//! (PERF-LIST-APPEND-QUADRATIC).
//!
//! The bytecode is `<read xs>; <v>; CallNative; <store xs>`: at the call the collection is held twice,
//! by its place and by the argument on the stack, so the native would copy all of it on every pass.
//! The store that follows overwrites the place anyway, so the place is released first (it holds `Unit`
//! while the native runs) and the argument is the only reference. The same reasoning as the
//! `s = s + x` peephole in [`super::concat`], for every kind of place: a local, a field, a static, an
//! element.
//!
//! The empty place is never seen: an `Update` native runs no program code, and between the call and
//! the store only constants and other locals are pushed ([`Vm::store_after`]). A place that holds
//! another collection than the argument is left alone, and so is a collection that a third binding
//! holds: the native then copies it.

use super::Vm;
use crate::chunk::Op;
use crate::native::NativeEval;
use crate::value::{unshared_element, Value};

/// How far past the call [`Vm::store_after`] looks: `xs.append(a).append(b)` is six ops.
const STORE_SCAN: usize = 16;

impl Vm<'_> {
    /// Run the `Update` native `f` on the top `argc` values and push its result.
    pub(super) fn call_update(
        &mut self,
        f: fn(&mut [Value]) -> Result<Value, String>,
        argc: usize,
        (func, fr): (usize, usize),
    ) -> Result<(), String> {
        let start = self.pop_n_start(argc);
        let id = self.stack[start].storage_id();
        // Unshared already (a temporary): nothing to release.
        let store = match id {
            Some(_) if !self.stack[start].storage_is_unique() => self.store_after(func, fr),
            _ => None,
        };
        let released = store.is_some_and(|at| {
            self.with_place(at, start, (func, fr), |place| {
                let same = place.storage_id() == id;
                if same {
                    *place = Value::Unit;
                }
                same
            })
        });
        let result = f(&mut self.stack[start..]);
        if let (Err(_), true, Some(at)) = (&result, released, store) {
            // The place gets its value back as the native left it (`NativeEval::Update`).
            let old = self.stack[start].clone();
            self.with_place(at, start, (func, fr), |place| {
                *place = old;
                true
            });
        }
        self.stack.truncate(start);
        self.stack.push(result?);
        Ok(())
    }

    /// The op index of the store the current native's result goes to, when only constants, locals and
    /// further `Update` calls or joins on that same result lie between (`xs = xs.append(a).append(b)`,
    /// `s = s + a + b`). None of those can fail or run program code, and a local read there is not the stored one.
    pub(super) fn store_after(&self, func: usize, fr: usize) -> Option<usize> {
        let code = &self.program.functions[func].chunk.code;
        let from = self.frames[fr].ip;
        let mut pushed = 0;
        let mut at = from;
        while at < code.len() && at - from < STORE_SCAN {
            match code[at] {
                Op::Const(_) | Op::GetLocal(_) => pushed += 1,
                Op::Concat(n) if n == pushed + 1 => pushed = 0,
                Op::CallNative(idx, argc) if argc == pushed + 1 => {
                    let NativeEval::Update(_) = crate::native::registry()[idx].eval else {
                        return None;
                    };
                    pushed = 0;
                }
                Op::SetLocal(slot) | Op::SetIndexLocal(slot) | Op::SetPathLocal(slot, _)
                    if pushed == 0 =>
                {
                    let read = |op: &Op| matches!(op, Op::GetLocal(s) if *s == slot);
                    return (!code[from..at].iter().any(read)).then_some(at);
                }
                Op::SetField(_) | Op::SetFieldOrHook(..) | Op::SetStatic(_) if pushed == 0 => {
                    return Some(at)
                }
                _ => return None,
            }
            at += 1;
        }
        None
    }

    /// Run `f` on the value the store at op `at` will overwrite; `start` is the stack index of the
    /// native's first argument, just above what the store consumes besides the value (an instance, or
    /// the indices). `false` when that value cannot be reached without a copy, or a setter hook runs.
    pub(super) fn with_place(
        &mut self,
        at: usize,
        start: usize,
        (func, fr): (usize, usize),
        f: impl FnOnce(&mut Value) -> bool,
    ) -> bool {
        let base = self.frames[fr].slot_base;
        match self.program.functions[func].chunk.code[at] {
            Op::SetLocal(slot) => {
                let i = self.frame_slot(base, slot);
                f(&mut self.stack[i])
            }
            Op::SetIndexLocal(slot) => self.with_element(base + slot, start - 1..start, f),
            Op::SetPathLocal(slot, depth) => {
                self.with_element(base + slot, start - depth..start, f)
            }
            Op::SetStatic(idx) => match &mut self.statics.borrow_mut()[idx] {
                Some(v) => f(v),
                None => false,
            },
            Op::SetField(name) | Op::SetFieldOrHook(name, _) => {
                let Value::Instance(inst) = &self.stack[start - 1] else {
                    return false;
                };
                if let Op::SetFieldOrHook(_, hook) = self.program.functions[func].chunk.code[at] {
                    if self.runtime_hook(inst, hook, (func, at)).is_some() {
                        return false; // the setter may read the old value
                    }
                }
                let Some(slot) = self.cached_slot(inst, name, (func, at)) else {
                    return false;
                };
                let mut fields = inst.fields.borrow_mut();
                fields[slot].as_mut().is_some_and(f)
            }
            _ => false,
        }
    }

    /// `f` on the element that the indices at `path` select in the container at `slot`.
    fn with_element(
        &mut self,
        slot: usize,
        path: std::ops::Range<usize>,
        f: impl FnOnce(&mut Value) -> bool,
    ) -> bool {
        let (locals, above) = self.stack.split_at_mut(path.start);
        unshared_element(&mut locals[slot], &above[..path.len()]).is_some_and(f)
    }
}
