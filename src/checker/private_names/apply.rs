//! Writing the internal names into the uses the checker resolved.

use super::rename::each_struct_pattern;
use super::*;
use crate::ast::{split_key, DestructurePat, FunctionDecl, LambdaBody, Stmt};
use crate::checker::calls::Answers;
use crate::checker::rewrite_foreach::{walk_member_stmts, walk_stmts};
use crate::checker::rewrite_pipe::walk::{visit_exprs_mut, visit_members_pre};

/// What the checker found each use to mean.
#[derive(Debug, Default, Clone)]
pub struct MemberUses {
    /// `(start of the use, source name)` to the internal or keyed name it means.
    pub(in crate::checker) names: HashMap<(usize, String), String>,
    /// `(start of a qualifier, its name)` to the full path of the module it names.
    pub(in crate::checker) modules: HashMap<(usize, String), String>,
    /// The uses in a trait's body that name a member of the class using the trait.
    pub(in crate::checker) in_trait: HashSet<(usize, String)>,
    /// `(class, keyed name)` to the declaration that call runs.
    pub(in crate::checker) answers: Answers,
}

/// Rename the uses [`Checker::member_key`] and `Checker::choose_method` recorded, and give each
/// declaration the keyed calls it answers. In a trait copy, whose bodies are not checked apart,
/// `this.` names one of its own members, so the copy's own names decide there, and the trait's own name
/// means the class it was copied for (DEC-612). A trait no class uses under its own name any more goes.
pub fn apply_member_uses(mut program: Program, uses: &MemberUses) -> Program {
    let names = &uses.names;
    let name_at = |span: Span, name: &mut String| {
        if let Some(n) = names.get(&(span.start, name.clone())) {
            name.clone_from(n);
        }
    };
    let modules = &uses.modules;
    if !modules.is_empty() {
        visit_exprs_mut(&mut program, &mut |e| {
            if let Expr::Member { object, .. } = e {
                if let Expr::Ident(q, span) = &mut **object {
                    if let Some(path) = modules.get(&(span.start, q.clone())) {
                        q.clone_from(path);
                    }
                }
            }
        });
    }
    if !names.is_empty() {
        visit_exprs_mut(&mut program, &mut |e| match e {
            Expr::Call { callee, span, .. } => {
                if let Expr::Member { name, .. } | Expr::Ident(name, _) = &mut **callee {
                    name_at(*span, name);
                }
            }
            Expr::ParentCall { method, span, .. } => name_at(*span, method),
            Expr::Member { name, span, .. } => name_at(*span, name),
            Expr::CloneWith { fields, span, .. } => {
                for (name, _) in fields {
                    name_at(*span, name);
                }
            }
            Expr::Match { arms, .. } => {
                for arm in arms {
                    each_struct_pattern(&mut arm.pattern, &mut |_, name, span| name_at(span, name));
                }
            }
            Expr::Lambda {
                body: LambdaBody::Block(stmts),
                ..
            } => walk_stmts(stmts, &mut |s| in_stmt(s, &name_at)),
            _ => {}
        });
        for item in &mut program.items {
            match item {
                Item::Function(f) => walk_stmts(&mut f.body, &mut |s| in_stmt(s, &name_at)),
                Item::Class(c) => walk_member_stmts(&mut c.members, &mut |s| in_stmt(s, &name_at)),
                Item::Trait(t) => walk_member_stmts(&mut t.members, &mut |s| in_stmt(s, &name_at)),
                Item::Test { body, .. } => walk_stmts(body, &mut |s| in_stmt(s, &name_at)),
                Item::Enum(_) | Item::Interface(_) | crate::item_leaves!() => {}
            }
        }
    }
    let mut copied: BTreeSet<String> = BTreeSet::new();
    for item in &mut program.items {
        if let Item::Trait(t) = item {
            if let Some((source, user)) = trait_copy_source(&t.name) {
                in_copy(&mut t.members, &uses.in_trait);
                let source = source.to_string();
                visit_members_pre(&mut t.members, &mut |e| {
                    if let Expr::Member { object, .. } = e {
                        match &mut **object {
                            Expr::Ident(n, _) if *n == source => n.clone_from(&user),
                            _ => {}
                        }
                    }
                });
                copied.insert(source);
            }
        }
    }
    let used: BTreeSet<String> = program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Class(c) => Some(c.uses.iter().map(|u| u.name.clone())),
            _ => None,
        })
        .flatten()
        .collect();
    program.items.retain(
        |it| !matches!(it, Item::Trait(t) if copied.contains(&t.name) && !used.contains(&t.name)),
    );
    give_answers(&mut program, &uses.answers);
    program
}

