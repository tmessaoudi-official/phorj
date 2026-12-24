//! DEC-531 (scout row 5k): PHP locals and parameters named with a phorj reserved word, or with the name of a
//! function of its package, which a phorj binding may not share (`E-SHADOW-FN`).
//!
//! PHP lets `$type`, `$new`, `$match` or `$class` name a variable; phorj reserves those words. A
//! local or a plain parameter is private to its function, so it is renamed with a `Value` suffix
//! (`$type` → `typeValue`) BEFORE lifting, across the whole function body including closures — a closure
//! capturing `$type` must see the same new name. Members keep their names: the parser accepts a
//! reserved word in member position, so a promoted `$type` stays the field `type`.
//!
//! Two refusals, both by name, never a guess:
//! * `typeValue` already taken in the same function. Choosing another spelling instead would mean
//!   a named argument `type:` (renamed `typeValue:`) could bind the OTHER parameter, silently.
//!
//! Why `Value` and not `_`: `E-NAME-CASE` rejects any `_` in a value name, so `type_` never checked
//! (DEC-531 as amended, 2026-09-24).
//! * a promoted reserved-word parameter READ in its constructor body — the body would need a local
//!   phorj cannot name; `$this->type` reads the same value.
//!
//! Named arguments follow their parameter: on `new X(…)` they name a constructor parameter, which
//! for a reserved word can only be a promoted one (a plain one is refused above), so they keep the
//! name; on any other call they get the `Value` suffix. A mismatch fails `phg check` loudly, never silently.
//!
//! The walks are total over the PHP AST (Invariant 3's rule applied here: no `_` arm), so a new
//! variant cannot be skipped without a compile error.
//!
//! The same pass then copies every parameter the body REASSIGNS into a mutable local (row 4q,
//! DEC-548 — see `copies`), after the rename, so a reserved-word parameter copies as `typeValueLocal`,
//! and makes a `foreach` or `catch` variable that repeats or outlives another a name of its own
//! (`binders`), before the copies, which see what the block then assigns.

use std::collections::{BTreeMap, BTreeSet};

use crate::lift::ast as php;
use crate::tokenizer::is_reserved_word;

mod binders;
mod copies;
mod reads;
mod walk;
use walk::{walk_params, walk_stmts};

/// What a visited name is: a variable (renamed through the scope's map) or a named argument of a
/// non-`new` call (renamed by the word alone — its parameter's scope is not this one).
#[derive(Clone, Copy, PartialEq)]
enum Site {
    Var,
    /// A variable being assigned — a reassigned PARAMETER is copied (row 4q, DEC-548).
    Write,
    NamedArg,
    /// A closure body starts / ends (the name is a placeholder): its writes are its own locals'.
    ClosureIn,
    ClosureOut,
}

type Sites<'a> = dyn FnMut(&mut String, Site) + 'a;

/// The suffix a reserved-word local gets (`$type` → `typeValue`).
const SUFFIX: &str = "Value";

/// Names a variable of the draft cannot have: phorj's reserved words, the package's functions (`E-SHADOW-FN`), those
/// its enum methods become included, and inside such a method the enum it is given.
#[derive(Clone)]
struct Taken(BTreeSet<String>);

impl Taken {
    fn has(&self, name: &str) -> bool {
        is_reserved_word(name) || self.0.contains(name)
    }
}

/// A copy of `prog` with every local and parameter whose name is taken renamed.
pub(in crate::lift) fn rename(prog: &php::PhpProgram) -> Result<php::PhpProgram, String> {
    let mut prog = prog.clone();
    let taken = Taken(super::project_names::functions_of(&prog.namespace));
    let mut top: Vec<&mut php::PhpStmt> = Vec::new();
    for item in &mut prog.items {
        match item {
            php::PhpItem::Function(f) => {
                scope(&f.name, &mut f.params, &mut f.body, false, &taken)?;
            }
            php::PhpItem::Class(c) => {
                let class = c.name.clone();
                for m in &mut c.members {
                    match m {
                        php::PhpMember::Method(m) => method(&class, m, &taken)?,
                        php::PhpMember::Prop { .. } | php::PhpMember::Const { .. } => {}
                    }
                }
            }
            php::PhpItem::Enum(e) => {
                let class = e.name.clone();
                let mut inside = taken.clone();
                inside.0.insert(super::enums::receiver_name(&class));
                for m in &mut e.methods {
                    method(&class, m, &inside)?;
                }
            }
            php::PhpItem::Interface(i) => {
                let class = i.name.clone();
                for m in &mut i.methods {
                    method(&class, m, &taken)?;
                }
            }
            php::PhpItem::Stmt(s) => top.push(s),
        }
    }
    // The file's top-level statements share ONE synthesized `main`, so they share one scope.
    let mut body: Vec<php::PhpStmt> = top.iter().map(|s| (**s).clone()).collect();
    scope("main", &mut [], &mut body, false, &taken)?;
    for (slot, new) in top.into_iter().zip(body) {
        *slot = new;
    }
    Ok(prog)
}

