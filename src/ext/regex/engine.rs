//! The two engines behind `Core.Regex` (DEC-461, REGEX-B) and the ONE query API the natives use.
//!
//! * [`Engine::Linear`] — `Regex.compile`: the `regex` crate, RE2-style, guaranteed linear-time,
//!   ReDoS-immune by construction. Its accepted syntax is exactly the *regular* subset PHP `preg_*`
//!   matches identically, so the byte-identity spine holds on every leg.
//! * [`Engine::Backtracking`] — `Regex.compileBacktracking`: `fancy-regex` (the 15th vetted
//!   dependency), PCRE-class syntax (look-around, back-references, atomic groups, possessive
//!   quantifiers) on a backtracking VM with a STEP BUDGET that raises a typed fault instead of
//!   hanging. It delegates the regular subset to `regex` (linear, no budget needed), so the two
//!   engines agree wherever both accept a pattern — and a catastrophic REGULAR pattern never trips
//!   the budget natively; the PHP leg's PCRE may (a disclosed, loud limitation).
//!
//! The linear engine REJECTS every PCRE-only construct up front (`reject::linear_unsupported`), and
//! BOTH engines reject the syntax the native engines and PCRE disagree on (`reject::pcre_divergent`): the crate
//! refuses most of them itself, but it silently read a possessive `a++` as `(a+)+` — `true` natively,
//! `false` under PCRE, with every leg exiting 0 (panel C2). The reject list is applied twice: at
//! compile time by the checker on a LITERAL pattern (`E-REGEX-UNSUPPORTED`), and at runtime here for a
//! dynamic one; the PHP twin `__phorj_regex_compile` ports the same scan, so a dynamic pattern faults on
//! every leg (`tests/differential.rs`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use fancy_regex::internal::{analyze, AnalyzeContext, Info};
use fancy_regex::{Expr, LookAround};

use super::reject::{linear_unsupported, pcre_divergent, RejectKind};

/// A refused pattern: the kind (for the checker's code + hint) and the fault text every leg raises.
#[derive(Debug)]
pub struct RegexError {
    pub kind: RejectKind,
    pub message: String,
}

impl From<RegexError> for String {
    fn from(e: RegexError) -> String {
        e.message
    }
}

/// Which engine compiled a `Regex` value — carried on the value's `engine` field.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Engine {
    Linear,
    Backtracking,
}

impl Engine {
    /// The value-field spelling (also the PHP twin's second constructor argument).
    pub fn name(self) -> &'static str {
        match self {
            Engine::Linear => "linear",
            Engine::Backtracking => "backtracking",
        }
    }
    pub fn from_name(s: &str) -> Option<Engine> {
        match s {
            "linear" => Some(Engine::Linear),
            "backtracking" => Some(Engine::Backtracking),
            _ => None,
        }
    }
}

/// The backtracking engine's step budget — `fancy-regex`'s `backtrack_limit`. The same order of
/// magnitude as PHP's default `pcre.backtrack_limit` (1 000 000), so a pattern that trips one tends to
/// trip the other; the PHP helper maps `PREG_BACKTRACK_LIMIT_ERROR` to the same fault text.
pub const STEP_BUDGET: usize = 1_000_000;

/// The typed fault a budget overrun raises (byte-identical on every leg — the PHP helper throws it).
pub const STEP_BUDGET_FAULT: &str =
    "regex step budget exceeded: the pattern backtracks catastrophically on this subject";

/// The largest program the backtracking engine may compile a pattern into, so a pattern built at run
/// time cannot exhaust the memory (that aborts the process). At this size the refusal costs about 80 ms
/// and 50 MB. The parts it hands to the linear engine are not counted here: [`part_limit`].
const PROGRAM_LIMIT: usize = 500_000;

/// The most memory one part handed to the linear engine may take (that engine's own default), and the
/// most all parts of a pattern may take together.
const PART_LIMIT: usize = 10 << 20;
const PARTS_LIMIT: usize = 512 << 20;

