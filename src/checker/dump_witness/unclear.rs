//! The comparisons no PHP can be written for (DEC-913).
//!
//! PHP holds text, a `decimal` and `bytes` as strings. A value of `string | decimal` is one
//! string for either, so `==` and a search by value would answer by its look: `"1.50"` is no `1.50d`, and
//! `"1.5"` is no `"1.50"`. A program that may compare two such values is refused, as `x is string` is for
//! them (DEC-833), and so is one that compares an instance whose class cannot say what its parent's type
//! parameter is.

use super::super::carry_thread::ctor_traits;
use super::super::dump_reach::{Binds, Printed};
use super::super::heir_bounds::can_keep;
use super::equal::EqualFacts;
use super::*;
use crate::ast::{Modifier, Type};
use crate::types::Ty;

/// What a member of a union is, as far as PHP holds it in a string. `Html` and an `Attribute` are text on every leg.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Text,
    Decimal,
    Bytes,
}

/// Whether two values of a union of these members may be one PHP string and differ.
fn clash(held: &[Held]) -> bool {
    held.iter().any(|h| *h != held[0])
}

fn members_of(ty: &Ty, out: &mut Vec<Held>) {
    match ty {
        Ty::String | Ty::Html | Ty::Attr => out.push(Held::Text),
        Ty::Decimal => out.push(Held::Decimal),
        Ty::Bytes => out.push(Held::Bytes),
        Ty::Optional(t) => members_of(t, out),
        Ty::Union(ts) => ts.iter().for_each(|t| members_of(t, out)),
        _ => {}
    }
}

/// Whether `ty` has a value in it that PHP cannot say the member of its union for.
pub(in crate::checker) fn unclear(ty: &Ty) -> bool {
    match ty {
        Ty::List(t) | Ty::FixedList(t, _) | Ty::Set(t) | Ty::Optional(t) => unclear(t),
        Ty::Map(k, v) => unclear(k) || unclear(v),
        Ty::Tuple(ts, _) | Ty::Intersection(ts) | Ty::Named(_, ts) => ts.iter().any(unclear),
        Ty::Union(ts) => {
            let mut held = Vec::new();
            members_of(ty, &mut held);
            clash(&held) || ts.iter().any(unclear)
        }
        _ => false,
    }
}

/// Whether `ty` has a value in it that nothing says the type of. An instance says it itself, an enum's value
/// does not.
pub(in crate::checker) fn erased(ty: &Ty, is_enum: &dyn Fn(&str) -> bool) -> bool {
    let within = |t: &Ty| erased(t, is_enum);
    match ty {
        Ty::Unknown => true,
        Ty::List(t) | Ty::FixedList(t, _) | Ty::Set(t) | Ty::Optional(t) => within(t),
        Ty::Map(k, v) => within(k) || within(v),
        Ty::Tuple(ts, _) | Ty::Intersection(ts) | Ty::Union(ts) => ts.iter().any(within),
        Ty::Named(n, ts) => is_enum(n) && ts.iter().any(within),
        _ => false,
    }
}

fn members_in(ty: &Type, out: &mut Vec<Held>) {
    match ty {
        Type::Named { name, .. } => match name.as_str() {
            "string" | "Html" | "Attribute" => out.push(Held::Text),
            "decimal" => out.push(Held::Decimal),
            "bytes" => out.push(Held::Bytes),
            _ => {}
        },
        Type::Optional { inner, .. } => members_in(inner, out),
        Type::Union(ts, _) => ts.iter().for_each(|t| members_in(t, out)),
        _ => {}
    }
}

/// The same for the declared type of a field.
fn unclear_field(ty: &Type) -> bool {
    match ty {
        Type::Optional { inner: t, .. } | Type::FixedList { elem: t, .. } => unclear_field(t),
        Type::Named { args: ts, .. } | Type::Tuple(ts, ..) | Type::Intersection(ts, _) => {
            ts.iter().any(unclear_field)
        }
        Type::Union(ts, _) => {
            let mut held = Vec::new();
            members_in(ty, &mut held);
            clash(&held) || ts.iter().any(unclear_field)
        }
        Type::Function { .. } | Type::Infer(_) | Type::Erased(..) => false,
    }
}

/// Whether a value of a type parameter of its class is in a field declared `ty`.
fn of_a_param(ty: &Type) -> bool {
    match ty {
        Type::Erased(_, at) => at.is_some(),
        Type::Optional { inner: t, .. } | Type::FixedList { elem: t, .. } => of_a_param(t),
        Type::Named { args: ts, .. }
        | Type::Tuple(ts, ..)
        | Type::Union(ts, _)
        | Type::Intersection(ts, _) => ts.iter().any(of_a_param),
        Type::Function { .. } | Type::Infer(_) => false,
    }
}

