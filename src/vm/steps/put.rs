//! Putting a value on the stack, or from one place on it to another ([`crate::value::place`]).

use crate::value::place::{copy, fill, give, give_made, shift};
use crate::value::{Fields, Value};
use std::cell::Ref;

/// One more place on `stack`, which holds nothing. `push` would make the `Unit` elsewhere and move it, as it asks for
/// the room afterwards.
#[inline(always)]
fn place(stack: &mut Vec<Value>) {
    stack.extend((0..1).map(|_| Value::Unit));
}

/// What `make` makes on top of `stack`.
#[inline(always)]
pub(in crate::vm) fn made(stack: &mut Vec<Value>, make: impl FnOnce() -> Value) {
    place(stack);
    if let Some(top) = stack.last_mut() {
        fill(top, make());
    }
}

/// `v` on top of `stack`.
#[inline(always)]
pub(in crate::vm) fn moved(stack: &mut Vec<Value>, v: Value) {
    place(stack);
    if let Some(top) = stack.last_mut() {
        give(top, v);
    }
}

/// What a function made on top of `stack`; the fault leaves the stack as it was.
#[inline(always)]
pub(in crate::vm) fn result(
    stack: &mut Vec<Value>,
    made: Result<Value, String>,
) -> Result<(), String> {
    place(stack);
    let given = match stack.last_mut() {
        Some(top) => give_made(top, made),
        None => Ok(()),
    };
    if given.is_err() {
        stack.pop();
    }
    given
}

/// A copy of `from`, which is elsewhere, on top of `stack`.
#[inline(always)]
pub(in crate::vm) fn copy_of(stack: &mut Vec<Value>, from: &Value) {
    place(stack);
    if let Some(top) = stack.last_mut() {
        copy(top, from);
    }
}

/// A copy of what `find` finds in `stack` or in `consts` on top of the stack; `false`: it found nothing, and the stack is as it was.
#[inline(always)]
pub(in crate::vm) fn found(
    stack: &mut Vec<Value>,
    consts: &[Value],
    find: impl for<'v> FnOnce(&'v [Value], &'v [Value]) -> Option<&'v Value>,
) -> bool {
    place(stack);
    if let Some((top, below)) = stack.split_last_mut() {
        if let Some(v) = find(below, consts) {
            copy(top, v);
            return true;
        }
    }
    stack.pop();
    false
}

/// The same for the field that `find` finds in the object at `at`.
#[inline(always)]
pub(in crate::vm) fn found_field(
    stack: &mut Vec<Value>,
    at: usize,
    find: impl for<'v> FnOnce(&'v Value) -> Option<(Ref<'v, Fields>, usize)>,
) -> bool {
    place(stack);
    if let Some((top, below)) = stack.split_last_mut() {
        if let Some((fields, slot)) = find(&below[at]) {
            if let Some(v) = &fields[slot] {
                copy(top, v);
                return true;
            }
        }
    }
    stack.pop();
    false
}

/// What `make` puts on top of `stack`, which it sees up to there; `false`: it put nothing, and the stack is as it was.
#[inline(always)]
pub(in crate::vm) fn put_by(
    stack: &mut Vec<Value>,
    make: impl FnOnce(&[Value], &mut Value) -> bool,
) -> bool {
    place(stack);
    if let Some((top, below)) = stack.split_last_mut() {
        if make(below, top) {
            return true;
        }
    }
    stack.pop();
    false
}

/// The value on top goes to `at`, which is below it.
#[inline(always)]
pub(in crate::vm) fn down(stack: &mut Vec<Value>, at: usize) {
    if let Some((top, below)) = stack.split_last_mut() {
        if let Some(to) = below.get_mut(at) {
            shift(to, top);
        }
    }
    let rest = stack.len().saturating_sub(1);
    stack.truncate(rest);
}

/// Of `stack` from `base` on only the value at `at` stays.
#[inline(always)]
pub(in crate::vm) fn only(stack: &mut Vec<Value>, base: usize, at: usize) {
    if at > base {
        let (below, above) = stack.split_at_mut(at);
        if let (Some(to), Some(from)) = (below.get_mut(base), above.first_mut()) {
            shift(to, from);
        }
    }
    stack.truncate(base + 1);
}
