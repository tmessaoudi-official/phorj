//! What `Debug.dump` is given, written into the program the PHP leg emits (DUMP-TYPES-LOST-PHP).
//!
//! The checker records the shape of what each generic call binds a type parameter to ([`Dumped`]).
//! `Debug.dump` is `static function dump<T>(T v)`, so the shape of the value it prints is that of its
//! `T`: this pass, run by the transpiler alone, hands it to the renderer inside, and `carry_thread`
//! finds the way there, through the user's own generic functions and classes too.

use super::carry_thread::{declare, each_body, Carried, Scope, Sites, Words, MADE};
use super::dump_reach::Binds;
use super::dump_shape::DumpShape;
use super::heir_bounds::loose::refuse_loose;
use super::heir_bounds::HeirFacts;
use super::key_carry::{CarryId, KeyFacts};
use super::rewrite_pipe::walk::{visit_members_pre, Visit};
use crate::ast::{ClassMember, Expr, Item, Program, StrPart};
use crate::token::{Span, INJECTED_SPAN_BASE};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

/// The parameter or field that says what the values of a type parameter look like: this and its name.
pub const DUMP_PREFIX: &str = "__phorj_dump_";
/// The PHP helper that puts a caller's own shapes into one; the pass writes it as a plain call.
pub const DUMP_HELPER: &str = "__phorj_debug_shape";

pub mod equal;
pub(super) mod silent;
pub(super) mod unclear;

const WORDS: Words = Words {
    prefix: DUMP_PREFIX,
    split:
        "transpile error: one value given to `Debug.dump` is checked with two different types, so \
            what it looks like in PHP cannot be chosen",
    lost: "PHP does not keep the type of the value `Debug.dump` prints",
};

/// What the checker knows of a type, for a dump of its values.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dumped {
    shape: DumpShape,
    /// The type parameters of the code around it, by the index the shape names them by.
    params: Vec<String>,
    split: bool,
    /// No type was inferred, so no value arrives.
    unknown: bool,
    /// PHP cannot say the member of a union in it.
    pub(super) unclear: bool,
    /// Nothing says the type of a value in it: it was taken out of one narrowed to a generic class.
    pub(super) erased: bool,
    /// The classes, enums and interfaces the type names.
    pub(super) names: BTreeSet<String>,
    /// Those of them only an instance says the type arguments of.
    pub(super) beside: BTreeSet<String>,
}

impl Dumped {
    pub(super) fn new(shape: DumpShape, params: Vec<String>, unknown: bool) -> Dumped {
        Dumped {
            shape,
            params,
            split: false,
            unknown,
            unclear: false,
            erased: false,
            names: BTreeSet::new(),
            beside: BTreeSet::new(),
        }
    }

    /// Whether the code around does not know all of what it is: a type parameter, or what an instance holds.
    pub(super) fn may_be_anything(&self) -> bool {
        self.erased || !self.params.is_empty() || !self.names.is_empty()
    }

    /// Whether what it says of a value of the type parameter of index `at` may be of a map's keys.
    pub(super) fn may_key(&self, at: usize, args: bool) -> bool {
        self.shape.may_key(at, args)
    }

    /// `self` at a site checked again, now with `new`.
    pub(super) fn merge(&mut self, mut new: Dumped) {
        self.names.append(&mut new.names);
        new.names.clone_from(&self.names);
        self.beside.append(&mut new.beside);
        new.beside.clone_from(&self.beside);
        self.unclear |= new.unclear;
        new.unclear = self.unclear;
        self.erased |= new.erased;
        new.erased = self.erased;
        if self.unknown {
            *self = new;
        } else if !new.unknown && *self != new {
            self.split = true;
        }
    }
}

impl Carried for Dumped {
    fn told(&self) -> bool {
        self.shape.tells()
    }

    fn split(&self) -> bool {
        self.split
    }

    fn unknown(&self) -> bool {
        self.unknown
    }

    fn params(&self) -> &[String] {
        &self.params
    }
}

/// What the checker knows of what a dump may print.
#[derive(Debug, Default, Clone)]
pub struct DumpFacts {
    /// The program can dump.
    pub on: bool,
    /// The types whose type arguments say nothing of an instance behind them (`silent`).
    pub silent: HashSet<String>,
    /// A generic call or construction: what it binds each type parameter of its callee to.
    pub(super) calls: HashMap<usize, Vec<(CarryId, Dumped)>>,
}

pub(super) fn is_debug(name: &str, span: Span) -> bool {
    span.start >= INJECTED_SPAN_BASE && name.rsplit('\\').next() == Some("Debug")
}

/// The calls of the renderer, inside `Debug`: each prints a value of the type parameter of its method.
fn renders(out: &mut Program, own: &KeyFacts) -> (HashMap<usize, Dumped>, Vec<CarryId>) {
    let (mut reads, mut ids) = (HashMap::new(), Vec::new());
    for item in &mut out.items {
        let Item::Class(c) = item else { continue };
        if !is_debug(&c.name, c.span) {
            continue;
        }
        for m in &mut c.members {
            let ClassMember::Method(f) = &*m else {
                continue;
            };
            let Some(id) = own.functions.get(&f.span.start).and_then(|o| o.first()) else {
                continue;
            };
            ids.push(id.clone());
            visit_members_pre(std::slice::from_mut(m), &mut |e| {
                if let Expr::Call { callee, span, .. } = e {
                    if matches!(&**callee, Expr::Member { name, .. } if name == "render") {
                        let shape = Dumped::new(DumpShape::param(0), vec![id.1.clone()], false);
                        reads.insert(span.start, shape);
                    }
                }
            });
        }
    }
    (reads, ids)
}

