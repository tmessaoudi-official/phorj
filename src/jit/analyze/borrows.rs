//! Who a borrowed handle belongs to. `T b = a;` copies `a`'s word: `b` names the same storage, which `a`
//! alone frees, writes in place and hands on. So nothing may do that to `a` while `b` is alive, and the
//! same holds for a string read out of an object's field. The VM copies on write; the compiled code does
//! not, so a function where it could matter stays on the VM.
//!
//! A cell is what one op pushed at one depth; where two paths meet, the cells they left at a depth are
//! one. What a cell may borrow from is gathered over the whole walk and never forgotten; the places that
//! end a value are kept with the cells alive there, and judged once the walk is done. A local set twice
//! can so decline a function that is sound, never the reverse.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// A cell's number.
type Cell = usize;

/// What a borrowed word belongs to.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Cell(Cell),
    /// A field of an instance: `(class, field)`.
    Field(usize, usize),
}

/// Something that frees, moves or writes the storage of a value.
#[derive(Clone)]
enum End {
    /// Of the local's own value.
    Cell(Cell),
    /// Of what a local holds and only borrowed.
    InPlace,
    Field(usize, usize),
    /// A call: what it runs may write a field.
    Call(Op),
}

/// The borrows of one analyze walk.
#[derive(Default)]
pub(super) struct Borrows {
    /// The op and the depth a cell was pushed at, to its number.
    numbers: BTreeMap<(usize, usize), Cell>,
    /// Each cell to the one it is the same as.
    same: Vec<Cell>,
    owners: Vec<BTreeSet<Owner>>,
    /// The cells on the stack now, and those on it at each block's start.
    now: Vec<Cell>,
    at_block: BTreeMap<usize, Vec<Cell>>,
    ends: Vec<(End, Vec<Cell>)>,
    /// How many cells `ends` and `at_block` hold; past [`MAX_KEPT`] nothing more is kept.
    kept: usize,
}

/// The most cells one function's walk may keep. Each call keeps those alive around it, so a body of
/// thousands of copies and calls would keep the product.
const MAX_KEPT: usize = 2_000_000;

/// The most owners the check of one function may visit, for the same reason.
const MAX_VISITS: usize = 5_000_000;

/// The op that pushes a function's parameters, for their cells.
const ENTRY: usize = usize::MAX;

/// Does a cell of this kind read storage it does not own?
fn is_borrow(k: &Kind) -> bool {
    match k {
        Kind::Str(o)
        | Kind::StrList(o)
        | Kind::StrIntMap(o)
        | Kind::IntList(o)
        | Kind::IntSet(o)
        | Kind::MapList(o)
        | Kind::SetList(o)
        | Kind::IntListList(o)
        | Kind::DynList(o)
        | Kind::Inst(_, o)
        | Kind::JMap(o)
        | Kind::JList(o)
        | Kind::Json(_, o) => *o == Own::Borrowed,
        // The cursor of a `for` walks the list's own cells; a union value may be one of them.
        Kind::IterPtr | Kind::IterEnd | Kind::Dyn => true,
        _ => false,
    }
}

impl Borrows {
    fn cell(&mut self, op: usize, depth: usize) -> Cell {
        let next = self.same.len();
        let cell = *self.numbers.entry((op, depth)).or_insert(next);
        if cell == next {
            self.same.push(next);
            self.owners.push(BTreeSet::new());
        }
        cell
    }

    fn find(&self, mut cell: Cell) -> Cell {
        while self.same[cell] != cell {
            cell = self.same[cell];
        }
        cell
    }

    /// The walk goes on at the start of the block `leader`, with `depth` cells on the stack.
    pub(super) fn enter(&mut self, leader: usize, depth: usize) {
        self.now = match self.at_block.get(&leader) {
            Some(cells) => cells.clone(),
            None => (0..depth).map(|d| self.cell(ENTRY, d)).collect(),
        };
    }

    /// The block `target` may follow, with `depth` cells on the stack: the first `kept` of those here now,
    /// and for a handler the thrown value.
    pub(super) fn leave_to(&mut self, target: usize, kept: usize, depth: usize) {
        let mut cells = self.now.clone();
        cells.truncate(kept);
        for d in cells.len()..depth {
            let thrown = self.cell(target, d);
            cells.push(thrown);
        }
        self.kept += cells.len();
        let there = self
            .at_block
            .entry(target)
            .or_insert_with(|| cells.clone())
            .clone();
        for (a, b) in there.into_iter().zip(cells) {
            let (a, b) = (self.find(a), self.find(b));
            if a != b {
                self.same[b] = a;
                let owners = std::mem::take(&mut self.owners[b]);
                self.owners[a].extend(owners);
            }
        }
    }

    fn owners_of(&self, cell: Cell) -> &BTreeSet<Owner> {
        &self.owners[self.find(cell)]
    }

    fn add_owners(&mut self, cell: Cell, owners: impl IntoIterator<Item = Owner>) {
        let cell = self.find(cell);
        self.owners[cell].extend(owners);
    }

    /// The op at `ip` ran with `before` cells on the stack and left `kinds`: what it pushed borrows from
    /// what it took. `field` is the field a `GetField` read.
    pub(super) fn ran(
        &mut self,
        op: &Op,
        ip: usize,
        before: usize,
        kinds: &[Kind],
        field: Option<(usize, usize)>,
    ) {
        let calls = borrows_calls::runs_code(op);
        // What a call took is in use while it runs; its result, if any, takes the first one's place.
        let taken = self.now[kinds.len().saturating_sub(1).min(before)..before].to_vec();
        self.pushed(op, ip, before, kinds, field);
        if calls {
            self.end(End::Call(op.clone()), kinds);
            if let Some((_, live)) = self.ends.last_mut() {
                live.extend(taken);
            }
        }
    }

