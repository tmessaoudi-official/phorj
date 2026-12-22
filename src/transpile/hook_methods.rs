//! PHP transpiler — property hooks reached through a composed trait (MI-TRANSPILE-COMPOSITION).
//!
//! PHP refuses a class that composes one hooked property through two traits ("Conflict resolution
//! between hooked properties is currently not supported"), and a multi-parent class composes every
//! parent's `T<P>`. So inside a decomposed `T<name>`, and inside a user trait such a class reaches, a
//! hook lowers to two methods (`__phorj_hook_get_<n>` / `__phorj_hook_set_<n>`), which PHP merges when
//! they come from one origin, and each concrete class that composes them declares the property once,
//! delegating to those methods. A trait only plain classes use keeps its inline hook.

use super::*;

/// One hook a class reaches through a composed trait: its type, name, and whether it reads / writes.
struct Reached {
    ty: Type,
    name: String,
    get: bool,
    set: Option<String>,
}

impl Transpiler {
    /// The user traits whose hooks lower to methods: those a decomposed or multi-parent class `use`s,
    /// and those whose hook a using class declares itself (its own wins, as an own method does; PHP
    /// refuses a class property beside a trait's hooked one of the same name).
    pub(super) fn seed_hook_traits(&mut self, program: &Program) {
        for it in &program.items {
            if let Item::Class(c) = it {
                let composed = c.extends.len() >= 2 || self.decomposed.contains(&c.name);
                for u in &c.uses {
                    let overridden = find_trait(program, &u.name).is_some_and(|t| {
                        t.members.iter().any(|m| {
                            matches!(m, ClassMember::Hook { name, .. }
                                if c.members.iter().any(|o| matches!(o, ClassMember::Hook { name: n, .. } if n == name)))
                        })
                    });
                    if composed || overridden {
                        self.composition.hook_traits.insert(u.name.clone());
                    }
                }
            }
        }
        self.seed_hooked_over_fields(program);
    }

    /// Whether a user trait's body is emitted with method hooks.
    pub(super) fn trait_hooks_as_methods(&self, name: &str) -> bool {
        self.composition.hook_traits.contains(name)
    }

    /// Run `f` with hooks emitted as methods (`on`) or inline, restoring the previous mode after.
    pub(super) fn with_method_hooks<R>(&mut self, on: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        let prev = std::mem::replace(&mut self.composition.hooks_as_methods, on);
        let r = f(self);
        self.composition.hooks_as_methods = prev;
        r
    }

    /// A hook as its two methods (the trait-side half).
    pub(super) fn emit_hook_methods(
        &mut self,
        ty: &Type,
        name: &str,
        get: &Option<Expr>,
        set: &Option<(Param, Vec<Stmt>)>,
    ) -> Result<(), String> {
        let hook = ClassMember::Hook {
            ty: ty.clone(),
            name: name.to_string(),
            get: get.clone(),
            set: set.clone(),
            span: crate::token::Span {
                start: 0,
                len: 0,
                line: 0,
                col: 0,
            },
        };
        if crate::ast::hook_uses_store(&hook) != (false, false) {
            return Err(format!(
                "the hook of `{name}` uses its own stored value and reaches a class through several \
                 parents or a trait; this combination does not transpile to PHP yet"
            ));
        }
        let pty = self.emit_type(ty);
        if let Some(g) = get {
            let e = self.emit_expr(g)?;
            self.line(&format!(
                "public function __phorj_hook_get_{name}(): {pty} {{ return {e}; }}"
            ));
        }
        if let Some((p, body)) = set {
            self.line(&format!(
                "public function __phorj_hook_set_{name}({pty} ${}): void {{",
                p.name
            ));
            self.indent += 1;
            self.push_scope();
            self.declare(&p.name);
            self.declare_kind(&p.name, kind_of_type(&p.ty)); // UNTYPED-CHECKED-OPERAND
            for s in body {
                self.emit_stmt(s)?;
            }
            self.pop_scope();
            self.indent -= 1;
            self.line("}");
        }
        Ok(())
    }

    /// The concrete-side half: one delegating property per hook `c` reaches through a composed trait
    /// (`own` = `c`'s own hooks too, when they went to its `T<name>`), minus the hooks `c` declares
    /// inline. `through_parents` = `c` composes its parents' `T<P>` (multi-parent or decomposed).
    pub(super) fn emit_hook_delegates(
        &mut self,
        c: &ClassDecl,
        program: &Program,
        own: bool,
        through_parents: bool,
    ) -> Result<(), String> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut out: Vec<Reached> = Vec::new();
        if !own {
            for m in &c.members {
                if let ClassMember::Hook { name, .. } = m {
                    seen.insert(name.clone());
                }
            }
        } else {
            push_hooks(&c.members, &mut seen, &mut out);
        }
        for u in &c.uses {
            if self.trait_hooks_as_methods(&u.name) {
                if let Some(t) = find_trait(program, &u.name) {
                    push_hooks(&t.members, &mut seen, &mut out);
                }
            }
        }
        if through_parents {
            let mut stack: Vec<String> = c.extends.iter().rev().cloned().collect();
            let mut visited: HashSet<String> = HashSet::new();
            while let Some(p) = stack.pop() {
                if !visited.insert(p.clone()) {
                    continue;
                }
                let Some(pc) = find_class(program, &p) else {
                    continue;
                };
                push_hooks(&pc.members, &mut seen, &mut out);
                for u in &pc.uses {
                    if let Some(t) = find_trait(program, &u.name) {
                        push_hooks(&t.members, &mut seen, &mut out);
                    }
                }
                stack.extend(pc.extends.iter().rev().cloned());
            }
        }
        for r in out {
            let name = &r.name;
            let pty = self.field_type(&c.name, name, &r.ty);
            self.line(&format!("public {pty}${name} {{"));
            self.indent += 1;
            if r.get {
                self.line(&format!("get => $this->__phorj_hook_get_{name}();"));
            }
            if let Some(v) = &r.set {
                self.line(&format!(
                    "set({pty}${v}) {{ $this->__phorj_hook_set_{name}(${v}); }}"
                ));
            } else if through_parents && self.reaches_hooked_over(c, program, own, name) {
                // A get-only hook over a real field stays backed: the constructor still writes it.
                self.line("set => $value;");
            }
            self.indent -= 1;
            self.line("}");
        }
        if through_parents {
            self.emit_hooked_over_fields(c, program, own, &seen)?;
        }
        Ok(())
    }
}

fn push_hooks(members: &[ClassMember], seen: &mut HashSet<String>, out: &mut Vec<Reached>) {
    for m in members {
        if let ClassMember::Hook {
            ty, name, get, set, ..
        } = m
        {
            if seen.insert(name.clone()) {
                out.push(Reached {
                    ty: ty.clone(),
                    name: name.clone(),
                    get: get.is_some(),
                    set: set.as_ref().map(|(p, _)| p.name.clone()),
                });
            }
        }
    }
}

pub(super) fn find_class<'a>(program: &'a Program, name: &str) -> Option<&'a ClassDecl> {
    program.items.iter().find_map(|it| match it {
        Item::Class(c) if c.name == name => Some(c),
        _ => None,
    })
}

pub(super) fn find_trait<'a>(
    program: &'a Program,
    name: &str,
) -> Option<&'a crate::ast::TraitDecl> {
    program.items.iter().find_map(|it| match it {
        Item::Trait(t) if t.name == name => Some(t),
        _ => None,
    })
}
