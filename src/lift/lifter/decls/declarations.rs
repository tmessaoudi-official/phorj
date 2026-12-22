//! PHP lifter — declaration lifting (functions, classes, members, methods).

use super::*;

impl Lifter {
    // ── declarations ──

    pub(in crate::lift::lifter) fn lift_function(
        &mut self,
        f: &php::PhpFunction,
    ) -> Result<FunctionDecl, String> {
        let _decl = super::super::throws::enter_decl(Some(&f.name)); // row 4j2(b)
        let mut declared = HashSet::new();
        let params = lift_params(&f.params)?;
        // DEC-504: the signature is what tells the BODY that `$row['bp']` is a field read. Set
        // before the body is lifted, and function-scoped — `$row` here is not `$row` next door.
        super::super::set_tuple_fields(params.iter().map(|p| (p.name.as_str(), &p.ty)));
        // Row 4p: a returned builder local's writes are the declared element shape. A return type
        // that does not lift registers nothing here; `lift_ret` below reports it, after the body, so
        // a named refusal inside the body keeps its precedence.
        if let Ok(ret) = lift_ret(&f.ret, Some(&f.body)) {
            super::super::declare_returned_builders(&f.body, &ret);
        }
        for p in &params {
            declared.insert(p.name.clone());
        }
        // DEC-397: PHP has FUNCTION scope, phorj has BLOCK scope, so a variable first assigned inside a
        // block would be DECLARED inside it and then be unknown outside. Plan the hoists BEFORE lifting
        // the body and seed `declared` with each hoisted name — seeding is what makes every in-block
        // assignment lift as a plain assignment for free, which is also what keeps the output clear of
        // `E-SHADOW-LOCAL` (a second declaration). See `hoist` for why this is restricted to blocks
        // that always execute.
        let param_names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        let plan = super::hoist::plan(&f.body, &param_names);
        let mut prelude: Vec<Stmt> = Vec::new();
        for (name, lit) in &plan.hoists {
            declared.insert(name.clone());
            prelude.push(Stmt::VarDecl {
                ty: Type::Infer(SP),
                name: name.clone(),
                init: lift_expr(lit)?,
                mutable: true,
                span: SP,
            });
        }
        let mut body = prelude;
        body.extend(self.lift_block(&f.body, &mut declared)?);
        let ret = lift_ret(&f.ret, Some(&f.body))?;
        super::seed::seed_returned_empty_literals(&mut body, &ret);
        super::seed::seed_returned_tuple_literals(&mut body, &ret);
        Ok(FunctionDecl {
            modifiers: Vec::new(),
            attrs: Vec::new(),
            vis: crate::ast::Visibility::Public,
            name: f.name.clone(),
            type_params: Vec::new(),
            type_param_bounds: Vec::new(),
            params,
            ret,
            throws: super::super::throws::clause(),
            body,
            foreign: false,
            generic_ret_from_param: None,
            private_window: None,
            answers: Vec::new(),
            span: SP,
        })
    }

    pub(in crate::lift::lifter) fn lift_class(
        &mut self,
        c: &php::PhpClass,
    ) -> Result<ClassDecl, String> {
        let _class = super::super::throws::enter_class(&c.name); // row 4j2(b)
        let _props = super::super::enter_class_props(c); // row 4p
        let mut members = Vec::new();
        for m in &c.members {
            members.push(self.lift_member(m, c.is_readonly)?);
        }
        Ok(ClassDecl {
            vis: crate::ast::Visibility::Public,
            // Attributes are attached by `lift` (LIFT-ATTR), which holds the `namespace`/`use` context
            // their names resolve against.
            attrs: Vec::new(),
            name: c.name.clone(),
            type_params: Vec::new(),
            type_param_bounds: Vec::new(),
            // Row 4j: a PHP exception base becomes its DEC-421 phorj counterpart; any other base is
            // the program's own class and keeps its name.
            extends: c
                .extends
                .iter()
                .map(
                    |b| match crate::native::error_prelude::phorj_error_for_php_exception(b) {
                        Some(_) => super::super::exceptions::phorj_error_name(b),
                        None => b.clone(),
                    },
                )
                .collect(),
            // PHP builtin interfaces phorj has no counterpart for are dropped (and noted — see `interfaces`).
            implements_args: vec![
                Vec::new();
                c.implements
                    .iter()
                    .filter(|n| !super::super::interfaces::is_builtin_interface(n))
                    .count()
            ],
            implements: c
                .implements
                .iter()
                .filter(|n| !super::super::interfaces::is_builtin_interface(n))
                .cloned()
                .collect(),
            // PHP is extensible-by-default (only `final` seals it); Phorj is final-by-default, so a
            // non-final PHP class lifts to `open` to preserve extensibility. `abstract` implies open.
            open: c.is_abstract || !c.is_final,
            is_abstract: c.is_abstract,
            // PHP has no sealed classes — a lifted class is never sealed.
            sealed: false,
            resolutions: Vec::new(),
            uses: Vec::new(),
            members,
            foreign: false,
            ctor_forwards: false,
            span: SP,
        })
    }

