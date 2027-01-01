//! Which type parameters an answer PHP does not keep has to travel through, and the parameters and
//! fields it travels in. The half `key_witness` and `dump_witness` share.
//!
//! Inside `f<T>` only the caller knows what `T` is, so the answer travels as it does for `Ordered`
//! (`order_witness`): one more parameter, or a private field the constructor sets. Only a type
//! parameter some read depends on gets one, and only when a call says something of it that PHP would not:
//! a program without either is emitted as before.

use super::carry_needs::Needs;
use super::dropped_params::declared_name;
use super::heir_bounds::{keep_in_fields, untold, HeirFacts};
use super::heir_reach::{Body, Reach, Use};
use super::heir_told::{missing, Kin};
use super::key_carry::{CarryId, KeyFacts};
use super::rewrite_pipe::walk::Visit;
use crate::ast::{ClassMember, Expr, FunctionDecl, Item, MemberSep, Param, Program, Stmt, Type};
use crate::token::Span;
use std::collections::{BTreeMap, HashMap, HashSet};

/// A span no table is keyed by, for the nodes a pass makes.
pub(super) const MADE: Span = Span {
    start: usize::MAX,
    len: 0,
    line: 0,
    col: 0,
};

/// What the checker recorded at one site.
pub(super) trait Carried {
    /// It says something PHP would not.
    fn told(&self) -> bool;
    /// One site checked twice with two answers.
    fn split(&self) -> bool;
    /// No type was inferred.
    fn unknown(&self) -> bool;
    /// The type parameters of the code around it that it depends on.
    fn params(&self) -> &[String];
}

/// The sites one pass is about, by `Span.start`.
pub(super) struct Sites<'a, S> {
    /// Where the answer is needed.
    pub(super) reads: &'a HashMap<usize, S>,
    /// A generic call or construction: what it binds each type parameter of its callee to.
    pub(super) calls: &'a HashMap<usize, Vec<(CarryId, S)>>,
    /// The same for a parent's type parameters, at a call through a class that extends it.
    pub(super) heirs: &'a BTreeMap<(usize, CarryId), S>,
    pub(super) heir_facts: &'a HeirFacts,
    /// The type parameters of each declaration.
    pub(super) own: &'a KeyFacts,
    /// Type parameters of classes whose instances hold the answer for whoever asks them.
    pub(super) held: Vec<CarryId>,
    /// An instance is asked as the class it was made of, so nobody waits for what a parent's constructor is
    /// told; one whose class cannot say it was refused before.
    pub(super) by_class: bool,
}

/// What the call at `at` binds the type parameters of a parent to.
pub(super) fn at_site<S>(
    heirs: &BTreeMap<(usize, CarryId), S>,
    at: usize,
) -> impl Iterator<Item = (&(usize, CarryId), &S)> {
    let first = |at| (at, (0, String::new()));
    let from = heirs.range(first(at)..);
    from.take_while(move |((site, _), _)| *site == at)
}

/// What a pass calls its own.
pub(super) struct Words {
    /// The parameter or field of a type parameter: this and its name.
    pub(super) prefix: &'static str,
    /// The refusal of a site checked twice with two answers.
    pub(super) split: &'static str,
    /// What PHP does not do, for the refusal of a call through an heir.
    pub(super) lost: &'static str,
}

