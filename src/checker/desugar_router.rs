//! `Http.autoRouter()` compile-time desugar (M6 W2).
//!
//! Collects every free function annotated `#[Route("METHOD", "/pattern")]` (in source order) and
//! rewrites each `Http.autoRouter()` call into an explicit router construction —
//! `new Router([]).route("M1", "/p1", fn1).route("M2", "/p2", fn2) …` — referencing each handler as a
//! first-class function value. This runs in `cli::check_and_expand`'s injection chain **before** the
//! type-checker, so the generated registration is type-checked like hand-written code and every
//! backend sees the *same* explicit `.route(…)` chain (the expand-before-backends discipline ⇒
//! byte-identity is trivial, with no runtime attribute machinery). The `#[Route]` attributes stay on
//! the functions for the checker's validation pass, then are inert for the backends.
//!
//! Loop-safe by construction: the synthesized router expression contains only `new`/`.route(…)` calls
//! — never an `Http.autoRouter()`.

use super::rewrite_pipe::walk::visit_exprs_mut;
use crate::ast::{
    ClassMember, CollKind, Expr, Item, LambdaBody, Modifier, Param, PerFile, Program, Stmt, Type,
};
use crate::token::Span;

/// One collected route: the `#[Route]` method literal, the pattern literal (both kept as the original
/// argument `Expr`s, so a raw-string pattern survives), and the **handler expression** — a bare
/// `Ident` for a free function, or a `function(Request req) => Class.method(req)` lambda for a (static)
/// method (M6 W2-ext slice 3).
type Route = (Expr, Expr, Expr);

/// Rewrite `Http.autoRouter()` calls into explicit `Router` construction, in the files that import
/// `Core.Http` (under the name they give it): in any other, `Http` is a class of the program's own.
pub fn desugar_auto_router(mut program: Program) -> Program {
    let http: PerFile<Option<String>> = PerFile::of_imports(&program, |items| {
        items.iter().find_map(|it| match it {
            Item::Import { path, alias, .. } if path[..] == ["Core", "Http"] => {
                Some(alias.clone().unwrap_or_else(|| "Http".to_string()))
            }
            _ => None,
        })
    });
    if !http.each().any(Option::is_some) {
        return program;
    }
    // A `#[Route]` static declared IN a trait is silently not registered even though it flattens into the
    // using class. Whether it should register is a ruling, not a mechanical fix — recorded in CD-31.
    let routes = collect_routes(&program);
    visit_exprs_mut(&mut program, &mut |e| {
        let Expr::Call {
            callee, args, span, ..
        } = e
        else {
            return;
        };
        let Expr::Member {
            object,
            name,
            safe: false,
            ..
        } = &**callee
        else {
            return;
        };
        let Expr::Ident(q, at) = &**object else {
            return;
        };
        let is_http = || http.at(*at).is_some_and(|h| h.as_ref() == Some(q));
        if name == "autoRouter" && args.is_empty() && is_http() {
            *e = build_router(&routes, *span);
        }
    });
    program
}

/// Every well-formed `#[Route(method, pattern)]` handler, in source order: free functions (handler =
/// a bare `Ident`) and **static** class methods (handler = a `function(Request req) => Class.method(req)`
/// lambda). A malformed `Route` (wrong arg count) is skipped — the checker reports `E-ROUTE-ARGS`; a
/// non-`static` `#[Route]` method is skipped here and reported `E-ROUTE-METHOD-STATIC`.
fn collect_routes(program: &Program) -> Vec<Route> {
    let mut out = Vec::new();
    for it in &program.items {
        match it {
            Item::Function(f) => {
                for attr in &f.attrs {
                    if attr.is_route() && attr.args.len() == 2 {
                        let handler = Expr::Ident(f.name.clone(), f.span);
                        out.push((attr.args[0].clone(), attr.args[1].clone(), handler));
                    }
                }
            }
            Item::Class(c) => {
                for m in &c.members {
                    let ClassMember::Method(f) = m else { continue };
                    if !f.modifiers.contains(&Modifier::Static) {
                        continue; // a non-static #[Route] method is an E-ROUTE-METHOD-STATIC error
                    }
                    for attr in &f.attrs {
                        if attr.is_route() && attr.args.len() == 2 {
                            let handler = method_handler_lambda(&c.name, &f.name, f.span);
                            out.push((attr.args[0].clone(), attr.args[1].clone(), handler));
                        }
                    }
                }
            }
            // A `#[Route]` in a trait is refused (`E-ROUTE-IN-TRAIT`, DEC-846); the others declare no
            // routable handler.
            Item::Trait(..)
            | Item::Enum(..)
            | Item::Interface(..)
            | Item::Test { .. }
            | crate::item_leaves!() => {}
        }
    }
    out
}

