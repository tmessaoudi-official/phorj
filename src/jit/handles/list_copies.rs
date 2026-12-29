//! One flat copy of a boxed list of short texts that is read again and again.
//!
//! A list that comes in through a parameter is the caller's own, a boxed one, and each `xs[i]` copied the text
//! into a slot of its own. Once a list was read more often than twice its length it is copied whole, as a list
//! made by native code is: the inline read finds the copy by the list's handle and borrows the text from it.
//!
//! A copy is right as long as its list is as it was. A boxed list changes only while it is built
//! ([`rt_u_list_push`]; the pairs of a map being built, too, but nothing indexes those), and its handle names
//! another value only after a release: both forget the copy.

use super::*;

/// The lists that can have one at a time, a power of two: a list is looked for in the place its handle names.
pub(in crate::jit) const LIST_COPIES: usize = 8;
/// The reads from which a copy is worth its making, however short the list is.
const READS_TO_COPY: usize = 16;

/// A list and its flat copy, read by the inline code; `list` -1: none.
#[repr(C)]
#[derive(Clone, Copy)]
pub(in crate::jit) struct ListCopy {
    list: i64,
    flat: i64,
}

/// The reads of a list since it took its place; `usize::MAX`: it cannot be copied.
#[derive(Clone, Copy)]
pub(super) struct ListReads {
    list: i64,
    reads: usize,
}

pub(super) const NO_COPIES: [ListCopy; LIST_COPIES] = [ListCopy { list: -1, flat: 0 }; LIST_COPIES];
pub(super) const NO_READS: [ListReads; LIST_COPIES] =
    [ListReads { list: -1, reads: 0 }; LIST_COPIES];

impl UbCtx {
    /// The handle `list` is about to change or to be free.
    pub(super) fn forget_list(&mut self, list: i64) {
        let at = list as usize % LIST_COPIES;
        if self.list_reads[at].list == list {
            self.list_reads[at] = NO_READS[at];
            self.list_copies[at] = NO_COPIES[at];
        }
    }

