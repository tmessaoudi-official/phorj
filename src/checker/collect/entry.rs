//! Collection pass — entry: name prebinding, top-level collect walk, alias-cycle detection,
//! reserved-symbol screening.

use super::*;

impl Checker {
    /// Phase 1 — hoist all top-level declarations and the active import map. There is no longer a
    /// builtin prelude: every callable is namespaced ("nothing in the wind"), so even `println` must
    /// be reached as `console.println` after `import core.console;` (M3 Wave 1). A bare `println(…)`
    /// now resolves as an unknown function.
    /// Name-binding pre-pass: register every top-level type's name (+ generic arity) as a placeholder
    /// before any member type is resolved, so a type reference is **order-independent** — a forward
    /// reference within a file and a cross-file reference (a sibling merged earlier by the loader's
    /// alphabetical sort) both resolve. Duplicate detection lives here (order-independent); the per-item
    /// collectors then treat a prebound name as "fill my placeholder", not a duplicate. Built-in-named
    /// types are skipped (the per-item collector emits `cannot redefine built-in type`).
    pub(in crate::checker) fn prebind_types(&mut self, program: &Program) {
        use crate::ast::Item;
        for item in &program.items {
            let (name, type_params, span): (&str, &[String], crate::token::Span) = match item {
                Item::Class(c) => (&c.name, &c.type_params, c.span),
                Item::Enum(e) => (&e.name, &e.type_params, e.span),
                Item::Interface(i) => (&i.name, &i.type_params[..], i.span),
                Item::Trait(t) => (&t.name, &[][..], t.span),
                Item::TypeAlias { name, span, .. } => (name, &[][..], *span),
                Item::Import { .. } | Item::Function(_) | Item::Test { .. } => continue,
            };
            if is_builtin_type_name(name) {
                continue; // the per-item collector reports `cannot redefine built-in type`
            }
            if !self.prebound.insert(name.to_string()) {
                self.err_coded(
                    span,
                    format!("type `{name}` is already defined"),
                    "E-DUP-TYPE",
                    Some("rename one declaration — a class/enum/interface/trait/type name must be unique".into()),
                );
                continue;
            }
            let bounds = match item {
                Item::Class(c) => {
                    let mut bounds = c.type_param_bounds.clone();
                    bounds.extend(key_carry::carried(&c.type_params, c.span));
                    bounds
                }
                Item::Enum(e) => e.type_param_bounds.clone(),
                _ => Vec::new(),
            };
            if !bounds.is_empty() {
                self.type_decl_bounds.insert(name.to_string(), bounds);
            }
            match item {
                // Its target is read where the alias is used, so an earlier item may use it.
                Item::TypeAlias { name, ty, .. } => {
                    self.aliases.insert(name.clone(), ty.clone());
                }
                Item::Enum(e) => {
                    // The variant names (field types unresolved) are known up front, so a parameter
                    // default naming a variant of an enum declared later checks whatever the order
                    // (DEFAULT-VARIANT-FORWARD-REF); `collect_enum` fills the real field types.
                    let mut info = EnumInfo::placeholder(type_params.to_vec());
                    for v in &e.variants {
                        info.variants
                            .insert(v.name.clone(), vec![Ty::Error; v.fields.len()]);
                    }
                    self.enums.insert(name.to_string(), info);
                }
                Item::Interface(_) => {
                    self.interfaces.insert(
                        name.to_string(),
                        InterfaceInfo::placeholder(type_params.to_vec()),
                    );
                }
                // A class or a trait (a trait reuses the class machinery, keyed by its name).
                _ => {
                    self.classes.insert(
                        name.to_string(),
                        ClassInfo::placeholder(type_params.to_vec()),
                    );
                    if matches!(item, Item::Trait(_)) {
                        self.traits.insert(name.to_string());
                    }
                }
            }
        }
    }

