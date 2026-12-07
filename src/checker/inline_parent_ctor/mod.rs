//! B1b — `parent.constructor(…)` forwarding, lowered before any backend runs.
//!
//! A subclass with its own constructor does not auto-run the parent's (matching PHP, which never
//! auto-chains `parent::__construct`). `parent.constructor(args)` forwards explicitly, running the
//! target's constructor plan on the **existing** instance. The VM's synthetic `<Class>::new` allocates
//! a *new* instance, so the parent constructor cannot simply be *called*; instead this pass replaces
//! the forwarding statement with a block that evaluates each argument once into a temp, promotes the
//! target's promoted parameters, runs the forwarded initializers (DEC-585), then CALLS one synthesized
//! method per owner body of the target's plan (`ast::ctor_plan`'s order, multiple inheritance
//! included): `protected function __phorj_ctorbody_<Owner>(<its params>)`, added once to the owner
//! class. A call gives each body its own parameters, locals and `return`, and `parent` inside it
//! means the owner's parent, as `new Owner(…)` runs it (PARENT-CTOR-AS-CALL, 2026-12-07: the body
//! used to be spliced into the child's constructor). Because the *same* lowered AST feeds every
//! backend (interpreter / VM / transpiler), `interp ≡ VM ≡ PHP` byte-identity holds by construction;
//! there is no new `Op` or `Value`. Reflection hides the synthesized method (`ClassTables`). Runs late
//! in `cli::check_and_expand`, so the cloned bodies are already de-sugared.
//!
//! `parent.constructor(…)` is statement-only inside a constructor body (checker
//! `E-PARENT-CTOR-STMT`/`-OUTSIDE`), so every occurrence is reachable here and the backends never see
//! a `ParentCall{method:"constructor"}`.

mod snap;
mod synth;

use crate::ast::{
    body_forwards, CatchClause, ClassMember, CtorParam, Expr, FunctionDecl, Item, Modifier,
    Program, Stmt,
};
use crate::token::Span;
use snap::{between, plan_owners, resolve_target, snapshot, Snap};
use std::collections::BTreeMap;
use synth::{assign_this, ctor_method, is_promoted, plain_param};

/// The name prefix of every method this lowering synthesizes; `ClassTables` (reflection) skips it.
pub const CTOR_LOWERING_PREFIX: &str = "__phorj_ctor";

/// What a synthesized method runs, in its own class's scope: the class's promoted constructor
/// parameters, its own initializer set, or its constructor body.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Promote,
    Init,
    Body,
}

/// The rewrite's state: the read-only snapshot, and the methods the calls need.
struct Cx<'a> {
    snap: &'a Snap,
    /// Each method a call needs, with the first call site's span.
    needed: BTreeMap<(Kind, String), Span>,
}

/// Inline every `parent.constructor(…)` forwarding statement (B1b). Returns the rewritten program.
pub fn inline_parent_ctors(mut program: Program) -> Program {
    // DEC-585: record which constructors forward BEFORE the calls are spliced away, so the backends'
    // prelude (`ast::field_initializers`) still knows which ancestors the call initializes.
    for item in &mut program.items {
        if let Item::Class(c) = item {
            c.ctor_forwards = c
                .members
                .iter()
                .any(|m| matches!(m, ClassMember::Constructor { body, .. } if body_forwards(body)));
        }
    }
    let snap = snapshot(&program);
    let mut cx = Cx {
        snap: &snap,
        needed: BTreeMap::new(),
    };
    for item in &mut program.items {
        if let Item::Class(c) = item {
            let lexical = c.name.clone();
            for m in &mut c.members {
                if let ClassMember::Constructor { body, .. } = m {
                    inline_stmts(body, &lexical, &mut cx);
                }
            }
        }
    }
    // Synthesize each needed method once; lowering a body may need further methods (its own
    // `parent.constructor(…)`), so drain until nothing new is asked for.
    let mut built: BTreeMap<(Kind, String), FunctionDecl> = BTreeMap::new();
    while let Some((key, span)) = cx
        .needed
        .iter()
        .find(|(k, _)| !built.contains_key(*k))
        .map(|(k, s)| (k.clone(), *s))
    {
        let (kind, class) = (key.0, key.1.as_str());
        let (params, body) = match kind {
            Kind::Promote => {
                let (ps, _) = snap[class]
                    .own_ctor
                    .as_ref()
                    .expect("plan_owners: own ctor");
                let ps: Vec<&CtorParam> = ps.iter().filter(|p| is_promoted(p)).collect();
                let body = ps
                    .iter()
                    .map(|p| assign_this(&p.name, Expr::Ident(p.name.clone(), span), span))
                    .collect();
                (ps.into_iter().map(plain_param).collect(), body)
            }
            Kind::Init => {
                let body = snap[class]
                    .field_inits
                    .iter()
                    .map(|(f, e)| assign_this(f, e.clone(), span))
                    .collect();
                (Vec::new(), body)
            }
            Kind::Body => {
                let (ps, mut body) = snap[class].own_ctor.clone().expect("plan_owners: own ctor");
                inline_stmts(&mut body, class, &mut cx);
                (ps.iter().map(plain_param).collect(), body)
            }
        };
        let mut f = FunctionDecl::synthetic(ctor_method(kind, class), params, None, body, span);
        f.modifiers.extend([Modifier::Protected]);
        built.insert(key, f);
    }
    for item in &mut program.items {
        if let Item::Class(c) = item {
            for kind in [Kind::Promote, Kind::Init, Kind::Body] {
                if let Some(f) = built.remove(&(kind, c.name.clone())) {
                    c.members.extend([ClassMember::Method(f)]);
                }
            }
        }
    }
    program
}

