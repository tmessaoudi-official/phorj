//! What a map's keys are, written into the program the PHP leg emits (GENERIC-STRING-KEY-INT-PHP).
//!
//! [`KeyFacts`] holds what the checker knows at every site. This pass, run by the transpiler alone,
//! spells it where PHP lost it: `Map.keys(m)` and `Map.entries(m)` take a second argument, `"s"` for
//! string keys and `"b"` for bool ones, and a two-binding `for` starts by turning its key back.
//!
//! Inside `f<K>` only the caller knows, so the answer travels as it does for `Ordered`
//! (`order_witness`): one more parameter, or a private field the constructor sets. Only a type
//! parameter some key read depends on gets one, and only when a call binds it to `string` or `bool`:
//! a program without either is emitted as before.

use super::heir_bounds::{keep_in_fields, untold, HeirFacts};
use super::heir_reach::{Body, Reach};
use super::key_carry::{CarryId, KeyFacts, KeyShape};
use super::rewrite_pipe::walk::Visit;
use crate::ast::{
    ClassMember, Expr, FunctionDecl, Item, MemberSep, Param, Program, Stmt, StrPart, Type,
};
use crate::token::Span;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// The parameter or field that says what the keys of a type parameter are: this and its name.
pub const KEY_PREFIX: &str = "__phorj_key_";
/// The PHP helper that turns one key back; the pass writes it as a plain call.
pub const KEY_HELPER: &str = "__phorj_key";

/// A span no table is keyed by, for the nodes this pass makes.
const MADE: Span = Span {
    start: usize::MAX,
    len: 0,
    line: 0,
    col: 0,
};

/// `program` as the PHP leg emits it. `Err` for what no PHP can be written for.
pub fn thread_key_witnesses<'a>(
    program: Cow<'a, Program>,
    facts: &KeyFacts,
    heirs: &HeirFacts,
) -> Result<Cow<'a, Program>, String> {
    let casts = |s: &KeyShape| matches!(s, KeyShape::Str | KeyShape::Bool);
    let direct = facts.reads.values().any(casts);
    let split = facts.reads.values().any(|s| *s == KeyShape::Conflict);
    let mut told = facts.calls.values().flatten().map(|(_, s)| s);
    let carries = (told.any(casts) || heirs.keys.values().any(casts))
        && (facts.reads.values()).any(|s| matches!(s, KeyShape::Param(_)));
    if !(direct || split || carries) {
        return Ok(program);
    }
    let ctor_traits: Vec<String> = program
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Trait(t) if t.members.iter().any(is_ctor) => Some(t.name.clone()),
            _ => None,
        })
        .collect();
    let mut out = program.into_owned();
    let mut needs = Needs::default();
    let cast = heirs.keys.iter().filter(|(_, s)| casts(s));
    needs.cast.extend(cast.map(|((_, id), _)| id.clone()));
    let sites = heirs.keys.keys().map(|(at, _)| *at).collect();
    let mut known = HashMap::new();
    let mut reach = Reach::of(&mut out, &sites, &heirs.forwards);
    each_body(&mut out, facts, &mut |scope, body, name| {
        body.walk(&mut Reader {
            facts,
            heirs,
            scope,
            name,
            reach: &mut reach,
            known: &mut known,
            needs: &mut needs,
        });
    });
    let needed = needs.solve(facts)?;
    let asks = |name: &str, id: &CarryId| {
        reach.needs.iter().any(|(own, body, passed)| {
            own == id && body == name && passed.as_ref().is_none_or(|p| needed.contains(p))
        })
    };
    for ((at, id), shape) in &heirs.keys {
        let same = matches!(shape, KeyShape::Unknown | KeyShape::Same);
        let told = known.get(&(*at, id.clone()));
        let same = same || told.is_some_and(|own| !needs.may_cast(own, facts));
        if !same && needed.contains(id) && reach.runs(*at, |name| asks(name, id)) {
            return Err(untold(&id.1, "PHP does not keep the kind of a map's key"));
        }
    }
    each_body(&mut out, facts, &mut |scope, body, _| {
        body.walk(&mut Writer {
            facts,
            scope,
            needed: &needed,
        });
    });
    for item in &mut out.items {
        match item {
            Item::Function(f) => take_params(f, facts, &needed),
            Item::Class(c) => {
                methods(&mut c.members).for_each(|f| take_params(f, facts, &needed));
                let own = facts.classes.get(&c.name).into_iter().flatten();
                let own = own.filter(|id| needed.contains(id));
                let names = own.map(|(_, p)| format!("{KEY_PREFIX}{p}")).collect();
                keep_in_fields(c, names, &ctor_traits)?;
            }
            Item::Trait(t) => methods(&mut t.members).for_each(|f| take_params(f, facts, &needed)),
            Item::Enum(_) | Item::Interface(_) | Item::Test { .. } => {}
            crate::item_leaves!() => {}
        }
    }
    Ok(Cow::Owned(out))
}

