//! Collection pass — what a class may declare again (DEC-779, DEC-816, DEC-819, DEC-852): one name
//! keeps one kind over the whole chain, and a redeclared field keeps its type and stays at least as
//! visible. A private member of a parent is not part of the subclass and constrains nothing.

use super::*;
use crate::ast::{ClassDecl, ClassMember, Item, Modifier, Program};

/// What a property name stands for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Stored,
    Static,
    Hook,
}

impl Kind {
    pub(super) fn word(self) -> &'static str {
        match self {
            Kind::Stored => "field",
            Kind::Static => "static field",
            Kind::Hook => "property hook",
        }
    }
}

/// One declaration of a property: by a class, or by a trait for each class that uses it.
#[derive(Clone)]
pub(super) struct Prop {
    pub(super) kind: Kind,
    /// The class or trait whose text declares it (one trait used twice is one declaration).
    pub(super) origin: String,
    pub(super) from_trait: bool,
    pub(super) vis: MemberVis,
    /// `private(set)` / `protected(set)`; writes follow `vis` without one.
    set_vis: Option<MemberVis>,
    pub(super) ty: Ty,
    has_set: bool,
    /// It can be read: a hook that only has a `set` cannot.
    pub(super) has_get: bool,
    pub(super) span: Span,
}

pub(super) type Props = std::collections::BTreeMap<String, Vec<Prop>>;

impl Checker {
    /// Runs after the member tables are merged; the class graph is already checked.
    pub(in crate::checker) fn check_member_redeclarations(&mut self, program: &Program) {
        self.check_private_modifiers(program);
        self.check_const_redeclarations(program);
        let mut done: HashMap<String, Props> = HashMap::new();
        for item in &program.items {
            if let Item::Class(c) = item {
                self.visible_props(c, program, &mut done, &mut Vec::new());
            }
        }
    }

    /// A private method has no override: `open private`, and `abstract private` in a class, promise
    /// one. A trait's `abstract private` states what the using class must provide.
    fn check_private_modifiers(&mut self, program: &Program) {
        for item in &program.items {
            let (members, in_trait) = match item {
                Item::Class(c) => (&c.members, false),
                Item::Trait(t) => (&t.members, true),
                _ => continue,
            };
            for m in members {
                let ClassMember::Method(f) = m else { continue };
                let has = |m: Modifier| f.modifiers.contains(&m);
                let word = if !has(Modifier::Private) {
                    continue;
                } else if has(Modifier::Open) {
                    "open"
                } else if has(Modifier::Abstract) && !in_trait {
                    "abstract"
                } else {
                    continue;
                };
                self.err_coded(
                    f.span,
                    format!("private method `{}` cannot be `{word}`", f.name),
                    "E-PRIVATE-OPEN",
                    Some(format!(
                        "a subclass does not see a private method, so it cannot override it; make it \
                         `protected {word}` or drop `{word}`"
                    )),
                );
            }
        }
    }

