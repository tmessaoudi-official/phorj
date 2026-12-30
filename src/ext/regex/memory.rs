//! How much memory compiled patterns may take (DEC-884), so that a pattern built at run time cannot
//! exhaust it: that aborts the process.
//!
//! A compiled pattern holds the backtracking engine's own program, the parts that engine hands to the
//! linear one, the tables a search fills for each part, and the space for each part's groups. Each has a
//! limit here, and [`Cache`] keeps patterns compiled up to a limit on their sum.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::slice::from_ref;

use fancy_regex::internal::{analyze, AnalyzeContext, Info};
use fancy_regex::{Assertion, Expr, LookAround};

use super::engine::{Compiled, Engine};

/// The largest program the backtracking engine may compile a pattern into. At this size the refusal
/// costs about 80 ms and 50 MB. The program grows with the text, by [`TEXT_COST`] at most.
pub(super) const PROGRAM_LIMIT: usize = 500_000;

/// The most one character of a pattern adds to that program: `|` is two steps of 72 bytes, in a list
/// that may be half empty.
const TEXT_COST: usize = 300;

/// The most memory one part may take (the linear engine's own default), and all parts of a pattern
/// together. Each has a second program of about the same size, to match backward. The smaller the sum, the
/// sooner a pattern that is too large is refused: 1.7 s at most over ten shapes measured (2026-12-22).
const PART_LIMIT: usize = 10 << 20;
const PARTS_LIMIT: usize = 128 << 20;

/// The most one table may take (the linear engine's own default), and all tables of a pattern together.
/// A search that needs more drops what it kept, or goes on without a table.
pub(super) const TABLE: usize = 2 << 20;
const TABLES_LIMIT: usize = 256 << 20;

/// A table for matching forward and one for matching backward.
const TABLES_OF_A_PART: usize = 2;

/// The sizes tried for a part of a pattern. Most take the first. Few and far apart, since each try reads
/// the pattern again.
pub(super) const SIZES: [usize; 3] = [64 << 10, 512 << 10, PART_LIMIT];

/// The first size tried when each part is measured.
const LEAST_PART: usize = 4 << 10;

/// The most an engine takes to read `pattern`, whether it accepts it or not (measured over 70 shapes,
/// 2026-12-30): so many bytes for each of its bytes, twice that when a letter stands for its other case as
/// well, and a table of ranges for each class of Unicode characters.
pub(super) fn to_read(pattern: &str, engine: Engine) -> usize {
    let per_byte = match engine {
        Engine::Linear => 550,
        Engine::Backtracking => 750,
    };
    let flags = |group: &str| {
        group
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .any(|b| b == b'i')
    };
    let folds = pattern.split("(?").skip(1).any(flags);
    let pairs = pattern.as_bytes().windows(2);
    let class = |w: &&[u8]| w[0] == b'\\' && b"wWdDsSpP".contains(&w[1]);
    let (times, table) = if folds { (2, 50_000) } else { (1, 35_000) };
    let texts = pattern.len().saturating_mul(per_byte * times);
    texts.saturating_add(pairs.filter(class).count().saturating_mul(table))
}

/// The most the building of a pattern takes that reads in `reading` and whose parts may each compile to
/// one of `sizes`: two programs for each part, and as much again twice for the one that is being made.
pub(super) fn to_build(reading: usize, sizes: impl Iterator<Item = usize> + Clone) -> usize {
    let largest = sizes.clone().max().unwrap_or(0);
    let programs = sizes.fold(0usize, usize::saturating_add);
    let programs = programs.saturating_mul(2);
    reading.saturating_add(programs).saturating_add(4 * largest)
}

/// Whether `size` is enough for `part` alone.
fn is_enough(part: &str, size: usize) -> bool {
    let made = regex::RegexBuilder::new(part).size_limit(size).build();
    // What it does not take for another reason is refused by the build of the pattern.
    !matches!(made, Err(regex::Error::CompiledTooBig(_)))
}

/// The size of a part with `groups` groups that is compiled within `size`: measured to a seventh where the
/// groups would count for much.
pub(super) fn close_size(part: &str, size: usize, groups: usize) -> usize {
    if places(size, groups) <= CACHE_LIMIT / 4 {
        return size;
    }
    let doubled = std::iter::successors(Some(LEAST_PART), |n| Some(n * 2));
    let mut sizes = doubled.take_while(|n| *n < size);
    let found = sizes.find(|n| is_enough(part, *n)).unwrap_or(size);
    let mut closer = [5, 6, 7].into_iter().map(|n| found / 8 * n);
    closer.find(|n| is_enough(part, *n)).unwrap_or(found)
}

/// How many times a pattern holds a part, how much each may take, and the groups in it.
#[derive(Clone, Copy)]
pub(super) struct Part {
    pub copies: usize,
    pub size: usize,
    pub groups: usize,
}

/// The parts of a pattern: the text of each, the times the pattern holds it, and its groups.
#[derive(Default)]
pub(super) struct Parts {
    each: BTreeMap<String, (usize, usize)>,
    /// Whether the backtracking engine repeats something itself: it keeps a place to go back to for each round.
    pub repeats: bool,
}

