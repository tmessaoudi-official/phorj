//! Checker plumbing — construction, diagnostics emission, scopes, bindings, lookups.

use super::*;

impl Checker {
    pub(super) fn new() -> Self {
        // Built-in `Error` marker interface (M-faults 2b): a thrown type is `class X implements
        // Error`. It declares **no** methods (a pure marker) — the `message` field is conventional and
        // special-cased only by the transpiler (`extends \Exception` + `parent::__construct`). The name
        // is reserved (see `is_builtin_type_name`), so user code cannot redefine it. Class `extends`
        // (inheritance) is a future slice (S6), so an interface is the only available shape today.
        let mut interfaces = HashMap::new();
        interfaces.insert(
            "Error".to_string(),
            InterfaceInfo {
                methods: HashMap::new(),
                extends: Vec::new(),
                type_params: Vec::new(),
            },
        );
        Checker {
            funcs: HashMap::new(),
            main_fns: Default::default(),
            enums: HashMap::new(),
            classes: HashMap::new(),
            interfaces,
            sealed_types: std::collections::BTreeSet::new(),
            traits: std::collections::HashSet::new(),
            trait_users: HashMap::new(),
            private_names: false,
            private_uses: HashMap::new(),
            trait_uses: HashSet::new(),
            used_keys: Default::default(),
            answers: Default::default(),
            prebound: std::collections::HashSet::new(),
            class_variant_clashes: std::collections::HashSet::new(),
            class_implements: std::collections::BTreeMap::new(),
            class_supertypes: std::collections::BTreeMap::new(),
            scopes: Vec::new(),
            fn_scope_floor: 0,
            captured: HashSet::new(),
            lambda_floor: None,
            errors: Vec::new(),
            warnings: Vec::new(),
            cur_ret: Ty::Void,
            cur_throws: Vec::new(),
            cur_is_main: false,
            try_catch_stack: Vec::new(),
            skip_throws_discharge: false,
            propagate_sink: Vec::new(),
            under_new: false,
            ctor_expected: None,
            in_field_init: false,
            in_static_init: false,
            test_mode: false,
            in_static_method: false,
            in_constructor: false,
            ctor_once_fields: Default::default(),
            parent_ctor_ok: false,
            cur_class: None,
            cur_package: String::new(),
            depth: 0,
            loop_depth: 0,
            finally_loop_base: None,
            aliases: HashMap::new(),
            alias_stack: Vec::new(),
            refused_aliases: HashSet::new(),
            expanded_aliases: HashMap::new(),
            reported_aliases: HashMap::new(),
            alias_cycle_reported: std::collections::HashSet::new(),
            imports: HashMap::new(),
            fn_imports: HashMap::new(),
            html_resolutions: HashMap::new(),
            ufcs_resolutions: HashMap::new(),
            default_fills: HashMap::new(),
            for_iter_lowerings: std::collections::HashSet::new(),
            for_bind_resolutions: HashMap::new(),
            tuple_bind_resolutions: HashMap::new(),
            cast_resolutions: HashMap::new(),
            pending_fill: None,
            pending_variadic: None,
            pending_named: None,
            reflect_resolutions: HashMap::new(),
            json_codecs: super::json_codec::JsonCodecs::default(),
            active_type_params: Vec::new(),
            active_type_param_bounds: Vec::new(),
            cur_class_type_params: Vec::new(),
            cur_class_type_param_bounds: Vec::new(),
            type_decl_bounds: HashMap::new(),
            return_overload_sets: HashMap::new(),
            free_fn_decls: Vec::new(),
            overload_def_renames: HashMap::new(),
            overload_resolutions: HashMap::new(),
            return_overload_methods: HashMap::new(),
            method_fn_decls: Vec::new(),
            reified_operands: Reified::default(),
            variant_resolutions: HashMap::new(),
            invoke_call_targets: HashMap::new(),
            to_string_targets: HashMap::new(),
            inferred_type_resolutions: HashMap::new(),
            tuple_field_indices: HashMap::new(),
            parent_parents: std::collections::BTreeMap::new(),
            parent_mro: std::collections::BTreeMap::new(),
            parent_origins: std::collections::BTreeMap::new(),
        }
    }

