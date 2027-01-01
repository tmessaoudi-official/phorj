//! What `==` compares, told to the PHP leg where PHP's values do not say it (STRING-EQ-DECIMAL-ERASED).
//!
//! PHP holds a `decimal` and `bytes` as strings, so `"1.50"` may be a number equal to `"1.5"` or a text
//! that is not. The checker records the type of what each `==`, `!=` and value search of a list or a map
//! compares ([`EqualFacts`]). Where that type has a type parameter in it only a caller knows the rest, and
//! where an instance is seen through an interface or a parent only the instance does: both are handed on as
//! for `Debug.dump`, by the same engine (`carry_thread`). A program that binds no type parameter to a
//! decimal or bytes is left as it was.

use super::super::dump_reach;
use super::unclear::Compared;
use super::*;
use crate::ast::{BinaryOp, UnaryOp};
use crate::checker::Checker;
use crate::types::Ty;
use std::collections::BTreeMap;

/// The parameter or field that says which PHP strings among a type parameter's values are decimals.
pub const EQUAL_PREFIX: &str = "__phorj_same_";
/// The call an `==` becomes where something is told: the two sides, and what they hold.
pub const EQUAL_HELPER: &str = "__phorj_eq_told";

const WORDS: Words = Words {
    prefix: EQUAL_PREFIX,
    split:
        "transpile error: one comparison is checked with two different types, so how its values \
            are equal in PHP cannot be chosen",
    lost: "PHP cannot tell a decimal from a string where the program compares it",
};

pub use dump_reach::{classes_beside, classes_written_beside};

/// What the checker knows of what a program compares for equality. Sites are keyed by `Span.start`: an
/// operator's, or a call's of a native that compares values.
#[derive(Debug, Default, Clone)]
pub struct EqualFacts {
    /// Every type a site was checked with.
    pub types: HashMap<usize, Vec<Ty>>,
    pub(super) shapes: HashMap<usize, Dumped>,
    /// What a value taken out of one narrowed to each generic class or interface may be: a class whose
    /// instance it may have been, and the type there.
    pub(super) narrowed: BTreeMap<String, Vec<(String, Dumped)>>,
}

impl Checker {
    /// Record that the values compared at `span` are of type `ty`. A scalar PHP keeps the type of is left
    /// out, like a type nothing is known of.
    pub(in crate::checker) fn record_equal(&mut self, ty: &Ty, span: Span) {
        let plain = matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::String | Ty::Null);
        if plain || matches!(ty, Ty::Error | Ty::Never) {
            return;
        }
        let new = self.dumped(Some(ty));
        let equal = &mut self.reified_operands.equal;
        let types = equal.types.entry(span.start).or_default();
        if !types.contains(ty) {
            types.push(ty.clone());
        }
        let known = equal.shapes.entry(span.start);
        known.or_insert_with(|| new.clone()).merge(new);
    }

    /// Record that a value was narrowed to the generic `name`, and nothing says its type arguments.
    pub(in crate::checker) fn record_narrowed(&mut self, name: &str) {
        if self.reified_operands.equal.narrowed.contains_key(name) {
            return;
        }
        let interface = self.interfaces.contains_key(name);
        let mut held = Vec::new();
        for (class, info) in &self.classes {
            if !self.is_subtype(class, name) {
                continue;
            }
            let own = info.type_params.iter().map(|p| Ty::Param(p.clone()));
            let own: Vec<Ty> = own.collect();
            // A class that says what it implements the interface with; else any type parameter of its own may be it.
            let said = match interface {
                true => self.iface_args_of(class, &own, name),
                false => None,
            };
            let all = said.unwrap_or(own);
            held.extend(all.iter().map(|ty| (class.clone(), self.dumped(Some(ty)))));
        }
        held.sort_by(|(a, _), (b, _)| a.cmp(b));
        let narrowed = &mut self.reified_operands.equal.narrowed;
        narrowed.insert(name.to_string(), held);
    }
}

fn fit(is: &Dumped) -> Dumped {
    Dumped {
        shape: is.shape.texts(),
        ..is.clone()
    }
}