impl Parts {
    /// What the backtracking engine hands over of `pattern`.
    pub fn of(pattern: &str) -> Parts {
        let mut found = Parts::default();
        // An error here comes back from the build, which reads the pattern the same way.
        if let Ok(tree) = Expr::parse_tree(pattern) {
            if let Ok(info) = analyze(&tree, AnalyzeContext::default()) {
                found.read(&info, false, 1);
            }
        }
        found
    }

    pub fn count(&self) -> usize {
        let copies = self.each.values().map(|(copies, _)| *copies);
        copies.fold(0, usize::saturating_add)
    }

    /// The parts when each takes `size`.
    pub fn all_of(&self, size: usize) -> Option<Vec<Part>> {
        self.by_size(|_, _| size)
    }

    /// The parts by the size of each. `None` when they need more than they may take together.
    pub fn measured(&self) -> Option<Vec<Part>> {
        // The least they take, before any is measured.
        self.by_size(|_, _| LEAST_PART)?;
        self.by_size(|part, groups| {
            // From 512 KB on, each size is twice the last one: a few of 10 MB would fill the limit.
            let above = std::iter::successors(Some(SIZES[1]), |n| Some(n * 2));
            let sizes = [LEAST_PART, SIZES[0]].into_iter().chain(above);
            let mut sizes = sizes.take_while(|n| *n < PART_LIMIT);
            let size = sizes.find(|n| is_enough(part, *n));
            close_size(part, size.unwrap_or(PART_LIMIT), groups)
        })
    }

    fn by_size(&self, size: impl Fn(&str, usize) -> usize) -> Option<Vec<Part>> {
        let mut left = PARTS_LIMIT;
        let each = self.each.iter().map(|(text, &(copies, groups))| {
            let size = size(text, groups);
            left = left.checked_sub(copies.checked_mul(size)?)?;
            Some(Part {
                copies,
                size,
                groups,
            })
        });
        each.collect()
    }

    /// Find the parts of `info`, which the program holds `copies` times. The engine hands over whole what
    /// needs no backtracking, unless a later piece does (`backed`: a retry of that one must come back into
    /// this one step by step).
    fn read(&mut self, info: &Info<'_>, backed: bool, copies: usize) {
        if !backed && !info.hard {
            return self.add(from_ref(info), copies);
        }
        match info.expr {
            Expr::Concat(_) => {
                let fixed = |i: &&Info<'_>| i.const_size && !i.hard;
                let before = info.children.iter().take_while(fixed).count();
                let (before, rest) = info.children.split_at(before);
                let after = rest.iter().rev();
                let after = after.take_while(|i| !i.hard && (i.const_size || !backed));
                let (middle, after) = rest.split_at(rest.len() - after.count());
                self.add(before, copies);
                self.each(middle, true, copies);
                self.add(after, copies);
            }
            Expr::Repeat { .. } => {
                self.repeats = true;
                self.each(&info.children, backed || info.hard, copies);
            }
            // Each alternative of a look-behind is one of its own.
            Expr::LookAround(_, LookAround::LookBehind | LookAround::LookBehindNeg) => {
                let inner = &info.children[0];
                match inner.expr {
                    Expr::Alt(_) => {
                        let branches = inner.children.iter();
                        branches.for_each(|i| self.behind(i, copies));
                    }
                    _ => self.behind(inner, copies),
                }
            }
            Expr::LookAround(..) | Expr::AtomicGroup(_) => {
                self.each(&info.children, false, copies);
            }
            _ if info.children.is_empty() => self.add(from_ref(info), copies),
            _ => self.each(&info.children, backed, copies),
        }
    }