    pub(in crate::lift::lifter) fn lift_member(
        &mut self,
        m: &php::PhpMember,
        readonly_class: bool,
    ) -> Result<ClassMember, String> {
        match m {
            php::PhpMember::Prop {
                vis,
                set_vis,
                is_static,
                is_readonly,
                ty,
                name,
                default,
            } => {
                let ty = lift_type(
                    ty.as_ref()
                        .ok_or_else(|| format!("lift: field `{name}` has no type (Tier-2)"))?,
                )?;
                let mut modifiers = vec![vis_modifier(*vis)];
                // PHP 8.4 asymmetric visibility lifts 1:1 onto DEC-241 (`public(set)` is
                // redundant in both languages — dropped). Invalid combinations (e.g. with
                // `readonly`) are lifted faithfully and rejected by the Phorj checker's own
                // DEC-241 diagnostics, not silently repaired here.
                match set_vis {
                    Some(php::PhpVisibility::Private) => modifiers.push(Modifier::PrivateSet),
                    Some(php::PhpVisibility::Protected) => modifiers.push(Modifier::ProtectedSet),
                    Some(php::PhpVisibility::Public) | None => {}
                }
                if *is_static {
                    modifiers.push(Modifier::Static);
                }
                // PHP properties are mutable unless `readonly` — on the property or on the whole
                // class (PHP 8.2 `readonly class`); mirror that faithfully.
                if !(*is_readonly || readonly_class) {
                    modifiers.push(Modifier::Mutable);
                }
                // A property default lifts to a phorj field initializer, static or instance alike
                // (Lane R-7): phorj evaluates an instance initializer per construction and the
                // transpiler lowers it to a constructor prelude, so `private int $n = 0;` round-trips.
                let init = default.as_ref().map(lift_expr).transpose()?;
                Ok(ClassMember::Field {
                    modifiers,
                    ty,
                    name: name.clone(),
                    init,
                    span: SP,
                })
            }
            php::PhpMember::Const {
                vis,
                ty,
                name,
                value,
            } => {
                // A typed constant (PHP 8.3) carries its own type — except `array`, which says nothing
                // about its elements; that and an untyped constant infer from the literal (DEC-533).
                let ty = const_type(name, ty, value)?;
                Ok(ClassMember::Field {
                    modifiers: vec![vis_modifier(*vis), Modifier::Const],
                    ty,
                    name: name.clone(),
                    init: Some(lift_expr(value)?),
                    span: SP,
                })
            }
            php::PhpMember::Method(method) => self.lift_method(method, readonly_class),
        }
    }

    pub(in crate::lift::lifter) fn lift_method(
        &mut self,
        m: &php::PhpMethod,
        readonly_class: bool,
    ) -> Result<ClassMember, String> {
        // Row 4j2(b): a constructor or magic method cannot declare `throws`; an ordinary method opens
        // its own declaration below.
        let _no_decl = super::super::throws::enter_decl(None);
        let mut declared = HashSet::new();
        // `__construct` → a Phorj `constructor` (with promotion), not an ordinary method.
        if m.name == "__construct" {
            let params = lift_ctor_params(&m.params, readonly_class)?;
            // Row 4p: the constructor resets the shape maps like any function — before, the
            // previous method's shapes answered here.
            super::super::set_tuple_fields(params.iter().map(|p| (p.name.as_str(), &p.ty)));
            for p in &params {
                declared.insert(p.name.clone());
            }
            let body = match &m.body {
                Some(b) => self.lift_block(b, &mut declared)?,
                None => Vec::new(),
            };
            // Preserve a non-public `__construct` visibility (the factory/singleton pattern);
            // a public ctor stays modifier-free to match the bare-`constructor` printer output.
            let modifiers = if m.vis == php::PhpVisibility::Public {
                Vec::new()
            } else {
                vec![vis_modifier(m.vis)]
            };
            return Ok(ClassMember::Constructor {
                modifiers,
                params,
                // PHP has no checked exceptions — a lifted PHP constructor declares no `throws`.
                throws: Vec::new(),
                body,
                span: SP,
            });
        }
        // DEC-331 D9: `__toString`→`#[ToString]` (etc.) lifts via `lift_magic_method`; `None` ⇒ ordinary.
        if let Some(res) = self.lift_magic_method(m) {
            return res;
        }
        let _decl = super::super::throws::enter_decl(Some(&m.name));
        let params = lift_params(&m.params)?;
        super::super::set_tuple_fields(params.iter().map(|p| (p.name.as_str(), &p.ty))); // DEC-504
        if let (Some(b), Ok(ret)) = (&m.body, lift_ret(&m.ret, m.body.as_deref())) {
            super::super::declare_returned_builders(b, &ret); // row 4p, as in `lift_function`
        }
        for p in &params {
            declared.insert(p.name.clone());
        }
        let mut modifiers = vec![vis_modifier(m.vis)];
        if m.is_static {
            modifiers.push(Modifier::Static);
        }
        if m.is_abstract {
            modifiers.push(Modifier::Abstract);
        } else if !m.is_final && !m.is_static && m.vis != php::PhpVisibility::Private {
            // PHP methods are overridable by default; Phorj is final-by-default, so mark `open` to
            // preserve overridability (abstract is implicitly open, so only the concrete case).
            // NOT for a static: phorj rejects `open static` outright (`E-OPEN-STATIC`), and PHP's
            // late static binding is not method overriding — marking it open produced 18 uncheckable
            // drafts across scout, every one of them a static factory.
            modifiers.push(Modifier::Open);
        }
        let mut body = match &m.body {
            Some(b) => self.lift_block(b, &mut declared)?,
            None => Vec::new(),
        };
        let ret = lift_ret(&m.ret, m.body.as_deref())?;
        super::seed::seed_returned_empty_literals(&mut body, &ret);
        super::seed::seed_returned_tuple_literals(&mut body, &ret);
        Ok(ClassMember::Method(FunctionDecl {
            modifiers,
            attrs: Vec::new(),
            vis: crate::ast::Visibility::Public,
            name: m.name.clone(),
            type_params: Vec::new(),
            type_param_bounds: Vec::new(),
            params,
            ret,
            throws: super::super::throws::clause(),
            body,
            foreign: false,
            generic_ret_from_param: None,
            private_window: None,
            answers: Vec::new(),
            span: SP,
        }))
    }
}