impl<S: Carried> Sites<'_, S> {
    /// Whether the program needs nothing of the pass.
    pub(super) fn idle(&self) -> bool {
        let mut calls = self.calls.values().flatten().map(|(_, s)| s);
        let told = calls.any(S::told) || self.heirs.values().any(S::told);
        let asks = |s: &S| s.told() || s.split() || (told && !s.params().is_empty());
        !self.reads.values().any(asks)
    }

    /// The type parameters to thread.
    pub(super) fn needed(
        &self,
        out: &mut Program,
        words: &Words,
    ) -> Result<HashSet<CarryId>, String> {
        let mut needs = Needs {
            read: self.held.clone(),
            ..Needs::default()
        };
        let told = self.heirs.iter().filter(|(_, s)| s.told());
        needs.told.extend(told.map(|((_, id), _)| id.clone()));
        let at = self.heirs.keys().map(|(at, _)| at);
        let at = at.chain(self.heir_facts.through.keys()).copied().collect();
        let mut known = HashMap::new();
        let mut reach = Reach::of(out, &at, &self.heir_facts.forwards);
        each_body(out, self.own, &mut |scope, body, name| {
            body.walk(&mut Reader {
                sites: self,
                scope,
                name,
                reach: &mut reach,
                known: &mut known,
                needs: &mut needs,
            });
        });
        let (reached, telling) = (needs.reached(self.own), needs.telling(self.own));
        let asked = match self.by_class {
            true => needs.asked(self.own, self.held.len()),
            false => reached.clone(),
        };
        let sets = (&reached, &telling, &asked);
        self.refuse_untold(out, words, &needs, sets, &known, &reach)?;
        let needed = needs.solve(reached).ok_or(words.split)?;
        // Nothing is handed on for a type parameter no call says anything of; an instance asked for its own
        // says that much, against a static type that says more (a union).
        let some = |id: &CarryId| telling.contains(id) || self.held.contains(id);
        Ok(needed.into_iter().filter(some).collect())
    }

    /// Refuse the program where the answer for a parent's type parameter is needed and nothing gives it.
    fn refuse_untold(
        &self,
        out: &Program,
        words: &Words,
        needs: &Needs,
        (reached, telling, asked): (&HashSet<CarryId>, &HashSet<CarryId>, &HashSet<CarryId>),
        known: &HashMap<(usize, CarryId), Vec<CarryId>>,
        reach: &Reach,
    ) -> Result<(), String> {
        let mut told: BTreeMap<&CarryId, Vec<usize>> = BTreeMap::new();
        for (site, shape) in self.heirs {
            let mut own = known.get(site).into_iter().flatten();
            if shape.told() || shape.split() || own.any(|own| telling.contains(own)) {
                told.entry(&site.1).or_default().push(site.0);
            }
        }
        for param in needs.nowhere(reached) {
            if told.keys().any(|id| id.1 == *param) || needs.of_an_interface(param, out) {
                return Err(untold(param, words.lost));
            }
        }
        let kin = match told.is_empty() {
            true => return Ok(()),
            false => Kin::of(out),
        };
        for (id, told) in told {
            let needing = reach.to(|name| {
                reach.needs.iter().any(|(own, body, used)| {
                    let used = match used {
                        Use::Read => true,
                        Use::Callee(p) => reached.contains(p),
                        Use::Parent(p) => asked.contains(p),
                    };
                    used && own == id && body == name
                })
            });
            let said = |at| {
                let site = (at, id.clone());
                let found = known.get(&site).map_or(0, Vec::len);
                let shape = self.heirs.get(&site);
                shape.is_some_and(|s| !s.unknown() && s.params().len() == found)
            };
            if missing(self.heir_facts, &kin, reach, &told, said, &needing) {
                return Err(untold(&id.1, words.lost));
            }
        }
        Ok(())
    }
}

/// Give each declaration of a type parameter among `needed` the parameter or the field that holds it.
pub(super) fn declare(
    out: &mut Program,
    own: &KeyFacts,
    needed: &HashSet<CarryId>,
    words: &Words,
) -> Result<(), String> {
    let ctor_traits = ctor_traits(out);
    let take = |f: &mut FunctionDecl| {
        let ids = own.functions.get(&f.span.start).into_iter().flatten();
        let ids = ids.filter(|id| needed.contains(id));
        f.params.extend(ids.map(|(_, p)| Param {
            ty: Type::Erased(MADE, None),
            name: format!("{}{p}", words.prefix),
            default: None,
            variadic: false,
            span: MADE,
        }));
    };
    for item in &mut out.items {
        match item {
            Item::Function(f) => take(f),
            Item::Class(c) => {
                methods(&mut c.members).for_each(take);
                let ids = own.classes.get(&c.name).into_iter().flatten();
                let ids = ids.filter(|id| needed.contains(id));
                let names = ids.map(|(_, p)| format!("{}{p}", words.prefix)).collect();
                keep_in_fields(c, names, &ctor_traits)?;
            }
            Item::Trait(t) => methods(&mut t.members).for_each(take),
            Item::Enum(_) | Item::Interface(_) | Item::Test { .. } => {}
            crate::item_leaves!() => {}
        }
    }
    Ok(())
}

/// The traits that bring a constructor.
pub(super) fn ctor_traits(program: &Program) -> Vec<String> {
    let brings = |m: &ClassMember| matches!(m, ClassMember::Constructor { .. });
    let items = program.items.iter();
    items
        .filter_map(|it| match it {
            Item::Trait(t) if t.members.iter().any(brings) => Some(t.name.clone()),
            _ => None,
        })
        .collect()
}

fn methods(members: &mut [ClassMember]) -> impl Iterator<Item = &mut FunctionDecl> {
    members.iter_mut().filter_map(|m| match m {
        ClassMember::Method(f) => Some(f),
        ClassMember::Constructor { .. } | ClassMember::Field { .. } | ClassMember::Hook { .. } => {
            None
        }
    })
}

