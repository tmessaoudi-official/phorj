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
use synth::{assign_this, ctor_body_method, is_promoted, plain_param};

/// The name prefix of a synthesized constructor-body method; `ClassTables` (reflection) skips it.
pub const CTOR_BODY_PREFIX: &str = "__phorj_ctorbody_";

/// The rewrite's state: the read-only snapshot, and the owners whose body method a call needs.
struct Cx<'a> {
    snap: &'a Snap,
    /// Each owner whose body method a call needs, with the first call site's span.
    needed: BTreeMap<String, Span>,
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
    // Synthesize each needed owner's body method once; lowering its body may need further owners
    // (its own `parent.constructor(…)`), so drain until nothing new is asked for.
    let mut built: BTreeMap<String, FunctionDecl> = BTreeMap::new();
    while let Some((owner, span)) = cx
        .needed
        .iter()
        .find(|(o, _)| !built.contains_key(*o))
        .map(|(o, s)| (o.clone(), *s))
    {
        let (params, mut body) = snap[&owner]
            .own_ctor
            .clone()
            .expect("plan_owners picked an own ctor");
        inline_stmts(&mut body, &owner, &mut cx);
        let mut f = FunctionDecl::synthetic(
            ctor_body_method(&owner),
            params.iter().map(plain_param).collect(),
            None,
            body,
            span,
        );
        f.modifiers.push(Modifier::Protected);
        built.insert(owner, f);
    }
    for item in &mut program.items {
        if let Item::Class(c) = item {
            if let Some(f) = built.remove(&c.name) {
                c.members.push(ClassMember::Method(f));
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
/// (direct parent, or the named `ancestor`), evaluate every argument once into a temp, promote, run the
/// forwarded initializers, then call each owner body of the target's plan. Returns an empty block when
/// the plan is empty (a no-op forward, checker-validated to take no arguments).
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
    // ① each argument, once and in order, into a temp typed by the parameter it feeds (a let-init
    //    reads the forwarding scope, so `parent.constructor(x)` with a parent param `x` is correct).
    for (i, (p, arg)) in params.iter().zip(args).enumerate() {
        out.push(Stmt::VarDecl {
            ty: p.ty.clone(),
            name: temp(i),
            init: arg.clone(),
            mutable: false,
            span,
        });
    }
    let ident = |i: usize| Expr::Ident(temp(i), span);
    // ② promote each visibility-modified parameter into its field.
    for (i, p) in params.iter().enumerate() {
        if is_promoted(p) {
            out.push(assign_this(&p.name, ident(i), span));
        }
    }
    // ③ initialize the forwarded ancestors (DEC-585): the target's chain, base-first, stopping at a
    //    class whose own constructor forwards (its body initializes what lies above it); then any
    //    class between the target and `lexical` (a named-ancestor forward skips their constructors,
    //    never their initializers: DEC-575).
    for (fname, init) in snap[&target].chain_inits.iter().chain(
        between(lexical, &target, snap)
            .iter()
            .flat_map(|c| &snap[c].field_inits),
    ) {
        out.push(assign_this(fname, init.clone(), span));
    }
    // ④ each owner body with a statement, as its own call, in plan order.
    let mut first = 0;
    for (owner, ps, has_body) in entries {
        let own = first..first + ps.len();
        first = own.end;
        if !has_body {
            continue;
        }
        cx.needed.entry(owner.to_string()).or_insert(span);
        out.push(Stmt::Expr(
            Expr::Call {
                callee: Box::new(Expr::Member {
                    object: Box::new(Expr::This(span)),
                    name: ctor_body_method(owner),
                    safe: false,
                    sep: crate::ast::MemberSep::Dot,
                    span,
                }),
                args: own.map(ident).collect(),
                type_args: Vec::new(),
                span,
            },
            span,
        ));
    }
    Stmt::Block(out, span)
}