/// The size limit for each part of `pattern` the backtracking engine hands to the linear one, where all
/// may take `budget` together. With the whole [`PARTS_LIMIT`], up to 51 parts each get a [`PART_LIMIT`].
fn part_limit(pattern: &str, budget: usize) -> usize {
    // An error here comes back from the build, which reads the pattern the same way.
    let Ok(tree) = Expr::parse_tree(pattern) else {
        return PART_LIMIT;
    };
    let count = analyze(&tree, AnalyzeContext::default()).map_or(1, |info| parts(&info, false));
    (budget / count.max(1)).min(PART_LIMIT)
}

/// How many parts the backtracking engine makes of `info`. It hands over whole what needs no
/// backtracking, unless a later piece does (`backed`: a retry of that one must come back into this one
/// step by step); plain text it keeps.
fn parts(info: &Info<'_>, backed: bool) -> usize {
    let whole = |infos: &[Info<'_>]| usize::from(!infos.iter().all(|i| is_text(i.expr)));
    if !backed && !info.hard {
        return whole(std::slice::from_ref(info));
    }
    let each = |infos: &[Info<'_>], backed| infos.iter().map(|i| parts(i, backed)).sum();
    match info.expr {
        Expr::Concat(_) => {
            let fixed = |i: &&Info<'_>| i.const_size && !i.hard;
            let before = info.children.iter().take_while(fixed).count();
            let (before, rest) = info.children.split_at(before);
            let after = rest.iter().rev();
            let after = after.take_while(|i| !i.hard && (i.const_size || !backed));
            let (middle, after) = rest.split_at(rest.len() - after.count());
            whole(before) + each(middle, true) + whole(after)
        }
        Expr::Repeat { .. } => each(&info.children, backed || info.hard),
        // Each alternative of a look-behind is one of its own.
        Expr::LookAround(_, LookAround::LookBehind | LookAround::LookBehindNeg) => {
            let inner = &info.children[0];
            match inner.expr {
                Expr::Alt(_) => each(&inner.children, false),
                _ => parts(inner, false),
            }
        }
        Expr::LookAround(..) | Expr::AtomicGroup(_) => each(&info.children, false),
        _ if info.children.is_empty() => whole(std::slice::from_ref(info)),
        _ => each(&info.children, backed),
    }
}

fn is_text(e: &Expr) -> bool {
    match e {
        Expr::Empty | Expr::Literal { .. } => true,
        Expr::Concat(es) => es.iter().all(is_text),
        _ => false,
    }
}

/// A compiled pattern on either engine.
pub enum Compiled {
    Linear(::regex::Regex),
    Backtracking(fancy_regex::Regex),
}

/// One match's captures: the whole match plus every group by index (`None` = did not participate).
pub struct Caps {
    pub whole: (usize, usize),
    pub groups: Vec<Option<(usize, usize)>>,
}

/// The patterns compiled so far, keyed by (engine, bare pattern): one pattern may legitimately be
/// compiled on BOTH engines in one program. Pure optimization.
#[derive(Default)]
struct Cache {
    compiled: HashMap<(Engine, String), Rc<Compiled>>,
    /// The most memory they may take together.
    bytes: usize,
    /// How many were compiled for it since the program started.
    #[cfg(test)]
    made: usize,
}

/// The cache is emptied when the patterns in it may take more than this together. Twice what the largest
/// one counts for: a program that goes back and forth between it and others keeps them all.
const CACHE_LIMIT: usize = 2 * PARTS_LIMIT;

/// How many patterns the cache holds, the bytes they count for, and how many were ever compiled for it.
#[cfg(test)]
pub(super) fn cached() -> (usize, usize, usize) {
    CACHE.with(|c| {
        let c = c.borrow();
        (c.compiled.len(), c.bytes, c.made)
    })
}

/// The budgets a pattern is tried with, so that a small one counts as small in the cache.
const BUDGETS: [usize; 5] = [1 << 20, 16 << 20, 64 << 20, 256 << 20, PARTS_LIMIT];

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

/// Validate `pattern` for `engine` WITHOUT compiling into the cache — the checker's compile-time gate
/// for literal patterns. `Err` carries the kind and the fault text a runtime `compile` would raise.
pub fn validate(pattern: &str, engine: Engine) -> Result<(), RegexError> {
    build(pattern, engine, PARTS_LIMIT).map(|_| ())
}

/// Compile `pattern`, in at most `budget` bytes.
fn build(pattern: &str, engine: Engine, budget: usize) -> Result<Compiled, RegexError> {
    // BOTH engines first: syntax the native engines and PCRE disagree on can be byte-identical on no
    // constructor (round-4 panel R1–R3/R6–R7).
    if let Some(what) = pcre_divergent(pattern) {
        return Err(RegexError {
            kind: RejectKind::NotPortable,
            message: format!(
                "unsupported regex: {what} — the native engines and PCRE disagree on it, so no \
                 engine can match it byte-identically; rewrite the pattern portably \
                 (`phg explain E-REGEX-UNSUPPORTED`)"
            ),
        });
    }
    match engine {
        Engine::Linear => {
            if let Some(what) = linear_unsupported(pattern) {
                return Err(RegexError {
                    kind: RejectKind::LinearOnly,
                    message: format!(
                        "invalid or unsupported regex: {what} is not supported by the linear engine \
                         (use `Regex.compileBacktracking` for PCRE-class syntax)"
                    ),
                });
            }
            ::regex::RegexBuilder::new(pattern)
                .size_limit(budget.min(PART_LIMIT))
                .build()
                .map(Compiled::Linear)
                .map_err(|e| RegexError {
                    kind: RejectKind::Invalid,
                    message: format!("invalid or unsupported regex: {e}"),
                })
        }
        Engine::Backtracking => fancy_regex::RegexBuilder::new(pattern)
            .backtrack_limit(STEP_BUDGET)
            .max_prog_size(PROGRAM_LIMIT)
            .delegate_size_limit(part_limit(pattern, budget))
            .build()
            .map(Compiled::Backtracking)
            .map_err(|e| RegexError {
                kind: RejectKind::Invalid,
                message: format!("invalid regex: {}", build_err(&e)),
            }),
    }
}

/// Compile `pattern` on `engine`, memoized. Returns a clean fault on an invalid/unsupported pattern.
pub fn compiled(pattern: &str, engine: Engine) -> Result<Rc<Compiled>, String> {
    let key = (engine, pattern.to_string());
    if let Some(re) = CACHE.with(|c| c.borrow().compiled.get(&key).cloned()) {
        return Ok(re);
    }
    let [small @ .., largest] = &BUDGETS;
    let within = |bytes: &usize| Some((build(pattern, engine, *bytes).ok()?, *bytes));
    let (re, bytes) = match small.iter().find_map(within) {
        Some(found) => found,
        None => (build(pattern, engine, *largest)?, *largest),
    };
    let re = Rc::new(re);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.bytes.saturating_add(bytes) > CACHE_LIMIT {
            c.compiled.clear();
            c.bytes = 0;
        }
        c.bytes += bytes;
        c.compiled.insert(key, re.clone());
        #[cfg(test)]
        {
            c.made += 1;
        }
    });
    Ok(re)
}