/// `program` as the PHP leg emits it. `Err` for what no PHP can be written for. `fields`: what each class
/// and enum has declared, its type parameters by their index.
pub fn thread_dump_shapes<'a>(
    program: Cow<'a, Program>,
    (facts, equal): (&DumpFacts, &equal::EqualFacts),
    own: &KeyFacts,
    heirs: &HeirFacts,
    fields: &[(String, DumpShape)],
) -> Result<Cow<'a, Program>, String> {
    if !facts.on {
        return Ok(program);
    }
    let mut out = program.into_owned();
    let (reads, read) = renders(&mut out, own);
    let binds = Binds::of(&mut out, facts, own, heirs);
    let (keys, in_args) = binds.keys(own, fields);
    let bound = || {
        let calls = facts.calls.values().flatten().map(|(id, is)| (id, is));
        calls.chain(heirs.dumps.iter().map(|((_, id), is)| (id, is)))
    };
    let asked = binds.back(read.clone(), own);
    let met = bound()
        .filter(|(id, _)| asked.contains(id))
        .map(|(_, is)| is);
    refuse_loose(heirs, met, (WORDS.lost, "E-TRANSPILE-DUMP-UNCLEAR"))?;
    if bound().any(|(id, is)| is.erased && asked.contains(id)) {
        let tells = |is: &Dumped| is.unclear || is.shape.without_keys(in_args).tells();
        if let Some((to, class)) = unclear::narrowed_to(equal, own, &binds, bound(), &tells) {
            return Err(format!(
                "transpile error: {}: it was taken out of one narrowed to `{to}`, and out of a `{class}` it may \
                 be of a type PHP holds as another: print the whole instance, or convert the value before (the \
                 program still runs with `phg run`) [E-TRANSPILE-DUMP-UNCLEAR]",
                WORDS.lost
            ));
        }
    }
    let fit = |id: &CarryId, is: &Dumped| match keys.contains(id) {
        true => is.clone(),
        false => Dumped {
            shape: is.shape.without_keys(in_args),
            ..is.clone()
        },
    };
    let calls = facts.calls.iter().map(|(at, binds)| {
        let binds = binds.iter().map(|(id, is)| (id.clone(), fit(id, is)));
        (*at, binds.collect())
    });
    let calls: HashMap<_, Vec<_>> = calls.collect();
    let dumps = heirs
        .dumps
        .iter()
        .map(|(at, is)| (at.clone(), fit(&at.1, is)));
    let dumps = dumps.collect();
    let sites = Sites {
        reads: &reads,
        calls: &calls,
        heirs: &dumps,
        heir_facts: heirs,
        own,
        held: binds.held(&out, own, read, &BTreeSet::new(), BTreeSet::new()),
        by_class: false,
    };
    if sites.idle() {
        return Ok(Cow::Owned(out));
    }
    let needed = sites.needed(&mut out, &WORDS)?;
    each_body(&mut out, own, &mut |scope, body, _| {
        body.walk(&mut Writer {
            sites: &sites,
            scope,
            needed: &needed,
        });
    });
    declare(&mut out, own, &needed, &WORDS)?;
    Ok(Cow::Owned(out))
}

/// The shape `is` as the generated PHP says it: `false` where the value says all, its text, or that text
/// with what the caller said put into it.
fn witness(is: &Dumped, scope: &Scope, needed: &HashSet<CarryId>, words: &Words) -> Expr {
    let unsaid = || Expr::Bool(false, MADE);
    let mut held = is.params.iter().map(|p| {
        let held = scope.holder(p, needed, words);
        held.unwrap_or_else(unsaid)
    });
    if is.shape == DumpShape::param(0) {
        return held.next().unwrap_or_else(unsaid);
    }
    let held: Vec<Expr> = held.collect();
    let text = is.shape.json();
    if text == "0" {
        return unsaid();
    }
    let text = Expr::Str(vec![StrPart::Literal(text)], MADE);
    if held.is_empty() {
        return text;
    }
    Expr::Call {
        callee: Box::new(Expr::Ident(DUMP_HELPER.into(), MADE)),
        args: std::iter::once(text).chain(held).collect(),
        type_args: Vec::new(),
        span: MADE,
    }
}

struct Writer<'a, 's> {
    sites: &'a Sites<'s, Dumped>,
    scope: Scope<'a>,
    needed: &'a HashSet<CarryId>,
}

impl Writer<'_, '_> {
    fn witness(&self, is: &Dumped) -> Expr {
        witness(is, &self.scope, self.needed, &WORDS)
    }
}

impl Visit for Writer<'_, '_> {
    fn expr(&mut self, e: &mut Expr) {
        let (Expr::Call { args, span, .. } | Expr::ParentCall { args, span, .. }) = e else {
            return;
        };
        if let Some(is) = self.sites.reads.get(&span.start) {
            args.push(self.witness(is));
        }
        for (callee, is) in self.sites.calls.get(&span.start).into_iter().flatten() {
            if self.needed.contains(callee) {
                args.push(self.witness(is));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No program is known that checks one call twice with two types: were there one, `phg transpile`
    /// refuses it instead of printing by either.
    #[test]
    fn a_call_checked_twice_keeps_what_both_visits_say() {
        let is = |at| Dumped::new(DumpShape::param(at), vec!["T".into(), "U".into()], false);
        let unknown = || Dumped::new(DumpShape::default(), Vec::new(), true);
        let merged = |mut a: Dumped, b| {
            a.merge(b);
            a
        };
        assert_eq!(merged(unknown(), is(0)), is(0));
        assert_eq!(merged(is(0), unknown()), is(0));
        assert_eq!(merged(is(0), is(0)), is(0));
        assert!(merged(is(0), is(1)).split());
    }
}
