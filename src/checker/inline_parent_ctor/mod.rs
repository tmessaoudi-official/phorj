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
//! `E-PARENT-CTOR-STMT`/`-OUTSIDE`; a lambda body is not the constructor's body, so one inside a lambda is
//! `-OUTSIDE` too), so every occurrence is reachable here and the backends never see a
//! `ParentCall{method:"constructor"}`.

mod forward;
mod guard;
pub(in crate::checker) mod snap;
pub(in crate::checker) mod synth;

use crate::ast::{
    body_forwards, CatchClause, ClassMember, CtorParam, Expr, FunctionDecl, Item, Modifier,
    Program, Stmt,
};
use crate::token::Span;
use forward::build_inline;
use snap::{skipped_inits, snapshot, Snap};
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
    /// While a constructor body is scanned (first pass): each forward's target and statement start,
    /// in source order; nothing is rewritten.
    targets: Option<Vec<(String, usize)>>,
    /// The constructor body being lowered: what each forward (by statement start) initializes besides
    /// its target's chain.
    skipped: BTreeMap<usize, Vec<String>>,
}

/// Inline every `parent.constructor(…)` forwarding statement (B1b). Returns the rewritten program.
pub fn inline_parent_ctors(mut program: Program) -> Program {
    // DEC-585: record which constructors forward BEFORE the calls are spliced away, so the backends'
    // prelude (`ast::field_initializers`) still knows which ancestors the call initializes.
    mark_ctor_forwards(&mut program);
    let snap = snapshot(&program);
    let mut cx = Cx {
        snap: &snap,
        needed: BTreeMap::new(),
        targets: None,
        skipped: BTreeMap::new(),
    };
    for item in &mut program.items {
        if let Item::Class(c) = item {
            let lexical = c.name.clone();
            for m in &mut c.members {
                if let ClassMember::Constructor { body, .. } = m {
                    lower_ctor_body(body, &lexical, &mut cx);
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
                lower_ctor_body(&mut body, class, &mut cx);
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
                    c.members.extend(guard::with_guard(kind, f, &c.name));
                }
            }
        }
    }
    program
}

/// Set [`crate::ast::ClassDecl::ctor_forwards`] on every class whose constructor forwards
/// (`parent.constructor(…)` anywhere in its body). The lowering does it first; the
/// `E-INIT-READ-BEFORE-SET` check does it on its own copy, so both read the same initializer chains.
pub(in crate::checker) fn mark_ctor_forwards(program: &mut Program) {
    for item in &mut program.items {
        if let Item::Class(c) = item {
            c.ctor_forwards = c
                .members
                .iter()
                .any(|m| matches!(m, ClassMember::Constructor { body, .. } if body_forwards(body)));
        }
    }
}

/// One `parent.constructor(…)` of a constructor body, as the lowering runs it.
pub(in crate::checker) struct Forward {
    /// The forwarding statement's start offset (its identity within the body).
    pub(in crate::checker) at: usize,
    /// The class whose constructor plan it runs.
    pub(in crate::checker) target: String,
    /// Whether it is a direct statement of the body (so certain to run).
    pub(in crate::checker) direct: bool,
    /// The ancestors it initializes besides its target's chain ([`skipped_inits`]).
    pub(in crate::checker) skipped: Vec<String>,
}

/// Every forward of a constructor body written in `lexical`, in source order: its target, whether it
/// is a direct statement of the body, and what it initializes besides its target's chain. Shared by
/// the lowering and the `E-INIT-READ-BEFORE-SET` check, so the check models exactly what runs.
pub(in crate::checker) fn body_forwards_of(
    body: &[Stmt],
    lexical: &str,
    snap: &Snap,
) -> Vec<Forward> {
    let mut cx = Cx {
        snap,
        needed: BTreeMap::new(),
        targets: Some(Vec::new()),
        skipped: BTreeMap::new(),
    };
    inline_stmts(&mut body.to_vec(), lexical, &mut cx);
    let found = cx.targets.take().unwrap_or_default();
    let direct: Vec<usize> = body
        .iter()
        .filter_map(|s| match s {
            Stmt::Expr(Expr::ParentCall { method, .. }, sp)
            | Stmt::Discard(Expr::ParentCall { method, .. }, sp)
                if method == "constructor" =>
            {
                Some(sp.start)
            }
            _ => None,
        })
        .collect();
    let forwards: Vec<(String, bool)> = found
        .iter()
        .map(|(t, at)| (t.clone(), direct.contains(at)))
        .collect();
    let sets = skipped_inits(lexical, &forwards, snap);
    found
        .into_iter()
        .zip(forwards)
        .zip(sets)
        .map(|(((target, at), (_, direct)), skipped)| Forward {
            at,
            target,
            direct,
            skipped,
        })
        .collect()
}

/// Lower one constructor body written in `lexical`: [`body_forwards_of`] finds every forward and
/// what each must initialize besides its target, then each forward is rewritten.
fn lower_ctor_body(body: &mut [Stmt], lexical: &str, cx: &mut Cx) {
    cx.skipped = body_forwards_of(body, lexical, cx.snap)
        .into_iter()
        .map(|f| (f.at, f.skipped))
        .collect();
    inline_stmts(body, lexical, cx);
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