    fn each(&mut self, infos: &[Info<'_>], backed: bool, copies: usize) {
        infos.iter().for_each(|i| self.read(i, backed, copies));
    }

    /// What a look-behind holds. One that needs backtracking and has no fixed length is compiled twice,
    /// beside a program that looks for where it starts.
    fn behind(&mut self, info: &Info<'_>, copies: usize) {
        match info.hard && !info.const_size {
            true => self.read(info, true, copies.saturating_mul(3)),
            false => self.read(info, false, copies),
        }
    }

    /// `infos` as one part. Plain text, and what needs backtracking, are steps of the engine's own program.
    fn add(&mut self, infos: &[Info<'_>], copies: usize) {
        if infos.iter().all(|i| i.hard || is_text(i.expr)) {
            return;
        }
        let mut text = String::new();
        for info in infos.iter().filter(|i| !i.hard && has_text(i.expr)) {
            info.expr.to_str(&mut text, 1);
        }
        let groups = infos.iter().map(|i| i.end_group() - i.start_group());
        let part = self.each.entry(text).or_insert((0, 0));
        part.0 = part.0.saturating_add(copies);
        part.1 = part.1.max(groups.sum::<usize>());
    }
}

/// The most one table of a pattern with `parts` parts may take, `wanted` at most.
pub(super) fn table(parts: usize, wanted: usize) -> usize {
    wanted.min(TABLES_LIMIT / TABLES_OF_A_PART / parts.max(1))
}

/// What a search keeps for `groups` groups: two positions for each at every step of the part, twice. (The
/// place of the match itself is not counted, nor that a part is measured with a small margin: they about
/// cancel.) A step takes at least [`STEP`] bytes of the program the size limits.
fn places(size: usize, groups: usize) -> usize {
    const STEP: usize = 32;
    let positions = (size / STEP).saturating_mul(4 * size_of::<usize>());
    positions.saturating_mul(groups)
}

/// What a compiled pattern may take.
#[derive(Clone, Copy)]
pub(super) struct Memory {
    /// Its programs.
    pub program: usize,
    /// What the searches fill and keep.
    pub search: usize,
}

/// The memory a pattern of `text` characters may take when each table takes at most `table`. `None` when
/// its groups would need more than the cache may hold.
pub(super) fn memory(parts: &[Part], table: usize, text: usize) -> Option<Memory> {
    let (mut groups, mut tables) = (0usize, 0usize);
    let mut program = text.saturating_mul(TEXT_COST);
    for part in parts {
        let places = places(part.size, part.groups).saturating_mul(part.copies);
        groups = groups.saturating_add(places);
        program = program.saturating_add(2 * (part.copies * part.size));
        tables = tables.saturating_add(part.copies.saturating_mul(TABLES_OF_A_PART * table));
    }
    let search = tables.saturating_add(groups);
    (groups <= CACHE_LIMIT).then_some(Memory { program, search })
}

/// What one search of `text` bytes may take when the backtracking engine repeats something itself, with `groups`
/// groups: the places it can go back to, at most [`STACK`], and what it must restore at each. (Measured over ten
/// shapes, 2026-12-30: up to 113 bytes for each byte.)
pub(super) fn stack(text: usize, groups: usize) -> usize {
    const STACK: usize = 1_000_000; // the engine's own limit
    let each = groups.saturating_mul(16).saturating_add(128);
    text.saturating_add(1).min(STACK).saturating_mul(each)
}

fn is_text(e: &Expr) -> bool {
    match e {
        Expr::Empty | Expr::Literal { .. } => true,
        Expr::Concat(es) => es.iter().all(is_text),
        _ => false,
    }
}

/// Whether [`Expr::to_str`] writes `e`: it panics on what the linear engine does not read.
fn has_text(e: &Expr) -> bool {
    match e {
        Expr::Assertion(a) => !matches!(a, Assertion::EndTextIgnoreTrailingNewlines { .. }),
        Expr::Empty | Expr::Any { .. } | Expr::Literal { .. } | Expr::Delegate { .. } => true,
        Expr::Concat(_) | Expr::Alt(_) | Expr::Group(_) | Expr::Repeat { .. } => {
            e.children_iter().all(has_text)
        }
        _ => false,
    }
}

/// The most memory the patterns of a thread that stay compiled may take together. One counts for half of it
/// at most: a program that goes back and forth between it and others keeps them all.
const CACHE_LIMIT: usize = 1 << 30;

/// The size of a table once the cache is a quarter full: more patterns stay compiled.
const SMALL_TABLE: usize = 128 << 10;

type Key = (Engine, String);

/// The patterns compiled so far, keyed by (engine, bare pattern): one pattern may legitimately be compiled
/// on BOTH engines in one program. Pure optimization.
#[derive(Default)]
pub(super) struct Cache {
    kept: Vec<(Key, Rc<Compiled>, usize)>,
    /// Where each one is in `kept`.
    places: HashMap<Key, usize>,
    /// The most memory they may take together.
    pub bytes: usize,
    /// How many were ever kept.
    pub made: usize,
}

impl Cache {
    pub fn get(&self, key: &Key) -> Option<Rc<Compiled>> {
        self.places.get(key).map(|i| self.kept[*i].1.clone())
    }

    pub fn table(&self) -> usize {
        match self.bytes < CACHE_LIMIT / 4 {
            true => TABLE,
            false => SMALL_TABLE,
        }
    }

    /// Keep `re`, which may take `bytes`. What must go for it is taken from anywhere: the oldest ones are
    /// the next ones used when a program goes through more patterns than fit, again and again.
    pub fn put(&mut self, key: Key, re: Rc<Compiled>, bytes: usize) {
        let bytes = bytes.min(CACHE_LIMIT / 2);
        while self.bytes + bytes > CACHE_LIMIT {
            // Spreads the count over the list (Knuth's multiplier); no value a program can see depends on it.
            let mixed = (self.made + self.kept.len()).wrapping_mul(2_654_435_769) >> 7;
            let (gone, _, freed) = self.kept.swap_remove(mixed % self.kept.len());
            self.bytes -= freed;
            let place = self.places.remove(&gone);
            if let Some((place, (moved, ..))) = place.and_then(|p| Some((p, self.kept.get(p)?))) {
                self.places.insert(moved.clone(), place);
            }
        }
        self.bytes += bytes;
        self.made += 1;
        self.places.insert(key.clone(), self.kept.len());
        self.kept.push((key, re, bytes));
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.kept.len()
    }
}
