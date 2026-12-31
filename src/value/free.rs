//! Freeing a value without a stack frame per link.
//!
//! An object that is the last holder of another frees it, which frees the next: Rust's own drop recurses
//! once per link, and a list of a few million nodes overflowed any stack (DROP-CHAIN-OVERFLOW). Past
//! [`MAX_DEPTH`] links the rest waits in a list that the outermost drop empties. A type can only refer
//! to itself through an object, an enum value, a closure or a container of a JSON document, so those are where
//! every chain passes.

use super::{ClosureData, EnumVal, Instance, Linked, Links, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many links one drop follows on the native stack.
const MAX_DEPTH: u32 = 256;

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    static LATER: RefCell<Vec<Vec<Value>>> = const { RefCell::new(Vec::new()) };
    /// Whether that list may hold something: asked at every outermost drop.
    static WAITING: Cell<bool> = const { Cell::new(false) };
}

/// How many waiting values share a block. The list is written when the memory may be used up: it grows
/// without a large request, by memory that the values freed meanwhile leave behind.
const BLOCK: usize = 1024;

/// Put `v` last on the list. With no memory even for that `v` is not freed.
fn wait(later: &mut Vec<Vec<Value>>, v: Value) {
    match later.last_mut() {
        Some(block) if block.len() < BLOCK => block.push(v),
        _ => {
            let mut block = Vec::new();
            if block.try_reserve_exact(BLOCK).is_err() || later.try_reserve(1).is_err() {
                return std::mem::forget(v);
            }
            block.push(v);
            later.push(block);
        }
    }
}

impl Value {
    /// Whether freeing this value can free others.
    #[inline]
    fn holds_more(&self) -> bool {
        if let Value::Json(node) = self {
            return node.holds_values();
        }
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
        WAITING.set(true);
        // Only at the end of the thread is the list gone: then `v` is dropped here after all.
        let _ = LATER.try_with(|l| wait(&mut l.borrow_mut(), v));
        return;
    }
    DEPTH.set(depth + 1);
    drop(v);
    DEPTH.set(depth);
    if depth == 0 && WAITING.get() {
        empty_list();
    }
}

#[cold]
fn next() -> Option<Value> {
    let last = LATER.try_with(|l| {
        let mut later = l.borrow_mut();
        let v = later.last_mut()?.pop();
        // The last block stays until nothing waits: the next value may need it at once.
        if v.is_none() || later.len() > 1 && later.last().is_some_and(Vec::is_empty) {
            later.pop();
        }
        v
    });
    last.ok().flatten()
}

#[cold]
fn empty_list() {
    while let Some(v) = next() {
        DEPTH.set(1);
        drop(v);
        DEPTH.set(0);
    }
    WAITING.set(false);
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

impl<T: Linked> Drop for Links<T> {
    #[inline]
    fn drop(&mut self) {
        if let Some(last) = Rc::get_mut(&mut self.0) {
            last.each_value(free_from);
        }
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
    #[cfg(feature = "json")]
    use crate::value::LazyJson;
    use crate::value::{ClassLayout, HKey, JsonNode, Payload, ValueMap};

    fn link(kind: usize, rest: Value) -> Value {
        match kind {
            0 => Value::Instance(Rc::new(Instance {
                class: "Node".into(),
                layout: ClassLayout::new(vec!["next".into()]),
                fields: RefCell::new([Some(rest)].into()),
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
            3 => link(0, Value::List(Rc::new(vec![rest]))),
            4 => Value::Json(JsonNode::Array(Links::new(vec![Value::Unit, rest]))),
            5 => {
                let mut map = ValueMap::default();
                map.insert(HKey::Int(0), rest).unwrap();
                Value::Json(JsonNode::Object(Links::new(map)))
            }
            #[cfg(feature = "json")]
            _ => {
                let Value::Json(read) = link(4, rest) else {
                    unreachable!()
                };
                Value::Json(JsonNode::Later(Rc::new(LazyJson {
                    src: "[".into(),
                    start: 0,
                    held: 0,
                    cached: read.into(),
                })))
            }
            #[cfg(not(feature = "json"))]
            _ => link(4, rest),
        }
    }

    /// Every link is freed, once, and none takes a stack frame of its own: this thread has 2 MB.
    #[test]
    fn a_long_chain_is_freed_whole() {
        for kind in 0..7 {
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
            assert_eq!(LATER.with_borrow(Vec::len), 0);
        }
    }

    /// Many values wait at once: what the last link holds, where the chain is as long as one drop follows.
    #[test]
    fn what_waits_is_freed_whole() {
        for links in MAX_DEPTH - 3..MAX_DEPTH + 3 {
            let end = Rc::new(vec![Value::Unit]);
            let wide = (0..5_000).map(|_| link(0, link(2, Value::List(end.clone()))));
            let mut chain = Value::List(Rc::new(wide.collect()));
            for _ in 0..links {
                chain = link(1, chain);
            }
            assert_eq!(Rc::strong_count(&end), 5_001);
            drop(chain);
            assert_eq!(Rc::strong_count(&end), 1, "{links} links");
            assert_eq!(LATER.with_borrow(Vec::len), 0, "{links} links");
        }
    }
}