/// The compile error's text. The size refusal gets its own: the crate's names a builder option.
fn build_err(e: &fancy_regex::Error) -> String {
    let too_large = match e {
        fancy_regex::Error::CompileError(c) => match &**c {
            fancy_regex::CompileError::PatternTooComplex => true,
            fancy_regex::CompileError::InnerError(part) => part.size_limit().is_some(),
            _ => false,
        },
        _ => false,
    };
    if too_large {
        "the pattern expands to too large a program; use fewer groups or smaller repeats"
            .to_string()
    } else {
        e.to_string()
    }
}

fn fancy_err(e: fancy_regex::Error) -> String {
    match e {
        fancy_regex::Error::RuntimeError(fancy_regex::RuntimeError::BacktrackLimitExceeded) => {
            STEP_BUDGET_FAULT.to_string()
        }
        other => format!("regex error: {other}"),
    }
}

impl Compiled {
    /// Every capture group's name by INDEX (groups 1..), `""` for an unnamed group — aligned with
    /// [`Caps::groups`], so a named-only view is a zip + filter (the natives' `findGroups` API).
    pub fn group_names(&self) -> Vec<String> {
        let all: Vec<Option<&str>> = match self {
            Compiled::Linear(re) => re.capture_names().collect(),
            Compiled::Backtracking(re) => re.capture_names().collect(),
        };
        all.into_iter()
            .skip(1)
            .map(|n| n.unwrap_or("").to_string())
            .collect()
    }

