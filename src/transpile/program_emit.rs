//! PHP transpiler — program orchestration: whole-program emission (flat + namespaced) and `main`
//! bootstrap shaping. Pass-1 name collection lives in `collect.rs`.

use super::*;

/// B2 — trait-alias lookup for MI/decomposed `parent.m(…)` calls: each call's `(ancestor-as-written,
/// method)` → the `private` trait alias it lowers to. See [`Transpiler::mi_parent_aliases`].
pub(super) type ParentAliasMap = std::collections::BTreeMap<(Option<String>, String), String>;

/// Feature B-static: the program's **non-literal** static-field initializers, as `(class, field,
/// init_expr)` in the shared backend order. These can't be PHP property defaults (PHP requires a constant
/// expression), so they are set once by a generated `__phorj_init_statics()` called before `main()`.
/// A literal static stays a plain PHP `static $x = <lit>;` default and is absent here.
pub(super) fn runtime_static_inits(program: &Program) -> Vec<(String, String, &Expr)> {
    // Plan row 4c item 1: the shared order every backend runs — a trait's static is set once per using
    // class (`U::$s = …`), the trait itself declaring it uninitialised.
    crate::ast::static_runtime_inits(program)
}

/// The entry-point bootstrap shape (Batch-1 B): `(main takes an argv param, main returns int)`. Drives
/// the PHP call site — argv is passed as [`crate::native::PHP_PROGRAM_ARGS`] (the same expression as
/// `Core.Process.arguments()`)
/// and an `int`-returning `main` is wrapped in `exit(…)` so the return value becomes the process exit
/// status. A `void` `main()` keeps the bare `main();` call (byte-identical to pre-Batch-1 B output).
fn main_entry_shape(program: &Program) -> (bool, bool) {
    match crate::ast::entry_for(program, crate::ast::EntryRole::Cli) {
        Some((_, f)) => {
            let has_argv = !f.params.is_empty();
            let returns_int = matches!(&f.ret, Some(Type::Named { name, .. }) if name == "int");
            (has_argv, returns_int)
        }
        None => (false, false),
    }
}

/// The PHP statement that invokes the entry point (Batch-1 B/D), given the namespace prefix (`""` in
/// flat mode, `"\Main\"` namespaced). A top-level entry is `{prefix}main(...)`; a class-static entry
/// (Batch-1 D) is `{prefix}App::main(...)`. Empty string when the program has no entry (a library/web
/// file) — the caller guards on that too. Composes [`main_entry_shape`]'s argv + exit-code decisions.
fn main_bootstrap_stmt(t: &mut Transpiler, program: &Program, ns_prefix: &str) -> String {
    let Some((entry_class, entry_decl)) =
        crate::ast::entry_for(program, crate::ast::EntryRole::Cli)
    else {
        return String::new();
    };
    let (has_argv, returns_int) = main_entry_shape(program);
    // DEC-191: the entry's NAME is whatever the program chose — key on the resolved decl.
    let callee = match entry_class {
        Some(c) => format!("{ns_prefix}{c}::{}", entry_decl.name),
        // DEC-420: a free entry carries the name its definition was emitted under (`exec` → `exec_`).
        None => format!("{ns_prefix}{}", php_free_fn_name(&entry_decl.name)),
    };
    let call = if has_argv {
        format!("{callee}({})", crate::native::PHP_PROGRAM_ARGS)
    } else {
        format!("{callee}()")
    };
    if returns_int {
        format!("exit({});", t.exit_code_php(call))
    } else {
        format!("{call};")
    }
}

/// Whether `cls`, a class it extends or a trait one of them uses has a `private` or `protected`
/// constructor, field or constant. A static initializer of such a class (the singleton pattern,
/// `static C inst = new C(...)`) runs in the class's own scope, as on the native legs: PHP refuses the
/// access from the global `__phorj_init_statics`.
pub(super) fn has_restricted_member(program: &Program, cls: &str) -> bool {
    let hidden = |mods: &[Modifier]| {
        mods.iter()
            .any(|m| matches!(m, Modifier::Private | Modifier::Protected))
    };
    let restricted = |members: &[ClassMember]| {
        members.iter().any(|m| match m {
            ClassMember::Constructor {
                modifiers, params, ..
            } => hidden(modifiers) || params.iter().any(|p| hidden(&p.modifiers)),
            ClassMember::Field { modifiers, .. } => hidden(modifiers),
            ClassMember::Method(_) | ClassMember::Hook { .. } => false,
        })
    };
    let mut seen: Vec<&str> = Vec::new();
    let mut stack = vec![cls];
    while let Some(name) = stack.pop() {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        for it in &program.items {
            match it {
                Item::Class(c) if c.name == name => {
                    if restricted(&c.members) {
                        return true;
                    }
                    stack.extend(c.extends.iter().map(String::as_str));
                    stack.extend(c.uses.iter().map(|u| u.name.as_str()));
                }
                Item::Trait(t) if t.name == name && restricted(&t.members) => return true,
                _ => {}
            }
        }
    }
    false
}

