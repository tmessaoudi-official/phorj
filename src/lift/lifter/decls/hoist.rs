//! DEC-397 — the function-scope hoist: PHP has FUNCTION scope, phorj has BLOCK scope.
//!
//! `src/lift/lifter/decls/statements.rs` emits a `VarDecl` at the site of a variable's first
//! assignment, so a variable first assigned inside a block is *declared* inside that block. The
//! reproducer, and the two errors it produced:
//!
//! ```php
//! function f(): int { if (true) { $b = 5; } $b = 7; return $b; }
//! ```
//! → `mutable var b = 5;` INSIDE the `if`, then `b = 7;` outside → `E-ASSIGN-UNKNOWN` +
//! `E-UNKNOWN-IDENT`.
//!
//! # Why this is much narrower than the ruled shape
//!
//! The ruling was "hoist the first assignment when its value is a literal". Measured against real PHP,
//! that is **unsound whenever the enclosing block is CONDITIONAL** — which is the common case:
//!
//! ```php
//! function f(bool $c): int { if ($c) { $b = 5; } return $b + 0; }
//! ```
//! `f(false)` prints **0** in PHP (reading an unassigned `$b` yields null + a warning, and `null + 0`
//! is `0`). A hoisted `mutable var b = 5;` makes it print **5**. [Verified against php-8.5.8:
//! `0|5`.] Worse, the hoist would make the file *compile* and be *wrong* — trading a loud
//! `E-UNKNOWN-IDENT` for a silent divergence that `tests/lift_roundtrip.rs` is built to catch.
//!
//! Reproducing PHP faithfully would need `T? b = null` plus an unwrap at every read, and the lifter
//! cannot infer `T` from untyped PHP locals (`mutable var b = null` is `E-INFER-NULL`). So the hoist is
//! restricted to blocks that **always execute**, and every other case is refused with a reason rather
//! than guessed (DEC-166).
//!
//! Always-executing, for this purpose: a bare `{ … }` block, the first clause of a `for`, and
//! `if (true) { … }` with no `elseif`/`else` — a literal-true condition, which is exactly the
//! reproducer's shape. The bodies of `while`/`for`/`foreach`/`try`/`catch`/`finally` and any
//! non-literal `if` are CONDITIONAL: `while` may run zero times, a `try` body may throw part-way through.
//! What counts is the way from the write to the block the two share: inside a loop, a `for` counter read
//! after its own loop is as safe as at the top of the function.
//!
//! An `if` with an `else` and a `try` write what every way through them writes (`definite`), so
//! `if ($c) { $b = 1; } else { $b = 2; } return $b;` hoists: any literal of the variable's type will do, since
//! each way to the read writes it first.

use super::super::super::ast as php;
use std::collections::{BTreeSet, HashMap};

mod definite;
mod walk;
use walk::sightings_in;

/// What the pre-scan decided for one function body.
pub(in crate::lift) struct HoistPlan {
    /// `(name, literal_initializer)` to declare at the top of the lifted body, in source order.
    pub(in crate::lift) hoists: Vec<(String, php::PhpExpr)>,
    /// Names that NEED hoisting for the output to compile but cannot be hoisted soundly, in source
    /// order. Each gets a `// CANNOT LIFT:` note — the draft still will not compile, which is
    /// in-contract for `phg lift`, but the reason is stated instead of left to `phg check`.
    pub(in crate::lift) blocked: Vec<String>,
}

/// One recorded sighting of a variable, in source order.
struct Sighting {
    /// A write whose right-hand side is a literal (the only kind that can be hoisted).
    literal_write: Option<php::PhpExpr>,
    /// What the written value is seen to be.
    kind: Option<Kind>,
    /// True when this sighting is a write of any shape.
    is_write: bool,
    /// True when it takes the value the variable holds: a read, or a write such as `$x .= …`.
    reads: bool,
    /// True for the end of a statement every way through which wrote the variable.
    joined: bool,
    /// The enclosing blocks, outermost first. Empty = the function body's own top level.
    path: Vec<Block>,
}