    /// The properties a subclass of `c` sees, checking `c` on the way. Parents first, each class
    /// once; `path` breaks an `extends` cycle (reported elsewhere).
    fn visible_props(
        &mut self,
        c: &ClassDecl,
        program: &Program,
        done: &mut HashMap<String, Props>,
        path: &mut Vec<String>,
    ) -> Props {
        if let Some(p) = done.get(&c.name) {
            return p.clone();
        }
        if path.contains(&c.name) {
            return Props::new();
        }
        path.push(c.name.clone());
        let params = self.classes.get(&c.name).map(|i| i.type_params.clone());
        let params = params.unwrap_or_default();
        let known = |p: &str| params.iter().any(|own| own == p);
        let mut inherited = Props::new();
        for parent in &c.extends {
            let decl = program.items.iter().find_map(|it| match it {
                Item::Class(p) if p.name == *parent => Some(p),
                _ => None,
            });
            let Some(p) = decl else { continue };
            for (name, props) in self.visible_props(p, program, done, path) {
                let met = inherited.entry(name).or_default();
                for mut q in props {
                    q.ty = dropped_params::drop_in(&q.ty, &known);
                    if !met.iter().any(|k| k.origin == q.origin && k.ty == q.ty) {
                        met.push(q);
                    }
                }
            }
        }
        path.pop();
        let own = self.own_props(c, program);
        for (name, props) in &own {
            if !self.check_props_of_one_class(c, name, props) {
                continue;
            }
            let p = &props[0];
            for q in inherited.get(name).into_iter().flatten() {
                if !self.check_prop_over(c, name, p, q) {
                    break;
                }
            }
        }
        for (name, props) in &inherited {
            // Fields two parent classes declare themselves are `check_mi_field_conflicts`'s.
            let plain = |p: &Prop| p.kind == Kind::Stored && !p.from_trait;
            if own.contains_key(name) || props.len() < 2 {
                continue;
            }
            // One field, of one type: a parent on one way to it does not declare its type parameter.
            if let Some(q) = props[1..].iter().find(|q| q.origin == props[0].origin) {
                let types = [&props[0].ty, &q.ty];
                let p = types.into_iter().find_map(dropped_params::dropped_in);
                self.err_coded(
                    c.span,
                    format!(
                        "class `{}` inherits `{name}` of `{}` twice, once as `{}` and once as `{}`",
                        c.name, q.origin, types[0], types[1]
                    ),
                    "E-MI-FIELD-CONFLICT",
                    p.map(|p| {
                        format!(
                            "declare `{p}` in each parent of `{}` that has `{name}`",
                            c.name
                        )
                    }),
                );
                continue;
            }
            if props.iter().all(plain) {
                continue;
            }
            self.err_coded(
                c.span,
                format!(
                    "class `{}` inherits `{name}` twice: a {} from `{}` and a {} from `{}`",
                    c.name,
                    props[0].kind.word(),
                    props[0].origin,
                    props[1].kind.word(),
                    props[1].origin
                ),
                "E-MI-FIELD-CONFLICT",
                Some(format!(
                    "declare `{name}` in `{}`, or rename it in one parent",
                    c.name
                )),
            );
        }
        let mut out = inherited;
        for (name, props) in own {
            // The class's own text comes first, so it is the one a subclass meets.
            let first = props.into_iter().next();
            match first.filter(|p| p.vis != MemberVis::Private) {
                Some(p) => out.insert(name, vec![p]),
                None => out.remove(&name),
            };
        }
        // One report is enough: below `c`, a name it inherits twice counts as settled.
        out.values_mut().for_each(|props| props.truncate(1));
        done.insert(c.name.clone(), out.clone());
        out
    }

    /// Every property `c` holds itself: its own text, then each used trait's.
    pub(super) fn own_props(&self, c: &ClassDecl, program: &Program) -> Props {
        let mut out = Props::new();
        self.collect_props(&c.name, &c.members, false, &mut out);
        for u in &c.uses {
            for it in &program.items {
                if let Item::Trait(t) = it {
                    if t.name == u.name {
                        self.collect_props(&t.name, &t.members, true, &mut out);
                    }
                }
            }
        }
        out
    }

