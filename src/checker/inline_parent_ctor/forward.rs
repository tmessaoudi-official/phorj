//! The block one `parent.constructor(…)` becomes (split from `mod.rs`, Invariant 13): argument temps,
//! then calls, so each part runs in its own class's scope.

use super::snap::{plan_owners, resolve_target};
use super::synth::{ctor_method, is_promoted};
use super::{Cx, Kind};
use crate::ast::{CtorParam, Expr, Stmt};
use crate::token::Span;

/// Build the block that replaces `parent.constructor(args)` written in `lexical`: resolve the target
/// (direct parent, or the named `ancestor`), evaluate every argument once into a temp, then, as calls
/// so each runs in its own class's scope (PHP's `private`), promote, run the forwarded initializers,
/// and run each owner body of the target's plan. Returns an empty block when there is nothing to run
/// (a no-op forward, checker-validated to take no arguments).
pub(super) fn build_inline(
    lexical: &str,
    ancestor: Option<&str>,
    args: &[Expr],
    cx: &mut Cx,
    span: Span,
) -> Stmt {
    let snap = cx.snap;
    let Some(target) = resolve_target(lexical, ancestor, snap) else {
        return Stmt::Block(Vec::new(), span);
    };
    if let Some(found) = &mut cx.targets {
        found.extend([(target, span.start)]);
        return Stmt::Block(Vec::new(), span);
    }
    let owners = plan_owners(&target, snap);
    let entries: Vec<(&str, &[CtorParam], bool)> = owners
        .iter()
        .map(|o| {
            let (params, body) = snap[o].own_ctor.as_ref().expect("plan_owners: own ctor");
            (o.as_str(), params.as_slice(), !body.is_empty())
        })
        .collect();
    let params: Vec<&CtorParam> = entries.iter().flat_map(|e| e.1).collect();
    let temp = |i: usize| format!("__phorj_pc{}_{i}", span.start);
    let mut out: Vec<Stmt> = Vec::new();
    // (1) each argument, once and in order, into a temp typed by the parameter it feeds (a let-init
    //     reads the forwarding scope, so `parent.constructor(x)` with a parent param `x` is correct).
    for (i, (p, arg)) in params.iter().zip(args).enumerate() {
        out.extend([Stmt::VarDecl {
            ty: p.ty.clone(),
            name: temp(i),
            init: arg.clone(),
            mutable: false,
            span,
        }]);
    }
    let ident = |i: usize| Expr::Ident(temp(i), span);
    let mut ranges = Vec::new();
    let mut first = 0;
    for (_, ps, _) in &entries {
        ranges.extend(std::iter::once(first..first + ps.len()));
        first += ps.len();
    }
    // (2) each owner's promoted parameters, in plan order.
    for ((owner, _, _), own) in entries.iter().zip(&ranges) {
        let promoted: Vec<Expr> = own
            .clone()
            .filter(|&i| is_promoted(params[i]))
            .map(ident)
            .collect();
        if !promoted.is_empty() {
            out.extend([cx.call(Kind::Promote, owner, promoted, span)]);
        }
    }
    // (3) initialize the forwarded ancestors (DEC-585): the target's chain, base-first, stopping at a
    //     class whose own constructor forwards (its body initializes what lies above it); then the
    //     ancestors no forward of this constructor initializes (a named-ancestor forward skips their
    //     constructors, never their initializers: DEC-575).
    let skipped = cx.skipped.get(&span.start).cloned().unwrap_or_default();
    for k in snap[&target].init_chain.iter().chain(&skipped) {
        if snap.get(k).is_some_and(|c| !c.field_inits.is_empty()) {
            out.extend([cx.call(Kind::Init, k, Vec::new(), span)]);
        }
    }
    // (4) each owner body with a statement, in plan order.
    for ((owner, _, has_body), own) in entries.iter().zip(ranges) {
        if *has_body {
            out.extend([cx.call(Kind::Body, owner, own.map(ident).collect(), span)]);
        }
    }
    Stmt::Block(out, span)
}

impl Cx<'_> {
    /// `this.__phorj_ctor<kind>_<class>(args);`, recording that the method is needed.
    fn call(&mut self, kind: Kind, class: &str, args: Vec<Expr>, span: Span) -> Stmt {
        self.needed.entry((kind, class.to_string())).or_insert(span);
        Stmt::Expr(
            Expr::Call {
                callee: Box::new(Expr::Member {
                    object: Box::new(Expr::This(span)),
                    name: ctor_method(kind, class),
                    safe: false,
                    sep: crate::ast::MemberSep::Dot,
                    span,
                }),
                args,
                type_args: Vec::new(),
                span,
            },
            span,
        )
    }
}
