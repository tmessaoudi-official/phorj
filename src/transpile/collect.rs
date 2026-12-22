//! PHP transpiler — **pass 1: `collect`**, the top-level name index.
//!
//! Split out of `program_emit.rs` by cohesion (Invariant 13): DEC-437 added the attribute-class index
//! here and pushed that file to 507, past the 500 hard cap. Indexing and emission are two passes over
//! the same program that share only the `Transpiler` — `collect` answers "what names exist", the emit
//! functions answer "what PHP do they become".

use super::kinds_calls::member_kind;
use super::*;

impl Transpiler {
    /// Pass 1 — index top-level names so call dispatch and match binding can resolve them.
    pub(super) fn collect(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Function(f) if f.foreign => {
                    // M8.5: a foreign `declare function` — index it as foreign (emitted nowhere; a call
                    // resolves to the `\name(…)` global form). Not added to `funcs`/`fn_ret_kinds`.
                    self.foreign_fns.insert(f.name.clone());
                }
                Item::Function(f) => {
                    self.funcs.insert(f.name.clone());
                    // T6c: a free function's return kind — overloads with differing kinds collapse
                    // to `Other` (the safe fallback), since the call site can't pick statically.
                    let rk = f.ret.as_ref().map_or(OpKind::Other, kind_of_type);
                    if let Some(i) = f.generic_ret_from_param {
                        self.fn_echo_param.insert(f.name.clone(), i);
                    }
                    match self.fn_ret_kinds.get(&f.name) {
                        Some(existing) if *existing != rk => {
                            self.fn_ret_kinds.insert(f.name.clone(), OpKind::Other);
                        }
                        None => {
                            self.fn_ret_kinds.insert(f.name.clone(), rk);
                        }
                        _ => {}
                    }
                }
                Item::Class(c) => {
                    self.classes.insert(c.name.clone());
                    // DEC-437: an attribute CLASS, indexed so a use site can be resolved to it by the
                    // same canonical-path rule the checker applies (DEC-435).
                    if c.attrs
                        .iter()
                        .any(crate::ast::Attribute::is_attribute_marker)
                    {
                        // `php_type_ref`, NOT the bare leaf: in a multi-package (namespaced) program a
                        // cross-package attribute class must be referenced by ABSOLUTE FQN (`\Ns\Tag`),
                        // exactly as `extends`/`implements` reference a type — a bare `#[Tag]` inside a
                        // `namespace` block would resolve to the CURRENT namespace and name a different
                        // class (or none). A single-package name has no `\` and stays bare, so the flat
                        // output is unchanged.
                        self.attr_classes
                            .push((c.name.replace('\\', "."), super::php_type_ref(&c.name)));
                    }
                    // M8.5: a foreign class is also indexed as foreign — its definition is suppressed and
                    // construction/static calls take the `\Name` global form. Its members' return kinds
                    // are still recorded below so a foreign method result is a typed operand.
                    if c.foreign {
                        self.foreign_classes.insert(c.name.clone());
                    }
                    // T6b: record this class's own field/hook/promoted-ctor-param operand kinds and
                    // its parents, so field reads (`p.x`, `this.x`) resolve to a native operand.
                    self.class_parents.insert(c.name.clone(), c.extends.clone());
                    // INTERFACE-RECEIVER: a method can also come from an interface or a used trait.
                    let supers = c.implements.iter().cloned();
                    let supers = supers
                        .chain(c.uses.iter().map(|u| u.name.clone()))
                        .collect();
                    self.method_supers.insert(c.name.clone(), supers);
                    let mut fields: HashMap<String, OpKind> = HashMap::new();
                    let mut types: HashMap<String, Type> = HashMap::new();
                    for m in &c.members {
                        match m {
                            ClassMember::Field { ty, name, .. }
                            | ClassMember::Hook { ty, name, .. } => {
                                fields.insert(name.clone(), member_kind(ty));
                                types.insert(name.clone(), ty.clone());
                            }
                            ClassMember::Constructor { params, .. } => {
                                // Promoted params (those with a visibility modifier) become fields;
                                // a non-promoted param is ctor-local and never read as `o.x`, so
                                // recording it is harmless.
                                for p in params {
                                    fields.insert(p.name.clone(), member_kind(&p.ty));
                                    types.insert(p.name.clone(), p.ty.clone());
                                }
                            }
                            // T6c: method return kinds — differing overloads collapse to `Other`.
                            ClassMember::Method(f) => self.record_method_ret(&c.name, f),
                        }
                    }
                    self.class_field_kinds.insert(c.name.clone(), fields);
                    self.class_field_types.insert(c.name.clone(), types);
                }
                // Interfaces are not callable/constructible, so they need no resolution index;
                // they are emitted as PHP `interface` blocks in pass 2. Their method results are typed
                // like a class's (INTERFACE-RECEIVER: `Cnt c; c.n() * 4` took PHP's bare `*`).
                Item::Interface(i) => {
                    self.method_supers.insert(i.name.clone(), i.extends.clone());
                    for f in &i.methods {
                        self.record_method_ret(&i.name, f);
                    }
                }
                Item::Enum(e) => {
                    self.enums.insert(e.name.clone()); // DEC-302: route Enum.cases()/from/tryFrom
                    for v in &e.variants {
                        self.variants.insert(v.name.clone());
                        self.variant_owner.insert(v.name.clone(), e.name.clone());
                        self.variant_fields.insert(
                            (e.name.clone(), v.name.clone()),
                            v.fields.iter().map(|p| p.name.clone()).collect(),
                        );
                        // T6b: payload kinds (positional) for variant-payload match bindings.
                        self.variant_field_kinds.insert(
                            (e.name.clone(), v.name.clone()),
                            v.fields.iter().map(|p| kind_of_type(&p.ty)).collect(),
                        );
                        self.variant_field_types.insert(
                            (e.name.clone(), v.name.clone()),
                            v.fields.iter().map(|p| p.ty.clone()).collect(),
                        );
                    }
                }
                Item::Import { path, alias, .. } => {
                    // The bound qualifier is the alias when present (`import a.b as c;` ⇒ `c`),
                    // else the path's last segment — the same rule as `native::import_map`.
                    // Honoring the alias matters since DEC-277: the friendly preludes import
                    // their raw natives as `import Core.Native.Debug as NativeDebug;`.
                    if let Some(q) = alias.clone().or_else(|| path.last().cloned()) {
                        self.imports.insert(q, path.join("."));
                    }
                    // DEC-197: a member import of a module FUNCTION (`import Core.Output.printLine;`)
                    // also binds the MODULE qualifier (`Output` → `Core.Output`), so the checker's
                    // bare→qualified rewrite (`Output.printLine(x)`) resolves here through the import
                    // map — mirroring `native::import_map`'s Http/Time/Decimal member-type binding. The
                    // checker rejects an un-imported qualified sibling upstream, so this never resolves
                    // a call the checker did not bless. `entry` keeps a whole-module import's binding.
                    if path.len() >= 3 {
                        let module = path[..path.len() - 1].join(".");
                        if crate::native::index_of(&module, &path[path.len() - 1]).is_some() {
                            self.imports
                                .entry(path[path.len() - 2].clone())
                                .or_insert(module);
                        }
                    }
                }
                // M-RT S8: a trait is emitted as a native PHP `trait` in pass 2; it needs no call/
                // construction resolution index (it is never called or constructed by name).
                // Its method results and fields are typed like a class's (INTERFACE-RECEIVER).
                Item::Trait(t) => {
                    let mut fields: HashMap<String, OpKind> = HashMap::new();
                    for m in &t.members {
                        match m {
                            ClassMember::Method(f) => self.record_method_ret(&t.name, f),
                            ClassMember::Field { ty, name, .. }
                            | ClassMember::Hook { ty, name, .. } => {
                                fields.insert(name.clone(), member_kind(ty));
                            }
                            // Promoted params become fields of the using class, as for a class.
                            ClassMember::Constructor { params, .. } => {
                                for p in params {
                                    fields.insert(p.name.clone(), member_kind(&p.ty));
                                }
                            }
                        }
                    }
                    self.class_field_kinds.insert(t.name.clone(), fields);
                }
                // Aliases are expanded out of the AST before transpiling; arm only for exhaustiveness.
                Item::TypeAlias { .. } => {}
                // M-Test: `test` items are checker-gated out of any transpiled build.
                Item::Test { .. } => {}
            }
        }
        // DEC-557: the reverse inheritance index (`extends` + every transitively implemented interface).
        for (child, parents) in self.class_parents.clone() {
            for p in parents {
                self.class_subtypes
                    .entry(p)
                    .or_default()
                    .push(child.clone());
            }
        }
        for (cls, ifaces) in crate::ast::class_implements(program) {
            for i in ifaces {
                self.class_subtypes.entry(i).or_default().push(cls.clone());
            }
        }
    }

    /// T6c: a class's, interface's or trait's method return kind and type; overloads that differ
    /// collapse to `Other` (kind) and `None` (type, spans included).
    fn record_method_ret(&mut self, owner: &str, f: &FunctionDecl) {
        self.record_method_vis(owner, f);
        let key = (owner.to_string(), f.name.clone());
        let rk = f.ret.as_ref().map_or(OpKind::Other, member_kind);
        if let Some(i) = f.generic_ret_from_param {
            self.method_echo_param.insert(key.clone(), i);
        }
        // GENERIC-OPERAND-CHECKED-ARITH: the declared return type, kept for substitution.
        self.method_ret_types
            .entry(key.clone())
            .and_modify(|t| {
                if *t != f.ret {
                    *t = None;
                }
            })
            .or_insert_with(|| f.ret.clone());
        match self.method_ret_kinds.get(&key) {
            Some(existing) if *existing != rk => {
                self.method_ret_kinds.insert(key, OpKind::Other);
            }
            None => {
                self.method_ret_kinds.insert(key, rk);
            }
            _ => {}
        }
    }
}
