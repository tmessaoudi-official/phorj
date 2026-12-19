//! Which parts of a compound assignment's place run once (DEC-643, COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE).
//!
//! `place op= value`, `place++` and `place--` reach the checker as `place = place op value`, so the
//! place is written twice. A part whose second run could be observed is bound to a temporary before
//! the statement (`checker::lower_compound_assigns`). This is the one list both the checker (which
//! types each temporary) and the lowering read, so they cannot disagree.

use super::Expr;

/// The parts of `place` to bind once, in the order written: a root that is not a local or `this`,
/// then each index that is not pure. Field steps stay in place: binding the object a field step
/// reads would write a value-typed field through a copy.
pub fn compound_hoists(place: &Expr) -> Vec<&Expr> {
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