    pub fn is_match(&self, s: &str) -> Result<bool, String> {
        match self {
            Compiled::Linear(re) => Ok(re.is_match(s)),
            Compiled::Backtracking(re) => re.is_match(s).map_err(fancy_err),
        }
    }

    /// Every non-overlapping match with its captures, left to right.
    pub fn captures_all(&self, s: &str) -> Result<Vec<Caps>, String> {
        match self {
            Compiled::Linear(re) => Ok(re
                .captures_iter(s)
                .map(|c| Caps {
                    whole: c.get(0).map(|m| (m.start(), m.end())).unwrap_or((0, 0)),
                    groups: (1..c.len())
                        .map(|i| c.get(i).map(|m| (m.start(), m.end())))
                        .collect(),
                })
                .collect()),
            Compiled::Backtracking(re) => {
                let mut out = Vec::new();
                for c in re.captures_iter(s) {
                    let c = c.map_err(fancy_err)?;
                    out.push(Caps {
                        whole: c.get(0).map(|m| (m.start(), m.end())).unwrap_or((0, 0)),
                        groups: (1..c.len())
                            .map(|i| c.get(i).map(|m| (m.start(), m.end())))
                            .collect(),
                    });
                }
                Ok(out)
            }
        }
    }

    /// The first match's captures, if any.
    pub fn captures_first(&self, s: &str) -> Result<Option<Caps>, String> {
        match self {
            Compiled::Linear(re) => Ok(re.captures(s).map(|c| Caps {
                whole: c.get(0).map(|m| (m.start(), m.end())).unwrap_or((0, 0)),
                groups: (1..c.len())
                    .map(|i| c.get(i).map(|m| (m.start(), m.end())))
                    .collect(),
            })),
            Compiled::Backtracking(re) => Ok(re.captures(s).map_err(fancy_err)?.map(|c| Caps {
                whole: c.get(0).map(|m| (m.start(), m.end())).unwrap_or((0, 0)),
                groups: (1..c.len())
                    .map(|i| c.get(i).map(|m| (m.start(), m.end())))
                    .collect(),
            })),
        }
    }

    /// Every whole-match span, left to right.
    pub fn find_all(&self, s: &str) -> Result<Vec<(usize, usize)>, String> {
        match self {
            Compiled::Linear(re) => Ok(re.find_iter(s).map(|m| (m.start(), m.end())).collect()),
            Compiled::Backtracking(re) => re
                .find_iter(s)
                .map(|m| m.map(|m| (m.start(), m.end())).map_err(fancy_err))
                .collect(),
        }
    }

    /// The first whole-match span, if any.
    pub fn find(&self, s: &str) -> Result<Option<(usize, usize)>, String> {
        match self {
            Compiled::Linear(re) => Ok(re.find(s).map(|m| (m.start(), m.end()))),
            Compiled::Backtracking(re) => {
                Ok(re.find(s).map_err(fancy_err)?.map(|m| (m.start(), m.end())))
            }
        }
    }

    /// Split `s` on every match — the pieces BETWEEN matches (empty pieces included), assembled here
    /// so both engines share one definition (the `regex` crate's `split` semantics).
    pub fn split(&self, s: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        let mut last = 0;
        for (start, end) in self.find_all(s)? {
            out.push(s[last..start].to_string());
            last = end;
        }
        out.push(s[last..].to_string());
        Ok(out)
    }
}