    fn pushed(
        &mut self,
        op: &Op,
        ip: usize,
        before: usize,
        kinds: &[Kind],
        field: Option<(usize, usize)>,
    ) {
        // Native code refuses to store a borrow today; were it to, the slot reads what the stored cell reads.
        if let Op::SetLocal(slot) = op {
            self.add_owners(self.now[*slot], [Owner::Cell(self.now[before - 1])]);
        }
        let Some(top) = kinds.len().checked_sub(1) else {
            self.now.clear();
            return;
        };
        if let Op::GetLocal(slot) = op {
            let (of, copy) = (self.now[*slot], self.cell(ip, top));
            self.now.truncate(top);
            self.now.push(copy);
            if is_borrow(&kinds[top]) {
                self.add_owners(copy, [Owner::Cell(of)]);
            }
            return;
        }
        // The rest push one cell at most, but for `IterElems`, whose first cell walks the list.
        let first = if matches!(op, Op::IterElems) && kinds[top] == Kind::IterPtr {
            top - 1
        } else {
            top
        };
        let pushes = !matches!(
            op,
            Op::SetLocal(_)
                | Op::SetIndexLocal(_)
                | Op::SetField(_)
                | Op::Pop
                | Op::Jump(_)
                | Op::JumpIfFalse(_)
                | Op::PushHandler(_)
                | Op::PopHandler
        );
        if !pushes {
            self.now.truncate(kinds.len());
            return;
        }
        // The cells it took, not what they borrow from now: where two paths meet, the second one walked adds
        // to a cell others were already made from (`(if (c) { p } else { q }).s`).
        let taken = self.now[first.min(before)..before].iter();
        let owners: Vec<Owner> = taken.map(|c| Owner::Cell(*c)).collect();
        self.now.truncate(first);
        for d in self.now.len()..kinds.len() {
            let cell = self.cell(ip, d);
            self.now.push(cell);
        }
        if is_borrow(&kinds[first]) {
            self.add_owners(self.now[first], owners);
        }
        if let Some((class, field)) = field.filter(|_| is_borrow(&kinds[top])) {
            self.add_owners(self.now[top], [Owner::Field(class, field)]);
        }
    }

    fn end(&mut self, end: End, kinds: &[Kind]) {
        if self.kept > MAX_KEPT {
            return;
        }
        let live = (0..kinds.len()).filter(|&d| is_borrow(&kinds[d]));
        let live: Vec<Cell> = live.map(|d| self.now[d]).collect();
        self.kept += live.len();
        self.ends.push((end, live));
    }

    /// The value of `slot` is freed, moved or written, with `kinds` on the stack.
    pub(super) fn slot_ends(&mut self, slot: usize, kinds: &[Kind]) {
        self.end(End::Cell(self.now[slot]), kinds);
    }

    /// `slot = …` stores a value over one of kind `kinds[slot]`; `in_place`: the value is made in the old
    /// one's storage (`t = t + x`, `t = List.append(t, x)`).
    pub(super) fn slot_set(&mut self, slot: usize, kinds: &[Kind], in_place: bool) {
        if kinds[slot].is_owned_handle() {
            self.slot_ends(slot, kinds);
        } else if in_place && kinds[slot].is_handle() && is_borrow(&kinds[slot]) {
            self.end(End::InPlace, kinds);
        }
    }

    /// A field that holds a handle is set, or its value is taken out.
    pub(super) fn field_ends(&mut self, class: usize, field: usize, kinds: &[Kind]) {
        self.end(End::Field(class, field), kinds);
    }

    /// Everything one of `cells` may borrow from, through other borrowed locals too. `visits` counts the work.
    fn all(&self, cells: impl Iterator<Item = Cell>, visits: &mut usize) -> BTreeSet<Owner> {
        let mut seen = BTreeSet::new();
        let mut todo: Vec<Cell> = cells.collect();
        while let Some(c) = todo.pop().filter(|_| *visits <= MAX_VISITS) {
            *visits += 1 + self.owners_of(c).len();
            for o in self.owners_of(c) {
                let o = match o {
                    Owner::Cell(c) => Owner::Cell(self.find(*c)),
                    field => *field,
                };
                if seen.insert(o) {
                    if let Owner::Cell(c) = o {
                        todo.push(c);
                    }
                }
            }
        }
        seen
    }

    /// Declines the function when a value may end while something still borrows it.
    pub(super) fn check(&self, program: &BytecodeProgram) -> Result<(), JitError> {
        let too_large = || JitError::Unsupported("unboxed: too many copies to follow".to_string());
        if self.kept > MAX_KEPT {
            return Err(too_large());
        }
        let mut visits = 0;
        for (end, live) in &self.ends {
            let cells = live.iter().map(|c| self.find(*c));
            let hurt = match end {
                End::InPlace => true,
                End::Cell(cell) => {
                    let cell = self.find(*cell);
                    let others = cells.filter(|c| *c != cell);
                    self.all(others, &mut visits).contains(&Owner::Cell(cell))
                }
                End::Field(c, f) => self.all(cells, &mut visits).contains(&Owner::Field(*c, *f)),
                End::Call(op) => {
                    let of = self.all(cells, &mut visits);
                    let fields = of.iter().filter_map(|o| match o {
                        Owner::Field(c, f) => inst_fields(&program.class_descs[*c])
                            .nth(*f)
                            .map(String::as_str),
                        Owner::Cell(_) => None,
                    });
                    borrows_calls::may_write(program, op, &fields.collect())
                }
            };
            if visits > MAX_VISITS {
                return Err(too_large());
            }
            if hurt {
                return Err(JitError::Unsupported(
                    "unboxed: a value ends while a copy of it is in use".to_string(),
                ));
            }
        }
        Ok(())
    }
}