    /// The boxed list `list` was read once more by the helper.
    pub(super) fn note_list_read(&mut self, list: i64) {
        let at = list as usize % LIST_COPIES;
        let seen = &mut self.list_reads[at];
        if seen.list != list {
            *seen = ListReads { list, reads: 1 };
            self.list_copies[at] = NO_COPIES[at];
            return;
        }
        seen.reads = seen.reads.saturating_add(1);
        let Some(Value::List(xs)) = self.handles.get(list as usize) else {
            return;
        };
        if seen.reads == usize::MAX || seen.reads < READS_TO_COPY.max(2 * xs.len()) {
            return;
        }
        seen.reads = usize::MAX;
        // Only in the first quarter of the arena, so that most of it stays for what native code makes itself.
        if self.bump + xs.len() as u64 > self.cap / 4 {
            return;
        }
        let short = |x: &Value| match x {
            Value::Str(t) if t.len() <= crate::phstr::INLINE_CAP => {
                Some((SlotText::new(t.as_bytes()), t.known_hash()))
            }
            _ => None,
        };
        let Some(texts) = xs.iter().map(short).collect::<Option<Vec<_>>>() else {
            return;
        };
        let base = self.bump;
        self.bump += texts.len() as u64;
        for (slot, (text, hash)) in (base..).zip(&texts) {
            self.write_slot(slot, *text, *hash, 0);
        }
        let flat = UB_TAG_FLAT | (texts.len() as i64) << 40 | base as i64;
        self.list_copies[at] = ListCopy { list, flat };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(of: &[&str]) -> Value {
        let texts = of.iter().map(|t| Value::Str((*t).into())).collect();
        Value::List(std::rc::Rc::new(texts))
    }

    /// The copy the inline code would read for `list`, as texts.
    fn copy_of(ctx: &UbCtx, list: i64) -> Option<Vec<String>> {
        let copy = ctx.list_copies[list as usize % LIST_COPIES];
        (copy.list == list).then(|| {
            let (base, len) = (copy.flat & UB_IDX_MASK, copy.flat >> 40 & 0xFFFFF);
            let text = |at| ctx.str_text(UB_TAG_SLOT | at).unwrap().to_string();
            (base..base + len).map(text).collect()
        })
    }

    fn read(ctx: &mut UbCtx, list: i64, times: usize) {
        for _ in 0..times {
            let word = rt_u_index(ctx, list, 0, 0);
            assert!(word >= 0);
            ctx.release(word);
        }
    }

    #[test]
    fn a_list_read_often_has_a_copy_until_it_changes_or_is_free() {
        let mut ctx = UbCtx::new(&[]);
        let of = ["", "é", "twenty-two bytes long!"];
        let list = ctx.alloc(texts(&of));
        read(&mut ctx, list, READS_TO_COPY - 1);
        assert_eq!(copy_of(&ctx, list), None);
        read(&mut ctx, list, 1);
        assert_eq!(copy_of(&ctx, list).unwrap(), of);

        let more = ctx.alloc_slot_bytes(b"more", 0, 0).unwrap();
        assert_eq!(rt_u_list_push(&mut ctx, list, more, 1), 0);
        assert_eq!(copy_of(&ctx, list), None, "the list has one text more");
        read(&mut ctx, list, READS_TO_COPY);
        assert_eq!(copy_of(&ctx, list).unwrap()[3], "more");

        ctx.release(list);
        assert_eq!(copy_of(&ctx, list), None, "the list is gone");
        assert_eq!(
            ctx.alloc(texts(&["other"])),
            list,
            "its handle is taken again"
        );
        assert_eq!(copy_of(&ctx, list), None);
        read(&mut ctx, list, READS_TO_COPY);
        assert_eq!(copy_of(&ctx, list).unwrap(), ["other"]);
        ctx.reset_for_run();
        assert_eq!(copy_of(&ctx, list), None, "another run");
    }

    #[test]
    fn a_long_list_is_copied_later_and_a_long_text_never() {
        let mut ctx = UbCtx::new(&[]);
        let long = ctx.alloc(texts(&["x"; 100]));
        read(&mut ctx, long, 199);
        assert_eq!(copy_of(&ctx, long), None);
        read(&mut ctx, long, 1);
        assert_eq!(copy_of(&ctx, long).unwrap().len(), 100);
        let bump = ctx.bump;
        let heap = ctx.alloc(texts(&["short", "a text of twenty-three."]));
        read(&mut ctx, heap, 1000);
        assert_eq!((copy_of(&ctx, heap), ctx.bump), (None, bump));
    }

    /// Two lists whose handles name one place: neither is read as the other.
    #[test]
    fn two_lists_in_one_place() {
        let mut ctx = UbCtx::new(&[]);
        let lists: Vec<i64> = (0..=LIST_COPIES)
            .map(|i| ctx.alloc(texts(&[&format!("list {i}")])))
            .collect();
        let (a, b) = (lists[0], lists[LIST_COPIES]);
        read(&mut ctx, a, READS_TO_COPY);
        assert_eq!(copy_of(&ctx, a).unwrap(), ["list 0"]);
        read(&mut ctx, b, 1);
        assert_eq!((copy_of(&ctx, a), copy_of(&ctx, b)), (None, None));
        read(&mut ctx, b, READS_TO_COPY);
        assert_eq!(copy_of(&ctx, b).unwrap(), [format!("list {LIST_COPIES}")]);
    }

    /// The copies stop at a quarter of the arena; the lists beyond are read by the helper.
    #[test]
    fn copies_leave_room() {
        let mut ctx = UbCtx::new(&[]);
        for i in 0..20 {
            let list = ctx.alloc(texts(&["x"; 500]));
            read(&mut ctx, list, 1000);
            assert_eq!(copy_of(&ctx, list).is_some(), i < 8, "list {i}");
            ctx.release(list);
        }
        assert!(ctx.bump <= ctx.cap / 4 + 2, "{}", ctx.bump);
    }
}
