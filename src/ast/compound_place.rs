//! Which parts of a compound assignment's place run once (DEC-643, COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE).
//!
//! `place op= value`, `place++` and `place--` reach the checker as `place = place op value`, so the
//! place is written twice. A part whose second run could be observed is bound to a temporary before
//! the statement (`checker::lower_compound_assigns`). This is the one list both the checker (which
//! types each temporary) and the lowering read. The one input they do not share is `bind_field`: the
//! checker records a class instance at every step it binds (`Ty::Error` at one it declines), and the
//! lowering binds exactly the steps recorded as a class instance. A step checked twice with two answers
//! reads as `Ty::Error` and stays in place; its inner parts are recorded either way.

use super::Expr;

/// The parts of `place` to bind once, in the order written: a root that is not a local or `this`,
/// then each index that is not pure. A field step stays in place (binding the object it reads would
/// write a value-typed field through a copy) unless `bind_field` accepts its object: a field read or an
/// element read whose value is a class instance, a shared handle, so a get hook on it runs once
/// (COMPOUND-HOOK-STEP-TWICE; `w.items[0].n` binds `w.items[0]`, never the list `w.items`). A bound step takes everything inside it along, run once there.
pub fn compound_hoists<'a>(
    place: &'a Expr,
    bind_field: &mut dyn FnMut(&Expr) -> bool,
) -> Vec<&'a Expr> {
    let mut steps = Vec::new();
    let mut e = place;
    loop {
        match e {
            Expr::Index { object, index, .. } => {
                if !pure(index) {
                    steps.push(&**index);
                }
                e = object;
            }
            Expr::Member { object, .. }
                if matches!(**object, Expr::Member { .. } | Expr::Index { .. })
                    && bind_field(object) =>
            {
                steps.push(&**object);
                break;
            }
            Expr::Member { object, .. } => e = object,
            root => {
                if !pure(root) {
                    steps.push(root);
                }
                break;
            }
        }
    }
    steps.reverse();
    steps
}

/// Whether running `e` a second time cannot be observed: an expression `ast::arg_has_effect` calls
/// effect-free (a literal, a local, `this`, a lambda), or arithmetic and comparison over such ones.
fn pure(e: &Expr) -> bool {
    match e {
        Expr::Binary { lhs, rhs, .. } => pure(lhs) && pure(rhs),
        Expr::Unary { expr, .. } => pure(expr),
        other => !super::arg_has_effect(other),
    }
}