    pub(in crate::checker) fn collect(&mut self, program: &Program) {
        use crate::ast::Item;
        self.imports = crate::native::import_map(&program.items);
        // DEC-197: bare-name → (module, native) map for member-imported module functions. Last-write
        // wins on a duplicate bound name; that duplicate is separately reported as `E-IMPORT-CONFLICT`
        // (`check_function_import_collisions`), which stops compilation — so the arbitrary pick is never
        // observed. Empty unless the program member-imports a stdlib function.
        self.fn_imports = super::function_imports::function_import_bindings(&program.items)
            .into_iter()
            .map(|(bound, module, real, _)| (bound, (module, real)))
            .collect();
        // Pre-bind all type names so member/annotation resolution is order-independent (forward +
        // cross-file references). Must run before the per-item collect loop resolves any type.
        self.prebind_types(program);
        self.collect_order_facts(program);
        self.collect_key_facts(program);
        self.collect_dump_facts(program);
        self.check_class_variant_names(program);
        self.json_codecs.note_injected(program);
        // M-RT super/parent: cache the inheritance tables once for `parent`-call resolution (the same
        // tables `ast::resolve_parent_method` threads to both backends).
        self.parent_parents = crate::ast::class_parents(program);
        self.parent_mro = crate::ast::class_mro(program);
        self.parent_origins = crate::ast::class_method_origins(program).0;
        for item in &program.items {
            // PHP reserves a set of words in symbol positions (a free function / class / enum /
            // interface / trait / type-alias). Several are usable Phorj value identifiers (param /
            // field / local / property / method — e.g. `var`, `list`, `print`, `int`) but naming a
            // *symbol* with one would transpile to invalid PHP, so reject it here with a clear
            // diagnostic (kind-aware — `int` is a legal PHP function name but not a class name) rather
            // than letting the PHP oracle fail. Methods are collected inside `collect_class` (a class
            // body), so they are exempt (legal as `->list()` / `->var()`). A library's type carries its
            // package (`Acme\Lib\Match`) and PHP refuses the short name all the same; a library's
            // function is renamed in the PHP instead (`php_free_fn_name`).
            if let Some((path, span, kind)) = reserved_symbol_decl(item) {
                let name = match kind {
                    "function" => path,
                    _ => path.rsplit('\\').next().unwrap_or(path),
                };
                if is_php_reserved_symbol_name(name, kind) {
                    // `Is`/`Let` parse on every PHP; 8.6 deprecates them as a type name (DEC-594).
                    let why = if matches!(name.to_ascii_lowercase().as_str(), "is" | "let") {
                        "is deprecated by PHP 8.6 as a type name"
                    } else {
                        "is a reserved word in PHP"
                    };
                    self.err_coded(
                        span,
                        format!("`{name}` {why} and cannot name a {kind}"),
                        "E-RESERVED-NAME",
                        Some(format!(
                            "`{name}` is fine as a variable, parameter, field, or method name — rename this {kind}"
                        )),
                    );
                    continue;
                }
                // DEC-202: a class-position name colliding with a PHP BUILTIN class would be
                // a fatal "cannot redeclare" in the transpiled leg — reject loudly (never an
                // invisible rename of a user-chosen top-level symbol). Type aliases erase
                // (no PHP symbol) and free functions live in PHP's separate function
                // namespace, so only class-position kinds are gated. A FOREIGN `declare
                // class` is exempt by design: it BINDS to the existing PHP builtin (the
                // whole point of interop) — nothing is redeclared.
                let is_foreign_bind = matches!(item, Item::Class(c) if c.foreign);
                // A compiler-INJECTED interface (`Core.IteratorModule`'s `Iterator`, DEC-257) is exempt:
                // the name is compiler-owned (never a user-chosen symbol, the thing DEC-202
                // protects against renaming invisibly) and the transpiled leg declares it inside
                // `namespace Main`, which never redeclares the root PHP builtin (verified vs 8.5).
                let is_injected_iface = matches!(item, Item::Interface(i) if i.injected);
                if !is_foreign_bind
                    && !is_injected_iface
                    && matches!(kind, "class" | "enum" | "interface" | "trait")
                    && is_php_builtin_class_name(path)
                {
                    self.err_coded(
                        span,
                        format!(
                            "`{name}` collides with a PHP builtin class and cannot name a {kind}"
                        ),
                        "E-RESERVED-NAME",
                        Some(format!(
                            "PHP preloads `{name}` (Core/SPL/date/json) — rename this {kind}, e.g. `My{name}`"
                        )),
                    );
                    continue;
                }
            }
            match item {
                Item::Function(f) => self.collect_function(f),
                Item::Enum(e) => self.collect_enum(e),
                Item::Class(c) => {
                    self.reject_dup_ctors("class", &c.name, &c.members);
                    self.collect_class(c);
                }
                Item::Interface(i) => self.collect_interface(i),
                Item::Trait(t) => {
                    self.reject_dup_ctors("trait", &t.name, &t.members);
                    self.collect_trait(t);
                }
                Item::Import { .. } => {} // import map already built above; nothing per-item to hoist
                Item::TypeAlias { name, span, .. } => {
                    if is_builtin_type_name(name) {
                        // Aliasing a built-in would make the checker (primitive wins) and the
                        // backend expansion (alias wins) disagree — reject it outright.
                        self.err(*span, format!("cannot redefine built-in type `{name}`"));
                    }
                }
                // M-Test: a `test` item declares no top-level symbol; nothing to hoist here. Its body
                // is checked (test mode) / rejected (normal build) in `check_program`.
                Item::Test { .. } => {}
            }
        }
        // Interfaces are fully registered now: validate the extends graph + every class's
        // `implements` (cycles, unknown names, method conformance) and build the shared
        // class→interface table the backends consume verbatim (M-RT S2).
        self.check_interface_graph(program);
        // W0-4: every alias is registered now — walk the alias→alias graph eagerly so a cycle that
        // is never *used* (never reaches `resolve_type`) is still rejected. Coded + deduped with the
        // resolve-time detection via `alias_cycle_reported`.
        self.check_alias_cycles(program);
    }

