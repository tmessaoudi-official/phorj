//! The declarations of a file, resolved: what each of them names of other packages, and what stands inside it.

use super::resolve::{resolve_expr, resolve_type, resolve_type_ref};
use super::resolve_stmts::resolve_block;
use super::*;

/// Resolve what stands inside a declaration that has `params`.
fn inside<R>(params: &[String], ctx: &ResolveCtx, resolve: impl FnOnce() -> R) -> R {
    let around = ctx.type_params.borrow().len();
    ctx.type_params.borrow_mut().extend_from_slice(params);
    let done = resolve();
    ctx.type_params.borrow_mut().truncate(around);
    done
}

/// Resolve the parameter types and defaults, the return, the thrown types and the body of a function.
fn resolve_function(f: &mut FunctionDecl, ctx: &ResolveCtx) {
    resolve_bounds(&mut f.type_param_bounds, ctx);
    let params = std::mem::take(&mut f.type_params);
    inside(&params, ctx, || {
        for p in &mut f.params {
            p.ty = resolve_type(&p.ty, ctx);
            p.default = p.default.take().map(|d| Box::new(resolve_expr(*d, ctx)));
        }
        f.ret = f.ret.as_ref().map(|r| resolve_type(r, ctx));
        // Row 4j0: a thrown type mangles like every other type the declaration names — lambdas
        // did since DEC-222, declarations did not, so `throws` of a package's own error was
        // `E-UNKNOWN-TYPE`.
        f.throws = f.throws.iter().map(|t| resolve_type(t, ctx)).collect();
        f.body = resolve_block(std::mem::take(&mut f.body), ctx);
    });
    f.type_params = params;
}

/// Resolve the interface each DEC-211 bound (`<T: Named>`) names, as `implements` is resolved: a bound
/// left as written named a type the mangling had renamed, so a conforming argument was refused
/// (BOUND-NAME-NOT-MANGLED).
fn resolve_bounds(bounds: &mut [(String, String)], ctx: &ResolveCtx) {
    for (_, iface) in bounds {
        if let Some(m) = resolve_type_ref(iface, ctx) {
            *iface = m;
        }
    }
}