/// The classes, traits and enums that declare a field whose type is `such`.
fn with_a_field(program: &Program, such: fn(&Type) -> bool) -> BTreeSet<&str> {
    let member = |m: &ClassMember| match m {
        ClassMember::Field { ty, .. } | ClassMember::Hook { ty, .. } => such(ty),
        ClassMember::Constructor { params, .. } => params
            .iter()
            .any(|p| p.modifiers.iter().any(Modifier::is_member_visibility) && such(&p.ty)),
        ClassMember::Method(_) => false,
    };
    let named = program.items.iter().filter_map(|item| {
        let (name, has) = match item {
            Item::Class(c) => (&c.name, c.members.iter().any(member)),
            Item::Trait(t) => (&t.name, t.members.iter().any(member)),
            Item::Enum(e) => {
                let mut payload = e.variants.iter().flat_map(|v| &v.fields);
                (&e.name, payload.any(|f| such(&f.ty)))
            }
            _ => return None,
        };
        has.then_some(name.as_str())
    });
    named.collect()
}

fn refused(what: &str) -> String {
    format!(
        "transpile error: {what}, and PHP holds text, a `decimal` and `bytes` alike, so it cannot \
         answer: give each its own type, or convert before you compare (the program still runs with \
         `phg run`) [E-TRANSPILE-EQUAL-UNCLEAR]"
    )
}

/// Whether PHP may hold a value of this type as another's.
fn may_differ(is: &Dumped) -> bool {
    is.unclear || is.shape.texts().tells()
}

/// A class or interface some value was narrowed to, and the class whose instance that may have been where what is
/// taken out of it is something `tells` of.
pub(super) fn narrowed_to<'a>(
    facts: &'a EqualFacts,
    own: &KeyFacts,
    binds: &Binds,
    bound: impl Iterator<Item = (&'a CarryId, &'a Dumped)>,
    tells: &dyn Fn(&Dumped) -> bool,
) -> Option<(&'a str, &'a str)> {
    let told = bound.filter(|(_, is)| tells(is)).map(|(id, _)| id);
    let told: HashSet<&CarryId> = told.collect();
    let given = |class: &str, is: &Dumped| {
        let ids = own.classes.get(class).into_iter().flatten();
        let ids = ids.filter(|(_, p)| is.params.contains(p)).cloned();
        let from = binds.back(ids.collect(), own);
        told.iter().any(|id| from.contains(*id))
    };
    let each = facts.narrowed.iter();
    let mut each = each.flat_map(|(to, held)| held.iter().map(move |(class, is)| (to, class, is)));
    let found = each.find(|(_, class, is)| tells(is) || given(class, is));
    found.map(|(to, class, _)| (to.as_str(), class.as_str()))
}

/// What a program compares, for the question whether PHP can answer it.
pub(super) struct Compared<'a> {
    pub(super) facts: &'a EqualFacts,
    pub(super) calls: &'a DumpFacts,
    pub(super) own: &'a KeyFacts,
    pub(super) heirs: &'a HeirFacts,
}

