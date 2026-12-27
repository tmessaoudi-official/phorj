use super::*;
use crate::ast::PerFile;
use crate::ast::{ClassMember, Item, Stmt, Type};
use crate::diagnostic::{Diagnostic, Stage};
use crate::token::Span;
use std::collections::HashSet;

mod concurrency;
mod expr;
mod internal_names;

pub(crate) use concurrency::{concurrency_refusal, concurrency_use};

/// Import-redesign S2 stage C — reject a **bare** injected Core member type used without a
/// member-import. Runs on the RAW user program at the top of [`crate::cli::check_and_expand_reified`],
/// BEFORE any prelude injection or the S1 qualifier collapse — so (a) the injected preludes' own
/// internal bare uses are never scanned (they are not in the program yet), and (b) the qualified form
/// `Http.Router` is still distinguishable from bare `Router` (S1 collapses it only afterwards).
///
/// Legal ways to name an injected member type:
///
/// - member-import it in the same file: `import Core.Http.Router;` → bare `Router`;
/// - qualify it: `Http.Router` (dotted — always allowed here; S1 collapses it to bare later).
///
/// A bare use with neither is `E-INJECTED-TYPE-BARE`. A name the program declares itself is exempt:
/// without the module's import it is simply the user's type, and with it the declaration is refused
/// later as `E-DUP-TYPE` (DEC-686, `cli::injected_clash`), which is the more useful message.
pub fn enforce_injected_discipline(prog: &Program) -> Vec<Diagnostic> {
    let mut errs = Vec::new();
    Ctx::over(prog, Rule::InjectedImport).walk_items(prog, &mut errs);
    internal_names::check_program(prog, &mut errs);
    errs
}

/// What the walk looks for. Both rules ask which type names a program writes, so they share the one
/// total walk.
#[derive(Clone, Copy, PartialEq)]
enum Rule {
    /// A bare injected type with no import (`E-INJECTED-TYPE-BARE`).
    InjectedImport,
    /// A use of green threads (`concurrency.rs`).
    Concurrency,
}

/// The injected member type → owning module qualifier. UA-L2 (registry-unification): the mapping is
/// now derived from the single `cli::CORE_MODULES` registry (a row's `bare_types` → its `qualifier`),
/// so a new Core module contributes its gated types there, not in a hand-synced match here. Reused by
/// the qualified-construction dispatch in `calls.rs`/`expr.rs`. Single-type value modules
/// (`Option`/`Result`/`Regex`/`Secret`) are leaf==type — no bare-vs-qualified ambiguity — so they carry
/// no `bare_types` and correctly return `None`. `Json` is leaf==type too, but also carries
/// `JsonOptions` (DEC-657), which is gated like any member type.
pub(super) fn module_of(name: &str) -> Option<&'static str> {
    crate::cli::core_module_of(name)
}

#[derive(Default)]
struct Imported {
    /// Library types, by the name they have in the library.
    types: HashSet<String>,
    /// The aliases of enum variants (`import Core.Result.Failure as Duration;`): what `new` builds, never a
    /// type.
    variants: HashSet<String>,
}

struct Ctx {
    /// The names each file imports.
    imported: PerFile<Imported>,
    user_types: HashSet<String>,
    /// The generic type parameters in scope (class, interface, enum, function): a parameter named
    /// like an injected type (`function g<Response>()`) is the parameter, not the injected type.
    tparams: std::cell::RefCell<Vec<String>>,
    rule: Rule,
}

