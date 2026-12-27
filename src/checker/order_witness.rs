//! How values compare, written into the program the PHP leg emits (DEC-826).
//!
//! PHP carries a `decimal` as a numeric string, so `strcmp` would order `"10"` before `"3.5"`, and
//! nothing at run time tells the two kinds apart. The checker knows the type at every site
//! ([`OrderFacts`]); this pass, run by the transpiler alone, spells it as an argument: `true` where the
//! value is a decimal, a list for a tuple (one entry a position), `false` where the value compares by
//! its own type.
//!
//! Inside `f<T: Ordered>` only the caller knows, so when some decimal is ordered anywhere the answer
//! travels with the call: a function or method takes one more parameter for each `Ordered` one, and an
//! instance of a class with such a parameter keeps it in a private field its constructor sets. A program
//! that orders no decimal gets none of that. The native legs need nothing: a decimal is a value kind.

use super::heir_bounds::{keep_in_fields, untold, HeirFacts};
use super::heir_reach::{each_body, Reach};
use super::heir_told::{missing, Kin};
use super::order_bound::{OrderFacts, OrderShape};
use super::rewrite_pipe::walk::{vblock, vexpr};
use crate::ast::{
    ClassDecl, ClassMember, Expr, FunctionDecl, Item, MemberSep, Param, Program, Stmt, Type,
};
use crate::token::Span;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

/// The parameter or field that says how a type parameter's values compare: this and its name.
pub const WITNESS_PREFIX: &str = "__phorj_ord_";
/// The PHP helper an ordering operator goes through; the pass writes it as a plain call.
pub const ORDERED_HELPER: &str = "__phorj_ordered";

/// A span no table is keyed by, for the nodes this pass makes.
const MADE: Span = Span {
    start: usize::MAX,
    len: 0,
    line: 0,
    col: 0,
};

impl OrderFacts {
    fn shapes(&self) -> impl Iterator<Item = &OrderShape> {
        let calls = self.calls.values().flatten();
        self.natives
            .values()
            .chain(self.operators.values())
            .chain(calls)
    }

    /// Whether the program orders a decimal anywhere.
    pub fn orders_a_decimal(&self) -> bool {
        fn holds(s: &OrderShape) -> bool {
            match s {
                OrderShape::Decimal => true,
                OrderShape::Tuple(parts) => parts.iter().any(holds),
                OrderShape::Unknown
                | OrderShape::Plain
                | OrderShape::Param(_)
                | OrderShape::Conflict => false,
            }
        }
        self.shapes().any(holds)
    }
}

/// `program` as the PHP leg emits it. `Err` for what no PHP can be written for.
pub fn thread_order_witnesses<'a>(
    program: &'a Program,
    facts: &OrderFacts,
    heirs: &HeirFacts,
) -> Result<Cow<'a, Program>, String> {
    fn split(s: &OrderShape) -> bool {
        match s {
            OrderShape::Conflict => true,
            OrderShape::Tuple(parts) => parts.iter().any(split),
            OrderShape::Unknown
            | OrderShape::Plain
            | OrderShape::Decimal
            | OrderShape::Param(_) => false,
        }
    }
    if facts.shapes().any(split) {
        return Err(
            "transpile error: one ordering is checked with two different types, so its PHP \
             comparison cannot be chosen"
                .into(),
        );
    }
    let threaded = facts.orders_a_decimal();
    refuse_untold(program, facts, heirs, threaded)?;
    if facts.operators.is_empty() && !threaded {
        return Ok(Cow::Borrowed(program));
    }
    let pass = Pass { facts, threaded };
    let mut out = program.clone();
    let ctor_traits: Vec<String> = out
        .items
        .iter()
        .filter_map(|it| match it {
            Item::Trait(t) if t.members.iter().any(is_ctor) => Some(t.name.clone()),
            _ => None,
        })
        .collect();
    for item in &mut out.items {
        match item {
            Item::Function(f) => pass.function(f),
            Item::Class(c) => pass.class(c, &ctor_traits)?,
            Item::Trait(t) => pass.members(&mut t.members),
            Item::Test { body, .. } => pass.block(body, &[]),
            Item::Enum(_) | Item::Interface(_) => {}
            crate::item_leaves!() => {}
        }
    }
    Ok(Cow::Owned(out))
}