/// `program` as the PHP leg emits it. `Err` for what no PHP can be written for.
pub fn thread_equal_shapes<'a>(
    program: Cow<'a, Program>,
    facts: &EqualFacts,
    calls: &DumpFacts,
    own: &KeyFacts,
    heirs: &HeirFacts,
) -> Result<Cow<'a, Program>, String> {
    if facts.shapes.is_empty() {
        return Ok(program);
    }
    let asked = Compared {
        facts,
        calls,
        own,
        heirs,
    };
    asked.refuse_at_site()?;
    refuse_loose(
        heirs,
        facts.shapes.values(),
        (WORDS.lost, "E-TRANSPILE-EQUAL-UNCLEAR"),
    )?;
    let bound = calls.calls.values().flatten().map(|(_, is)| is);
    let told = |is: &Dumped| is.shape.texts().tells();
    let told = bound.chain(heirs.dumps.values()).any(told);
    if !told && !asked.may_be_unclear(&program) {
        return Ok(program);
    }
    let mut out = program.into_owned();
    let binds = Binds::of(&mut out, calls, own, heirs);
    let sites = facts.shapes.iter().filter(|(_, is)| !is.params.is_empty());
    let reads: HashMap<usize, Dumped> = sites.map(|(at, is)| (*at, fit(is))).collect();
    let mut read = Vec::new();
    each_body(&mut out, own, &mut |scope, body, _| {
        body.walk(&mut |e: &mut Expr| {
            if let Some(is) = compared(e).and_then(|at| reads.get(&at)) {
                read.extend(is.params.iter().filter_map(|p| scope.find(p)).cloned());
            }
        });
    });
    let names = facts.shapes.values().flat_map(|is| &is.names);
    let names = names.cloned().collect();
    let beside = facts.shapes.values().chain(asked.bound().map(|(_, is)| is));
    let beside: BTreeSet<String> = beside.flat_map(|is| &is.beside).cloned().collect();
    asked.refuse_within(&out, &binds, read.clone(), (&names, beside.clone()))?;
    if !told {
        return Ok(Cow::Owned(out));
    }
    let held = binds.held(&out, own, read, &names, beside);
    if reads.is_empty() && held.is_empty() {
        return Ok(Cow::Owned(out));
    }
    let calls = calls.calls.iter().map(|(at, binds)| {
        let binds = binds.iter().map(|(id, is)| (id.clone(), fit(is)));
        (*at, binds.collect())
    });
    let calls: HashMap<_, Vec<_>> = calls.collect();
    let dumps = heirs.dumps.iter().map(|(at, is)| (at.clone(), fit(is)));
    let dumps = dumps.collect();
    let sites = Sites {
        reads: &reads,
        calls: &calls,
        heirs: &dumps,
        heir_facts: heirs,
        own,
        held,
        by_class: true,
    };
    let coded = |e: String| format!("{e} [E-TRANSPILE-EQUAL-UNCLEAR]");
    let needed = sites.needed(&mut out, &WORDS).map_err(coded)?;
    each_body(&mut out, own, &mut |scope, body, _| {
        body.walk(&mut Writer {
            sites: &sites,
            scope,
            needed: &needed,
        });
    });
    declare(&mut out, own, &needed, &WORDS).map_err(coded)?;
    Ok(Cow::Owned(out))
}

/// The site `e` compares values at, were it one.
fn compared(e: &Expr) -> Option<usize> {
    match e {
        Expr::Call { span, .. } => Some(span.start),
        Expr::Binary {
            op: BinaryOp::Eq | BinaryOp::NotEq,
            span,
            ..
        } => Some(span.start),
        _ => None,
    }
}

struct Writer<'a, 's> {
    sites: &'a Sites<'s, Dumped>,
    scope: Scope<'a>,
    needed: &'a HashSet<CarryId>,
}

impl Visit for Writer<'_, '_> {
    fn expr(&mut self, e: &mut Expr) {
        let is = compared(e).and_then(|at| self.sites.reads.get(&at));
        let told = is.map(|is| witness(is, &self.scope, self.needed, &WORDS));
        let told = told.filter(|w| !matches!(w, Expr::Bool(..)));
        if let (Expr::Binary { op, lhs, rhs, .. }, Some(told)) = (&mut *e, &told) {
            let gone = || Box::new(Expr::Null(MADE));
            let sides = [
                std::mem::replace(lhs, gone()),
                std::mem::replace(rhs, gone()),
            ];
            let differ = *op == BinaryOp::NotEq;
            let call = Expr::Call {
                callee: Box::new(Expr::Ident(EQUAL_HELPER.into(), MADE)),
                args: sides
                    .into_iter()
                    .map(|e| *e)
                    .chain([told.clone()])
                    .collect(),
                type_args: Vec::new(),
                span: MADE,
            };
            *e = match differ {
                true => Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(call),
                    span: MADE,
                },
                false => call,
            };
            return;
        }
        let (Expr::Call { args, span, .. } | Expr::ParentCall { args, span, .. }) = e else {
            return;
        };
        args.extend(told); // a native: what its values hold comes after its own arguments
        for (callee, is) in self.sites.calls.get(&span.start).into_iter().flatten() {
            if self.needed.contains(callee) {
                args.push(witness(is, &self.scope, self.needed, &WORDS));
            }
        }
    }
}
