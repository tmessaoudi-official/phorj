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

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::memory::{self, Memory, Part, Parts};
use super::reject::{linear_unsupported, pcre_divergent, RejectKind};
use crate::value::alloc;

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

/// A pattern compiled by either engine.
enum Matcher {
    Linear(::regex::Regex),
    Backtracking(fancy_regex::Regex),
}

/// A compiled pattern.
pub struct Compiled {
    matcher: Matcher,
    /// What its searches may keep, asked for at the first one: it is not there when the pattern is made.
    tables: Cell<usize>,
    /// The groups of a pattern whose searches take a stack besides.
    repeats: Option<usize>,
}

/// One match's captures: the whole match plus every group by index (`None` = did not participate).
pub struct Caps {
    pub whole: (usize, usize),
    pub groups: Vec<Option<(usize, usize)>>,
}

impl Caps {
    /// One more match of `out`, or the fault when there is no memory for it.
    fn keep(self, out: &mut Vec<Caps>) -> Result<(), String> {
        const BLOCK: usize = 16; // what the allocator takes for each block
        alloc::admit::<u8>(std::mem::size_of_val(self.groups.as_slice()) + BLOCK)?;
        alloc::push(out, self)
    }
}

thread_local! {
    pub(super) static CACHE: RefCell<memory::Cache> = RefCell::default();
}

/// Validate `pattern` for `engine` WITHOUT compiling into the cache — the checker's compile-time gate
/// for literal patterns. `Err` carries the kind and the fault text a runtime `compile` would raise.
pub fn validate(pattern: &str, engine: Engine) -> Result<(), RegexError> {
    build(pattern, engine, memory::TABLE).map(|_| ())
}

/// Room for what the scan of `pattern` keeps: what is open around it and the names of the groups.
pub(super) fn scan_room(pattern: &str) -> Result<(), String> {
    alloc::admit::<[u8; 40]>(pattern.len())
}

/// Compile `pattern`, with at most `table` bytes for each table a search fills, and say how much memory
/// it may take.
fn build(pattern: &str, engine: Engine, table: usize) -> Result<(Compiled, usize), RegexError> {
    let scan = scan_room(pattern);
    if scan.is_ok() {
        refuse(pattern, engine)?;
    }
    let made = scan.and_then(|()| match engine {
        Engine::Linear => linear(pattern, table),
        Engine::Backtracking => backtracking(pattern, table),
    });
    let made = made.and_then(|(matcher, bytes, repeats)| {
        let bytes = bytes.ok_or(TOO_MANY_GROUPS)?;
        let tables = Cell::new(bytes.search);
        let re = Compiled {
            matcher,
            tables,
            repeats,
        };
        Ok((re, bytes.program.saturating_add(bytes.search)))
    });
    made.map_err(|message| RegexError {
        kind: RejectKind::Invalid,
        message,
    })
}