    /// W0-4: detect `type` alias cycles by a graph walk over alias→alias edges, independent of whether
    /// the alias is ever used. An unused cycle (`type A = B; type B = A;`) never reaches `resolve_type`,
    /// so this collect-time pass is the only thing that catches it. One `E-ALIAS-CYCLE` per cycle,
    /// deduped against the resolve-time use-site path through `alias_cycle_reported`.
    pub(in crate::checker) fn check_alias_cycles(&mut self, program: &Program) {
        use crate::ast::Item;
        // Each alias in the order it is declared, for where a cycle starts and is reported.
        let mut order: HashMap<&str, (usize, Span)> = HashMap::new();
        for item in &program.items {
            if let Item::TypeAlias { name, span, .. } = item {
                let next = order.len();
                order.entry(name).or_insert((next, *span));
            }
        }
        let mut starts: Vec<(&str, usize)> = order.iter().map(|(n, (at, _))| (*n, *at)).collect();
        starts.sort_by_key(|(_, at)| *at);
        let refs = |name: &str| {
            let mut out = Vec::new();
            if let Some(ty) = self.aliases.get(name) {
                collect_alias_refs(ty, &self.aliases, &mut out);
            }
            out.reverse();
            out
        };
        // One walk over the whole graph: an alias is `done` once everything it leads to has been seen, and
        // meeting one of the `path` closes a cycle.
        let mut done: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut cycles: Vec<Vec<String>> = Vec::new();
        for (name, _) in starts {
            let mut path: Vec<(String, Vec<String>)> = vec![(name.to_string(), refs(name))];
            let mut on_path: HashMap<String, usize> = HashMap::from([(name.to_string(), 0)]);
            if done.contains(name) {
                continue;
            }
            while let Some((_, open)) = path.last_mut() {
                let Some(next) = open.pop() else {
                    if let Some((finished, _)) = path.pop() {
                        on_path.remove(&finished);
                        done.insert(finished);
                    }
                    continue;
                };
                if let Some(from) = on_path.get(&next) {
                    cycles.push(path[*from..].iter().map(|(n, _)| n.clone()).collect());
                } else if !done.contains(&next) {
                    on_path.insert(next.clone(), path.len());
                    let of_next = refs(&next);
                    path.push((next, of_next));
                }
            }
        }
        // Each cycle from its first alias, the first cycle first.
        let place = |n: &String| order.get(n.as_str()).map_or(usize::MAX, |(at, _)| *at);
        for cycle in &mut cycles {
            let first = (0..cycle.len()).min_by_key(|i| place(&cycle[*i]));
            cycle.rotate_left(first.unwrap_or(0));
        }
        cycles.sort_by_key(|c| place(&c[0]));
        let spans: Vec<Option<Span>> = cycles
            .iter()
            .map(|c| order.get(c[0].as_str()).map(|(_, span)| *span))
            .collect();
        for (mut cycle, span) in cycles.into_iter().zip(spans) {
            let first = cycle[0].clone();
            cycle.push(first);
            if let Some(span) = span {
                self.report_alias_cycle(&cycle, span);
            }
        }
    }