impl Ctx {
    /// The names `prog` imports and declares, for a walk under `rule`.
    fn over(prog: &Program, rule: Rule) -> Ctx {
        // `import Core.<Module…>.<Type>;` binds the leaf bare. `>= 3` covers deeper modules too
        // (`import Core.Runtime.Integer.UncheckedOverflow;`); the leaf of a module import
        // (`Core.Runtime.Integer`) is taken as well, and no check asks about a module's name.
        let imported = PerFile::of_imports(prog, |items| {
            let mut names = Imported::default();
            for it in items {
                let Item::Import { path, alias, .. } = it else {
                    continue;
                };
                if path.len() < 3 || path[0] != "Core" {
                    continue;
                }
                let leaf = &path[path.len() - 1];
                match alias {
                    Some(alias)
                        if path.len() == 3 && crate::cli::is_library_variant(&path[1], leaf) =>
                    {
                        names.variants.insert(alias.clone());
                    }
                    _ => drop(names.types.insert(leaf.clone())),
                }
            }
            names
        });
        let mut ctx = Ctx {
            imported,
            user_types: HashSet::new(),
            tparams: std::cell::RefCell::new(Vec::new()),
            rule,
        };
        for it in &prog.items {
            match it {
                Item::Class(c) => drop(ctx.user_types.insert(c.name.clone())),
                Item::Enum(e) => drop(ctx.user_types.insert(e.name.clone())),
                Item::Interface(i) => drop(ctx.user_types.insert(i.name.clone())),
                Item::Trait(t) => drop(ctx.user_types.insert(t.name.clone())),
                Item::TypeAlias { name, .. } => drop(ctx.user_types.insert(name.clone())),
                _ => {}
            }
        }
        ctx
    }

    fn walk_items(&self, prog: &Program, errs: &mut Vec<Diagnostic>) {
        for it in &prog.items {
            match it {
                Item::Function(f) => self.walk_fn(f, errs),
                Item::Class(c) => {
                    self.walk_attrs(&c.attrs, errs);
                    self.with_tparams(&c.type_params, || {
                        self.walk_bounds(&c.type_param_bounds, c.span, errs);
                        for n in c.extends.iter().chain(&c.implements) {
                            self.check_name(n, c.span, errs);
                        }
                        for t in c.implements_args.iter().flatten() {
                            self.walk_type(t, errs);
                        }
                        for m in &c.members {
                            self.walk_member(m, errs);
                        }
                    });
                }
                Item::Interface(i) => self.with_tparams(&i.type_params, || {
                    for n in &i.extends {
                        self.check_name(n, i.span, errs);
                    }
                    for m in &i.methods {
                        self.walk_fn(m, errs);
                    }
                }),
                Item::Trait(t) => {
                    for m in &t.members {
                        self.walk_member(m, errs);
                    }
                }
                Item::Enum(e) => self.with_tparams(&e.type_params, || {
                    self.walk_bounds(&e.type_param_bounds, e.span, errs);
                    for v in &e.variants {
                        for p in &v.fields {
                            self.walk_type(&p.ty, errs);
                        }
                    }
                }),
                Item::TypeAlias { ty, .. } => self.walk_type(ty, errs),
                // A `test` block is never transpiled.
                Item::Test { body, .. } => {
                    if self.rule != Rule::Concurrency {
                        self.walk_block(body, errs);
                    }
                }
                Item::Import { .. } => {}
            }
        }
    }

    /// The `#[…]` attributes of a class or a function (DEC-194 2a/2b): a bare injected one must be imported,
    /// one that names an attribute class of the program is not injected (DEC-846).
    fn walk_attrs(&self, attrs: &[crate::ast::Attribute], errs: &mut Vec<Diagnostic>) {
        for attr in attrs {
            // A compiler-SYNTHESIZED attribute (zero span — synth_empty_main, the test runner's
            // synthetic entry) is exempt: no user wrote it, so there is nothing to import-gate.
            if attr.span.start == 0 && attr.span.len == 0 && attr.span.line == 0 {
                continue;
            }
            if !attr.own {
                self.check_name(&attr.name, attr.span, errs);
            }
            for a in &attr.args {
                self.walk_expr(a, errs);
            }
        }
    }

    /// Flag a bare injected member type name (span points at the use site) unless it is member-imported
    /// or shadowed by a user declaration. Dotted (qualified) names are always fine.
    fn check_name(&self, name: &str, span: Span, errs: &mut Vec<Diagnostic>) {
        if self.tparams.borrow().iter().any(|t| t == name) {
            return;
        }
        self.check_type_name(name, span, errs);
    }