    /// Record an error and return the poison type so callers can keep going.
    pub(super) fn err(&mut self, span: Span, msg: impl Into<String>) -> Ty {
        self.errors
            .push(Diagnostic::new(Stage::Type, msg, span.line, span.col));
        Ty::Error
    }

    /// Like [`Self::err`] with an optional hint and no diagnostic code.
    pub(super) fn err_hinted(
        &mut self,
        span: Span,
        msg: impl Into<String>,
        hint: Option<String>,
    ) -> Ty {
        let mut d = Diagnostic::new(Stage::Type, msg, span.line, span.col);
        d.hint = hint;
        self.errors.push(d);
        Ty::Error
    }

    /// Like [`Self::err`] but attaches a stable diagnostic `code` (for `phg explain`) and an
    /// optional hint.
    pub(super) fn err_coded(
        &mut self,
        span: Span,
        msg: impl Into<String>,
        code: &'static str,
        hint: Option<String>,
    ) -> Ty {
        let mut d = Diagnostic::new(Stage::Type, msg, span.line, span.col).with_code(code);
        d.hint = hint;
        self.errors.push(d);
        Ty::Error
    }

    /// Record a non-fatal lint (the warning channel — M3 S2.5). Unlike [`err_coded`] this does not
    /// poison a type; it is collected separately and surfaced to stderr without failing the build.
    pub(super) fn warn_coded(
        &mut self,
        span: Span,
        msg: impl Into<String>,
        code: &'static str,
        hint: Option<String>,
    ) {
        let mut d = Diagnostic::new(Stage::Type, msg, span.line, span.col).with_code(code);
        d.hint = hint;
        self.warnings.push(d);
    }

    /// Assignment-failure diagnostic. Recognizes the optional-misuse case (a `T?` used where a
    /// non-optional `T` is required) and attaches `E-OPT-ASSIGN` + an unwrap hint; otherwise the
    /// generic type-mismatch message.
    pub(super) fn err_assign(&mut self, span: Span, actual: &Ty, declared: &Ty) {
        let optional_misuse =
            matches!(actual, Ty::Optional(_) | Ty::Null) && !matches!(declared, Ty::Optional(_));
        if optional_misuse {
            self.err_coded(
                span,
                format!("cannot use `{actual}` where non-optional `{declared}` is required"),
                "E-OPT-ASSIGN",
                Some("unwrap it first with `??`, `?.`, `if (var …)`, or `!`".into()),
            );
        } else if let (Ty::Named(a, errors), Ty::Named(d, _)) = (actual, declared) {
            let hint = (a == "Task" && d == "Task" && errors.len() > 1).then(|| {
                "a declared `Task<T>` has no place for the errors: `join` it where it was spawned, or \
                 handle them inside the spawned function"
                    .to_string()
            });
            self.err_hinted(
                span,
                format!("expected `{declared}`, found `{actual}`"),
                hint,
            );
        } else {
            self.err(span, format!("expected `{declared}`, found `{actual}`"));
        }
    }