fn give_answers(program: &mut Program, answers: &Answers) {
    if answers.is_empty() {
        return;
    }
    let mut of: HashMap<&DeclAt, Vec<(String, String)>> = HashMap::new();
    for (call, decl) in answers {
        of.entry(decl).or_default().push(call.clone());
    }
    let give = |f: &mut FunctionDecl, holder: &str| {
        if let Some(calls) = of.get(&(holder.to_string(), f.span.start)) {
            f.answers.clone_from(calls);
        }
    };
    for item in &mut program.items {
        let (holder, members) = match item {
            Item::Function(f) => {
                give(f, "");
                continue;
            }
            Item::Class(c) => (&c.name, &mut c.members),
            Item::Trait(t) => (&t.name, &mut t.members),
            _ => continue,
        };
        for m in members {
            if let ClassMember::Method(f) = m {
                give(f, holder);
            }
        }
    }
}

fn in_stmt(s: &mut Stmt, name_at: &impl Fn(Span, &mut String)) {
    if let Stmt::Destructure {
        pat: DestructurePat::Struct { fields, .. },
        ..
    } = s
    {
        for f in fields {
            name_at(f.span, &mut f.field);
        }
    }
}

/// The calls the checker rewrote in the trait's own body came back with the trait's names
/// (`this.m__ret_int(…)`, or `this.m()` inside a rewritten call).
fn in_copy(members: &mut [ClassMember], in_trait: &HashSet<(usize, String)>) {
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut methods: BTreeMap<String, String> = BTreeMap::new();
    for m in members.iter() {
        let (map, name) = match m {
            ClassMember::Field { name, .. } => (&mut fields, name),
            ClassMember::Method(f) => (&mut methods, &f.name),
            ClassMember::Constructor { .. } | ClassMember::Hook { .. } => continue,
        };
        if let Some((source, _)) = private_source(name) {
            let at = name.find("__ret_").unwrap_or(name.len());
            map.insert(source.to_string(), name[..at].to_string());
        }
    }
    let own = |object: &Expr, at: Span, name: &str| {
        matches!(object, Expr::This(_)) || in_trait.contains(&(at.start, name.to_string()))
    };
    let mut called = BTreeSet::new();
    visit_members_pre(members, &mut |e| match e {
        Expr::Call {
            callee, span: at, ..
        } => {
            if let Expr::Member {
                object, name, span, ..
            } = &mut **callee
            {
                called.insert(span.start);
                let end = name.find("__ret_").unwrap_or(split_key(name).0.len());
                if let Some(n) = methods.get(&name[..end]) {
                    if own(object, *at, &name[..end]) {
                        *name = format!("{n}{}", &name[end..]);
                    }
                }
            }
        }
        Expr::Member {
            object, name, span, ..
        } if !called.contains(&span.start) && own(object, *span, name) => {
            if let Some(n) = fields.get(name.as_str()) {
                name.clone_from(n);
            }
        }
        Expr::CloneWith {
            object,
            fields: set,
            span,
        } => {
            for (name, _) in set {
                if let (true, Some(n)) = (own(object, *span, name), fields.get(name)) {
                    name.clone_from(n);
                }
            }
        }
        _ => {}
    });
}