impl Transpiler {
    /// M-RT S6b: multiple inheritance lowers to traits/interfaces (PHP has no MI). A multi-parent class
    /// that is itself a parent of one is decomposed: its children `use` its `T<name>` and implement its
    /// `I<name>`. One dispatch for the flat and the namespaced emit (MI-CROSS-PACKAGE-TRANSPILE).
    fn emit_class_dispatch(&mut self, c: &ClassDecl, program: &Program) -> Result<(), String> {
        if self.decomposed.contains(&c.name) {
            self.emit_decomposed_class(c, program)
        } else if c.extends.len() >= 2 {
            self.emit_multi_class(c, program)
        } else {
            self.emit_class(c, program)
        }
    }

    pub(super) fn emit_program(&mut self, program: &Program) -> Result<(), String> {
        self.records_exit = Self::records_exit_code(program);
        // A mangled (`\`-bearing) top-level name means a multi-package project (M5 S2c): switch to
        // the brace-namespace form. A single-package program (every existing example) has no `\`
        // names and stays on the flat path — byte-identical to today's output.
        self.namespaced = program.items.iter().any(|it| match it {
            Item::Function(f) => f.name.contains('\\'),
            // A cross-package *type* (class/enum/interface) is mangled too — a project may export
            // only types and no functions (M-RT cross-package types), so check type names as well.
            Item::Class(c) => c.name.contains('\\'),
            Item::Enum(e) => e.name.contains('\\'),
            Item::Interface(i) => i.name.contains('\\'),
            // A cross-package *trait* is mangled too (a class composes it via `use \FQN`), so a
            // project may carry only a library trait + a `package Main` consumer — switch on it.
            Item::Trait(t) => t.name.contains('\\'),
            _ => false,
        });
        if self.namespaced {
            return self.emit_program_namespaced(program);
        }
        self.out.push_str(PHP_PROLOGUE);
        let mut emitted_overloads: HashSet<String> = HashSet::new();
        // CLASS-DECL-ORDER: every type after what it extends, implements or uses (PHP hoists only a
        // type with neither), otherwise source order.
        let order = super::decl_order::flat_item_order(program);
        let emitted = order.iter().map(|&i| &program.items[i]);
        let emitted: Vec<&Item> = emitted.filter(|it| self.keeps(it)).collect();
        self.record_emit_order(emitted.into_iter());
        for i in order {
            let item = &program.items[i];
            // DEC-320 split emission: a per-file/runtime pass emits only its routed items.
            if !self.keeps(item) {
                continue;
            }
            // DEC-419: the declaration's `/** … */` doc comment, re-emitted as a PHP docblock. One site
            // for every top-level kind, so a new kind cannot silently lose its docs.
            if let Some(span) = crate::ast::item_decl_span(item) {
                self.emit_doc_block(span);
            }
            match item {
                Item::Import { .. } => {}
                // M8.5: a foreign `declare function` produces no PHP definition (PHP already has it).
                Item::Function(f) if f.foreign => {}
                Item::Function(f) => {
                    self.emit_free_fn(&program.items, f, &mut emitted_overloads)?
                }
                Item::Enum(e) => self.emit_enum(e)?,
                // M8.5: a foreign `declare class` produces no PHP definition (PHP already has it).
                Item::Class(c) if c.foreign => {}
                Item::Class(c) => {
                    // M-RT S6b: multiple inheritance lowers to traits/interfaces (PHP has no MI). A
                    // multi-parent class that is itself a parent of one is decomposed: its children
                    // `use` its `T<name>` and implement its `I<name>`.
                    self.emit_class_dispatch(c, program)?;
                }
                Item::Interface(i) => self.emit_interface(i)?,
                // M-RT S8: a native PHP `trait` (composed by classes via `use`).
                Item::Trait(t) => self.emit_trait(t)?,
                // Aliases are expanded out of the AST before transpiling; arm only for exhaustiveness.
                Item::TypeAlias { .. } => {}
                // M-Test: `test` items are checker-gated out of any transpiled build.
                Item::Test { .. } => {}
            }
        }
        // Feature B-static: runtime static initializers run once, before `main` (matching the Rust
        // backends' eager-at-startup eval). PHP hoists the function, so emitting its body after the
        // call is fine.
        let rt_statics = runtime_static_inits(program);
        // The interpreter auto-invokes `main`; PHP does not. Emit the call so the output
        // is a runnable program, not just definitions.
        // Batch-1 D: the entry may be a top-level `main` OR a class-static `main` (so the guard is
        // `entry_point`, not `funcs.contains("main")` — a static entry isn't a free function).
        // DEC-320: a split build embeds phorj code in a host PHP app — no bootstrap; the runtime
        // pass still initializes statics AT INCLUDE TIME (composer `files` loads it before any
        // user code, the same before-main point the classic emit guarantees).
        let before_run = self.out.len();
        if self.split == split::SplitPass::Off
            && crate::ast::entry_for(program, crate::ast::EntryRole::Cli).is_some()
        {
            if !rt_statics.is_empty() {
                self.line("__phorj_init_statics();");
            }
            let stmt = main_bootstrap_stmt(self, program, "");
            self.line(&stmt);
        }
        if self.split == split::SplitPass::Runtime && !rt_statics.is_empty() {
            self.line("__phorj_init_statics();");
        }
        if self.split != split::SplitPass::File && !rt_statics.is_empty() {
            self.emit_init_statics_fn(program, &rt_statics, false)?;
        }
        // The runtime helpers, each defined once when used. PHP hoists top-level function
        // declarations, so emitting them after `main();` is still callable from any body.
        // DEC-320: a per-file pass emits NO helpers — they all live in the shared runtime.
        if self.split != split::SplitPass::File {
            self.emit_runtime_helpers();
            self.emit_log_helpers();
            self.emit_fs_helpers();
            self.emit_db_helpers();
            self.insert_set_class(before_run);
        }
        Ok(())
    }

