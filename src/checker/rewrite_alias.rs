use super::*;

/// Expand every `type` alias into its underlying type and drop the alias declarations, so the
/// interpreter, compiler, and transpiler all see alias-free types (aliases are pure front-end
/// sugar). Runs *after* [`check`] succeeds — which has already rejected cycles and built-in
/// shadowing — so counting the aliases followed is enough of a guard against a residual
/// self-reference, and the resolver can be a simple "look the name up, recurse" walk. Statements and expressions share
/// `erase_generics`' total walk, so a type inside an expression is expanded like any other.
pub fn expand_aliases(program: &Program) -> Program {
    use super::rewrite_generics::walk::{self, TyMap};
    use crate::ast::{
        ClassDecl, ClassMember, CtorParam, EnumDecl, EnumVariant, Expr, FunctionDecl,
        InterfaceDecl, Item, Param, Stmt, Type,
    };
    type Aliases = HashMap<String, Type>;

    let mut aliases: Aliases = HashMap::new();
    for item in &program.items {
        if let Item::TypeAlias { name, ty, .. } = item {
            aliases.insert(name.clone(), ty.clone());
        }
    }

    fn rt(ty: &Type, a: &Aliases, hops: usize) -> Type {
        // `hops` counts the aliases followed: more than there are is a cycle, which check() refused.
        if hops > a.len() {
            return ty.clone();
        }
        match ty {
            Type::Named { name, args, span } => {
                if let Some(target) = a.get(name) {
                    rt(target, a, hops + 1)
                } else {
                    Type::Named {
                        name: name.clone(),
                        args: args.iter().map(|x| rt(x, a, hops)).collect(),
                        span: *span,
                    }
                }
            }
            Type::Optional { inner, span } => Type::Optional {
                inner: Box::new(rt(inner, a, hops)),
                span: *span,
            },
            Type::Function {
                params,
                ret,
                throws,
                span,
            } => Type::Function {
                params: params.iter().map(|p| rt(p, a, hops)).collect(),
                ret: Box::new(rt(ret, a, hops)),
                // DEC-222: dealias the throws types too (an alias used as a thrown type dealiases here).
                throws: throws.iter().map(|t| rt(t, a, hops)).collect(),
                span: *span,
            },
            // A union expands each member (an alias used as a member dealiases here), M-RT S4.
            Type::Union(members, span) => {
                Type::Union(members.iter().map(|m| rt(m, a, hops)).collect(), *span)
            }
            Type::Tuple(members, labels, span) => Type::Tuple(
                members.iter().map(|m| rt(m, a, hops)).collect(),
                labels.clone(),
                *span,
            ),
            // An intersection expands each member likewise (M-RT S5).
            Type::Intersection(members, span) => {
                Type::Intersection(members.iter().map(|m| rt(m, a, hops)).collect(), *span)
            }
            // `[T; N]`: dealias the element (`[MyAlias; 2]` expands its element here).
            Type::FixedList { elem, len, span } => Type::FixedList {
                elem: Box::new(rt(elem, a, hops)),
                len: *len,
                span: *span,
            },
            Type::Infer(s) => Type::Infer(*s),
            Type::Erased(s, i) => Type::Erased(*s, *i),
        }
    }
    fn rparam(p: &Param, a: &Aliases) -> Param {
        Param {
            ty: rt(&p.ty, a, 0),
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
            rt(ty, self.0, 0)
        }
    }
    fn rstmt(s: &Stmt, a: &Aliases) -> Stmt {
        walk::rstmt(s, &Dealias(a))
    }
    fn rexpr(e: &Expr, a: &Aliases) -> Expr {
        walk::rexpr(e, &Dealias(a))
    }
    fn rfunc(f: &FunctionDecl, a: &Aliases) -> FunctionDecl {
        FunctionDecl {
            modifiers: f.modifiers.clone(),
            attrs: f.attrs.clone(),
            vis: f.vis,
            name: f.name.clone(),
            type_params: f.type_params.clone(),
            type_param_bounds: f.type_param_bounds.clone(),
            params: f.params.iter().map(|p| rparam(p, a)).collect(),
            ret: f.ret.as_ref().map(|t| rt(t, a, 0)),
            throws: f.throws.iter().map(|t| rt(t, a, 0)).collect(),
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
                ty: rt(ty, a, 0),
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
                        ty: rt(&p.ty, a, 0),
                        name: p.name.clone(),
                        // A default is a literal (no alias can appear inside) — carry it verbatim.
                        default: p.default.clone(),
                        span: p.span,
                    })
                    .collect(),
                // A ctor's `throws` type may name a type alias — rewrite it like the fn path (line ~207).
                throws: throws.iter().map(|t| rt(t, a, 0)).collect(),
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
                ty: rt(ty, a, 0),
                name: name.clone(),
                get: get.as_ref().map(|e| rexpr(e, a)),
                set: set.as_ref().map(|(p, b)| {
                    (
                        Param {
                            ty: rt(&p.ty, a, 0),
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
            Item::Class(c) => Some(Item::Class(ClassDecl {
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
                    .map(|a| a.iter().map(|t| rt(t, &aliases, 0)).collect())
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
            })),
            // M-RT S8: a trait's member type annotations are alias-rewritten exactly like a class's.
            Item::Trait(t) => Some(Item::Trait(crate::ast::TraitDecl {
                name: t.name.clone(),
                members: t.members.iter().map(|m| rmember(m, &aliases)).collect(),
                span: t.span,
            })),
            Item::Interface(i) => Some(Item::Interface(InterfaceDecl {
                vis: i.vis,
                name: i.name.clone(),
                type_params: i.type_params.clone(),
                extends: i.extends.clone(),
                methods: i.methods.iter().map(|m| rfunc(m, &aliases)).collect(),
                sealed: i.sealed,
                injected: i.injected,
                span: i.span,
            })),
            Item::Enum(e) => Some(Item::Enum(EnumDecl {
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
            })),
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
    }
}
