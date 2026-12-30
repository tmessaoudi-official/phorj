//! `List.unique`, `List.difference`, `List.intersection`: membership by Phorj value equality. The
//! elements that can be map keys (int, bool, string) are looked up in a [`ValueSet`]; comparing every
//! pair made the three quadratic. Any other element is compared with `eq_val`, as before.

use crate::value::{alloc, HKey, Value, ValueSet};
use std::rc::Rc;

/// The values seen so far: answers "is an equal one here?".
#[derive(Default)]
struct Members {
    keys: ValueSet,
    /// Those that are no key. An int equals a decimal of the same number, so a key looks here too.
    others: Vec<Value>,
}

impl Members {
    fn of(xs: &[Value]) -> Result<Members, String> {
        let mut m = Members::default();
        for x in xs {
            m.add(x)?;
        }
        Ok(m)
    }

    fn add(&mut self, x: &Value) -> Result<(), String> {
        match HKey::from_value(x) {
            Some(k) => self.keys.insert(k).map(drop),
            None => alloc::push(&mut self.others, x.clone()),
        }
    }

    fn has(&self, x: &Value) -> Result<bool, String> {
        match HKey::from_value(x) {
            Some(k) if self.keys.contains(&k)? => return Ok(true),
            Some(_) => {}
            None => {
                for k in self.keys.iter() {
                    if k.to_value().equals(x)? {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(x.place_in(&self.others)?.is_some())
    }
}

/// `unique`: first-occurrence-order dedupe.
pub(super) fn list_unique(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(xs)] => {
            let mut seen = Members::default();
            let mut out: Vec<Value> = Vec::new();
            for x in xs.iter() {
                if !seen.has(x)? {
                    seen.add(x)?;
                    alloc::push(&mut out, x.clone())?;
                }
            }
            Ok(Value::List(Rc::new(out)))
        }
        _ => Err("List.unique expects (List<T>)".into()),
    }
}

/// The elements of `a` whose presence in `b` is `wanted`, in `a`'s order, duplicates kept.
fn select(a: &[Value], b: &[Value], wanted: bool) -> Result<Value, String> {
    let b = Members::of(b)?;
    let mut kept = Vec::new();
    for x in a {
        if b.has(x)? == wanted {
            alloc::push(&mut kept, x.clone())?;
        }
    }
    Ok(Value::List(Rc::new(kept)))
}

/// `difference(a, b)`: a's elements NOT present in b, by STRICT value equality (typed, NOT PHP
/// `array_diff`'s string coercion).
pub(super) fn list_difference(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(a), Value::List(b)] => select(a, b, false),
        _ => Err("List.difference expects (List<T>, List<T>)".into()),
    }
}

/// `intersection(a, b)`: a's elements ALSO present in b, strict.
pub(super) fn list_intersection(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(a), Value::List(b)] => select(a, b, true),
        _ => Err("List.intersection expects (List<T>, List<T>)".into()),
    }
}
