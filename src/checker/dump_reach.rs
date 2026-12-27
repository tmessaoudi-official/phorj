//! What a `Debug.dump` can come to print: which type parameters it reads, which instances it may meet.
//!
//! An instance keeps the shapes of its type arguments for whoever sees it through an interface, a parent or
//! a union, which say nothing of them. That is worth asking for, and worth a refusal where no call can say
//! it, only in a class whose instances some dump may print: a program that prints `1` is left alone.

use super::carry_needs::spread;
use super::carry_thread::{at_site, ctor_traits, each_body, Carried};
use super::dump_shape::DumpShape;
use super::dump_witness::{DumpFacts, Dumped};
use super::heir_bounds::{can_keep, HeirFacts};
use super::key_carry::{CarryId, KeyFacts};
use crate::ast::{instanceof_table, ClassMember, Expr, Item, Program, Type};
use crate::types::Ty;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The classes, enums and interfaces `ty` names. A function value prints none.
pub(super) fn names_of(ty: &Ty, out: &mut BTreeSet<String>) {
    match ty {
        Ty::Named(n, args) => {
            out.insert(n.clone());
            args.iter().for_each(|t| names_of(t, out));
        }
        Ty::List(t) | Ty::FixedList(t, _) | Ty::Set(t) | Ty::Optional(t) => names_of(t, out),
        Ty::Map(k, v) => {
            names_of(k, out);
            names_of(v, out);
        }
        Ty::Tuple(ts, _) | Ty::Union(ts) | Ty::Intersection(ts) => {
            ts.iter().for_each(|t| names_of(t, out));
        }
        _ => {}
    }
}

/// The same for a declared type.
fn names_in(ty: &Type, out: &mut BTreeSet<String>) {
    match ty {
        Type::Named { name, args, .. } => {
            out.insert(name.clone());
            args.iter().for_each(|t| names_in(t, out));
        }
        Type::Optional { inner: t, .. } | Type::FixedList { elem: t, .. } => names_in(t, out),
        Type::Tuple(ts, ..) | Type::Union(ts, _) | Type::Intersection(ts, _) => {
            ts.iter().for_each(|t| names_in(t, out));
        }
        Type::Function { .. } | Type::Infer(_) | Type::Erased(..) => {}
    }
}

/// What each call of the program binds the type parameters of its callee to.
#[derive(Default)]
pub(super) struct Binds {
    /// The caller's own type parameters in it.
    from: HashMap<CarryId, Vec<CarryId>>,
    names: HashMap<CarryId, BTreeSet<String>>,
    /// What a caller's type parameter stands for inside a type it binds.
    inside: Vec<(CarryId, usize, Dumped)>,
}

impl Binds {
    pub(super) fn of(
        out: &mut Program,
        facts: &DumpFacts,
        own: &KeyFacts,
        heirs: &HeirFacts,
    ) -> Binds {
        let mut binds = Binds::default();
        let mut nowhere: Vec<(CarryId, String)> = Vec::new();
        let calls = facts.calls.values().flatten().map(|(id, is)| (id, is));
        for (id, is) in calls.chain(heirs.dumps.iter().map(|((_, id), is)| (id, is))) {
            let names = binds.names.entry(id.clone()).or_default();
            names.extend(is.names.iter().cloned());
        }
        each_body(out, own, &mut |scope, body, _| {
            body.walk(&mut |e: &mut Expr| {
                let (Expr::Call { span, .. } | Expr::ParentCall { span, .. }) = e else {
                    return;
                };
                let calls = facts.calls.get(&span.start).into_iter().flatten();
                let calls = calls.map(|(id, is)| (id, is));
                let heirs = at_site(&heirs.dumps, span.start).map(|((_, id), is)| (id, is));
                for (callee, is) in calls.chain(heirs) {
                    for (at, p) in is.params().iter().enumerate() {
                        let Some(id) = scope.find(p) else {
                            nowhere.push((callee.clone(), p.clone()));
                            continue;
                        };
                        let from = binds.from.entry(callee.clone()).or_default();
                        from.push(id.clone());
                        binds.inside.push((id.clone(), at, is.clone()));
                    }
                }
            });
        });
        // A value taken out of an instance whose class does not say what `T` is: any `T` it may be.
        for (callee, p) in nowhere {
            let any = binds.names.keys().filter(|id| id.1 == p).cloned();
            binds.from.entry(callee).or_default().extend(any);
        }
        binds
    }

    fn back(&self, first: Vec<CarryId>, own: &KeyFacts) -> HashSet<CarryId> {
        spread(first, own, |id| {
            self.from.get(id).cloned().unwrap_or_default()
        })
    }