    /// Multi-package emission (M5 S2c, M5-7): `namespace …{}` brace-blocks, one per package in name order unless a
    /// type must follow one in a later-sorting package (CLASS-DECL-ORDER: a package may then span several blocks), then a
    /// nameless `namespace {}` block that bootstraps `\Main\main()` and holds the global `opt!`
    /// helper. A definition's namespace is its mangled prefix (`Acme\Util\compute` ⇒ `Acme\Util`,
    /// `Acme\Geometry\Point` ⇒ `Acme\Geometry`); bare names (the `main` package) land in `Main`. A
    /// cross-package type's definition (class/enum/interface) is bucketed into its own namespace
    /// (M-RT cross-package types). The bootstrap block is emitted last so every package's functions
    /// and types are already declared when it runs.
    pub(super) fn emit_program_namespaced(&mut self, program: &Program) -> Result<(), String> {
        use std::collections::BTreeMap;
        self.out.push_str(PHP_PROLOGUE);
        let mut buckets: BTreeMap<String, Vec<&Item>> = BTreeMap::new();
        for item in &program.items {
            // DEC-320 split emission: a per-file/runtime pass buckets only its routed items.
            if !self.keeps(item) {
                continue;
            }
            let ns = match item {
                // M8.5: a foreign `declare` (function or class) produces no PHP definition — PHP already
                // has it. References emit the global `\Name` form; never bucket it into a namespace.
                Item::Function(f) if f.foreign => continue,
                Item::Class(c) if c.foreign => continue,
                Item::Function(f) => namespace_of(&f.name),
                Item::Enum(e) => namespace_of(&e.name),
                Item::Class(c) => namespace_of(&c.name),
                Item::Interface(i) => namespace_of(&i.name),
                // A `use`d trait is bucketed into its own package namespace, exactly like a class
                // (its FQN is the mangled prefix); the using class emits `use \Acme\Mix\Greet`.
                Item::Trait(t) => namespace_of(&t.name),
                _ => continue,
            };
            buckets.entry(ns).or_default().push(item);
        }
        // DEC-325 P1 (recorded KNOWN_ISSUES): injected prelude classes/enums land in `namespace
        // Main`, so a bare reference from any OTHER package fatals (`Class "Acme\\X\\FileSystem"
        // not found`). Alias every Main-bucket top-level name into each non-Main block (`use
        // \\Main\\X;` — inert when unused; skipped when the block declares the same name itself).
        // Derived from the FULL program (not the possibly-filtered buckets): a DEC-320 per-file
        // pass still needs every Main-bucket name aliased — the injected preludes it references
        // are emitted by the RUNTIME pass, not this one. Byte-identical for the classic emit.
        let main_names: Vec<(bool, String)> = {
            let items: Vec<&Item> = program
                .items
                .iter()
                .filter(|it| match it {
                    Item::Function(f) if f.foreign => false,
                    Item::Class(c) if c.foreign => false,
                    Item::Function(f) => namespace_of(&f.name) == "Main",
                    Item::Enum(e) => namespace_of(&e.name) == "Main",
                    Item::Class(c) => namespace_of(&c.name) == "Main",
                    Item::Interface(i) => namespace_of(&i.name) == "Main",
                    Item::Trait(t) => namespace_of(&t.name) == "Main",
                    _ => false,
                })
                .collect();
            Some(items)
                .filter(|v| !v.is_empty())
                .map(|items| {
                    let mut ns_names = Vec::new();
                    for it in items {
                        match it {
                            Item::Class(c) => ns_names.push((false, c.name.clone())),
                            Item::Interface(i) => ns_names.push((false, i.name.clone())),
                            Item::Trait(t) => ns_names.push((false, t.name.clone())),
                            Item::Enum(e) => {
                                ns_names.push((false, e.name.clone()));
                                for v in &e.variants {
                                    ns_names
                                        .push((false, php_scoped_variant_name(&e.name, &v.name)));
                                }
                            }
                            Item::Function(f) => ns_names.push((true, f.name.clone())),
                            _ => {}
                        }
                    }
                    // An overload set is one PHP function (its dispatcher): one `use` per name
                    // (PROJECT-FN-OVERLOAD-DUP-DEF; PHP refuses a repeated `use function`).
                    let mut seen = HashSet::new();
                    ns_names.retain(|n| seen.insert(n.clone()));
                    ns_names
                })
                .unwrap_or_default()
        };
        let mut emitted_overloads: HashSet<String> = HashSet::new();
        // CLASS-DECL-ORDER across packages: one stable topological order over every bucketed item,
        // keyed by bucket order then source order; consecutive items of one namespace share a block
        // (PHP accepts a namespace's blocks repeated). With no edge against that key it is exactly one
        // block per namespace, in name order, as before.
        let seq: Vec<(&String, &Item)> = buckets
            .iter()
            .flat_map(|(ns, items)| items.iter().map(move |it| (ns, *it)))
            .collect();
        let seq_items: Vec<&Item> = seq.iter().map(|&(_, it)| it).collect();
        let edges = super::decl_order::type_decl_edges(&seq_items);
        let mut runs: Vec<(String, Vec<&Item>)> = Vec::new();
        let order = super::decl_order::stable_topo_order(seq.len(), &edges, |i| i);
        self.record_emit_order(order.iter().map(|&i| seq_items[i]));
        for i in order {
            let (ns, item) = seq[i];
            match runs.last_mut() {
                Some((last, run)) if last == ns => run.push(item),
                _ => runs.push((ns.clone(), vec![item])),
            }
        }
        for (ns, items) in &runs {
            // The aliases and the overload groups read the namespace's WHOLE bucket, not this block.
            let bucket = &buckets[ns];
            self.line(&format!("namespace {ns} {{"));
            self.current_ns = Some(ns.clone());
            self.indent += 1;
            if ns != "Main" {
                let declared: HashSet<String> = bucket
                    .iter()
                    .filter_map(|it| match it {
                        Item::Class(c) => Some(leaf_name(&c.name)),
                        Item::Interface(i) => Some(leaf_name(&i.name)),
                        Item::Trait(t) => Some(leaf_name(&t.name)),
                        Item::Enum(e) => Some(leaf_name(&e.name)),
                        Item::Function(f) => Some(leaf_name(&f.name)),
                        _ => None,
                    })
                    .collect();
                for (is_fn, name) in &main_names {
                    if declared.contains(name) {
                        continue;
                    }
                    if *is_fn {
                        // DEC-420: the same mangled name the `Main` definition carries.
                        self.line(&format!("use function \\Main\\{};", php_free_fn_name(name)));
                    } else {
                        self.line(&format!("use \\Main\\{name};"));
                    }
                }
            }
            for item in items {
                // DEC-419: same docblock re-emission as the flat path — the namespaced form must not
                // silently drop documentation just because the program spans packages.
                if let Some(span) = crate::ast::item_decl_span(item) {
                    self.emit_doc_block(span);
                }
                match item {
                    Item::Function(f) => {
                        // Group M-RT overloads within this package's bucket (same full name).
                        let group: Vec<&FunctionDecl> = bucket
                            .iter()
                            .filter_map(|it| match &**it {
                                Item::Function(g) if g.name == f.name => Some(g),
                                _ => None,
                            })
                            .collect();
                        if group.len() > 1 {
                            if emitted_overloads.insert(f.name.clone()) {
                                self.emit_overload_set(&f.name, &group, false)?;
                            }
                        } else {
                            self.emit_function(f, false)?;
                        }
                    }
                    Item::Enum(e) => self.emit_enum(e)?,
                    // MI-CROSS-PACKAGE-TRANSPILE: the same multiple-inheritance dispatch as the flat path.
                    Item::Class(c) => self.emit_class_dispatch(c, program)?,
                    Item::Interface(i) => self.emit_interface(i)?,
                    // M-RT S8 cross-package: a native PHP `trait` declared in its package's block.
                    Item::Trait(t) => self.emit_trait(t)?,
                    _ => {}
                }
            }
            self.indent -= 1;
            self.line("}");
        }
        // TRANSPILE-XPKG-STATIC-INIT-NEVER-RUN: the runtime static initializers, as the flat path
        // runs them, defined in their own `namespace Main` block so every class name is qualified.
        let rt_statics = runtime_static_inits(program);
        if self.split != split::SplitPass::File && !rt_statics.is_empty() {
            self.line("namespace Main {");
            self.current_ns = Some("Main".to_string());
            self.indent += 1;
            self.emit_init_statics_fn(program, &rt_statics, true)?;
            self.indent -= 1;
            self.line("}");
        }
        self.line("namespace {");
        self.indent += 1;
        // DEC-455.11: the `__phorj_*` runtime helpers below live in the GLOBAL namespace, but the
        // injected preludes they instantiate (`new RequestBody(…)`, `new RegexMatch(…)`, …) are
        // `package Main` classes emitted into `namespace Main {}`. A bare name here resolves to
        // `\RequestBody` and PHP fatals with `Class "RequestBody" not found` — for every project
        // touching Http, Regex, Json, Decimal or Session. Alias the Main-bucket names in, exactly as
        // the DEC-325 loop does for each non-Main package block.
        //
        // Why centrally and not per helper family: `emit_json_helpers` already qualifies ITS class
        // references with a `\Main\` prefix (`runtime_tables.rs`), and that per-family fix was never
        // carried to the other four preludes — which is precisely how this defect survived. One
        // alias block covers every prelude that exists and every one added later.
        //
        // FUNCTIONS are deliberately NOT aliased. The helper bodies call PHP builtins bare
        // (`count`, `strlen`, `implode`), and inside the global block a bare call already resolves
        // to the builtin; a `use function \Main\count;` would hijack it. Class aliases carry no such
        // hazard — the helpers spell every PHP builtin CLASS fully qualified (`\Error`,
        // `\ArithmeticError`, `\Closure`), and the global block declares no classes of its own.
        //
        // Emitted BEFORE the bootstrap statement: a `use` only binds names that follow it.
        if self.split != split::SplitPass::File {
            for (is_fn, name) in &main_names {
                if !*is_fn {
                    self.line(&format!("use \\Main\\{name};"));
                }
            }
        }
        let runs_init = match self.split {
            split::SplitPass::Off => {
                crate::ast::entry_for(program, crate::ast::EntryRole::Cli).is_some()
            }
            split::SplitPass::Runtime => true,
            split::SplitPass::File => false,
        };
        let before_run = self.out.len();
        if runs_init && !rt_statics.is_empty() {
            self.line("\\Main\\__phorj_init_statics();");
        }
        if self.split == split::SplitPass::Off
            && crate::ast::entry_for(program, crate::ast::EntryRole::Cli).is_some()
        {
            let stmt = main_bootstrap_stmt(self, program, "\\Main\\");
            self.line(&stmt);
        }
        // DEC-320: helpers live in the shared runtime for a split build (see the flat path).
        if self.split != split::SplitPass::File {
            self.emit_runtime_helpers();
            self.emit_log_helpers();
            self.emit_fs_helpers();
            self.emit_db_helpers();
            self.insert_set_class(before_run);
        }
        self.indent -= 1;
        self.line("}");
        Ok(())
    }
}

/// The declared LEAF of a (possibly package-mangled) top-level name — `Acme\\Fs\\Probe` → `Probe`,
/// bare names unchanged. Used by the DEC-325 `use \\Main\\…` aliasing to skip names a namespace
/// declares itself.
fn leaf_name(name: &str) -> String {
    name.rsplit('\\').next().unwrap_or(name).to_string()
}
