//! The tree-walker's side of `NativeEval::Update` (the twin of `vm::reuse`): an assignment whose value
//! is `List.append(xs, v)`, `Map.set(m, k, v)`, ... on the assigned place itself releases the place
//! before the native runs, so the native changes the storage instead of copying it
//! (PERF-LIST-APPEND-QUADRATIC).

use super::*;
use crate::native::NativeEval;
use crate::value::unshared_element;

/// The place an assignment is about to overwrite. Its receiver and indices are already evaluated.
pub(super) enum Place<'a> {
    Local(&'a str),
    Field(&'a Instance, &'a str),
    Static(&'a (String, String)),
    Element(&'a str, &'a [Value]),
}

impl Interp<'_> {
    /// Evaluate `value`, which will be stored in `place` with no program code in between.
    pub(super) fn eval_for(&mut self, value: &Expr, place: &Place) -> R<Value> {
        self.stack_room()?;
        if let Expr::Binary {
            op: BinaryOp::Add,
            lhs,
            rhs,
            ..
        } = value
        {
            return self.add_onto(lhs, rhs, place);
        }
        let Some((native, args)) = self.update_call(value) else {
            return self.eval(value);
        };
        let mut argv = match args {
            // `xs.append(a).append(b)`: the inner call's result goes to the same place when the later
            // arguments cannot fail, run code or read the place.
            [inner, rest @ ..] if rest.iter().all(|e| is_inert(e, place)) => {
                let mut argv = vec![self.eval_for(inner, place)?];
                argv.extend(self.eval_args(rest)?);
                argv
            }
            _ => self.eval_args(args)?,
        };
        let id = argv.first().and_then(Value::storage_id);
        let released = id.is_some()
            && !argv[0].storage_is_unique()
            && self.with_place(place, |held| {
                let same = held.storage_id() == id;
                if same {
                    *held = Value::Unit;
                }
                same
            });
        native(&mut argv).or_else(|msg| {
            if released {
                // The native left its arguments as they were: so must the place be.
                let old = argv.swap_remove(0);
                self.with_place(place, |held| {
                    *held = old;
                    true
                });
            }
            rt(msg)
        })
    }

    /// `lhs + rhs`; a string that grows by it (`s = s + x`) grows in place.
    fn add_onto(&mut self, lhs: &Expr, rhs: &Expr, place: &Place) -> R<Value> {
        let mut l = if is_inert(rhs, place) {
            self.eval_for(lhs, place)?
        } else {
            self.eval(lhs)?
        };
        let r = self.eval(rhs)?;
        let (Value::Str(tail), Some(id)) = (&r, l.storage_id()) else {
            return arith(BinaryOp::Add, l, r, self.cur_unchecked);
        };
        let released = !l.storage_is_unique()
            && self.with_place(place, |held| {
                let same = held.storage_id() == Some(id);
                if same {
                    *held = Value::Unit;
                }
                same
            });
        if let Value::Str(s) = &mut l {
            if s.append_in_place(tail.as_bytes()) {
                return Ok(l);
            }
        }
        let old = released.then(|| l.clone());
        let joined = arith(BinaryOp::Add, l, r, self.cur_unchecked);
        if let (Err(_), Some(old)) = (&joined, old) {
            // The machine refused the memory; a `finally` may still read the place.
            self.with_place(place, |held| {
                *held = old;
                true
            });
        }
        joined
    }

    /// The `Update` native `e` calls, with its arguments.
    #[allow(clippy::type_complexity)] // the native's own signature
    fn update_call<'e>(
        &self,
        e: &'e Expr,
    ) -> Option<(fn(&mut [Value]) -> Result<Value, String>, &'e [Expr])> {
        let Expr::Call { callee, args, .. } = e else {
            return None;
        };
        let Expr::Member {
            object,
            name,
            safe: false,
            ..
        } = &**callee
        else {
            return None;
        };
        let Expr::Ident(q, _) = &**object else {
            return None;
        };
        if !crate::native::may_update(name) || self.frame.lookup(q).is_some() {
            return None;
        }
        let idx = crate::native::index_of_qualified(&self.imports, q, name)?;
        match crate::native::registry()[idx].eval {
            NativeEval::Update(f) if crate::ast::arg_slots(args).is_none() => Some((f, args)),
            _ => None,
        }
    }

    /// Run `f` on the value `place` holds; `false` when it cannot be reached without a copy, or when
    /// a setter hook runs in its stead.
    fn with_place(&mut self, place: &Place, f: impl FnOnce(&mut Value) -> bool) -> bool {
        match place {
            Place::Local(name) => self.frame.lookup_mut(name).is_some_and(f),
            Place::Field(inst, name) => {
                if self.hook_set(&inst.class, name).is_some() {
                    return false; // the setter may read the old value
                }
                let Some(slot) = inst.layout.slot(name) else {
                    return false;
                };
                inst.fields.borrow_mut()[slot].as_mut().is_some_and(f)
            }
            Place::Static(key) => self.statics.borrow_mut().get_mut(*key).is_some_and(f),
            Place::Element(root, indices) => self
                .frame
                .lookup_mut(root)
                .and_then(|held| unshared_element(held, indices))
                .is_some_and(f),
        }
    }
}

/// Whether evaluating `e` cannot fail, run program code or read `place`: a literal, a local other than
/// the one the place is (or is in), or a string made of these.
fn is_inert(e: &Expr, place: &Place) -> bool {
    match e {
        Expr::Int(..)
        | Expr::Float(..)
        | Expr::Decimal { .. }
        | Expr::Bool(..)
        | Expr::Null(..) => true,
        Expr::Str(parts, _) => parts.iter().all(|part| match part {
            StrPart::Literal(_) => true,
            StrPart::Expr(e) => is_inert(e, place),
        }),
        Expr::Ident(name, _) => match place {
            Place::Local(root) | Place::Element(root, _) => name != root,
            Place::Field(..) | Place::Static(_) => true,
        },
        _ => false,
    }
}
