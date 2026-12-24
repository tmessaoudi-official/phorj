//! Who a borrowed handle belongs to. `T b = a;` copies `a`'s word: `b` names the same storage, which `a`
//! alone frees, writes in place and hands on. So nothing may do that to `a` while `b` is alive, and the
//! same holds for a string read out of an object's field. The VM copies on write; the compiled code does
//! not, so a function where it could matter stays on the VM.
//!
//! What a cell may borrow from is gathered per stack depth over the whole walk and never forgotten; the
//! places that end a value are kept with the cells alive there, and judged once the walk is done. A
//! depth used for two things in turn can so decline a function that is sound, never the reverse.

use super::*;
use std::collections::BTreeSet;

/// What a borrowed word belongs to.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    /// The local at this depth.
    Slot(usize),
    /// A field of an instance: `(class, field)`.
    Field(usize, usize),
}

/// Something that frees, moves or writes the storage of a value.
#[derive(Clone)]
enum End {
    /// Of the local's own value.
    Slot(usize),
    /// Of what a local holds and only borrowed.
    InPlace,
    Field(usize, usize),
    /// A call: what it runs may write a field.
    Call(Op),
}

/// The borrows of one analyze walk.
#[derive(Default)]
pub(super) struct Borrows {
    owners: Vec<BTreeSet<Owner>>,
    ends: Vec<(End, Vec<usize>)>,
}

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
    fn at(&mut self, depth: usize) -> &mut BTreeSet<Owner> {
        if self.owners.len() <= depth {
            self.owners.resize(depth + 1, BTreeSet::new());
        }
        &mut self.owners[depth]
    }

    /// `op` ran with `before` cells on the stack and left `kinds`: what it pushed borrows from what it
    /// took. `field` is the field a `GetField` read.
    pub(super) fn after(
        &mut self,
        op: &Op,
        before: usize,
        kinds: &[Kind],
        field: Option<(usize, usize)>,
    ) {
        let Some(top) = kinds.len().checked_sub(1) else {
            return;
        };
        if let Op::GetLocal(slot) = op {
            if is_borrow(&kinds[top]) {
                self.at(top).insert(Owner::Slot(*slot));
            }
            return;
        }
        // The rest push one cell at most, but for `IterElems`, whose first cell walks the list.
        let pushed = if matches!(op, Op::IterElems) && kinds[top] == Kind::IterPtr {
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
        if pushes && is_borrow(&kinds[pushed]) {
            let taken: Vec<Owner> = (pushed..before.max(pushed))
                .flat_map(|d| self.at(d).iter().copied().collect::<Vec<_>>())
                .collect();
            self.at(pushed).extend(taken);
        }
        if let Some((class, field)) = field {
            self.at(top).insert(Owner::Field(class, field));
        }
    }

    fn end(&mut self, end: End, kinds: &[Kind]) {
        let live = (0..kinds.len()).filter(|&d| is_borrow(&kinds[d]));
        self.ends.push((end, live.collect()));
    }

    /// The value of `slot` is freed, moved or written, with `kinds` on the stack.
    pub(super) fn slot_ends(&mut self, slot: usize, kinds: &[Kind]) {
        self.end(End::Slot(slot), kinds);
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

    /// A field that holds a handle is set.
    pub(super) fn field_ends(&mut self, class: usize, field: usize, kinds: &[Kind]) {
        self.end(End::Field(class, field), kinds);
    }

    /// `op` ran; it is a call or runs no code of the program.
    pub(super) fn call(&mut self, op: &Op, kinds: &[Kind]) {
        if borrows_calls::runs_code(op) {
            self.end(End::Call(op.clone()), kinds);
        }
    }

    /// Everything the cell at `depth` may borrow from, through other borrowed locals too.
    fn all(&self, depth: usize) -> BTreeSet<Owner> {
        let mut seen = BTreeSet::new();
        let mut todo = vec![depth];
        while let Some(d) = todo.pop() {
            for o in self.owners.get(d).into_iter().flatten() {
                if seen.insert(*o) {
                    if let Owner::Slot(s) = o {
                        todo.push(*s);
                    }
                }
            }
        }
        seen
    }

    /// Declines the function when a value may end while something still borrows it.
    pub(super) fn check(&self, program: &BytecodeProgram) -> Result<(), JitError> {
        for (end, live) in &self.ends {
            let hurt = match end {
                End::InPlace => true,
                End::Slot(slot) => live
                    .iter()
                    .any(|d| d != slot && self.all(*d).contains(&Owner::Slot(*slot))),
                End::Field(c, f) => live
                    .iter()
                    .any(|&d| self.all(d).contains(&Owner::Field(*c, *f))),
                End::Call(op) => {
                    let of: BTreeSet<Owner> = live.iter().flat_map(|&d| self.all(d)).collect();
                    let fields = of.iter().filter_map(|o| match o {
                        Owner::Field(c, f) => Some(program.class_descs[*c].fields[*f].as_str()),
                        Owner::Slot(_) => None,
                    });
                    borrows_calls::may_write(program, op, &fields.collect())
                }
            };
            if hurt {
                return Err(JitError::Unsupported(
                    "unboxed: a value ends while a copy of it is in use".to_string(),
                ));
            }
        }
        Ok(())
    }
}
