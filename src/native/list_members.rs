//! `List.unique`, `List.difference`, `List.intersection`: membership by Phorj value equality. The
//! elements that can be map keys (int, bool, string) are looked up in a [`ValueSet`]; comparing every
//! pair made the three quadratic. Any other element is compared with `eq_val`, as before.

use crate::value::{HKey, Value, ValueSet};
use std::rc::Rc;

/// The values seen so far: answers "is an equal one here?".
#[derive(Default)]
struct Members {
    keys: ValueSet,
    /// Those that are no key. An int equals a decimal of the same number, so a key looks here too.
    others: Vec<Value>,
}

impl Members {
    fn of(xs: &[Value]) -> Members {
        let mut m = Members::default();
        for x in xs {
            m.add(x);
        }
        m
    }

    fn add(&mut self, x: &Value) {
        match HKey::from_value(x) {
            Some(k) => {
                self.keys.insert(k);
            }
            None => self.others.push(x.clone()),
        }
    }

    fn has(&self, x: &Value) -> bool {
        let as_key = match HKey::from_value(x) {
            Some(k) => self.keys.contains(&k),
            None => self.keys.iter().any(|k| k.to_value().eq_val(x)),
        };
        as_key || self.others.iter().any(|y| y.eq_val(x))
    }
}

/// `unique`: first-occurrence-order dedupe.
pub(super) fn list_unique(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(xs)] => {
            let mut seen = Members::default();
            let mut out: Vec<Value> = Vec::new();
            for x in xs.iter() {
                if !seen.has(x) {
                    seen.add(x);
                    out.push(x.clone());
                }
            }
            Ok(Value::List(Rc::new(out)))
        }
        _ => Err("List.unique expects (List<T>)".into()),
    }
}

/// The elements of `a` whose presence in `b` is `wanted`, in `a`'s order, duplicates kept.
fn select(a: &[Value], b: &[Value], wanted: bool) -> Value {
    let b = Members::of(b);
    let kept = a.iter().filter(|x| b.has(x) == wanted).cloned().collect();
    Value::List(Rc::new(kept))
}

/// `difference(a, b)`: a's elements NOT present in b, by STRICT value equality (typed, NOT PHP
/// `array_diff`'s string coercion).
pub(super) fn list_difference(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(a), Value::List(b)] => Ok(select(a, b, false)),
        _ => Err("List.difference expects (List<T>, List<T>)".into()),
    }
}

/// `intersection(a, b)`: a's elements ALSO present in b, strict.
pub(super) fn list_intersection(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(a), Value::List(b)] => Ok(select(a, b, true)),
        _ => Err("List.intersection expects (List<T>, List<T>)".into()),
    }
}
