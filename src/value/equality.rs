//! `==` on two values (`Value::equals`), shared by every backend.

use super::*;
use std::collections::HashSet;

/// How many levels one comparison descends on the native stack.
const MAX_EQ_DEPTH: usize = 512;

/// Two instances under comparison.
type Pair = (*const Instance, *const Instance);

/// What one comparison has met. A pair is never removed, so equal pairs are compared once; a pair that
/// differs ends the whole comparison, so an entry for one is never read.
#[derive(Default)]
struct Compared {
    depth: usize,
    later: Vec<(Value, Value)>,
    few: Vec<Pair>,
    many: HashSet<Pair>,
    /// The memory is used up, and the answer says nothing.
    refused: bool,
}

impl Compared {
    /// Records `pair`; false when it was there. The first few need no hashing.
    fn first_time(&mut self, pair: Pair) -> bool {
        if self.few.contains(&pair) {
            return false;
        }
        if self.few.len() < 8 {
            self.few.push(pair);
            return true;
        }
        if self.many.contains(&pair) {
            return false;
        }
        // As many again, with the control byte of each place.
        let more = self.many.capacity().max(32);
        if self.many.len() == self.many.capacity()
            && (alloc::admit::<(Pair, u64)>(2 * more).is_err()
                || self.many.try_reserve(more).is_err())
        {
            self.refused = true;
            return false;
        }
        self.many.insert(pair)
    }

    /// Whether to go on: a comparison that is refused has no answer to look for.
    fn put_off(&mut self, a: &Value, b: &Value) -> bool {
        self.refused |= alloc::push(&mut self.later, (a.clone(), b.clone())).is_err();
        !self.refused
    }
}

fn same_list(a: &[Value], b: &[Value], at: &mut Compared) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.eq_val_rec(y, at))
}

/// Maps compare **order-independently** (insertion order is part of iteration, not of identity): same key set
/// with equal values. This matches PHP associative `==`.
fn same_map(a: &ValueMap<Value>, b: &ValueMap<Value>, at: &mut Compared) -> bool {
    a.len() == b.len()
        && a.iter().all(|(k, v)| {
            let other = b.get(k);
            at.refused |= other.is_err();
            matches!(other, Ok(Some(bv)) if v.eq_val_rec(bv, at))
        })
}

/// Two JSON nodes, as two enum values: the same variant, and equal payloads.
#[allow(clippy::float_cmp)] // intentional: language-level float equality
fn same_node(a: &JsonNode, b: &JsonNode, at: &mut Compared) -> bool {
    if a.case() != b.case() {
        return false;
    }
    let (Ok(a), Ok(b)) = (a.opened(), b.opened()) else {
        at.refused = true;
        return false;
    };
    match (a, b) {
        (JsonNode::Null, JsonNode::Null) => true,
        (JsonNode::Bool(a), JsonNode::Bool(b)) => a == b,
        (JsonNode::Int(a), JsonNode::Int(b)) => a == b,
        (JsonNode::Float(a), JsonNode::Float(b)) => a == b,
        (JsonNode::Str(a), JsonNode::Str(b)) => a == b,
        (JsonNode::Array(a), JsonNode::Array(b)) => same_list(a, b, at),
        (JsonNode::Object(a), JsonNode::Object(b)) => same_map(a, b, at),
        _ => false,
    }
}