/// `function(Request req) -> Response { return Class.method(req); }` — the handler value for a `#[Route]`
/// static method (a static call isn't itself a first-class value, so it's wrapped in a lambda).
fn method_handler_lambda(class: &str, method: &str, sp: Span) -> Expr {
    let named = |n: &str| Type::Named {
        name: n.to_string(),
        args: Vec::new(),
        span: sp,
    };
    let call = Expr::Call {
        callee: Box::new(Expr::Member {
            object: Box::new(Expr::Ident(class.to_string(), sp)),
            name: method.to_string(),
            safe: false,
            sep: crate::ast::MemberSep::Dot,
            span: sp,
        }),
        args: vec![Expr::Ident("req".to_string(), sp)],
        type_args: Vec::new(),
        span: sp,
    };
    Expr::Lambda {
        params: vec![Param {
            ty: named("Request"),
            name: "req".to_string(),
            default: None,
            variadic: false,
            span: sp,
        }],
        ret: Some(named("Response")),
        throws: Vec::new(),
        body: LambdaBody::Block(vec![Stmt::Return {
            value: Some(call),
            span: sp,
        }]),
        span: sp,
    }
}

/// `new Router([], []).route(m1, p1, h1).route(m2, p2, h2) …` — built fresh at each call site. Each
/// handler `hN` is the collected handler `Expr` (a bare `Ident` for a free function, or a
/// `function(Request req) => Class.method(req)` lambda for a static method). The `new`/`.route` wrapper nodes
/// carry the `Http.autoRouter()` call's span, so a downstream type error points at the call site.
fn build_router(routes: &[Route], sp: Span) -> Expr {
    // `new Router(new List<Route>(), new List<(Request, (Request) -> Response) -> Response>())` —
    // an empty route table + empty middleware list (M6 W2-ext slice 1). DEC-214 part-2: empty
    // collections are CONSTRUCTED (bare `[]` is now `E-EMPTY-LITERAL`), so the type args are spelled
    // to match the `Router` constructor's `List<Route>` / `List<mw>` parameters exactly.
    let named = |n: &str| Type::Named {
        name: n.into(),
        args: Vec::new(),
        span: sp,
    };
    // `(Request) -> Response` (the `next` continuation), then `(Request, next) -> Response` (a mw).
    let next_fn = Type::Function {
        params: vec![named("Request")],
        ret: Box::new(named("Response")),
        throws: Vec::new(),
        span: sp,
    };
    let mw_ty = Type::Function {
        params: vec![named("Request"), next_fn],
        ret: Box::new(named("Response")),
        throws: Vec::new(),
        span: sp,
    };
    let empty_routes = Expr::NewColl {
        kind: CollKind::List,
        args: vec![named("Route")],
        span: sp,
    };
    let empty_mws = Expr::NewColl {
        kind: CollKind::List,
        args: vec![mw_ty],
        span: sp,
    };
    let mut e = Expr::New(
        Box::new(Expr::Call {
            callee: Box::new(Expr::Ident("Router".into(), sp)),
            args: vec![empty_routes, empty_mws],
            type_args: Vec::new(),
            span: sp,
        }),
        sp,
    );
    for (method, pattern, handler) in routes {
        e = Expr::Call {
            callee: Box::new(Expr::Member {
                object: Box::new(e),
                name: "route".into(),
                safe: false,
                sep: crate::ast::MemberSep::Dot,
                span: sp,
            }),
            args: vec![method.clone(), pattern.clone(), handler.clone()],
            type_args: Vec::new(),
            span: sp,
        };
    }
    e
}