/// Rewrite every statement-position `parent.constructor(…)` within `stmts` (and nested bodies). The
/// `lexical` class is the one whose constructor body these statements belong to — it determines which
/// parent `parent.constructor` resolves to.
fn inline_stmts(stmts: &mut [Stmt], lexical: &str, cx: &mut Cx) {
    for s in stmts.iter_mut() {
        inline_stmt(s, lexical, cx);
    }
}

fn inline_stmt(s: &mut Stmt, lexical: &str, cx: &mut Cx) {
    match s {
        Stmt::Expr(e, span) | Stmt::Discard(e, span) => {
            if let Expr::ParentCall {
                method,
                ancestor,
                args,
                ..
            } = e
            {
                if method == "constructor" {
                    // Clone the parts before dropping the borrow of `e`, then replace the statement.
                    let anc = ancestor.clone();
                    let args = args.clone();
                    let sp = *span;
                    *s = build_inline(lexical, anc.as_deref(), &args, cx, sp);
                }
            }
        }
        Stmt::Block(b, _) => inline_stmts(b, lexical, cx),
        Stmt::If {
            then_block,
            else_block,
            ..
        } => {
            inline_stmts(then_block, lexical, cx);
            if let Some(eb) = else_block {
                inline_stmts(eb, lexical, cx);
            }
        }
        Stmt::For { body, .. } | Stmt::While { body, .. } | Stmt::Using { body, .. } => {
            inline_stmts(body, lexical, cx)
        }
        Stmt::CFor {
            init, step, body, ..
        } => {
            if let Some(i) = init {
                inline_stmt(i, lexical, cx);
            }
            if let Some(st) = step {
                inline_stmt(st, lexical, cx);
            }
            inline_stmts(body, lexical, cx);
        }
        Stmt::Try {
            body,
            catches,
            finally_block,
            ..
        } => {
            inline_stmts(body, lexical, cx);
            for CatchClause { body, .. } in catches.iter_mut() {
                inline_stmts(body, lexical, cx);
            }
            if let Some(fb) = finally_block {
                inline_stmts(fb, lexical, cx);
            }
        }
        Stmt::Destructure {
            else_block: Some(eb),
            ..
        } => inline_stmts(eb, lexical, cx),
        Stmt::VarDecl { .. }
        | Stmt::Assign { .. }
        | Stmt::Return { .. }
        | Stmt::Throw { .. }
        | Stmt::Destructure {
            else_block: None, ..
        }
        | crate::stmt_leaves!() => {}
    }
}

/// Build the block that replaces `parent.constructor(args)` written in `lexical`: resolve the target
/// (direct parent, or the named `ancestor`), evaluate every argument once into a temp, then, as calls
/// so each runs in its own class's scope (PHP's `private`), promote, run the forwarded initializers,
/// and run each owner body of the target's plan. Returns an empty block when there is nothing to run
/// (a no-op forward, checker-validated to take no arguments).
fn build_inline(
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
    //     class whose own constructor forwards (its body initializes what lies above it); then any
    //     class between the target and `lexical` (a named-ancestor forward skips their constructors,
    //     never their initializers: DEC-575).
    for k in snap[&target]
        .init_chain
        .iter()
        .chain(&between(lexical, &target, snap))
    {
        if !snap[k].field_inits.is_empty() {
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