/// The type a right-hand side shows by itself.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Int,
    Float,
    Text,
    Bool,
    Null,
}

/// A block, and whether it always runs once the one around it does.
type Block = (usize, bool);

/// The function's own body among the numbers of its blocks.
const BODY: usize = usize::MAX;

/// Plan the hoists for `body`, given the names already bound as parameters.
///
/// A parameter is EXCLUDED: `declared` is already seeded with param names, so
/// `function f(int $b) { if (true) { $b = 5; } return $b; }` lifts correctly today, and hoisting it
/// would emit a second declaration — `E-SHADOW-LOCAL`, the very error DEC-397 says the lifter must not
/// produce.
pub(in crate::lift) fn plan(body: &[php::PhpStmt], params: &[String]) -> HoistPlan {
    let (sightings, order, blocked) = sightings_in(body, params);
    planned(&sightings, order, blocked)
}

/// [`plan`] from what the walk of the body found: the names in `order`, and what closures inside block.
fn planned(sightings: &Sightings, order: Vec<String>, mut blocked: Vec<String>) -> HoistPlan {
    let mut hoists = Vec::new();
    for name in order {
        let seen = &sightings[&name];
        let first = &seen[0];
        // A read before every write: PHP reads an unassigned variable, or, in a loop, what the turn before wrote.
        // No phorj shape reproduces the first, and nothing here tells them apart.
        if !first.is_write {
            if seen.iter().any(|s| s.is_write) {
                blocked.push(name);
            }
            continue;
        }
        match (
            reach(seen),
            seen.iter().find_map(|s| s.literal_write.as_ref()),
        ) {
            // One declaration has one type.
            (Reach::Function { .. }, Some(lit)) if one_type(seen) => {
                hoists.push((name, lit.clone()));
            }
            (Reach::Blocks | Reach::Function { read: false }, _) => {}
            _ => blocked.push(name),
        }
    }
    HoistPlan { hoists, blocked }
}

fn one_type(seen: &[Sighting]) -> bool {
    let mut kinds = seen.iter().filter_map(|s| s.kind);
    let first = kinds.next();
    kinds.all(|k| Some(k) == first)
}

/// How far a variable's writes reach the places that read it.
enum Reach {
    /// Each block that starts by writing the variable declares it for itself, and nothing outside reads it: two
    /// branches, or two `for ($i = 0; …)`, are two variables.
    Blocks,
    /// Used outside those blocks, always after a write: one variable, declared at the top.
    Function { read: bool },
    /// Read where PHP may find it unassigned.
    Beyond,
}

fn reach(seen: &[Sighting]) -> Reach {
    // A block's number names the way to it. `homes` holds the blocks that write the variable first,
    // `runs` and `joined` the outermost block each write runs in whenever that block does.
    let [mut homes, mut runs, mut joined] = [const { BTreeSet::new() }; 3];
    let (mut outside, mut read) = (false, false);
    for s in seen {
        let around = || std::iter::once(BODY).chain(s.path.iter().map(|(b, _)| *b));
        let always_in = s.path.iter().rfind(|(_, always)| !always);
        let always_in = always_in.map_or(BODY, |(b, _)| *b);
        if s.joined {
            joined.insert(always_in);
            continue;
        }
        if around().any(|b| homes.contains(&b)) {
            continue;
        }
        // Whether one of the writes always runs before control gets here.
        let after_a_block = around().any(|b| runs.contains(&b));
        let after_a_write = after_a_block || around().any(|b| joined.contains(&b));
        if s.reads {
            if !after_a_write {
                return Reach::Beyond;
            }
            read = true;
        }
        // A plain write after an `if` that wrote it too begins another variable.
        outside |= after_a_block || (after_a_write && s.reads);
        homes.insert(around().last().unwrap_or(BODY));
        runs.insert(always_in);
    }
    match outside {
        true => Reach::Function { read },
        false => Reach::Blocks,
    }
}

type Sightings = HashMap<String, Vec<Sighting>>;
