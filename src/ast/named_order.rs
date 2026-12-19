//! A call's argument list in WRITTEN order (DEC-643, NAMED-ARG-EVAL-ORDER).
//!
//! Every argument is evaluated once, left to right as written, on every leg. When a named call writes
//! two arguments that can have an effect out of declaration order, the checker keeps the written
//! order and marks each named argument with its declared `slot` (`Expr::NamedArg { slot: Some(k) }`);
//! a leading positional argument's slot is its index. Each backend evaluates the list in order and
//! passes the values by slot. Every other call reaches the backends as a plain positional list.

use super::{Expr, StrPart};

/// The expression an argument contributes: a slotted named argument's value, else the argument.
pub fn arg_value(a: &Expr) -> &Expr {
    match a {
        Expr::NamedArg {
            value,
            slot: Some(_),
            ..
        } => value,
        other => other,
    }
}

/// The declared slot of each argument when the list is in written order, `None` for a positional list.
pub fn arg_slots(args: &[Expr]) -> Option<Vec<usize>> {
    if !args
        .iter()
        .any(|a| matches!(a, Expr::NamedArg { slot: Some(_), .. }))
    {
        return None;
    }
    Some(
        args.iter()
            .enumerate()
            .map(|(i, a)| match a {
                Expr::NamedArg { slot: Some(k), .. } => *k,
                _ => i,
            })
            .collect(),
    )
}

/// The values of `args`, evaluated in list order, rearranged into declaration (slot) order.
pub fn into_slot_order<T>(args: &[Expr], vals: Vec<T>) -> Vec<T> {
    let Some(slots) = arg_slots(args) else {
        return vals;
    };
    let mut out: Vec<Option<T>> = vals.iter().map(|_| None).collect();
    for (v, k) in vals.into_iter().zip(slots) {
        out[k] = Some(v);
    }
    out.into_iter()
        .map(|v| v.expect("DEC-643: the checker's slots are a permutation"))
        .collect()
}

/// Whether argument `e` can have an effect, or read state another argument's effect can change, so it
/// must keep its place: anything but a literal, a lambda (creating it does nothing, its captures are
/// by value), a local or `this`. No Phorj expression assigns a caller's local (assignment is a
/// statement, a `match` arm is an expression, a lambda captures by value), so reading one gives the
/// same value whenever it runs; a field read (`this.items`) stays in, since a call beside it may
/// change the shared instance or run a hook.
pub fn arg_has_effect(e: &Expr) -> bool {
    match e {
        Expr::Int(..)
        | Expr::Float(..)
        | Expr::Decimal { .. }
        | Expr::Bool(..)
        | Expr::Null(..)
        | Expr::Bytes(..)
        | Expr::Ident(..)
        | Expr::This(..)
        | Expr::Lambda { .. } => false,
        Expr::Str(parts, _) => parts.iter().any(|p| matches!(p, StrPart::Expr(_))),
        // A collection literal does nothing of its own: it has an effect when an element has one.
        Expr::List(items, _) | Expr::Tuple(items, ..) => items.iter().any(arg_has_effect),
        Expr::Map(pairs, _) => pairs
            .iter()
            .any(|(k, v)| arg_has_effect(k) || arg_has_effect(v)),
        _ => true,
    }
}