    /// As [`Self::check_name`], for what `new` builds: a type parameter in scope does not make it legal,
    /// because construction never names a parameter, and an imported variant does.
    pub(super) fn check_built_name(&self, name: &str, span: Span, errs: &mut Vec<Diagnostic>) {
        let own = self.imported.at(span);
        if !own.is_some_and(|own| own.variants.contains(name)) {
            self.check_type_name(name, span, errs);
        }
    }

    fn check_type_name(&self, name: &str, span: Span, errs: &mut Vec<Diagnostic>) {
        if name.contains('.') || self.user_types.contains(name) {
            return;
        }
        // No import makes `Channel` or `Task` another type.
        if self.rule == Rule::Concurrency {
            concurrency::check_name(name, span, errs);
            return;
        }
        let own = self.imported.at(span);
        if own.is_some_and(|own| own.types.contains(name)) {
            return;
        }
        if let Some(module) = module_of(name) {
            errs.push(
                Diagnostic::new(
                    Stage::Type,
                    format!(
                        "`{name}` is an injected `Core.{module}` type used bare without importing it"
                    ),
                    span.line,
                    span.col,
                )
                .with_code("E-INJECTED-TYPE-BARE")
                .with_hint(format!(
                    "member-import it — `import Core.{module}.{name};` — or write it qualified as `{module}.{name}`"
                )),
            );
        }
    }

    fn walk_type(&self, ty: &Type, errs: &mut Vec<Diagnostic>) {
        match ty {
            Type::Named { name, args, span } => {
                self.check_name(name, *span, errs);
                for a in args {
                    self.walk_type(a, errs);
                }
            }
            Type::Optional { inner, .. } => self.walk_type(inner, errs),
            Type::Function {
                params,
                ret,
                throws,
                ..
            } => {
                for p in params {
                    self.walk_type(p, errs);
                }
                self.walk_type(ret, errs);
                // DEC-222: a thrown type may name an injected type too.
                for t in throws {
                    self.walk_type(t, errs);
                }
            }
            Type::Union(members, _)
            | Type::Intersection(members, _)
            | Type::Tuple(members, _, _) => {
                for m in members {
                    self.walk_type(m, errs);
                }
            }
            Type::FixedList { elem, .. } => self.walk_type(elem, errs),
            Type::Infer(_) | Type::Erased(..) => {}
        }
    }

    /// Run `walk` with `tps` in scope as type parameters.
    fn with_tparams(&self, tps: &[String], walk: impl FnOnce()) {
        let depth = self.tparams.borrow().len();
        self.tparams.borrow_mut().extend(tps.iter().cloned());
        walk();
        self.tparams.borrow_mut().truncate(depth);
    }

    fn walk_fn(&self, f: &crate::ast::FunctionDecl, errs: &mut Vec<Diagnostic>) {
        self.with_tparams(&f.type_params, || self.walk_fn_in_scope(f, errs));
    }

    /// A generic bound names an interface (`<T: Labelled>`); the pairs carry no span of their own.
    fn walk_bounds(&self, bounds: &[(String, String)], span: Span, errs: &mut Vec<Diagnostic>) {
        for (_, b) in bounds {
            self.check_name(b, span, errs);
        }
    }

    fn walk_fn_in_scope(&self, f: &crate::ast::FunctionDecl, errs: &mut Vec<Diagnostic>) {
        self.walk_bounds(&f.type_param_bounds, f.span, errs);
        // `#[Route]` (and any future attribute naming an injected type) is subject to the same rule.
        self.walk_attrs(&f.attrs, errs);
        for p in &f.params {
            self.walk_type(&p.ty, errs);
        }
        if let Some(r) = &f.ret {
            self.walk_type(r, errs);
        }
        for t in &f.throws {
            self.walk_type(t, errs);
        }
        self.walk_block(&f.body, errs);
    }