fn method(class: &str, m: &mut php::PhpMethod, taken: &Taken) -> Result<(), String> {
    let name = format!("{class}::{}", m.name);
    let mut empty = Vec::new();
    let body = m.body.as_mut().unwrap_or(&mut empty);
    scope(&name, &mut m.params, body, m.name == "__construct", taken)
}

/// Rename the variables with a taken name of ONE function scope (params + body, closures included).
fn scope(
    fname: &str,
    params: &mut [php::PhpParam],
    body: &mut Vec<php::PhpStmt>,
    ctor: bool,
    taken: &Taken,
) -> Result<(), String> {
    // Promoted constructor parameters are FIELDS: they keep their name.
    let promoted: BTreeSet<String> = params
        .iter()
        .filter(|p| ctor && p.promotion.is_some())
        .map(|p| p.name.clone())
        .collect();
    let mut seen = BTreeSet::new();
    for p in params.iter_mut().filter(|p| !promoted.contains(&p.name)) {
        seen.insert(p.name.clone());
    }
    let mut collect = |n: &mut String, site: Site| {
        if matches!(site, Site::Var | Site::Write) {
            seen.insert(n.clone());
        }
    };
    walk_params(params, &mut collect);
    walk_stmts(body, &mut collect);
    if let Some(n) = promoted
        .iter()
        .find(|n| is_reserved_word(n) && seen.contains(*n))
    {
        return Err(format!(
            "lift: promoted parameter `${n}` of `{fname}` is a phorj reserved word, so it lifts as the \
             field `{n}` — but the constructor body reads `${n}`, a local phorj cannot name; read \
             `$this->{n}` there instead"
        ));
    }
    let mut map = BTreeMap::new();
    let ours = |n: &&String| *n != "this" && !promoted.contains(*n);
    for n in seen.iter().filter(|n| taken.has(n)).filter(ours) {
        let to = format!("{n}{SUFFIX}");
        if seen.contains(&to) {
            return Err(format!(
                "lift: `${n}` in `{fname}` has the name of a phorj reserved word or of a function, and its renaming `${to}` is \
                 already taken — rename one of them in the PHP source"
            ));
        }
        map.insert(n.clone(), to);
    }
    let mut apply = |n: &mut String, site: Site| match site {
        Site::Var | Site::Write => {
            if let Some(to) = map.get(n.as_str()) {
                *n = to.clone();
            }
        }
        Site::NamedArg => {
            if taken.has(n) {
                n.push_str(SUFFIX);
            }
        }
        Site::ClosureIn | Site::ClosureOut => {}
    };
    for p in params.iter_mut().filter(|p| !promoted.contains(&p.name)) {
        apply(&mut p.name, Site::Var);
    }
    walk_params(params, &mut apply);
    walk_stmts(body, &mut apply);
    copy_reassigned(params, &[], body);
    Ok(())
}

/// A block closure's body, given a copy of each parameter and each by-value capture it writes.
pub(in crate::lift) fn copy_closure_writes(
    params: &[php::PhpParam],
    captured: &[String],
    body: &mut Vec<php::PhpStmt>,
) {
    copy_reassigned(params, captured, body);
}

/// Row 4q, DEC-548: copy every parameter and every `captured` name the body writes — see `copies`.
fn copy_reassigned(params: &[php::PhpParam], captured: &[String], body: &mut Vec<php::PhpStmt>) {
    let names: Vec<String> = params
        .iter()
        .map(|p| p.name.clone())
        .chain(captured.iter().cloned())
        .collect();
    binders::separate(&names, body);
    let (mut seen, mut written): (BTreeSet<String>, _) =
        (names.iter().cloned().collect(), BTreeSet::new());
    // A write inside a closure is to the closure's own local — PHP captures by value.
    let mut depth = 0usize;
    walk_stmts(body, &mut |n: &mut String, site: Site| match site {
        Site::ClosureIn => depth += 1,
        Site::ClosureOut => depth -= 1,
        Site::Write if depth == 0 => {
            written.insert(n.clone());
            seen.insert(n.clone());
        }
        Site::Var | Site::Write => {
            seen.insert(n.clone());
        }
        Site::NamedArg => {}
    });
    let copies = copies::plan(&names, &written, &seen);
    if copies.is_empty() {
        return;
    }
    let map: BTreeMap<String, String> = copies.iter().cloned().collect();
    walk_stmts(body, &mut |n: &mut String, site: Site| {
        if matches!(site, Site::Var | Site::Write) {
            if let Some(to) = map.get(n.as_str()) {
                *n = to.clone();
            }
        }
    });
    copies::prepend(body, params, &copies);
}
