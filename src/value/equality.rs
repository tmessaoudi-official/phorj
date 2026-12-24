//! `==` on two values (`Value::eq_val`), shared by every backend.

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
        self.many.insert(pair)
    }
}

impl Value {
    /// Structural value equality for `==` / `!=`. Instances are shared handles, so `a.next = b;
    /// b.next = a` can form a cycle: a pair met again counts as equal (co-inductive bisimulation, the
    /// standard cyclic equality), so `==` always ends, on every backend alike. PHP `==` is likewise
    /// cycle-protected.
    pub fn eq_val(&self, other: &Value) -> bool {
        let mut at = Compared::default();
        self.eq_val_rec(other, &mut at)
            && std::iter::from_fn(|| at.later.pop().map(|(a, b)| a.eq_val_rec(&b, &mut at)))
                .all(|equal| equal)
    }

    /// Past [`MAX_EQ_DEPTH`] levels a pair waits in `at.later`, so a chain of any length needs no more
    /// stack.
    fn eq_val_rec(&self, other: &Value, at: &mut Compared) -> bool {
        if at.depth >= MAX_EQ_DEPTH && self.holds_values() {
            at.later.push((self.clone(), other.clone()));
            return true;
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
            #[cfg(feature = "json")]
            Value::JsonLazy(_) => true,
            _ => false,
        }
    }

    #[allow(clippy::float_cmp)] // intentional: language-level float equality
    fn eq_one(&self, other: &Value, at: &mut Compared) -> bool {
        // A lazy Json node (DEC-294) compares as the enum it materializes to — one level here, then
        // recurse (children materialize as they are compared). Keeps `==` byte-identical to eager Json.
        #[cfg(feature = "json")]
        {
            if let Value::JsonLazy(l) = self {
                return crate::ext::json::materialize_lazy(l).eq_val_rec(other, at);
            }
            if let Value::JsonLazy(l) = other {
                return self.eq_val_rec(&crate::ext::json::materialize_lazy(l), at);
            }
        }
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
            (List(a), List(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.eq_val_rec(y, at))
            }
            // Maps compare **order-independently** (insertion order is part of iteration, not of
            // identity): same key set with `eq_val` values. This matches PHP associative `==`.
            (Map(a), Map(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .all(|(k, v)| b.get(k).is_some_and(|bv| v.eq_val_rec(bv, at)))
            }
            // Sets compare **order-independently** (insertion order is iteration, not identity):
            // same cardinality and same membership. Both are deduped by `build_set`, so a one-way
            // containment check at equal length suffices.
            (Set(a), Set(b)) => a.len() == b.len() && a.iter().all(|k| b.contains(k)),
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
                let mut same = |x: &Option<Value>, y: &Option<Value>| match (x, y) {
                    (Some(xv), Some(yv)) => xv.eq_val_rec(yv, at),
                    (None, None) => true,
                    _ => false,
                };
                if !a.layout.every_slot_counts() {
                    let (fa, fb) = (a.own_fields(), b.own_fields());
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