    fn collect_props(
        &self,
        origin: &str,
        members: &[ClassMember],
        from_trait: bool,
        out: &mut Props,
    ) {
        let Some(info) = self.classes.get(origin) else {
            return;
        };
        let mut add = |name: &str, kind: Kind, mods: &[Modifier], ty: Option<&Ty>, span: Span| {
            out.entry(name.to_string()).or_default().push(Prop {
                kind,
                origin: origin.to_string(),
                from_trait,
                vis: MemberVis::of(mods),
                set_vis: MemberVis::set_of(mods),
                ty: ty.cloned().unwrap_or(Ty::Error),
                has_set: kind != Kind::Hook || info.hooks.get(name).is_some_and(|h| h.has_set),
                has_get: kind != Kind::Hook || info.hooks.get(name).is_some_and(|h| h.has_get),
                span,
            });
        };
        for m in members {
            match m {
                ClassMember::Field {
                    modifiers,
                    name,
                    span,
                    ..
                } => {
                    if modifiers.contains(&Modifier::Const) {
                        continue;
                    }
                    if modifiers.contains(&Modifier::Static) {
                        add(name, Kind::Static, modifiers, info.statics.get(name), *span);
                    } else {
                        add(name, Kind::Stored, modifiers, info.fields.get(name), *span);
                    }
                }
                ClassMember::Constructor { params, .. } => {
                    for p in params {
                        if p.modifiers.iter().any(Modifier::is_member_visibility) {
                            let ty = info.fields.get(&p.name);
                            add(&p.name, Kind::Stored, &p.modifiers, ty, p.span);
                        }
                    }
                }
                ClassMember::Hook { name, span, .. } => {
                    let ty = info.hooks.get(name).map(|h| &h.ty);
                    add(name, Kind::Hook, &[], ty, *span);
                }
                ClassMember::Method(_) => {}
            }
        }
    }

    /// The declarations of `name` that meet in `c` itself: its own text and its traits'. Returns
    /// whether they fit.
    fn check_props_of_one_class(&mut self, c: &ClassDecl, name: &str, props: &[Prop]) -> bool {
        let first = &props[0];
        for q in &props[1..] {
            let both_here = !first.from_trait && !q.from_trait;
            let span = if first.from_trait { c.span } else { first.span };
            if (first.kind == Kind::Static) != (q.kind == Kind::Static) {
                if both_here && (first.kind == Kind::Hook || q.kind == Kind::Hook) {
                    return false; // `E-HOOK-DUP` at the class
                }
                self.err_member_kind(span, name, first, q);
                return false;
            }
            // A class's own hook replaces a trait's field or hook of its name.
            if first.kind == Kind::Hook && !first.from_trait {
                continue;
            }
            if q.kind != Kind::Hook && first.kind != Kind::Hook {
                // One field in the object: both texts must describe it. A static starts once.
                let same = p_eq(first, q) && first.kind == Kind::Stored;
                if same || both_here {
                    continue;
                }
                self.err_coded(
                    span,
                    format!(
                        "class `{}` gets the {} `{name}` twice, from `{}` and from `{}`",
                        c.name,
                        q.kind.word(),
                        first.origin,
                        q.origin
                    ),
                    "E-FIELD-OVERRIDE",
                    Some(if first.kind == Kind::Static {
                        "a static field has one declaration and one first value; drop one".into()
                    } else {
                        "both must have the same type and visibility; drop or rename one".into()
                    }),
                );
                return false;
            }
            if both_here {
                return false; // `E-HOOK-DUP` at the class
            }
            self.err_coded(
                span,
                format!(
                    "class `{}` gets `{name}` twice: a {} from `{}` and a {} from `{}`",
                    c.name,
                    first.kind.word(),
                    first.origin,
                    q.kind.word(),
                    q.origin
                ),
                "E-HOOK-DUP",
                Some(format!(
                    "a property hook stores nothing, so it cannot share a name with a field; rename \
                     one, or declare the hook `{name}` in `{}`",
                    c.name
                )),
            );
            return false;
        }
        true
    }

