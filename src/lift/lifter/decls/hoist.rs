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
use std::collections::HashMap;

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
    /// True when this sighting is a write of any shape.
    is_write: bool,
    /// True when it takes the value the variable holds: a read, or a write such as `$x .= …`.
    reads: bool,
    /// True for the end of a statement every way through which wrote the variable.
    joined: bool,
    /// The enclosing blocks, outermost first. Empty = the function body's own top level.
    path: Vec<Block>,
}

/// A block, and whether it always runs once the one around it does.
type Block = (usize, bool);

/// Plan the hoists for `body`, given the names already bound as parameters.
///
/// A parameter is EXCLUDED: `declared` is already seeded with param names, so
/// `function f(int $b) { if (true) { $b = 5; } return $b; }` lifts correctly today, and hoisting it
/// would emit a second declaration — `E-SHADOW-LOCAL`, the very error DEC-397 says the lifter must not
/// produce.
pub(in crate::lift) fn plan(body: &[php::PhpStmt], params: &[String]) -> HoistPlan {
    let (sightings, order, mut blocked) = sightings_in(body, params);
    let mut hoists = Vec::new();
    for name in order {
        let seen = &sightings[&name];
        let first = &seen[0];
        // Only a variable whose FIRST sighting is a write needs anything: if a READ comes first, PHP is
        // reading an unassigned variable and no phorj shape reproduces that.
        if !first.is_write {
            continue;
        }
        match (
            reach(seen),
            seen.iter().find_map(|s| s.literal_write.as_ref()),
        ) {
            (Reach::Function { .. }, Some(lit)) => hoists.push((name, lit.clone())),
            (Reach::Blocks | Reach::Function { read: false }, _) => {}
            _ => blocked.push(name),
        }
    }
    HoistPlan { hoists, blocked }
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
    let (mut homes, mut joined): (Vec<&[Block]>, Vec<&[Block]>) = (Vec::new(), Vec::new());
    let (mut outside, mut read) = (false, false);
    for (i, s) in seen.iter().enumerate() {
        if s.joined {
            joined.push(&s.path);
            continue;
        }
        if homes.iter().any(|h| s.path.starts_with(h)) {
            continue;
        }
        // Whether one of the writes always runs before control gets here.
        let runs_before = |h: &&[Block]| {
            let shared = h.iter().zip(&s.path).take_while(|(a, b)| a == b).count();
            h[shared..].iter().all(|(_, always)| *always)
        };
        let after_a_block = homes.iter().any(runs_before);
        let after_a_write = after_a_block || joined.iter().any(runs_before);
        if s.reads && i > 0 {
            if !after_a_write {
                return Reach::Beyond;
            }
            read = true;
        }
        // A plain write after an `if` that wrote it too begins another variable.
        outside |= after_a_block || (after_a_write && s.reads);
        homes.push(&s.path);
    }
    match outside {
        true => Reach::Function { read },
        false => Reach::Blocks,
    }
}

type Sightings = HashMap<String, Vec<Sighting>>;
