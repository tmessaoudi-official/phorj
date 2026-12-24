//! Freeing a value without a stack frame per link.
//!
//! An object that is the last holder of another frees it, which frees the next: Rust's own drop recurses
//! once per link, and a list of a few million nodes overflowed any stack (DROP-CHAIN-OVERFLOW). Past
//! [`MAX_DEPTH`] links the rest waits in a list that the outermost drop empties. A type can only refer
//! to itself through an object, an enum value or a closure, so those three are where every chain passes.

use super::{ClosureData, EnumVal, Instance, Value};
use std::cell::{Cell, RefCell};

/// How many links one drop follows on the native stack.
const MAX_DEPTH: u32 = 256;

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    static LATER: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

impl Value {
    /// Whether freeing this value can free others.
    #[inline]
    fn holds_more(&self) -> bool {
        !matches!(
            self,
            Value::Int(_)
                | Value::Float(_)
                | Value::Bool(_)
                | Value::Str(_)
                | Value::Decimal { .. }
                | Value::Bytes(_)
                | Value::Unit
                | Value::Null
        )
    }
}

/// Free `v`, now or, too deep, when the outermost drop gets to it.
fn free(v: Value) {
    let depth = DEPTH.get();
    if depth >= MAX_DEPTH {
        // Only at the end of the thread is the list gone: then `v` is dropped here after all.
        let _ = LATER.try_with(|l| l.borrow_mut().push(v));
        return;
    }
    DEPTH.set(depth + 1);
    drop(v);
    DEPTH.set(depth);
    if depth == 0 {
        empty_list();
    }
}

#[cold]
fn next() -> Option<Value> {
    LATER.try_with(|l| l.borrow_mut().pop()).ok().flatten()
}

#[inline]
fn empty_list() {
    let waiting = LATER.try_with(|l| !l.borrow().is_empty());
    while waiting == Ok(true) {
        let Some(v) = next() else { return };
        DEPTH.set(1);
        drop(v);
        DEPTH.set(0);
    }
}

#[inline]
fn free_from(v: &mut Value) {
    if v.holds_more() {
        free(std::mem::replace(v, Value::Unit));
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.fields
            .get_mut()
            .iter_mut()
            .flatten()
            .for_each(free_from);
    }
}

impl Drop for EnumVal {
    fn drop(&mut self) {
        self.payload.iter_mut().for_each(free_from);
    }
}

impl Drop for ClosureData {
    fn drop(&mut self) {
        match self {
            ClosureData::Tree {
                env, this_capture, ..
            } => {
                env.iter_mut().for_each(|(_, v)| free_from(v));
                this_capture.iter_mut().for_each(free_from);
            }
            ClosureData::Byte { captures, .. } => captures.iter_mut().for_each(free_from),
            ClosureData::Named(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{ClassLayout, Payload};
    use std::rc::Rc;

    fn link(kind: usize, rest: Value) -> Value {
        match kind {
            0 => Value::Instance(Rc::new(Instance {
                class: "Node".into(),
                layout: ClassLayout::new(vec!["next".into()]),
                fields: RefCell::new(vec![Some(rest)]),
            })),
            1 => Value::Enum(Rc::new(EnumVal {
                ty: "Chain".into(),
                variant: "Link".into(),
                payload: Payload::from_vec(vec![Value::Int(1), rest]),
            })),
            2 => Value::Closure(Rc::new(ClosureData::Byte {
                func: 0,
                captures: vec![rest],
            })),
            _ => link(0, Value::List(Rc::new(vec![rest]))),
        }
    }

    /// Every link is freed, once, and none takes a stack frame of its own: this thread has 2 MB.
    #[test]
    fn a_long_chain_is_freed_whole() {
        for kind in 0..4 {
            let end = Rc::new(vec![Value::Unit]);
            let mut chain = Value::List(end.clone());
            for _ in 0..200_000 {
                chain = link(kind, chain);
            }
            // Held twice: the shared part stays.
            let shared = chain.clone();
            drop(link(kind, chain));
            assert_eq!(Rc::strong_count(&end), 2);
            drop(shared);
            assert_eq!(Rc::strong_count(&end), 1, "kind {kind}");
            assert_eq!(DEPTH.get(), 0);
        }
    }
}