    /// Emit one `E-ALIAS-CYCLE` for a detected cycle, deduped: if any name in the cycle was already
    /// reported (by the other detection path), stay silent. Marks every member reported (W0-4).
    pub(in crate::checker) fn report_alias_cycle(&mut self, cycle: &[String], span: Span) {
        if cycle.iter().any(|n| self.alias_cycle_reported.contains(n)) {
            return;
        }
        for n in cycle {
            self.alias_cycle_reported.insert(n.clone());
        }
        self.err_coded(
            span,
            format!("type alias cycle: {}", cycle.join(" → ")),
            "E-ALIAS-CYCLE",
            Some(
                "break the cycle so every alias bottoms out at a built-in, class, or enum type"
                    .into(),
            ),
        );
    }
}

/// Collect the alias-name references inside a type annotation (W0-4). Walks the `Type` structure and
/// pushes every `Named` head that is itself a registered alias — the edges of the alias→alias graph
/// used by `check_alias_cycles`. Non-alias names (classes, primitives, enums) and generic args that
/// aren't aliases are ignored; nested composite types (optional, union, intersection, function,
/// fixed-list) are recursed so `type A = List<B>?` still records the edge to `B`.
pub(in crate::checker) fn collect_alias_refs(
    ty: &crate::ast::Type,
    aliases: &HashMap<String, crate::ast::Type>,
    out: &mut Vec<String>,
) {
    use crate::ast::Type;
    match ty {
        Type::Named { name, args, .. } => {
            if aliases.contains_key(name) {
                out.push(name.clone());
            }
            for a in args {
                collect_alias_refs(a, aliases, out);
            }
        }
        Type::Optional { inner, .. } => collect_alias_refs(inner, aliases, out),
        Type::Union(members, _) | Type::Intersection(members, _) | Type::Tuple(members, _, _) => {
            for m in members {
                collect_alias_refs(m, aliases, out);
            }
        }
        Type::Function {
            params,
            ret,
            throws,
            ..
        } => {
            for p in params {
                collect_alias_refs(p, aliases, out);
            }
            collect_alias_refs(ret, aliases, out);
            // DEC-222: a thrown type may name an alias too.
            for t in throws {
                collect_alias_refs(t, aliases, out);
            }
        }
        Type::FixedList { elem, .. } => collect_alias_refs(elem, aliases, out),
        Type::Infer(_) | Type::Erased(..) => {}
    }
}

/// The name, span, and human label of a top-level item that defines a *symbol* in PHP's namespace
/// (free function / class / enum / interface / trait / type-alias) — the positions where a
/// PHP-reserved name (e.g. `var`) would transpile to invalid PHP. `None` for imports.
pub(in crate::checker) fn reserved_symbol_decl(
    item: &crate::ast::Item,
) -> Option<(&str, Span, &'static str)> {
    use crate::ast::Item;
    match item {
        Item::Function(f) => Some((&f.name, f.span, "function")),
        Item::Class(c) => Some((&c.name, c.span, "class")),
        Item::Enum(e) => Some((&e.name, e.span, "enum")),
        Item::Interface(i) => Some((&i.name, i.span, "interface")),
        Item::Trait(t) => Some((&t.name, t.span, "trait")),
        Item::TypeAlias { name, span, .. } => Some((name, *span, "type alias")),
        Item::Import { .. } => None,
        // A `test` name is a string label, not a PHP symbol — no reserved-name concern.
        Item::Test { .. } => None,
    }
}

/// The type of a *literal constant* expression, or `None` if `e` is not a literal (M4 default
/// parameters: a default value must be a literal, so its type is determined without invoking the full
/// checker). A string literal qualifies only when it has no interpolation holes (all `Literal` parts).
pub(in crate::checker) fn literal_ty(e: &crate::ast::Expr) -> Option<Ty> {
    use crate::ast::{Expr, StrPart};
    match e {
        Expr::Int(..) => Some(Ty::Int),
        Expr::Float(..) => Some(Ty::Float),
        Expr::Decimal { .. } => Some(Ty::Decimal),
        Expr::Bool(..) => Some(Ty::Bool),
        Expr::Bytes(..) => Some(Ty::Bytes),
        Expr::Null(_) => Some(Ty::Null),
        Expr::Str(parts, _) if parts.iter().all(|p| matches!(p, StrPart::Literal(_))) => {
            Some(Ty::String)
        }
        // A negative number (DEC-533) — `-5` parses as `Unary(Neg, 5)` and is a literal constant.
        Expr::Unary {
            op: crate::ast::UnaryOp::Neg,
            expr,
            ..
        } => literal_ty(expr).filter(|t| matches!(t, Ty::Int | Ty::Float | Ty::Decimal)),
        _ => None,
    }
}
