//! The shape a named call reaches the backends in (DEC-643, NAMED-ARG-EVAL-ORDER).
//!
//! `normalize_named_args` gives the slot-ordered list the type check reads. This picks what the
//! backends receive: that same positional list when running it in slot order runs every argument that
//! can have an effect in the order written, else the WRITTEN list with each named argument (and each
//! omitted default, appended) carrying its declared slot (`ast::named_order`).

use super::*;
use crate::ast::Expr;

impl Checker {
    /// Record (as `pending_named`, consumed by `record_pending_fill`) the argument list a named call
    /// reaches the backends with. `args` is the call as written, `pos` the slot-ordered list
    /// `normalize_named_args` returned for it, `param_names` the callee's.
    pub(in crate::checker) fn set_pending_named(
        &mut self,
        args: &[Expr],
        pos: Vec<Expr>,
        param_names: &[String],
    ) {
        self.pending_named = Some(Self::written_order_args(args, pos, param_names));
    }

    fn written_order_args(args: &[Expr], pos: Vec<Expr>, param_names: &[String]) -> Vec<Expr> {
        // The declared slot of each written argument (a leading positional one sits in its own).
        let written: Vec<usize> = args
            .iter()
            .enumerate()
            .map(|(i, a)| match a {
                Expr::NamedArg { name, .. } => param_names
                    .iter()
                    .position(|p| p == name)
                    .expect("normalize_named_args accepted every name"),
                _ => i,
            })
            .collect();
        // The omitted slots, filled from defaults, run after every written argument.
        let omitted: Vec<usize> = (0..pos.len()).filter(|k| !written.contains(k)).collect();
        let runs: Vec<usize> = written.iter().chain(omitted.iter()).copied().collect();
        let effects: Vec<usize> = runs
            .iter()
            .copied()
            .filter(|k| crate::ast::arg_has_effect(&pos[*k]))
            .collect();
        if effects.windows(2).all(|w| w[0] < w[1]) {
            return pos;
        }
        runs.into_iter()
            .enumerate()
            .map(|(i, k)| {
                let value = pos[k].clone();
                if i == k && !matches!(args.get(i), Some(Expr::NamedArg { .. })) {
                    return value;
                }
                let span = match args.get(i) {
                    Some(Expr::NamedArg { span, .. }) => *span,
                    _ => Self::expr_span(&value),
                };
                Expr::NamedArg {
                    name: param_names[k].clone(),
                    value: Box::new(value),
                    slot: Some(k),
                    span,
                }
            })
            .collect()
    }
}

/// Convert a native parameter's [`NativeDefault`] literal to the equivalent `Expr` literal, used when
/// filling an omitted trailing native argument (M4 default parameters). The span is the call site's
/// (the synthesized literal needs *a* span; it is never re-matched by the call-rewrite pass since its
/// offset differs from the call key only conceptually — it carries no nested sugar regardless).
pub(in crate::checker) fn native_default_expr(
    d: crate::native::NativeDefault,
    span: Span,
) -> crate::ast::Expr {
    use crate::ast::{Expr, StrPart};
    use crate::native::NativeDefault as D;
    match d {
        D::Bool(b) => Expr::Bool(b, span),
        D::Int(n) => Expr::Int(n, span),
        D::Float(f) => Expr::Float(f, span),
        D::Str(s) => Expr::Str(vec![StrPart::Literal(s.to_string())], span),
        D::Null => Expr::Null(span),
    }
}