    fn walk_member(&self, m: &ClassMember, errs: &mut Vec<Diagnostic>) {
        match m {
            ClassMember::Field { ty, init, .. } => {
                self.walk_type(ty, errs);
                if let Some(i) = init {
                    self.walk_expr(i, errs);
                }
            }
            ClassMember::Constructor {
                params,
                throws,
                body,
                ..
            } => {
                for p in params {
                    self.walk_type(&p.ty, errs);
                }
                // DEC-221: a ctor `throws` type is subject to the same import discipline as a fn's (walk_fn).
                for t in throws {
                    self.walk_type(t, errs);
                }
                self.walk_block(body, errs);
            }
            ClassMember::Method(f) => self.walk_fn(f, errs),
            ClassMember::Hook { ty, get, set, .. } => {
                self.walk_type(ty, errs);
                if let Some(g) = get {
                    self.walk_expr(g, errs);
                }
                if let Some((p, b)) = set {
                    self.walk_type(&p.ty, errs);
                    self.walk_block(b, errs);
                }
            }
        }
    }

    fn walk_block(&self, stmts: &[Stmt], errs: &mut Vec<Diagnostic>) {
        for s in stmts {
            self.walk_stmt(s, errs);
        }
    }

    fn walk_stmt(&self, s: &Stmt, errs: &mut Vec<Diagnostic>) {
        match s {
            Stmt::VarDecl { ty, init, .. } => {
                self.walk_type(ty, errs);
                self.walk_expr(init, errs);
            }
            Stmt::Assign { target, value, .. } => {
                self.walk_expr(target, errs);
                self.walk_expr(value, errs);
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    self.walk_expr(v, errs);
                }
            }
            Stmt::If {
                cond,
                guard,
                then_block,
                else_block,
                ..
            } => {
                self.walk_expr(cond, errs);
                if let Some(g) = guard {
                    self.walk_expr(g, errs);
                }
                self.walk_block(then_block, errs);
                if let Some(b) = else_block {
                    self.walk_block(b, errs);
                }
            }
            Stmt::For {
                ty,
                val,
                iter,
                body,
                ..
            } => {
                self.walk_type(ty, errs);
                if let Some((t, _)) = val {
                    self.walk_type(t, errs);
                }
                self.walk_expr(iter, errs);
                self.walk_block(body, errs);
            }
            Stmt::Using { ty, init, body, .. } => {
                self.walk_type(ty, errs);
                self.walk_expr(init, errs);
                self.walk_block(body, errs);
            }
            Stmt::While { cond, body, .. } => {
                self.walk_expr(cond, errs);
                self.walk_block(body, errs);
            }
            Stmt::CFor {
                init,
                cond,
                step,
                body,
                ..
            } => {
                if let Some(i) = init {
                    self.walk_stmt(i, errs);
                }
                if let Some(c) = cond {
                    self.walk_expr(c, errs);
                }
                if let Some(st) = step {
                    self.walk_stmt(st, errs);
                }
                self.walk_block(body, errs);
            }
            Stmt::Block(stmts, _) => self.walk_block(stmts, errs),
            Stmt::Expr(e, _) | Stmt::Discard(e, _) => self.walk_expr(e, errs),
            Stmt::Throw { value, .. } => self.walk_expr(value, errs),
            Stmt::Try {
                body,
                catches,
                finally_block,
                ..
            } => {
                self.walk_block(body, errs);
                for c in catches {
                    self.walk_type(&c.ty, errs);
                    self.walk_block(&c.body, errs);
                }
                if let Some(b) = finally_block {
                    self.walk_block(b, errs);
                }
            }
            Stmt::Destructure {
                pat,
                init,
                else_block,
                span,
            } => {
                // The pattern's type names are annotations too: a struct pattern's class and a
                // tuple binder's explicit type.
                match pat {
                    crate::ast::DestructurePat::Struct { type_name, .. } => {
                        self.check_name(type_name, *span, errs)
                    }
                    crate::ast::DestructurePat::Tuple { binders, .. } => {
                        for t in binders.iter().filter_map(|(t, _, _)| t.as_ref()) {
                            self.walk_type(t, errs);
                        }
                    }
                    crate::ast::DestructurePat::List { .. } => {}
                }
                self.walk_expr(init, errs);
                if let Some(b) = else_block {
                    self.walk_block(b, errs);
                }
            }
            Stmt::Break(_) | Stmt::Continue(_) => {}
        }
    }
}
