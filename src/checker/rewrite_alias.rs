use super::alias_ends::Aliases;
use super::*;

/// Expand every `type` alias into its underlying type and drop the alias declarations, so the
/// interpreter, compiler, and transpiler all see alias-free types (aliases are pure front-end
/// sugar). Runs *after* [`check`] succeeds, which has rejected cycles, built-in shadowing and types too large to
/// write out. Statements and expressions share `erase_generics`' total walk, so a type inside an expression is
/// expanded like any other.
pub fn expand_aliases(program: &Program) -> Program {
    use super::rewrite_generics::walk::{self, TyMap};
    use crate::ast::{
        ClassDecl, ClassMember, CtorParam, EnumDecl, EnumVariant, Expr, FunctionDecl,
        InterfaceDecl, Item, Param, Stmt, Type,
    };
    let aliases = Aliases::of(program);

    fn rparam(p: &Param, a: &Aliases) -> Param {
        Param {
            ty: a.expand(&p.ty),
            name: p.name.clone(),
            // A default is a literal — no alias-bearing types inside — so carry it verbatim.
            default: p.default.clone(),
            variadic: p.variadic,
            span: p.span,
        }
    }
    // Statements and expressions go through the walk `erase_generics` uses, so a type written
    // inside an expression (a lambda's parameters, return and body) is expanded too. Cloning
    // expressions unchanged left `type Num = int` in a lambda for the VM, which then refused `n * 2`
    // (ALIAS-SURVIVES-IN-EXPRESSIONS).
    struct Dealias<'a>(&'a Aliases);
    impl TyMap for Dealias<'_> {
        fn ty(&self, ty: &Type) -> Type {
            self.0.expand(ty)
        }
    }
    fn rstmt(s: &Stmt, a: &Aliases) -> Stmt {
        walk::rstmt(s, &Dealias(a))
    }
    fn rexpr(e: &Expr, a: &Aliases) -> Expr {
        walk::rexpr(e, &Dealias(a))
    }
    fn rfunc(f: &FunctionDecl, a: &Aliases) -> FunctionDecl {
        let a = &*a.without(&f.type_params);
        FunctionDecl {
            modifiers: f.modifiers.clone(),
            attrs: f.attrs.clone(),
            vis: f.vis,
            name: f.name.clone(),
            type_params: f.type_params.clone(),
            type_param_bounds: f.type_param_bounds.clone(),
            params: f.params.iter().map(|p| rparam(p, a)).collect(),
            ret: f.ret.as_ref().map(|t| a.expand(t)),
            throws: f.throws.iter().map(|t| a.expand(t)).collect(),
            body: f.body.iter().map(|s| rstmt(s, a)).collect(),
            foreign: f.foreign,
            generic_ret_from_param: f.generic_ret_from_param,
            private_window: f.private_window,
            answers: f.answers.clone(),
            span: f.span,
        }
    }
    fn rmember(m: &ClassMember, a: &Aliases) -> ClassMember {
        match m {
            ClassMember::Field {
                modifiers,
                ty,
                name,
                init,
                span,
            } => ClassMember::Field {
                modifiers: modifiers.clone(),
                ty: a.expand(ty),
                name: name.clone(),
                // A field initializer may hold a lambda (`static (Num) -> Num f = function(Num n) …`).
                init: init.as_ref().map(|e| rexpr(e, a)),
                span: *span,
            },
            ClassMember::Constructor {
                modifiers,
                params,
                throws,
                body,
                span,
            } => ClassMember::Constructor {
                modifiers: modifiers.clone(),
                params: params
                    .iter()
                    .map(|p| CtorParam {
                        modifiers: p.modifiers.clone(),
                        ty: a.expand(&p.ty),
                        name: p.name.clone(),
                        // A default is a literal (no alias can appear inside) — carry it verbatim.
                        default: p.default.clone(),
                        span: p.span,
                    })
                    .collect(),
                // A ctor's `throws` type may name a type alias — rewrite it like the fn path (line ~207).
                throws: throws.iter().map(|t| a.expand(t)).collect(),
                body: body.iter().map(|s| rstmt(s, a)).collect(),
                span: *span,
            },
            ClassMember::Method(f) => ClassMember::Method(rfunc(f, a)),
            // A property hook (M-mut.7b): expand aliases in its type, its set parameter, its get
            // expression and its set block.
            ClassMember::Hook {
                ty,
                name,
                get,
                set,
                span,
            } => ClassMember::Hook {
                ty: a.expand(ty),
                name: name.clone(),
                get: get.as_ref().map(|e| rexpr(e, a)),
                set: set.as_ref().map(|(p, b)| {
                    (
                        Param {
                            ty: a.expand(&p.ty),
                            name: p.name.clone(),
                            default: p.default.clone(),
                            variadic: p.variadic,
                            span: p.span,
                        },
                        b.iter().map(|s| rstmt(s, a)).collect(),
                    )
                }),
                span: *span,
            },
        }
    }

    let items = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::TypeAlias { .. } => None,
            Item::Import { .. } => Some(item.clone()),
            Item::Function(f) => Some(Item::Function(rfunc(f, &aliases))),
            Item::Class(c) => {
                let aliases = aliases.without(&c.type_params);
                Some(Item::Class(ClassDecl {
                    vis: c.vis,
                    attrs: c.attrs.clone(),
                    name: c.name.clone(),
                    type_params: c.type_params.clone(),
                    type_param_bounds: c.type_param_bounds.clone(),
                    extends: c.extends.clone(),
                    implements: c.implements.clone(),
                    implements_args: c
                        .implements_args
                        .iter()
                        .map(|a| a.iter().map(|t| aliases.expand(t)).collect())
                        .collect(),
                    open: c.open,
                    is_abstract: c.is_abstract,
                    sealed: c.sealed,
                    resolutions: c.resolutions.clone(),
                    uses: c.uses.clone(),
                    members: c.members.iter().map(|m| rmember(m, &aliases)).collect(),
                    foreign: c.foreign,
                    ctor_forwards: c.ctor_forwards,
                    span: c.span,
                }))
            }
            // M-RT S8: a trait's member type annotations are alias-rewritten exactly like a class's.
            Item::Trait(t) => Some(Item::Trait(crate::ast::TraitDecl {
                name: t.name.clone(),
                members: t.members.iter().map(|m| rmember(m, &aliases)).collect(),
                span: t.span,
            })),
            Item::Interface(i) => {
                let aliases = aliases.without(&i.type_params);
                Some(Item::Interface(InterfaceDecl {
                    vis: i.vis,
                    name: i.name.clone(),
                    type_params: i.type_params.clone(),
                    extends: i.extends.clone(),
                    methods: i.methods.iter().map(|m| rfunc(m, &aliases)).collect(),
                    sealed: i.sealed,
                    injected: i.injected,
                    span: i.span,
                }))
            }
            Item::Enum(e) => {
                let aliases = aliases.without(&e.type_params);
                Some(Item::Enum(EnumDecl {
                    vis: e.vis,
                    name: e.name.clone(),
                    type_params: e.type_params.clone(),
                    type_param_bounds: e.type_param_bounds.clone(),
                    backing_type: e.backing_type.clone(),
                    variants: e
                        .variants
                        .iter()
                        .map(|v| EnumVariant {
                            name: v.name.clone(),
                            fields: v.fields.iter().map(|p| rparam(p, &aliases)).collect(),
                            backing_value: v.backing_value.clone(),
                            span: v.span,
                        })
                        .collect(),
                    injected: e.injected,
                    span: e.span,
                }))
            }
            // M-Test: a `test` body may use a `type` alias, so its statements are alias-rewritten like
            // a function body — keeping test bodies alias-free for the `phg test` runner (M-Test T3).
            Item::Test { name, body, span } => Some(Item::Test {
                name: name.clone(),
                body: body.iter().map(|s| rstmt(s, &aliases)).collect(),
                span: *span,
            }),
        })
        .collect();

    Program {
        package: program.package.clone(),
        items,
        span: program.span,
        files: program.files.clone(),
    }
}