/// Rewrite one top-level item: rename a function to its mangled global name and resolve its body;
/// resolve a class's method/constructor bodies (a class is always `package Main` — library types
/// are rejected upstream). Enums/imports/aliases have no call sites to rewrite.
pub(super) fn resolve_item(item: Item, ctx: &ResolveCtx) -> Item {
    match item {
        // M8.5: a foreign `declare` describes a *global* PHP symbol (`\strlen`, `\DateTimeImmutable`) —
        // it has no package, so it must never be mangled to a package-FQN. Pass it through untouched.
        // (Ambient `.d.phg` items bypass this pass entirely; this also covers an inline `declare` inside
        // a library-package file, where mangling would otherwise corrupt the global name.)
        Item::Function(f) if f.foreign => Item::Function(f),
        Item::Class(c) if c.foreign => Item::Class(c),
        Item::Function(mut f) => {
            f.name = mangle(&ctx.package, &f.name);
            resolve_function(&mut f, ctx);
            Item::Function(f)
        }
        Item::Class(mut c) => {
            c.name = mangle(&ctx.package, &c.name);
            resolve_bounds(&mut c.type_param_bounds, ctx);
            // A cross-package parent class (`class Dog extends Animal` where `Animal` is imported via
            // a type import — unified `import`) must be mangled to its FQN so the checker's inheritance tables, the
            // backends' ancestor resolution, and the transpiler's `extends \FQN` all line up.
            for ext in &mut c.extends {
                if let Some(m) = resolve_type_ref(ext, ctx) {
                    *ext = m;
                }
            }
            for imp in &mut c.implements {
                if let Some(m) = resolve_type_ref(imp, ctx) {
                    *imp = m;
                }
            }
            // A `use T;` trait-composition clause names a trait by its (possibly cross-package) name;
            // mangle it to the trait's FQN so the checker's by-name flatten (`trait.name == use.name`)
            // and the transpiler's `use \FQN` both line up with the mangled trait declaration.
            for u in &mut c.uses {
                if let Some(m) = resolve_type_ref(&u.name, ctx) {
                    u.name = m;
                }
            }
            // A clause (`use P.m`, `rename P.m as n`, `exclude P.m`) names one of those parents or
            // traits, so it is mangled with them; a bare name matched none and the clause was dropped.
            for r in &mut c.resolutions {
                let (Resolution::Use { parent, .. }
                | Resolution::Rename { parent, .. }
                | Resolution::Exclude { parent, .. }) = r;
                if let Some(m) = resolve_type_ref(parent, ctx) {
                    *parent = m;
                }
            }
            let params = std::mem::take(&mut c.type_params);
            inside(&params, ctx, || {
                for t in c.implements_args.iter_mut().flatten() {
                    *t = resolve_type(t, ctx);
                }
                resolve_members(&mut c.members, ctx);
            });
            c.type_params = params;
            Item::Class(c)
        }
        // A trait's members are resolved exactly like a class's (it carries no `implements`/`uses` and
        // is not a subtype). Mangling its name lets a cross-package `use` and type import (unified `import`) find it.
        Item::Trait(mut t) => {
            t.name = mangle(&ctx.package, &t.name);
            resolve_members(&mut t.members, ctx);
            Item::Trait(t)
        }
        Item::Enum(mut e) => {
            e.name = mangle(&ctx.package, &e.name);
            resolve_bounds(&mut e.type_param_bounds, ctx);
            inside(&e.type_params, ctx, || {
                for p in e.variants.iter_mut().flat_map(|v| &mut v.fields) {
                    p.ty = resolve_type(&p.ty, ctx);
                    p.default = p.default.take().map(|d| Box::new(resolve_expr(*d, ctx)));
                }
            });
            Item::Enum(e)
        }
        Item::Interface(mut i) => {
            i.name = mangle(&ctx.package, &i.name);
            for ext in &mut i.extends {
                if let Some(m) = resolve_type_ref(ext, ctx) {
                    *ext = m;
                }
            }
            inside(&i.type_params, ctx, || {
                for m in &mut i.methods {
                    resolve_function(m, ctx);
                }
            });
            Item::Interface(i)
        }
        // DEC-486: a `test` body in a LIBRARY file has call sites and type names to resolve exactly
        // like a function body — `phg check` now checks it (test mode), and before this arm the
        // named catch-all left `new Box()` unmangled, so the merged unit failed with
        // `unknown function \`Box\`` [reproduced 2026-09-02]. Same DEC-356/CD-31 class as the nine
        // item walks widened that day.
        Item::Test { name, body, span } => Item::Test {
            name,
            body: resolve_block(body, ctx),
            span,
        },
        // An alias names its target as any annotation does.
        Item::TypeAlias { name, ty, span } => Item::TypeAlias {
            name: mangle(&ctx.package, &name),
            ty: resolve_type(&ty, ctx),
            span,
        },
        // An import binds a qualifier — no call site.
        leaf @ Item::Import { .. } => leaf,
    }
}

/// Resolve every member body + type annotation of a class or trait (shared by both `resolve_item`
/// arms): mangle/qualify cross-package type names and rewrite call sites inside method/constructor
/// bodies, field types, and property-hook get/set bodies.
pub(super) fn resolve_members(members: &mut [ClassMember], ctx: &ResolveCtx) {
    for m in members {
        match m {
            ClassMember::Method(f) => {
                resolve_function(f, ctx);
            }
            ClassMember::Constructor {
                params,
                throws,
                body,
                ..
            } => {
                for p in params.iter_mut() {
                    p.ty = resolve_type(&p.ty, ctx);
                    p.default = p.default.take().map(|d| Box::new(resolve_expr(*d, ctx)));
                }
                *throws = throws.iter().map(|t| resolve_type(t, ctx)).collect(); // row 4j0
                let b = std::mem::take(body);
                *body = resolve_block(b, ctx);
            }
            // A field initializer (instance or static) names types, statics and functions like a
            // method body does, so it is resolved the same way (XPKG-STATIC-INIT-NEW-REFUSED).
            ClassMember::Field { ty, init, .. } => {
                *ty = resolve_type(ty, ctx);
                if let Some(e) = init.take() {
                    *init = Some(resolve_expr(e, ctx));
                }
            }
            // A property hook (M-mut.7b) carries a type plus a `get` expression and/or a
            // `set` block — each of which may name cross-package types or call cross-package
            // functions, so resolve them exactly like a method body (mangle + type-rewrite).
            ClassMember::Hook { ty, get, set, .. } => {
                *ty = resolve_type(ty, ctx);
                if let Some(e) = get.take() {
                    *get = Some(resolve_expr(e, ctx));
                }
                if let Some((p, body)) = set.take() {
                    let pty = resolve_type(&p.ty, ctx);
                    *set = Some((
                        Param {
                            ty: pty,
                            name: p.name,
                            default: p.default,
                            variadic: p.variadic,
                            span: p.span,
                        },
                        resolve_block(body, ctx),
                    ));
                }
            }
        }
    }
}