/// Refuse the program where a method of a generic parent orders values that may be decimals, and nothing
/// says whether they are.
fn refuse_untold(
    program: &Program,
    facts: &OrderFacts,
    heirs: &HeirFacts,
    threaded: bool,
) -> Result<(), String> {
    fn told(s: &OrderShape, threaded: bool) -> bool {
        match s {
            OrderShape::Unknown | OrderShape::Plain => false,
            OrderShape::Param(_) => threaded,
            OrderShape::Decimal | OrderShape::Conflict => true,
            OrderShape::Tuple(parts) => parts.iter().any(|s| told(s, threaded)),
        }
    }
    let told = heirs.order.iter().filter(|(_, s)| told(s, threaded));
    let mut by_param: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for ((at, p), _) in told {
        by_param.entry(p).or_default().push(*at);
    }
    if by_param.is_empty() {
        return Ok(());
    }
    let (reach, needs) = class_needs(program, facts, heirs);
    let kin = Kin::of(program);
    for (p, told) in by_param {
        let needing = reach.to(|name| needs.contains(&(p.to_string(), name.to_string())));
        let said = |at| {
            let said = heirs.order.get(&(at, p.to_string()));
            said.is_some_and(|s| *s != OrderShape::Unknown)
        };
        if missing(heirs, &kin, &reach, &told, said, &needing) {
            return Err(untold(p, "PHP cannot tell a decimal from a string"));
        }
    }
    Ok(())
}

/// The bodies that ask how a type parameter of their class compares: the parameter, the body's name.
fn class_needs(
    program: &Program,
    facts: &OrderFacts,
    heirs: &HeirFacts,
) -> (Reach, HashSet<(String, String)>) {
    fn params(s: &OrderShape, own: &[String], add: &mut impl FnMut(&str)) {
        match s {
            OrderShape::Param(p) if !own.contains(p) => add(p),
            OrderShape::Tuple(parts) => parts.iter().for_each(|s| params(s, own, add)),
            _ => {}
        }
    }
    let mut needs = HashSet::new();
    let mut program = program.clone();
    let sites = heirs.order.keys().map(|(at, _)| at);
    let sites = sites.chain(heirs.through.keys()).copied().collect();
    let reach = Reach::of(&mut program, &sites, &heirs.forwards);
    each_body(&mut program, &mut |at, body| {
        let own = at.function.and_then(|d| facts.functions.get(&d));
        let own = own.map_or(&[][..], Vec::as_slice);
        let mut add = |p: &str| {
            needs.insert((p.to_string(), at.name.to_string()));
        };
        body.walk(&mut |e: &mut Expr| match e {
            Expr::Binary { span, .. } => {
                let shape = facts.operators.get(&span.start);
                shape.into_iter().for_each(|s| params(s, own, &mut add));
            }
            Expr::Call { span, .. } | Expr::ParentCall { span, .. } => {
                let native = facts.natives.get(&span.start).into_iter();
                let calls = facts.calls.get(&span.start).into_iter().flatten();
                native.chain(calls).for_each(|s| params(s, own, &mut add));
                let here = (span.start, String::new())..(span.start + 1, String::new());
                let heirs = heirs.order.range(here);
                heirs.for_each(|(_, s)| params(s, own, &mut add));
            }
            _ => {}
        });
    });
    (reach, needs)
}

fn is_ctor(m: &ClassMember) -> bool {
    matches!(m, ClassMember::Constructor { .. })
}

struct Pass<'a> {
    facts: &'a OrderFacts,
    /// Whether the answers travel with the calls; without, a type parameter's values are no decimals.
    threaded: bool,
}

