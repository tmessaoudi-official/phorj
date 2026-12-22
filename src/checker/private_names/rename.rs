//! Writing the internal names into one class or trait copy: its definitions, and the uses whose
//! class the text shows.

use super::*;
use crate::ast::{Pattern, Stmt};
use crate::checker::rewrite_pipe::walk::{visit_block_pre, visit_members_pre};

/// The private names one class holds that got an internal name.
#[derive(Default)]
pub(super) struct Names {
    fields: BTreeMap<String, String>,
    methods: BTreeMap<String, String>,
}

impl Names {
    pub(super) fn add(&mut self, space: Space, name: &str, holder: &str) {
        let map = match space {
            Space::Field => &mut self.fields,
            Space::Method => &mut self.methods,
        };
        map.insert(name.to_string(), private_name(name, holder));
    }

    /// Whether `members` declare or ask for one of the names.
    pub(super) fn touch(&self, members: &[ClassMember]) -> bool {
        members.iter().any(|m| match m {
            ClassMember::Field { name, .. } | ClassMember::Hook { name, .. } => {
                self.fields.contains_key(name)
            }
            ClassMember::Method(f) => self.methods.contains_key(&f.name),
            ClassMember::Constructor { params, .. } => params
                .iter()
                .any(|p| promoted(p) && self.fields.contains_key(&p.name)),
        })
    }

    /// Rename in the members of `type_name` (a class, or the trait a copy was made from).
    pub(super) fn in_type(&self, type_name: &str, members: &mut [ClassMember]) {
        for m in members.iter_mut() {
            match m {
                ClassMember::Field {
                    modifiers, name, ..
                } if !modifiers.contains(&Modifier::Const) => set(name, &self.fields),
                ClassMember::Hook { name, .. } => set(name, &self.fields),
                ClassMember::Method(f) => set(&mut f.name, &self.methods),
                ClassMember::Constructor { params, body, .. } => self.in_ctor(params, body),
                ClassMember::Field { .. } => {}
            }
        }
        // A called `a.b` names a method and any other names a field; a call comes before its callee.
        let mut called = BTreeSet::new();
        visit_members_pre(members, &mut |e| self.in_expr(type_name, e, &mut called));
    }

    /// A promoted parameter is the field and the parameter at once: both take the internal name, so
    /// the body's own uses of the parameter follow. A name cannot be shadowed, so every bare use in
    /// the body is the parameter.
    fn in_ctor(&self, params: &mut [CtorParam], body: &mut [Stmt]) {
        let mut own: BTreeMap<String, String> = BTreeMap::new();
        for p in params.iter_mut().filter(|p| promoted(p)) {
            if let Some(n) = self.fields.get(&p.name) {
                own.insert(p.name.clone(), n.clone());
                p.name.clone_from(n);
            }
        }
        if !own.is_empty() {
            visit_block_pre(body, &mut |e| {
                if let Expr::Ident(name, _) = e {
                    set(name, &own);
                }
            });
        }
    }

    fn in_expr(&self, type_name: &str, e: &mut Expr, called: &mut BTreeSet<usize>) {
        let of_type = |object: &Expr| match object {
            Expr::This(_) => true,
            Expr::Ident(n, _) => n == type_name,
            _ => false,
        };
        match e {
            Expr::Call { callee, .. } => {
                if let Expr::Member {
                    object, name, span, ..
                } = &mut **callee
                {
                    called.insert(span.start);
                    if of_type(object) {
                        set(name, &self.methods);
                    }
                }
            }
            Expr::Member {
                object, name, span, ..
            } if of_type(object) && !called.contains(&span.start) => set(name, &self.fields),
            Expr::CloneWith { object, fields, .. } if matches!(**object, Expr::This(_)) => {
                for (name, _) in fields {
                    set(name, &self.fields);
                }
            }
            _ => {}
        }
    }

    /// The class's clauses over its copied traits name the copies.
    pub(super) fn in_clauses(&self, c: &mut ClassDecl, copied: &BTreeSet<String>) {
        let user = c.name.clone();
        for u in &mut c.uses {
            if copied.contains(&u.name) {
                u.name = trait_copy_name(&u.name, &user);
            }
        }
        for r in &mut c.resolutions {
            let (parent, method) = match r {
                Resolution::Rename {
                    parent,
                    method,
                    as_name,
                    ..
                } => {
                    if !c.extends.contains(parent) {
                        set(as_name, &self.methods);
                    }
                    (parent, method)
                }
                Resolution::Use { parent, method, .. }
                | Resolution::Exclude { parent, method, .. } => (parent, method),
            };
            if copied.contains(parent) {
                *parent = trait_copy_name(parent, &user);
                set(method, &self.methods);
            }
        }
    }
}

fn set(name: &mut String, map: &BTreeMap<String, String>) {
    if let Some(n) = map.get(name) {
        name.clone_from(n);
    }
}

/// Every struct pattern in `p`: its type, one field name, and the pattern's span.
pub(super) fn each_struct_pattern(p: &mut Pattern, f: &mut impl FnMut(&str, &mut String, Span)) {
    match p {
        Pattern::Struct {
            type_name,
            fields,
            span,
        } => {
            for fp in fields {
                f(type_name, &mut fp.field, *span);
                each_struct_pattern(&mut fp.pat, f);
            }
        }
        Pattern::Variant { fields, .. } => {
            for sub in fields {
                each_struct_pattern(sub, f);
            }
        }
        Pattern::Binding { .. } | Pattern::Type { .. } | crate::pattern_leaves!() => {}
    }
}