/// The type parameters a body can name: its declaration's, a parameter of the PHP function each, and
/// its class's, a field of the instance each.
#[derive(Clone, Copy)]
pub(super) struct Scope<'a> {
    own: &'a [CarryId],
    class: &'a [CarryId],
}

impl Scope<'_> {
    pub(super) fn find(&self, param: &str) -> Option<&CarryId> {
        let named = |id: &&CarryId| id.1 == param;
        let own = self.own.iter().find(named);
        own.or_else(|| self.class.iter().find(named))
    }

    /// Where the code reads what its caller said of `param`; `None` when no caller says anything.
    pub(super) fn holder(
        &self,
        param: &str,
        needed: &HashSet<CarryId>,
        words: &Words,
    ) -> Option<Expr> {
        let id = self.find(param).filter(|id| needed.contains(id))?;
        let name = format!("{}{param}", words.prefix);
        Some(if self.own.contains(id) {
            Expr::Ident(name, MADE)
        } else {
            Expr::Member {
                object: Box::new(Expr::This(MADE)),
                name,
                safe: false,
                sep: MemberSep::Dot,
                span: MADE,
            }
        })
    }
}

/// Hand each piece of code to `f`, with the type parameters it can name.
pub(super) fn each_body(
    program: &mut Program,
    own: &KeyFacts,
    f: &mut impl FnMut(Scope, Body, &str),
) {
    super::heir_reach::each_body(program, &mut |at, body| {
        let function = at.function.and_then(|d| own.functions.get(&d));
        let class = at.class.and_then(|c| own.classes.get(c));
        let scope = Scope {
            own: function.map_or(&[], Vec::as_slice),
            class: class.map_or(&[], Vec::as_slice),
        };
        f(scope, body, at.name);
    });
}

struct Reader<'a, 's, S> {
    sites: &'a Sites<'s, S>,
    scope: Scope<'a>,
    name: &'a str,
    reach: &'a mut Reach,
    /// What a call through an heir binds a type parameter to, where that is of the caller's own.
    known: &'a mut HashMap<(usize, CarryId), Vec<CarryId>>,
    needs: &'a mut Needs,
}

impl<S: Carried> Reader<'_, '_, S> {
    fn read(&mut self, span: Span) {
        let Some(shape) = self.sites.reads.get(&span.start) else {
            return;
        };
        self.needs.lost |= shape.split();
        for p in shape.params() {
            match self.scope.find(p) {
                Some(id) => {
                    self.needs.read.push(id.clone());
                    let need = (id.clone(), self.name.to_string(), Use::Read);
                    self.reach.needs.push(need);
                }
                None => self.needs.nowhere.push((declared_name(p).into(), None)),
            }
        }
    }

    /// Note that `callee` is bound to `shape`; the caller's own type parameters in it.
    fn bind(&mut self, callee: &CarryId, shape: &S, used: fn(CarryId) -> Use) -> Vec<CarryId> {
        if shape.told() {
            self.needs.told.insert(callee.clone());
        }
        if shape.split() {
            self.needs.split.insert(callee.clone());
        }
        let mut found = Vec::new();
        for id in shape.params().iter().filter_map(|p| self.scope.find(p)) {
            let from = self.needs.from.entry(callee.clone());
            from.or_default().push(id.clone());
            let need = (id.clone(), self.name.to_string(), used(callee.clone()));
            self.reach.needs.push(need);
            found.push(id.clone());
        }
        found
    }
}

impl<S: Carried> Visit for Reader<'_, '_, S> {
    fn expr(&mut self, e: &mut Expr) {
        if let Expr::Binary { span, .. } = e {
            return self.read(*span);
        }
        let (Expr::Call { span, .. } | Expr::ParentCall { span, .. }) = e else {
            return;
        };
        self.read(*span);
        let sites = self.sites;
        for (callee, shape) in sites.calls.get(&span.start).into_iter().flatten() {
            self.bind(callee, shape, Use::Callee);
            let params = shape.params().iter();
            let nowhere = params.filter(|p| self.scope.find(p).is_none());
            let nowhere = nowhere.map(|p| (declared_name(p).into(), Some(callee.clone())));
            self.needs.nowhere.extend(nowhere);
        }
        // A method of a generic parent, called where this body's own parameters are what it is bound to.
        for (site, shape) in at_site(sites.heirs, span.start) {
            if !shape.params().is_empty() {
                let found = self.bind(&site.1, shape, Use::Parent);
                self.known.insert(site.clone(), found);
            }
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        if let Stmt::For {
            val: Some(_), span, ..
        } = s
        {
            self.read(*span);
        }
    }
}