impl Pass<'_> {
    fn function(&self, f: &mut FunctionDecl) {
        let mut own: &[String] = &[];
        if let (true, Some(names)) = (self.threaded, self.facts.functions.get(&f.span.start)) {
            own = names;
            f.params.extend(names.iter().map(|n| Param {
                ty: Type::Erased(MADE, None),
                name: format!("{WITNESS_PREFIX}{n}"),
                default: None,
                variadic: false,
                span: MADE,
            }));
        }
        self.block(&mut f.body, own);
    }

    fn class(&self, c: &mut ClassDecl, ctor_traits: &[String]) -> Result<(), String> {
        self.members(&mut c.members);
        let Some(names) = self.facts.classes.get(&c.name).filter(|_| self.threaded) else {
            return Ok(());
        };
        let names = names.iter().map(|n| format!("{WITNESS_PREFIX}{n}"));
        keep_in_fields(c, names.collect(), ctor_traits)
    }

    fn members(&self, members: &mut [ClassMember]) {
        for m in members {
            match m {
                ClassMember::Method(f) => self.function(f),
                ClassMember::Constructor { body, .. } => self.block(body, &[]),
                ClassMember::Field { init, .. } => {
                    if let Some(e) = init {
                        self.expr(e, &[]);
                    }
                }
                ClassMember::Hook { get, set, .. } => {
                    if let Some(g) = get {
                        self.expr(g, &[]);
                    }
                    if let Some((_, body)) = set {
                        self.block(body, &[]);
                    }
                }
            }
        }
    }

    fn block(&self, body: &mut [Stmt], own: &[String]) {
        vblock(body, false, &mut |e: &mut Expr| self.rewrite(e, own));
    }

    fn expr(&self, e: &mut Expr, own: &[String]) {
        vexpr(e, false, &mut |e: &mut Expr| self.rewrite(e, own));
    }

    /// `own` holds the type parameters whose answer is a parameter of the enclosing function; any other
    /// is the class's, read from the instance.
    fn witness(&self, shape: &OrderShape, own: &[String]) -> Expr {
        match shape {
            OrderShape::Decimal => Expr::Bool(true, MADE),
            OrderShape::Param(p) if self.threaded => {
                let name = format!("{WITNESS_PREFIX}{p}");
                if own.contains(p) {
                    Expr::Ident(name, MADE)
                } else {
                    Expr::Member {
                        object: Box::new(Expr::This(MADE)),
                        name,
                        safe: false,
                        sep: MemberSep::Dot,
                        span: MADE,
                    }
                }
            }
            OrderShape::Tuple(parts) => {
                let parts: Vec<Expr> = parts.iter().map(|p| self.witness(p, own)).collect();
                if parts.iter().all(is_false) {
                    Expr::Bool(false, MADE)
                } else {
                    Expr::List(parts, MADE)
                }
            }
            OrderShape::Unknown
            | OrderShape::Plain
            | OrderShape::Param(_)
            | OrderShape::Conflict => Expr::Bool(false, MADE), // a conflict was refused up front
        }
    }

    fn rewrite(&self, e: &mut Expr, own: &[String]) {
        if let Expr::Binary { lhs, rhs, span, .. } = e {
            // `a < b` becomes `__phorj_ordered(a, b, w) < 0`: the operator keeps its result type.
            if let Some(shape) = self.facts.operators.get(&span.start) {
                let zero = || Expr::Int(0, MADE);
                let (l, r) = (
                    std::mem::replace(&mut **lhs, zero()),
                    std::mem::replace(&mut **rhs, zero()),
                );
                **lhs = Expr::Call {
                    callee: Box::new(Expr::Ident(ORDERED_HELPER.into(), MADE)),
                    args: vec![l, r, self.witness(shape, own)],
                    type_args: Vec::new(),
                    span: MADE,
                };
            }
        } else if let Expr::Call { args, span, .. } | Expr::ParentCall { args, span, .. } = e {
            if let Some(shape) = self.facts.natives.get(&span.start) {
                let w = self.witness(shape, own);
                if !is_false(&w) {
                    args.push(w);
                }
            } else if self.threaded {
                let shapes = self.facts.calls.get(&span.start).into_iter().flatten();
                args.extend(shapes.map(|s| self.witness(s, own)));
            }
        }
    }
}

fn is_false(e: &Expr) -> bool {
    matches!(e, Expr::Bool(false, _))
}