    /// `p`, declared by `c`, against `q`, which `c` inherits. Returns whether it fits.
    fn check_prop_over(&mut self, c: &ClassDecl, name: &str, p: &Prop, q: &Prop) -> bool {
        let span = if p.from_trait { c.span } else { p.span };
        if (p.kind == Kind::Static) != (q.kind == Kind::Static) {
            self.err_member_kind(span, name, p, q);
            return false;
        }
        if p.kind == Kind::Stored && q.kind == Kind::Hook {
            self.err_coded(
                span,
                format!(
                    "field `{name}` has the name of a property hook `{}` inherits from `{}`",
                    c.name, q.origin
                ),
                "E-HOOK-DUP",
                Some(format!(
                    "declare `{name}` as a hook, or give the field another name"
                )),
            );
            return false;
        }
        if q.set_vis == Some(MemberVis::Private) {
            self.err_coded(
                span,
                format!(
                    "{} `{name}` is declared again, but only `{}` may write it (`private(set)`)",
                    p.kind.word(),
                    q.origin
                ),
                "E-FIELD-OVERRIDE",
                Some(format!(
                    "make it `protected(set)` in `{}`, or give this one another name",
                    q.origin
                )),
            );
            return false;
        }
        let known = p.ty != Ty::Error && q.ty != Ty::Error;
        if known && p.ty != q.ty {
            // A property that can only be read may return something narrower.
            let read_only =
                p.kind == Kind::Hook && q.kind == Kind::Hook && !p.has_set && !q.has_set;
            if !(read_only && self.ty_assignable(&p.ty, &q.ty)) {
                self.err_coded(
                    span,
                    format!(
                        "{} `{name}` is `{}` here, but `{}` declares it as `{}`",
                        p.kind.word(),
                        p.ty,
                        q.origin,
                        q.ty
                    ),
                    "E-FIELD-OVERRIDE",
                    Some(
                        dropped_params::unnamed(&q.origin, std::slice::from_ref(&q.ty))
                            .unwrap_or_else(|| {
                                format!("declare it as `{}`, or give it another name", q.ty)
                            }),
                    ),
                );
                return false;
            }
        }
        let reads = self.vis_covers((p.vis, &c.name), (q.vis, &q.origin));
        let writes = self.vis_covers(
            (p.set_vis.unwrap_or(p.vis), &c.name),
            (q.set_vis.unwrap_or(q.vis), &q.origin),
        );
        if !reads || !writes {
            let (now, was, suffix) = if reads {
                (
                    p.set_vis.unwrap_or(p.vis),
                    q.set_vis.unwrap_or(q.vis),
                    "(set)",
                )
            } else {
                (p.vis, q.vis, "")
            };
            self.err_narrower(span, p.kind.word(), name, (now, was, suffix), &q.origin);
            return false;
        }
        true
    }

    fn err_member_kind(&mut self, span: Span, name: &str, p: &Prop, q: &Prop) {
        self.err_coded(
            span,
            format!(
                "`{name}` is a {} here and a {} in `{}`",
                p.kind.word(),
                q.kind.word(),
                q.origin
            ),
            "E-MEMBER-KIND",
            Some("a name is static or per object, not both; rename one of them".into()),
        );
    }

    /// The `E-OVERRIDE-VISIBILITY` refusal: `name` is `now` here and was `was` on `owner`.
    pub(super) fn err_narrower(
        &mut self,
        span: Span,
        what: &str,
        name: &str,
        (now, was, suffix): (MemberVis, MemberVis, &str),
        owner: &str,
    ) {
        self.err_coded(
            span,
            format!(
                "{what} `{name}` is {}{suffix} here, but `{owner}` declares it {}{suffix}",
                now.word(),
                was.word()
            ),
            "E-OVERRIDE-VISIBILITY",
            Some(format!(
                "code holding a `{owner}` may use `{name}`, so a subclass cannot hide it; make it \
                 {}{suffix} or wider",
                was.word()
            )),
        );
    }

    /// Whether everyone who reaches a member of visibility `was` on class `q` also reaches it as
    /// `now` on class `p`, a subclass of `q`.
    pub(super) fn vis_covers(
        &self,
        (now, p): (MemberVis, &str),
        (was, q): (MemberVis, &str),
    ) -> bool {
        use MemberVis::{Internal, Private, Protected, Public};
        match (now, was) {
            (Public, _) | (_, Private) | (Protected, Protected) => true,
            (Internal, Internal) => {
                Self::pkg_subtree_contains(Self::pkg_of_mangled(p), Self::pkg_of_mangled(q))
            }
            (Private | Protected | Internal, _) => false,
        }
    }
}

/// Whether two declarations of one stored field say the same about it.
fn p_eq(a: &Prop, b: &Prop) -> bool {
    a.ty == b.ty && a.vis == b.vis && a.set_vis == b.set_vis
}