#[cfg(test)]
thread_local! {
    /// How often a pattern was handed to an engine.
    pub(super) static TRIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The memory is `None` for a pattern with too many groups; last, [`Compiled::repeats`].
type Made = (Matcher, Option<Memory>, Option<usize>);

fn linear(pattern: &str, table: usize) -> Result<Made, String> {
    let reading = memory::to_read(pattern, Engine::Linear);
    let mut refused = String::new();
    for size in memory::SIZES {
        #[cfg(test)]
        TRIED.set(TRIED.get() + 1);
        alloc::admit::<u8>(memory::to_build(reading, [size].into_iter()))?;
        let mut builder = ::regex::RegexBuilder::new(pattern);
        match builder.size_limit(size).dfa_size_limit(table).build() {
            Ok(re) => {
                let groups = re.captures_len() - 1;
                let part = Part {
                    copies: 1,
                    size: memory::close_size(pattern, size, groups),
                    groups,
                };
                let bytes = memory::memory(&[part], table, pattern.len());
                return Ok((Matcher::Linear(re), bytes, None));
            }
            Err(e) => {
                refused = format!("invalid or unsupported regex: {e}");
                if !matches!(e, ::regex::Error::CompiledTooBig(_)) {
                    break;
                }
            }
        }
    }
    Err(refused)
}

fn backtracking(pattern: &str, table: usize) -> Result<Made, String> {
    let reading = memory::to_read(pattern, Engine::Backtracking);
    alloc::admit::<u8>(reading)?;
    let parts = Parts::of(pattern);
    let table = memory::table(parts.count(), table);
    let repeats = parts.repeats;
    let room = |parts: &[Part]| {
        let each = |p: &Part| std::iter::repeat_n(p.size, p.copies);
        alloc::admit::<u8>(memory::to_build(reading, parts.iter().flat_map(each)))
    };
    let build = |most: usize| {
        #[cfg(test)]
        TRIED.set(TRIED.get() + 1);
        fancy_regex::RegexBuilder::new(pattern)
            .backtrack_limit(STEP_BUDGET)
            .max_prog_size(memory::PROGRAM_LIMIT)
            .delegate_size_limit(most)
            .delegate_dfa_size_limit(table)
            .build()
            .map_err(|e| build_err(&e))
    };
    let made = |re: fancy_regex::Regex, parts: Vec<Part>| {
        let repeats = repeats.then(|| re.captures_len() - 1);
        let bytes = memory::memory(&parts, table, pattern.len());
        Ok((Matcher::Backtracking(re), bytes, repeats))
    };
    // Small first: only the parts of a pattern that needs more are measured.
    let [small @ .., largest] = memory::SIZES;
    for size in small {
        let Some(parts) = parts.all_of(size) else {
            break;
        };
        room(&parts)?;
        match build(size) {
            Ok(re) => match made(re, parts)? {
                (_, None, _) => break,
                made => return Ok(made),
            },
            Err((false, text)) => return Err(format!("invalid regex: {text}")),
            Err((true, _)) => {}
        }
    }
    // Each part is built alone to measure it.
    alloc::admit::<u8>(memory::to_build(reading, [largest].into_iter()))?;
    let Some(parts) = parts.measured() else {
        return Err(format!("invalid regex: {TOO_LARGE}"));
    };
    room(&parts)?;
    match build(largest) {
        Ok(re) => made(re, parts),
        Err((_, text)) => Err(format!("invalid regex: {text}")),
    }
}

const TOO_LARGE: &str =
    "the pattern expands to too large a program; use fewer groups or smaller repeats";

const TOO_MANY_GROUPS: &str =
    "invalid regex: the pattern has too many groups for its size; use fewer groups or smaller repeats";

/// The constructs `engine` does not take.
fn refuse(pattern: &str, engine: Engine) -> Result<(), RegexError> {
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
    if engine == Engine::Linear {
        if let Some(what) = linear_unsupported(pattern) {
            return Err(RegexError {
                kind: RejectKind::LinearOnly,
                message: format!(
                    "invalid or unsupported regex: {what} is not supported by the linear engine \
                     (use `Regex.compileBacktracking` for PCRE-class syntax)"
                ),
            });
        }
    }
    Ok(())
}

/// Compile `pattern` on `engine`, memoized. Returns a clean fault on an invalid/unsupported pattern.
pub fn compiled(pattern: &str, engine: Engine) -> Result<Rc<Compiled>, String> {
    alloc::admit::<u8>(pattern.len())?;
    let key = (engine, pattern.to_string());
    let (kept, table) = CACHE.with(|c| (c.borrow().get(&key), c.borrow().table()));
    if let Some(re) = kept {
        return Ok(re);
    }
    let (re, bytes) = build(pattern, engine, table)?;
    let re = Rc::new(re);
    CACHE.with(|c| c.borrow_mut().put(key, re.clone(), bytes));
    Ok(re)
}

/// Whether the pattern is too large, and the compile error's text. The size refusal gets its own: the
/// crate's names a builder option.
fn build_err(e: &fancy_regex::Error) -> (bool, String) {
    let too_large = match e {
        fancy_regex::Error::CompileError(c) => match &**c {
            fancy_regex::CompileError::PatternTooComplex
            | fancy_regex::CompileError::DfaBuildError(..) => true,
            fancy_regex::CompileError::InnerError(part) => part.size_limit().is_some(),
            _ => false,
        },
        _ => false,
    };
    let text = if too_large {
        TOO_LARGE.to_string()
    } else {
        e.to_string()
    };
    (too_large, text)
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
        let all: Vec<Option<&str>> = match &self.matcher {
            Matcher::Linear(re) => re.capture_names().collect(),
            Matcher::Backtracking(re) => re.capture_names().collect(),
        };
        all.into_iter()
            .skip(1)
            .map(|n| n.unwrap_or("").to_string())
            .collect()
    }

    /// Ask for what a search of `s` takes.
    fn room(&self, s: &str) -> Result<(), String> {
        let stack = self
            .repeats
            .map_or(0, |groups| memory::stack(s.len(), groups));
        let tables = self.tables.get();
        if tables + stack > 0 {
            alloc::admit::<u8>(tables.saturating_add(stack))?;
            self.tables.set(0);
        }
        Ok(())
    }

    pub fn is_match(&self, s: &str) -> Result<bool, String> {
        self.room(s)?;
        match &self.matcher {
            Matcher::Linear(re) => Ok(re.is_match(s)),
            Matcher::Backtracking(re) => re.is_match(s).map_err(fancy_err),
        }
    }

    /// Every non-overlapping match with its captures, left to right.
    pub fn captures_all(&self, s: &str) -> Result<Vec<Caps>, String> {
        self.room(s)?;
        match &self.matcher {
            Matcher::Linear(re) => {
                let mut out = Vec::new();
                for c in re.captures_iter(s) {
                    let caps = Caps {
                        whole: c.get(0).map(|m| (m.start(), m.end())).unwrap_or((0, 0)),
                        groups: (1..c.len())
                            .map(|i| c.get(i).map(|m| (m.start(), m.end())))
                            .collect(),
                    };
                    caps.keep(&mut out)?;
                }
                Ok(out)
            }
            Matcher::Backtracking(re) => {
                let mut out = Vec::new();
                for c in re.captures_iter(s) {
                    let c = c.map_err(fancy_err)?;
                    let caps = Caps {
                        whole: c.get(0).map(|m| (m.start(), m.end())).unwrap_or((0, 0)),
                        groups: (1..c.len())
                            .map(|i| c.get(i).map(|m| (m.start(), m.end())))
                            .collect(),
                    };
                    caps.keep(&mut out)?;
                }
                Ok(out)
            }
        }
    }

    /// The first match's captures, if any.
    pub fn captures_first(&self, s: &str) -> Result<Option<Caps>, String> {
        self.room(s)?;
        match &self.matcher {
            Matcher::Linear(re) => Ok(re.captures(s).map(|c| Caps {
                whole: c.get(0).map(|m| (m.start(), m.end())).unwrap_or((0, 0)),
                groups: (1..c.len())
                    .map(|i| c.get(i).map(|m| (m.start(), m.end())))
                    .collect(),
            })),
            Matcher::Backtracking(re) => Ok(re.captures(s).map_err(fancy_err)?.map(|c| Caps {
                whole: c.get(0).map(|m| (m.start(), m.end())).unwrap_or((0, 0)),
                groups: (1..c.len())
                    .map(|i| c.get(i).map(|m| (m.start(), m.end())))
                    .collect(),
            })),
        }
    }

    /// Every whole-match span, left to right.
    pub fn find_all(&self, s: &str) -> Result<Vec<(usize, usize)>, String> {
        self.room(s)?;
        match &self.matcher {
            Matcher::Linear(re) => {
                let mut out = Vec::new();
                for m in re.find_iter(s) {
                    alloc::push(&mut out, (m.start(), m.end()))?;
                }
                Ok(out)
            }
            Matcher::Backtracking(re) => {
                let mut out = Vec::new();
                for m in re.find_iter(s) {
                    let m = m.map_err(fancy_err)?;
                    alloc::push(&mut out, (m.start(), m.end()))?;
                }
                Ok(out)
            }
        }
    }

    /// The first whole-match span, if any.
    pub fn find(&self, s: &str) -> Result<Option<(usize, usize)>, String> {
        self.room(s)?;
        match &self.matcher {
            Matcher::Linear(re) => Ok(re.find(s).map(|m| (m.start(), m.end()))),
            Matcher::Backtracking(re) => {
                Ok(re.find(s).map_err(fancy_err)?.map(|m| (m.start(), m.end())))
            }
        }
    }

    /// Split `s` on every match — the pieces BETWEEN matches (empty pieces included), assembled here
    /// so both engines share one definition (the `regex` crate's `split` semantics).
    pub fn split<'s>(&self, s: &'s str) -> Result<Vec<&'s str>, String> {
        let hits = self.find_all(s)?;
        let mut out = alloc::vec(hits.len() + 1)?;
        let mut last = 0;
        for (start, end) in hits {
            out.push(&s[last..start]);
            last = end;
        }
        out.push(&s[last..]);
        Ok(out)
    }
}