    /// The type parameters whose values may be the keys of a map that is printed, as a string or a bool
    /// needs a word there alone; and whether a class or an enum has such a map.
    pub(super) fn keys(
        &self,
        own: &KeyFacts,
        fields: &[(String, DumpShape)],
    ) -> (HashSet<CarryId>, bool) {
        let in_args = fields.iter().any(|(_, is)| is.keys_a_param());
        let inside = self.inside.iter();
        let inside = inside.filter(|(_, at, is)| is.may_key(*at, in_args));
        let mut first: Vec<CarryId> = inside.map(|(id, ..)| id.clone()).collect();
        for (class, is) in fields {
            let ids = own.classes.get(class).into_iter().flatten().enumerate();
            let ids = ids.filter(|(at, _)| is.may_key(*at, in_args));
            first.extend(ids.map(|(_, id)| id.clone()));
        }
        (self.back(first, own), in_args)
    }

    /// The type parameters an instance has to say itself: those of the classes whose instances a dump may
    /// print. `read`: those the renderer prints a value of.
    pub(super) fn held(
        &self,
        program: &Program,
        own: &KeyFacts,
        mut read: Vec<CarryId>,
    ) -> Vec<CarryId> {
        let printed = Printed::of(program);
        let mut met: BTreeSet<&str> = BTreeSet::new();
        loop {
            let asked = self.back(read.clone(), own);
            let names = asked.iter().filter_map(|id| self.names.get(id)).flatten();
            let more = printed.by(names.map(String::as_str).collect());
            if more == met {
                break;
            }
            let ids = more.iter().filter_map(|c| own.classes.get(*c)).flatten();
            read.extend(ids.cloned());
            met = more;
        }
        let traits = ctor_traits(program);
        let classes = program.items.iter().filter_map(|it| match it {
            Item::Class(c) if met.contains(&*c.name) && can_keep(c, &traits) => {
                own.classes.get(&c.name)
            }
            _ => None,
        });
        classes.flatten().cloned().collect()
    }
}

/// What an instance of each class has in it, by the types its fields are declared with.
struct Printed {
    /// Every class or interface each class is an instance of.
    above: BTreeMap<String, Vec<String>>,
    /// The names in the field types of a class, a trait or an enum, and the traits it uses.
    fields: HashMap<String, BTreeSet<String>>,
    /// The classes that use each trait: `this` in a method of it is one of them.
    users: HashMap<String, Vec<String>>,
}

impl Printed {
    fn of(program: &Program) -> Printed {
        let mut fields: HashMap<String, BTreeSet<String>> = HashMap::new();
        let mut users: HashMap<String, Vec<String>> = HashMap::new();
        for item in &program.items {
            let (name, members, uses) = match item {
                Item::Class(c) => (&c.name, &c.members[..], &c.uses[..]),
                Item::Trait(t) => (&t.name, &t.members[..], &[][..]),
                Item::Enum(e) => {
                    let names = fields.entry(e.name.clone()).or_default();
                    let payload = e.variants.iter().flat_map(|v| &v.fields);
                    payload.for_each(|f| names_in(&f.ty, names));
                    continue;
                }
                _ => continue,
            };
            let names = fields.entry(name.clone()).or_default();
            names.extend(uses.iter().map(|u| u.name.clone()));
            for used in uses {
                users
                    .entry(used.name.clone())
                    .or_default()
                    .push(name.clone());
            }
            for m in members {
                match m {
                    ClassMember::Field { ty, .. } => names_in(ty, names),
                    ClassMember::Constructor { params, .. } => {
                        params.iter().for_each(|p| names_in(&p.ty, names));
                    }
                    ClassMember::Method(_) | ClassMember::Hook { .. } => {}
                }
            }
        }
        let above = instanceof_table(program);
        Printed {
            above,
            fields,
            users,
        }
    }

    /// The classes and enums whose values one of the types `names` may have in it.
    fn by<'a>(&'a self, names: Vec<&'a str>) -> BTreeSet<&'a str> {
        let mut below: HashMap<&str, Vec<&str>> = HashMap::new();
        for (class, above) in &self.above {
            for up in above {
                below.entry(up).or_default().push(class);
            }
        }
        let (mut met, mut open) = (BTreeSet::new(), names);
        let mut seen = HashSet::new();
        while let Some(name) = open.pop() {
            if !seen.insert(name) {
                continue;
            }
            open.extend(
                self.users
                    .get(name)
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            );
            for class in below.get(name).into_iter().flatten().copied().chain([name]) {
                let above = self.above.get(class).into_iter().flatten();
                for part in above.map(String::as_str).chain([class]) {
                    if met.insert(part) {
                        let fields = self.fields.get(part).into_iter().flatten();
                        open.extend(fields.map(String::as_str));
                    }
                }
            }
        }
        met
    }
}
