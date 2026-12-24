//! What the checker knows about the `empty` value that PHP cannot see: which calls give it
//! (`record_held_empty`), and which `x is null` it makes `false`. A `void` result held through a type
//! parameter is still PHP `null`, so `x is null` (`is_null`) can be `true` there while the interpreter
//! and VM, which keep `empty` distinct from `null`, say `false`. When the operand's static type holds `empty` and cannot
//! hold `null`, the answer is known to be `false`: the site is recorded (keyed by the test's span) and
//! `rewrite_ufcs` rebuilds it as `(x is null) && false` on every leg, so the operand is evaluated once
//! and the result is `false` everywhere (Invariant 2: the oracle is right).

use super::*;
use crate::checker::{HeldEmpty, VoidCallback};
use crate::types::Ty;

/// Holds `empty`, and nothing that could be `null` at run time.
fn empty_never_null(t: &Ty) -> bool {
    match t {
        Ty::Empty => true,
        Ty::Union(ms) => {
            ms.iter().any(|m| matches!(m, Ty::Empty))
                && ms.iter().all(|m| {
                    !matches!(
                        m,
                        Ty::Null
                            | Ty::Optional(_)
                            | Ty::Param(_)
                            | Ty::Unknown
                            | Ty::Error
                            | Ty::Union(_)
                    )
                })
        }
        _ => false,
    }
}

/// Where in a value of type `at`, given for `param`, a function that returns nothing stands for one whose
/// result is a type parameter's.
fn void_callback(param: &Ty, at: &Ty) -> Option<VoidCallback> {
    let each = |p: &Ty, a: &Ty| void_callback(p, a).map(|s| VoidCallback::Each(Box::new(s)));
    match (param, at) {
        (Ty::Optional(p), Ty::Optional(a)) => void_callback(p, a),
        (Ty::Optional(p), a) => void_callback(p, a),
        (Ty::Function(_, p, _), Ty::Function(_, a, _)) => {
            if matches!(**a, Ty::Void) {
                ty_has_param(p).then_some(VoidCallback::Itself)
            } else {
                void_callback(p, a).map(|s| VoidCallback::Result(Box::new(s)))
            }
        }
        (Ty::List(p) | Ty::FixedList(p, _), Ty::List(a) | Ty::FixedList(a, _)) => each(p, a),
        (Ty::Map(_, p), Ty::Map(_, a)) => each(p, a),
        (Ty::Tuple(ps, _), Ty::Tuple(ats, _)) => {
            let parts: Vec<_> = ps
                .iter()
                .zip(ats)
                .map(|(p, a)| void_callback(p, a))
                .collect();
            let some = parts.iter().any(Option::is_some);
            some.then_some(VoidCallback::Parts(parts))
        }
        (Ty::Named(m, ps), Ty::Named(n, ats)) if m == n => {
            let mut pairs = ps.iter().zip(ats);
            let some = pairs.any(|(p, a)| void_callback(p, a).is_some());
            some.then_some(VoidCallback::Inside)
        }
        _ => None,
    }
}

impl Checker {
    /// Record what the call at `start` gives, for the transpiler ([`crate::checker::Reified::empties`]).
    pub(in crate::checker) fn record_held_empty(&mut self, start: usize, ty: &Ty) {
        let held = match ty {
            Ty::Void | Ty::Empty => HeldEmpty::Always,
            _ => HeldEmpty::Unknown,
        };
        let slot = self.reified_operands.empties.entry(start).or_insert(held);
        if *slot != held {
            *slot = HeldEmpty::Unknown;
        }
    }

    /// Record that the call at `span` is a `?.` one of something that returns `ret`.
    pub(in crate::checker) fn record_safe_void(&mut self, ret: &Ty, span: Span) {
        if matches!(ret, Ty::Void) {
            self.reified_operands.safe_voids.insert(span.start);
        }
    }

    /// Record a function value that returns nothing, given as `arg` where `param` takes what it returns
    /// as a value of a type parameter.
    pub(in crate::checker) fn record_void_callback(
        &mut self,
        arg: &crate::ast::Expr,
        param: &Ty,
        at: &Ty,
    ) {
        if let Some(place) = void_callback(param, at) {
            let key = crate::checker::resolutions::expr_key(arg);
            self.reified_operands.void_callbacks.insert(key, place);
        }
    }

    /// Record the arguments that, for a receiver whose class has `void` for a type parameter, stand for
    /// functions that return one: the signatures as written say where.
    pub(in crate::checker) fn record_void_class_args(
        &mut self,
        sigs: &[crate::checker::calls::MethodSig],
        args: &[crate::ast::Expr],
    ) {
        for sig in sigs {
            for (i, arg) in args.iter().enumerate() {
                let (i, arg) = match arg {
                    crate::ast::Expr::NamedArg { name, value, .. } => {
                        let Some(i) = sig.param_names.iter().position(|n| n == name) else {
                            continue;
                        };
                        (i, &**value)
                    }
                    arg => (i, arg),
                };
                if let (Some(raw), Some(at)) = (sig.declared.get(i), sig.params.get(i)) {
                    self.record_void_callback(arg, raw, at);
                }
            }
        }
    }

    /// Record an `x is null` whose operand type `v` holds `empty` and never `null`.
    pub(in crate::checker) fn record_empty_null_test(&mut self, v: &Ty, prim: &Ty, span: Span) {
        if matches!(prim, Ty::Null) && empty_never_null(v) {
            self.cast_resolutions
                .insert(span.start, crate::ast::Expr::Bool(false, span));
        }
    }
}
