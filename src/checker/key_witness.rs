//! What a map's keys are, written into the program the PHP leg emits (GENERIC-STRING-KEY-INT-PHP).
//!
//! [`KeyFacts`] holds what the checker knows at every site. This pass, run by the transpiler alone,
//! spells it where PHP lost it: `Map.keys(m)` and `Map.entries(m)` take a second argument, `"s"` for
//! string keys and `"b"` for bool ones, and a two-binding `for` starts by turning its key back. Inside
//! `f<K>` the caller says it (`carry_thread`), when some call binds `K` to `string` or `bool`.

use super::carry_thread::{declare, each_body, Carried, Scope, Sites, Words, MADE};
use super::heir_bounds::HeirFacts;
use super::key_carry::{CarryId, KeyFacts, KeyShape};
use super::rewrite_pipe::walk::Visit;
use crate::ast::{Expr, Program, Stmt, StrPart};
use std::borrow::Cow;
use std::collections::HashSet;

/// The parameter or field that says what the keys of a type parameter are: this and its name.
pub const KEY_PREFIX: &str = "__phorj_key_";
/// The PHP helper that turns one key back; the pass writes it as a plain call.
pub const KEY_HELPER: &str = "__phorj_key";

const WORDS: Words = Words {
    prefix: KEY_PREFIX,
    split: "transpile error: one map is checked with two different key types, so what its \
            keys are in PHP cannot be chosen",
    lost: "PHP does not keep the kind of a map's key",
};

impl Carried for KeyShape {
    fn told(&self) -> bool {
        matches!(self, KeyShape::Str | KeyShape::Bool)
    }

    fn split(&self) -> bool {
        *self == KeyShape::Conflict
    }

    fn unknown(&self) -> bool {
        *self == KeyShape::Unknown
    }

    fn params(&self) -> &[String] {
        match self {
            KeyShape::Param(p) => std::slice::from_ref(p),
            KeyShape::Unknown
            | KeyShape::Same
            | KeyShape::Str
            | KeyShape::Bool
            | KeyShape::Conflict => &[],
        }
    }
}

/// `program` as the PHP leg emits it. `Err` for what no PHP can be written for.
pub fn thread_key_witnesses<'a>(
    program: Cow<'a, Program>,
    facts: &KeyFacts,
    heirs: &HeirFacts,
) -> Result<Cow<'a, Program>, String> {
    let sites = Sites {
        reads: &facts.reads,
        calls: &facts.calls,
        heirs: &heirs.keys,
        heir_facts: heirs,
        own: facts,
        held: Vec::new(),
        by_class: false,
    };
    if sites.idle() {
        return Ok(program);
    }
    let mut out = program.into_owned();
    let needed = sites.needed(&mut out, &WORDS)?;
    each_body(&mut out, facts, &mut |scope, body, _| {
        body.walk(&mut Writer {
            facts,
            scope,
            needed: &needed,
        });
    });
    declare(&mut out, facts, &needed, &WORDS)?;
    Ok(Cow::Owned(out))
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
            KeyShape::Param(p) => self.scope.holder(p, self.needed, &WORDS),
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