fn is_ctor(m: &ClassMember) -> bool {
    matches!(m, ClassMember::Constructor { .. })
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
struct Scope<'a> {
    own: &'a [CarryId],
    class: &'a [CarryId],
}

impl Scope<'_> {
    fn find(&self, param: &str) -> Option<&CarryId> {
        let named = |id: &&CarryId| id.1 == param;
        let own = self.own.iter().find(named);
        own.or_else(|| self.class.iter().find(named))
    }
}

/// Hand each piece of code to `f`, with the type parameters it can name.
fn each_body(program: &mut Program, facts: &KeyFacts, f: &mut impl FnMut(Scope, Body, &str)) {
    super::heir_reach::each_body(program, &mut |at, body| {
        let own = at.function.and_then(|d| facts.functions.get(&d));
        let class = at.class.and_then(|c| facts.classes.get(c));
        let scope = Scope {
            own: own.map_or(&[], Vec::as_slice),
            class: class.map_or(&[], Vec::as_slice),
        };
        f(scope, body, at.name);
    });
}

/// Which type parameters a key read depends on.
#[derive(Default)]
struct Needs {
    read: Vec<CarryId>,
    /// A callee's parameter, and the caller's own one it is bound to.
    from: HashMap<CarryId, Vec<CarryId>>,
    /// Bound to `string` or `bool` by some call.
    cast: HashSet<CarryId>,
    /// Bound to two answers at one call.
    split: HashSet<CarryId>,
    lost: bool,
}

const SPLIT: &str =
    "transpile error: one map is checked with two different key types, so what its \
                     keys are in PHP cannot be chosen";

impl Needs {
    /// Whether some call may bind `id` to `string` or `bool`, itself or through its caller's.
    fn may_cast(&self, id: &CarryId, facts: &KeyFacts) -> bool {
        let mut seen = HashSet::new();
        let mut open = vec![id];
        while let Some(id) = open.pop() {
            if !seen.insert(id) {
                continue;
            }
            if self.cast.contains(id) || self.split.contains(id) {
                return true;
            }
            open.extend(self.from.get(id).into_iter().flatten());
            let family = facts.families.values().find(|f| f.contains(id));
            open.extend(family.into_iter().flatten());
        }
        false
    }

    /// The parameters to thread: none when no key that reaches a read is a string or a bool.
    fn solve(&self, facts: &KeyFacts) -> Result<HashSet<CarryId>, String> {
        let mut needed = HashSet::new();
        let mut open = self.read.clone();
        while let Some(id) = open.pop() {
            if !needed.insert(id.clone()) {
                continue;
            }
            open.extend(self.from.get(&id).into_iter().flatten().cloned());
            let family = facts.families.values().find(|f| f.contains(&id));
            open.extend(family.into_iter().flatten().cloned());
        }
        if self.lost || needed.iter().any(|id| self.split.contains(id)) {
            return Err(SPLIT.into());
        }
        if needed.iter().all(|id| !self.cast.contains(id)) {
            needed.clear();
        }
        Ok(needed)
    }
}

struct Reader<'a> {
    facts: &'a KeyFacts,
    heirs: &'a HeirFacts,
    scope: Scope<'a>,
    name: &'a str,
    reach: &'a mut Reach,
    /// What a call through an heir binds a type parameter to, where that is one of the caller's own.
    known: &'a mut HashMap<(usize, CarryId), CarryId>,
    needs: &'a mut Needs,
}

impl Reader<'_> {
    fn read(&mut self, span: Span) {
        match self.facts.reads.get(&span.start) {
            Some(KeyShape::Param(p)) => match self.scope.find(p) {
                Some(id) => {
                    self.needs.read.push(id.clone());
                    let need = (id.clone(), self.name.to_string(), None);
                    self.reach.needs.push(need);
                }
                None => self.needs.lost = true,
            },
            Some(KeyShape::Conflict) => self.needs.lost = true,
            Some(KeyShape::Unknown | KeyShape::Same | KeyShape::Str | KeyShape::Bool) | None => {}
        }
    }
}

