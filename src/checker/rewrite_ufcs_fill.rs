//! `rewrite_ufcs`' replacement rebuild — split out of `rewrite_ufcs_walk.rs` (Invariant 13).
//!
//! A site recorded in the combined call-rewrite map (UFCS, member-imported function, converting cast,
//! overload selector, `Reflection.typeName`) is rebuilt here from its checker-constructed replacement,
//! with every embedded check-time clone of a site child swapped for the LIVE child
//! (UFCS-REPLACEMENT-IS-A-STALE-CLONE, 2026-12-09).

use super::walk::{rexpr, Map};
use crate::ast::{Expr, MatchArm};
use std::collections::HashMap;

/// The LIVE direct children of a rewritten site, keyed by their full span `(start, len)`.
///
/// UFCS-REPLACEMENT-IS-A-STALE-CLONE (2026-12-09): a replacement in the map embeds CHECK-TIME clones
/// of the site's receiver and arguments, but by the time this pass runs the earlier passes
/// (`apply_default_fills`, `desugar_variadic_params`, `expand_aliases`, `erase_generics`, `unwrap_new`)
/// have already rewritten the LIVE children — splicing the clones restored an unfilled `mk()` or an
/// unpacked `sum(1, 2, 3)` and the VM panicked. So the site's live children are collected here and
/// `fill` swaps each embedded clone for the live child of the same span. Spans survive every earlier
/// pass (a fill or a variadic pack keeps the call's `(` span; `new C(..)` and its inner call share a
/// span, so `unwrap_new` keeps it too), and a replacement's own frame never reuses a child's span (it
/// is built on the site's own token or on `synth_span()`), so the match is exact. A clone matching no
/// live child keeps the previous behaviour: it is re-walked as it is.
pub(super) type Holes = HashMap<(usize, usize), Expr>;

pub(super) fn holes_of(children: impl IntoIterator<Item = Expr>) -> Holes {
    children
        .into_iter()
        .map(|e| {
            let s = crate::checker::Checker::expr_span(&e);
            ((s.start, s.len), e)
        })
        .collect()
}

/// A call site's live children: its arguments and, for a method-shaped callee (`x.f(..)`: a UFCS
/// receiver or a resolved overload's receiver), the receiver. A bare or qualified callee name is
/// rebuilt by the replacement itself and is never a hole.
pub(super) fn call_holes(callee: Expr, args: Vec<Expr>) -> Holes {
    let recv = match callee {
        Expr::Member { object, .. } => Some(*object),
        _ => None,
    };
    holes_of(recv.into_iter().chain(args))
}

#[inline(never)]
pub(super) fn apply_repl(repl: &Expr, holes: &Holes, u: &Map) -> Expr {
    fill(repl, holes, u)
}

/// Rebuild a checker-constructed replacement: an embedded clone of a site child becomes that LIVE
/// child (then walked for nested sugar); the frame the checker synthesized around it (the call, its
/// callee, a `match` and its arm bodies) is rebuilt WITHOUT a map lookup, so a frame node that reuses
/// the site's own span (the `?.` desugar's arm-body call) cannot re-match its key and loop.
fn fill(repl: &Expr, holes: &Holes, u: &Map) -> Expr {
    let s = crate::checker::Checker::expr_span(repl);
    if let Some(live) = holes.get(&(s.start, s.len)) {
        return rexpr(live.clone(), u);
    }
    match repl {
        // A resolved UFCS / imported-function / overload / conversion call, or a `Reflection.typeName`
        // object-case `className` / erased-case `kind` call.
        Expr::Call {
            callee,
            args,
            type_args,
            span,
        } => Expr::Call {
            callee: Box::new(fill(callee, holes, u)),
            args: args.iter().map(|a| fill(a, holes, u)).collect(),
            type_args: type_args.clone(),
            span: *span,
        },
        // A qualified callee (`Output.printLine`) or an overload's method callee (`recv.f__ret_int`).
        // The separator is normalized to `.` exactly as `rexpr`'s `Member` arm does (this callee went
        // through `rexpr` before the fill existed).
        Expr::Member {
            object,
            name,
            safe,
            sep: _,
            span,
        } => Expr::Member {
            object: Box::new(fill(object, holes, u)),
            name: name.clone(),
            safe: *safe,
            sep: crate::ast::MemberSep::Dot,
            span: *span,
        },
        // The `?.` UFCS null-safe desugar (`x?.f(a)` → `match x { null => null, r => f(r, a) }`) and
        // `typeName`'s optional null-branch. The scrutinee is the embedded receiver/argument; the arm
        // bodies hold the synthesized call whose ARGUMENTS are embedded clones too (they used to be
        // cloned unwalked, so a default fill or a nested UFCS in `x?.f(mk())` reached the backends).
        // Patterns and guards are synthesized (a binding / `null`, no guard) and are cloned.
        Expr::Match {
            scrutinee,
            arms,
            span,
        } => Expr::Match {
            scrutinee: Box::new(fill(scrutinee, holes, u)),
            arms: arms
                .iter()
                .map(|a| MatchArm {
                    body: fill(&a.body, holes, u),
                    ..a.clone()
                })
                .collect(),
            span: *span,
        },
        // Any other shape is either a synthesized leaf (a callee name, the `?.` binding, `typeName`'s
        // baked string literal, a native default appended to an imported-function call) or an
        // embedded clone that matched no live child: walk it as before.
        //
        // DEC-356 EXEMPTION (CD-27), deliberate and recorded. This match's domain is NOT user AST: it
        // dispatches on replacements the CHECKER constructed, so making it exhaustive over all 38
        // `Expr` variants would mean two dozen arms asserting nothing about reachable code.
        // `unreachable!()` is worse still — DEC-356's own headline find was a valid program hitting
        // exactly such a panic (`html literal not resolved before compilation`), so adding one here on
        // a checker path would be repeating the mistake. The exemption is the arm below; every OTHER
        // catch-all in this file is fixed.
        other => rexpr(other.clone(), u),
    }
}