    /// Every name currently visible — block-scope locals + top-level functions + (inside a method)
    /// the current class's fields — used to suggest the nearest match on an unknown identifier.
    pub(super) fn in_scope_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for scope in &self.scopes {
            names.extend(scope.keys().cloned());
        }
        names.extend(self.funcs.keys().cloned());
        if let Some(cls) = &self.cur_class {
            if let Some(info) = self.classes.get(cls) {
                names.extend(info.fields.keys().cloned());
            }
        }
        names
    }

    /// The closest candidate to `name` within a small edit distance (≤ 2), if any — the
    /// "did you mean `…`?" suggestion.
    pub(super) fn nearest_name(&self, name: &str, candidates: &[String]) -> Option<String> {
        candidates
            .iter()
            .map(|c| (levenshtein(name, c), c))
            .filter(|(d, _)| *d > 0 && *d <= 2)
            // Ties break by name: the candidates come from `HashMap` scopes (Invariant 10).
            .min_by(|(da, a), (db, b)| da.cmp(db).then_with(|| a.cmp(b)))
            .map(|(_, c)| c.clone())
    }

    // ---- M-faults 2b: checked-exception discharge ----

    // ---- scopes ----
    pub(super) fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }
    pub(super) fn pop_scope(&mut self) {
        self.scopes.pop();
    }
    pub(super) fn declare(&mut self, name: &str, ty: Ty, span: Span) {
        self.declare_binding(name, ty, false, span);
    }
    /// Declare a binding with an explicit mutability (M-mut.1). `declare` is the immutable-default
    /// shorthand used by params, patterns, and if-let bindings (none of which are reassignable).
    pub(super) fn declare_binding(&mut self, name: &str, ty: Ty, mutable: bool, span: Span) {
        // A value binding may not shadow an imported module qualifier: were `console` both a local
        // and `import core.console;`, the run backends (locals-first) would treat `console.x()` as a
        // method call while the transpiler (import-map-driven) would emit the native — a silent
        // divergence. Forbidding the overlap keeps all four backends consistent (M3 Wave 1).
        if self.imports.contains_key(name) {
            self.err_coded(
                span,
                format!("`{name}` shadows the imported module qualifier `{name}`"),
                "E-SHADOW-IMPORT",
                Some(format!(
                    "rename the binding, or remove the matching `import …{name};`"
                )),
            );
        }
        // Likewise, a value binding may not shadow a top-level function name. A bare `f(…)` call
        // dispatches functions-first in the run backends but locals-first in the transpiler, and a
        // bare `f` value reference resolves to the function in the backends but the local in PHP —
        // so an overlap is a silent four-backend divergence (the function-name analogue of
        // E-SHADOW-IMPORT, made reachable once functions became first-class values in M3 S3).
        // Code outside `Main` cannot name a `Main` function (`visible_fn`), so a library's or a
        // prelude's binding shadows none; every leg reads the binding first. It shadows the library's
        // own function, which the loader named in full: every use of the name is that function.
        let library = !self.cur_package.is_empty();
        let hidden = (library || span.is_injected()) && self.main_fns.contains(name);
        let own = library && {
            let full = format!("{}\\{name}", self.cur_package);
            self.funcs.contains_key(&full)
        };
        if own || (self.funcs.contains_key(name) && !hidden) {
            self.err_coded(
                span,
                format!("`{name}` shadows the top-level function `{name}`"),
                "E-SHADOW-FN",
                Some(format!(
                    "rename the binding; a local may not share a name with a function (`{name}` is callable as a value)"
                )),
            );
        }
        // DEC-339 (the P0) — reject a declaration whose name is already bound by a LIVE local or
        // parameter in this function, same scope or an enclosing one. phorj has block scope and PHP has
        // none, so a shadowing declaration mistranspiles: the PHP leg writes through to the outer
        // variable. Ten declaration forms can shadow (locals, `for` counters, `for…in` loop variables,
        // `match` arm bindings, binding-`if`s, `catch` bindings, …), and one of them silently changes
        // ITERATION COUNT — so the rule is enforced here, at the single chokepoint every form funnels
        // through, rather than in the transpiler where it would have to be re-implemented ten times and
        // would still let `phg run` accept a program that cannot transpile.
        //
        // `fn_scope_floor` is what keeps the accepted cases working: a lambda starts a new function, so
        // its params may shadow an enclosing local, and so may its body unless it reads that local
        // (`captured`: a capture lives in the lambda's own PHP scope). Sibling scopes are already popped, so they never
        // collide. Class fields are not in `scopes` at all, so a method local may share a field's name.
        // Canonical 23-row case list: `docs/specs/UNIFIED-SPEC.md#block-scope-shadowing--the-redeclaration-rule`.
        if let Some(prev) = self.live_binding_span(name) {
            self.err_coded(
                span,
                format!(
                    "`{name}` is already declared in this function — a nested redeclaration would mean one thing here and another in the transpiled PHP"
                ),
                "E-SHADOW-LOCAL",
                Some(format!(
                    "the existing `{name}` is declared at line {}; rename this one, or assign to it instead of declaring a new one",
                    prev.line
                )),
            );
        } else if self.captured.contains(name) {
            let outer = self.innermost_binding(name).map_or(0, |b| b.span.line);
            self.err_coded(
                span,
                format!(
                    "this lambda reads the `{name}` declared outside it — a second `{name}` in its body would replace the one it reads in the transpiled PHP"
                ),
                "E-SHADOW-LOCAL",
                Some(format!(
                    "the `{name}` it reads is declared at line {outer}; rename this one"
                )),
            );
        }
        self.declare_raw(name, ty, mutable, span, None);
    }

    /// Install a binding WITHOUT any of the shadow checks. The one legitimate bypass: a
    /// COMPILER-SYNTHESIZED narrowing shadow (`if (x is int) { … }` installs `x: int` in the
    /// then-block), which is not a user declaration at all — the author wrote no second `x`, and there
    /// is nothing for DEC-339 to reject. Running the rule here would make flow narrowing itself illegal.
    ///
    /// Never call this for anything the author actually wrote; that is [`Self::declare_binding`].
    pub(super) fn declare_narrowed(&mut self, name: &str, ty: Ty, mutable: bool, span: Span) {
        // DEC-537: the shadow remembers the DECLARED type — an outer shadow's, or the binding's own.
        let declared = self
            .innermost_binding(name)
            .map(|b| b.declared.clone().unwrap_or(b.ty.clone()));
        self.declare_raw(name, ty, mutable, span, declared);
    }

    fn declare_raw(&mut self, name: &str, ty: Ty, mutable: bool, span: Span, declared: Option<Ty>) {
        let top = self.scopes.len().saturating_sub(1);
        let home = match declared {
            Some(_) => self.innermost_binding(name).map_or(top, |b| b.home),
            None => top,
        };
        if let Some(top) = self.scopes.last_mut() {
            top.insert(
                name.to_string(),
                Binding {
                    ty,
                    mutable,
                    span,
                    declared,
                    home,
                },
            );
        }
    }

    pub(super) fn innermost_binding(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    /// The declared type of `name` when its innermost binding is a narrowing shadow (DEC-537).
    pub(super) fn narrowed_declared(&self, name: &str) -> Option<Ty> {
        self.innermost_binding(name)
            .and_then(|b| b.declared.clone())
    }

    /// DEC-537 (scope ruled 2026-09-25 20:01): the declared type an assignment to `name` is checked
    /// against when it is a DIRECT statement of the block that narrowed it — the shadow lives in the
    /// innermost scope — and no other narrowing of `name` is live in this function. Changing the type
    /// through an inner shadow would leave an outer one stale, and a nested assignment could be
    /// followed by reads that the narrowing already typed (a loop's next iteration), so both keep the
    /// narrowed check.
    pub(super) fn direct_narrowed_declared(&self, name: &str) -> Option<Ty> {
        let floor = self.fn_scope_floor.min(self.scopes.len());
        let live = &self.scopes[floor..];
        let (last, rest) = live.split_last()?;
        let declared = last.get(name)?.declared.clone()?;
        let other = rest
            .iter()
            .any(|scope| scope.get(name).is_some_and(|b| b.declared.is_some()));
        (!other).then_some(declared)
    }

    /// Retype the innermost-scope binding of `name` — the narrowing following an assignment.
    pub(super) fn retype_direct(&mut self, name: &str, ty: Ty) {
        if let Some(b) = self.scopes.last_mut().and_then(|s| s.get_mut(name)) {
            b.ty = ty;
        }
    }

    /// The declaration span of a LIVE binding named `name` in the current function, or `None`.
    ///
    /// "Live" means: in a scope at or above [`Checker::fn_scope_floor`] — i.e. belonging to the
    /// function currently being checked, never to an enclosing function across a lambda boundary.
    /// Searched innermost-first so the reported span is the nearest colliding declaration.
    fn live_binding_span(&self, name: &str) -> Option<Span> {
        self.scopes[self.fn_scope_floor.min(self.scopes.len())..]
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).map(|b| b.span))
    }
    /// A local binding's `(type, mutable)` — locals only (does not fall through to class fields).
    /// Used by the reassignment check (M-mut.1): a non-local target is `E-ASSIGN-UNKNOWN`.
    pub(super) fn lookup_binding(&self, name: &str) -> Option<(Ty, bool)> {
        for scope in self.scopes.iter().rev() {
            if let Some(b) = scope.get(name) {
                return Some((b.ty.clone(), b.mutable));
            }
        }
        None
    }
    /// Resolve a name against the lexical scope stack only (params + locals + captures). Bare *field*
    /// access is intentionally NOT resolved here (2026-06-27): Phorj requires `this.field` everywhere,
    /// matching PHP's `$this->field` (no bare field access) — a bare field reference is reported as
    /// `E-BARE-FIELD` at the `Ident` site, not silently resolved.
    pub(super) fn lookup(&self, name: &str) -> Option<Ty> {
        for scope in self.scopes.iter().rev() {
            if let Some(Binding { ty: t, .. }) = scope.get(name) {
                return Some(t.clone());
            }
        }
        None
    }
    /// Is `name` an instance field of the class currently being checked? Used by the `Ident` site to
    /// turn a bare field reference into a targeted `E-BARE-FIELD` ("write `this.{name}`").
    /// In a TRAIT body this also answers for every class using the trait (row 4b, TRAIT-BARE-NAME):
    /// the body runs with `this` = that class, where every leg reads the field.
    pub(super) fn is_cur_field(&self, name: &str) -> bool {
        self.cur_field_owner(name).is_some()
    }

    /// The class whose field the bare `name` matched for [`Self::is_cur_field`]: the current class
    /// itself, else (in a trait body) the first using class by name that stores it.
    pub(super) fn cur_field_owner(&self, name: &str) -> Option<String> {
        let cur = self.cur_class.as_ref()?;
        let stores = |c: &&String| {
            self.classes
                .get(*c)
                .is_some_and(|i| i.fields.contains_key(name))
        };
        if stores(&cur) {
            return Some(cur.clone());
        }
        self.trait_users
            .get(cur)?
            .iter()
            .filter(stores)
            .min()
            .cloned()
    }

    // ---- totality: structural termination analysis (M-RT totality cluster) ----
    // Conservatively answers "does control definitely never fall through this block / statement?".
    // Drives return-on-all-paths (`E-MISSING-RETURN`/`E-NEVER-RETURN`) and the `W-UNREACHABLE` lint.
    // Soundness direction: returns `true` only for shapes that *provably* diverge — a false `true`
    // would silently suppress a real missing-return error, so it never over-claims.

    // ---- statements ----
}

impl Checker {
    /// LIBRARY-REACHES-MAIN (DEC-671 (a), nothing in the wind): the free-function overload set a bare
    /// `name` names from the code being checked. `Main`'s functions keep their bare names in the merged
    /// unit, so library code (a non-empty `cur_package`) would otherwise reach one it never imported.
    pub(in crate::checker) fn visible_fn(&self, name: &str) -> Option<&Vec<FnSig>> {
        if !self.cur_package.is_empty() && self.main_fns.contains(name) {
            return None;
        }
        self.funcs.get(name)
    }
}