impl Compared<'_> {
    /// Whether a comparison may meet what PHP cannot answer, were it asked; the rest of the program has to be
    /// read then.
    pub(super) fn may_be_unclear(&self, program: &Program) -> bool {
        let mut narrowed = self.facts.narrowed.values().flatten();
        self.bound().any(|(_, is)| is.unclear)
            || narrowed.any(|(_, is)| may_differ(is))
            || !with_a_field(program, unclear_field).is_empty()
    }

    pub(super) fn bound(&self) -> impl Iterator<Item = (&CarryId, &Dumped)> {
        let calls = self.calls.calls.values().flatten().map(|(id, is)| (id, is));
        calls.chain(self.heirs.dumps.iter().map(|((_, id), is)| (id, is)))
    }

    /// Refuse a comparison that is unclear by its own type.
    pub(super) fn refuse_at_site(&self) -> Result<(), String> {
        let sites = self.facts.types.iter();
        let found = sites.filter_map(|(at, ts)| Some((at, ts.iter().find(|t| unclear(t))?)));
        match found.min_by_key(|(at, _)| **at) {
            Some((_, ty)) => Err(refused(&format!("values of type `{ty}` are compared"))),
            None => Ok(()),
        }
    }

    /// Refuse one that is so by what a caller gives a type parameter, or by what an instance holds. `read`:
    /// the type parameters compared; `names`: the types, and those of them in a union beside another.
    pub(super) fn refuse_within(
        &self,
        program: &Program,
        binds: &Binds,
        read: Vec<CarryId>,
        (names, beside): (&BTreeSet<String>, BTreeSet<String>),
    ) -> Result<(), String> {
        let printed = Printed::of(program, beside);
        let (asked, met, behind) = self.met(binds, &printed, read, names);
        let mut unclear = self
            .bound()
            .filter(|(id, is)| is.unclear && asked.contains(*id));
        if let Some((id, _)) = unclear.next() {
            let what = format!("values of `{}` are compared and a caller gives both", id.1);
            return Err(refused(&what));
        }
        self.refuse_erased(binds, &asked)?;
        let fields = with_a_field(program, unclear_field);
        if let Some(class) = met.iter().find(|c| fields.contains(**c)) {
            let what =
                format!("values of `{class}` are compared and one of its fields may be either");
            return Err(refused(&what));
        }
        self.refuse_mute(program, binds, &behind)?;
        self.refuse_untold(program, binds, &printed, &met)
    }

    /// Refuse the comparison of a value nothing says the type of, where what it was taken out of may hold a decimal
    /// or bytes there.
    fn refuse_erased(&self, binds: &Binds, asked: &HashSet<CarryId>) -> Result<(), String> {
        let handed = |(id, is): (&CarryId, &Dumped)| is.erased && asked.contains(id);
        if !self.facts.shapes.values().any(|is| is.erased) && !self.bound().any(handed) {
            return Ok(());
        }
        match narrowed_to(self.facts, self.own, binds, self.bound(), &may_differ) {
            None => Ok(()),
            Some((to, class)) => Err(refused(&format!(
                "a value taken out of one narrowed to `{to}` is compared, its type is not known there, and out of \
                 a `{class}` it may be a `decimal` or `bytes`"
            ))),
        }
    }

    /// What the comparisons of `read` and of values of the types `names` come to meet: type parameters,
    /// classes, and the classes seen through an interface, a parent or a union.
    fn met<'a>(
        &self,
        binds: &'a Binds,
        printed: &'a Printed,
        mut read: Vec<CarryId>,
        names: &'a BTreeSet<String>,
    ) -> (HashSet<CarryId>, BTreeSet<&'a str>, BTreeSet<&'a str>) {
        let mut behind = BTreeSet::new();
        loop {
            let asked = binds.back(read.clone(), self.own);
            let named = asked.iter().flat_map(|id| binds.names(id));
            let named: Vec<&str> = named.chain(names).map(String::as_str).collect();
            let typed = printed.typed(named.clone()).into_iter();
            let through = typed.filter(|n| printed.hides(n));
            let more = printed.by(through.collect());
            if more == behind {
                return (asked, printed.by(named), behind);
            }
            let ids = more.iter().filter_map(|c| self.own.classes.get(*c));
            read.extend(ids.flatten().cloned());
            behind = more;
        }
    }

    /// Refuse an instance that has to say itself what it holds, a decimal or bytes, and that has no
    /// constructor of its own to be told in.
    fn refuse_mute(
        &self,
        program: &Program,
        binds: &Binds,
        behind: &BTreeSet<&str>,
    ) -> Result<(), String> {
        let traits = ctor_traits(program);
        for item in &program.items {
            let Item::Class(c) = item else { continue };
            if !behind.contains(&*c.name) || can_keep(c, &traits) {
                continue;
            }
            let mut ids = self.own.classes.get(&c.name).into_iter().flatten();
            if let Some(id) = ids.find(|id| self.tells(binds, id)) {
                let what = format!(
                    "values of `{}` are compared through another type, and the class has no constructor of its \
                     own to be told what its `{}` is",
                    c.name, id.1
                );
                return Err(refused(&what));
            }
        }
        Ok(())
    }

    /// Whether some value of the type parameter `id` is a decimal or bytes.
    fn tells(&self, binds: &Binds, id: &CarryId) -> bool {
        let from = binds.back(vec![id.clone()], self.own);
        self.bound()
            .any(|(id, is)| from.contains(id) && is.shape.texts().tells())
    }

    /// Refuse the comparison of an instance that holds a value of its parent's type parameter, where a
    /// method gave it a decimal or bytes: nothing of the instance says so.
    fn refuse_untold(
        &self,
        program: &Program,
        binds: &Binds,
        printed: &Printed,
        met: &BTreeSet<&str>,
    ) -> Result<(), String> {
        let holds = with_a_field(program, of_a_param);
        let tells = |is: &Dumped| is.shape.texts().tells();
        let (forwards, heirs) = (&self.heirs.forwards, &self.heirs.dumps);
        // A type parameter of the class that is named like its parent's is that one: the class does say it, where each
        // class between them does.
        let says = |class: &str, up: &str, param: &str| {
            let own = |c: &str| {
                let mut ids = self.own.classes.get(c).into_iter().flatten();
                ids.any(|(_, p)| p == param)
            };
            let mut between = printed
                .above(class)
                .filter(|c| *c != up && printed.above(c).any(|a| a == up));
            own(class) && between.all(own)
        };
        let given = |id: &CarryId| {
            let calls = heirs
                .iter()
                .filter(|((at, of), _)| of == id && !forwards.contains(at));
            let mut calls = calls.map(|(_, is)| is).peekable();
            if calls.peek().is_none() {
                return false;
            }
            let from = binds.back(vec![id.clone()], self.own);
            calls.any(tells) || self.bound().any(|(id, is)| from.contains(id) && tells(is))
        };
        for item in &program.items {
            let Item::Class(c) = item else { continue };
            if !met.contains(&*c.name) {
                continue;
            }
            for up in printed
                .above(&c.name)
                .filter(|up| *up != c.name && holds.contains(up))
            {
                let mut ids = self.own.classes.get(up).into_iter().flatten();
                if let Some(id) = ids.find(|id| !says(&c.name, up, &id.1) && given(id)) {
                    let what = format!(
                        "values of `{}` are compared, which does not say what the `{}` of `{up}` is",
                        c.name, id.1
                    );
                    return Err(refused(&what));
                }
            }
        }
        Ok(())
    }
}