impl Visit for Reader<'_> {
    fn expr(&mut self, e: &mut Expr) {
        let (Expr::Call { span, .. } | Expr::ParentCall { span, .. }) = e else {
            return;
        };
        self.read(*span);
        for (callee, shape) in self.facts.calls.get(&span.start).into_iter().flatten() {
            match shape {
                KeyShape::Str | KeyShape::Bool => {
                    self.needs.cast.insert(callee.clone());
                }
                KeyShape::Param(p) => {
                    if let Some(id) = self.scope.find(p) {
                        let from = self.needs.from.entry(callee.clone());
                        from.or_default().push(id.clone());
                        let need = (id.clone(), self.name.to_string(), Some(callee.clone()));
                        self.reach.needs.push(need);
                    }
                }
                KeyShape::Conflict => {
                    self.needs.split.insert(callee.clone());
                }
                KeyShape::Unknown | KeyShape::Same => {}
            }
        }
        // A method of a generic parent, called where this body's own parameter is its key.
        for ((at, id), shape) in &self.heirs.keys {
            let KeyShape::Param(p) = shape else { continue };
            if let Some(own) = self.scope.find(p).filter(|_| *at == span.start) {
                let from = self.needs.from.entry(id.clone());
                from.or_default().push(own.clone());
                self.known.insert((*at, id.clone()), own.clone());
                let need = (own.clone(), self.name.to_string(), Some(id.clone()));
                self.reach.needs.push(need);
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

struct Writer<'a> {
    facts: &'a KeyFacts,
    scope: Scope<'a>,
    needed: &'a HashSet<CarryId>,
}

impl Writer<'_> {
    /// What says how the keys of `shape` come back; `None` when PHP gives them back as they were.
    fn witness(&self, shape: &KeyShape) -> Option<Expr> {
        let text = |s: &str| Expr::Str(vec![StrPart::Literal(s.into())], MADE);
        match shape {
            KeyShape::Str => Some(text("s")),
            KeyShape::Bool => Some(text("b")),
            KeyShape::Param(p) => {
                let id = self.scope.find(p).filter(|id| self.needed.contains(id))?;
                let name = format!("{KEY_PREFIX}{p}");
                Some(if self.scope.own.contains(id) {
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
            KeyShape::Unknown | KeyShape::Same | KeyShape::Conflict => None,
        }
    }
}

impl Visit for Writer<'_> {
    fn expr(&mut self, e: &mut Expr) {
        let (Expr::Call { args, span, .. } | Expr::ParentCall { args, span, .. }) = e else {
            return;
        };
        if let Some(shape) = self.facts.reads.get(&span.start) {
            args.extend(self.witness(shape));
        }
        for (callee, shape) in self.facts.calls.get(&span.start).into_iter().flatten() {
            if self.needed.contains(callee) {
                args.push(self.witness(shape).unwrap_or(Expr::Bool(false, MADE)));
            }
        }
    }

    /// `string k` in a `for` is turned back by its written type; a type parameter needs the witness.
    fn stmt(&mut self, s: &mut Stmt) {
        let Stmt::For {
            name,
            val: Some(_),
            body,
            span,
            ..
        } = s
        else {
            return;
        };
        let shape = self.facts.reads.get(&span.start);
        let Some(shape @ KeyShape::Param(_)) = shape else {
            return;
        };
        let Some(w) = self.witness(shape) else { return };
        let key = Expr::Ident(name.clone(), MADE);
        body.insert(
            0,
            Stmt::Assign {
                target: key.clone(),
                value: Expr::Call {
                    callee: Box::new(Expr::Ident(KEY_HELPER.into(), MADE)),
                    args: vec![key, w],
                    type_args: Vec::new(),
                    span: MADE,
                },
                compound: None,
                span: MADE,
            },
        );
    }
}

fn take_params(f: &mut FunctionDecl, facts: &KeyFacts, needed: &HashSet<CarryId>) {
    let own = facts.functions.get(&f.span.start).into_iter().flatten();
    let own = own.filter(|id| needed.contains(id));
    f.params.extend(own.map(|(_, p)| Param {
        ty: Type::Erased(MADE, None),
        name: format!("{KEY_PREFIX}{p}"),
        default: None,
        variadic: false,
        span: MADE,
    }));
}