impl Value {
    /// Structural value equality for `==` / `!=`. Instances are shared handles, so `a.next = b;
    /// b.next = a` can form a cycle: a pair met again counts as equal (co-inductive bisimulation, the
    /// standard cyclic equality), so `==` always ends, on every backend alike. PHP `==` is likewise
    /// cycle-protected.
    ///
    /// The fault is that of two values the memory has no room to compare.
    #[inline]
    pub fn equals(&self, other: &Value) -> Result<bool, String> {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => Ok(a == b),
            (Value::Str(a), Value::Str(b)) => Ok(a == b),
            _ => self.equals_deep(other),
        }
    }

    fn equals_deep(&self, other: &Value) -> Result<bool, String> {
        let mut at = Compared::default();
        let equal = self.eq_val_rec(other, &mut at)
            && std::iter::from_fn(|| at.later.pop().map(|(a, b)| a.eq_val_rec(&b, &mut at)))
                .all(|equal| equal);
        if at.refused {
            return Err(faults::FAULT_OUT_OF_MEMORY.to_string());
        }
        Ok(equal)
    }

    /// [`Value::equals`] for constants, keys and what backs an enum: it has no fault to report.
    pub fn eq_val(&self, other: &Value) -> bool {
        self.equals(other).unwrap_or(false)
    }

    /// The place of the first of `xs` that equals `self`.
    pub fn place_in<'a>(
        &self,
        xs: impl IntoIterator<Item = &'a Value>,
    ) -> Result<Option<usize>, String> {
        for (i, x) in xs.into_iter().enumerate() {
            if x.equals(self)? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    /// Past [`MAX_EQ_DEPTH`] levels a pair waits in `at.later`, so a chain of any length needs no more
    /// stack.
    fn eq_val_rec(&self, other: &Value, at: &mut Compared) -> bool {
        if at.depth >= MAX_EQ_DEPTH && self.holds_values() {
            return at.put_off(self, other);
        }
        at.depth += 1;
        let equal = self.eq_one(other, at);
        at.depth -= 1;
        equal
    }

    /// Whether comparing this value compares others.
    fn holds_values(&self) -> bool {
        match self {
            Value::List(_) | Value::Map(_) | Value::Enum(_) | Value::Instance(_) => true,
            Value::Json(node) => node.holds_values(),
            _ => false,
        }
    }

    #[allow(clippy::float_cmp)] // intentional: language-level float equality
    fn eq_one(&self, other: &Value, at: &mut Compared) -> bool {
        use Value::*;
        match (self, other) {
            (Int(a), Int(b)) => a == b,
            (Float(a), Float(b)) => a == b,
            // Decimal equality is **numeric, scale-insensitive** (`1.50d == 1.5d`): align both to the
            // max scale and compare unscaled. Mixed `decimal`/`int` widens the int to scale 0 (so
            // `2d == 2` matches `decimal == int` operator typing). An alignment overflow can't occur
            // here — it would only change two unequal values, never make equal values compare wrong:
            // when alignment overflows, the magnitudes differ by ≥10^Δ at i128 scale, so they are not
            // equal, and `decimal_cmp` orders them by sign, never `Equal`.
            (Decimal { .. } | Int(_), Decimal { .. } | Int(_))
                if matches!((self, other), (Decimal { .. }, _) | (_, Decimal { .. })) =>
            {
                decimal_cmp(self, other) == Some(Ordering::Equal)
            }
            (Bool(a), Bool(b)) => a == b,
            (Str(a), Str(b)) => a == b,
            (Bytes(a), Bytes(b)) => a == b,
            (Unit, Unit) => true,
            (List(a), List(b)) => same_list(a, b, at),
            (Map(a), Map(b)) => same_map(a, b, at),
            (Json(a), Json(b)) => same_node(a, b, at),
            // Sets compare **order-independently** (insertion order is iteration, not identity):
            // same cardinality and same membership. Both are deduped by `build_set`, so a one-way
            // containment check at equal length suffices.
            (Set(a), Set(b)) => {
                a.len() == b.len()
                    && a.iter().all(|k| {
                        let held = b.contains(k);
                        at.refused |= held.is_err();
                        held == Ok(true)
                    })
            }
            (Enum(a), Enum(b)) => {
                a.ty == b.ty
                    && a.variant == b.variant
                    && a.payload.len() == b.payload.len()
                    && a.payload
                        .iter()
                        .zip(b.payload.iter())
                        .all(|(x, y)| x.eq_val_rec(y, at))
            }
            (Instance(a), Instance(b)) => {
                if a.class != b.class {
                    return false;
                }
                if a.make_all().and_then(|()| b.make_all()).is_err() {
                    at.refused = true;
                    return false;
                }
                // Met before (a cycle, or a shared part): assume equal.
                if a.fields.borrow().iter().flatten().any(Value::holds_values)
                    && !at.first_time((Rc::as_ptr(a), Rc::as_ptr(b)))
                {
                    return true;
                }
                // Same class ⇒ same shared `layout` ⇒ identical slot order, so compare slot-aligned.
                // An unset slot (`None`) is equal only to another unset slot — byte-identical to the
                // pre-S1b key-set comparison (a `None` slot was an absent HashMap key there).
                // The lowering's initializer guard is not compared (DEC-674 (a)), nor is a slot a hook
                // replaces: no code can read it (DEC-817).
                let counted = (!a.layout.every_slot_counts())
                    .then(|| (a.own_fields().ok(), b.own_fields().ok()));
                if let Some((None, _) | (_, None)) = counted {
                    at.refused = true;
                    return false;
                }
                let mut same = |x: &Option<Value>, y: &Option<Value>| match (x, y) {
                    (Some(xv), Some(yv)) => xv.eq_val_rec(yv, at),
                    (None, None) => true,
                    _ => false,
                };
                if let Some((Some(fa), Some(fb))) = counted {
                    return fa.len() == fb.len()
                        && (fa.iter().zip(&fb))
                            .filter(|((i, _), _)| !a.layout.is_hooked(*i))
                            .all(|((_, x), (_, y))| same(x, y));
                }
                let fa = a.fields.borrow();
                let fb = b.fields.borrow();
                fa.len() == fb.len() && fa.iter().zip(fb.iter()).all(|(x, y)| same(x, y))
            }
            (Null, Null) => true,
            // Functions are not comparable — the checker forbids `==`/`!=` on function
            // types; this arm is a defensive fallback (EV-7, well-typed programs never reach it).
            (Closure(_), _) | (_, Closure(_)) => false,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` objects, each with a list of its own: a comparison remembers those that hold others.
    fn objects(n: i64) -> Value {
        let layout = ClassLayout::from_sorted_names(&["ids"]);
        let object = |id| {
            let made = Instance::new("Node".into(), layout.clone());
            made.set_field("ids", Value::List(Rc::new(vec![Value::Int(id)])));
            Value::Instance(Rc::new(made))
        };
        Value::List(Rc::new((0..n).map(object).collect()))
    }

    /// What a comparison remembers of the objects it met is asked for.
    #[test]
    fn a_comparison_without_room_for_its_pairs_is_the_fault() {
        let (a, b) = (objects(50_000), objects(50_000));
        assert_eq!(a.equals(&b), Ok(true));
        alloc::on_machine(|| 100_000);
        assert_eq!(a.equals(&b), Err(faults::FAULT_OUT_OF_MEMORY.to_string()));
    }
}
