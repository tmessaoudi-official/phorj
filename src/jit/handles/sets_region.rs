//! The arena region of sets and of lists of sets. Slots 0..`UB_SLOT_CAP` hold everything else; the ones after
//! them hold only set blocks and set-list blocks, so neither side can take the other's last slot.
//!
//! Every block has a count: how many OWNED words name it. A new block has one; a copy adds one (inline,
//! `emit_set_retain`); [`rt_u_set_release`] takes one away and puts the block on a free list at 0. A borrowed
//! copy (`query_copy`) has none: the local it came from keeps the block alive while it is used.

use super::*;

/// The first slot of the region.
pub(in crate::jit) const UB_SET_FIRST: i64 = UB_SLOT_CAP as i64;
/// How many slots it has.
pub(super) const UB_SET_SLOTS: usize = 4096;

/// What the region has given out.
pub(super) struct SetRegion {
    /// The count of the block that starts at each slot. Compiled code reads and writes it: never resized.
    rc: Vec<u32>,
    /// The next slot never used in this run.
    bump: usize,
    /// Freed set blocks, by the log2 of their bucket count.
    free_sets: Vec<Vec<u32>>,
    /// Freed set-list blocks, by their length.
    free_lists: Vec<Vec<u32>>,
    /// Whether a block was refused in this run because no slot was left.
    pub(super) full: bool,
}

impl SetRegion {
    pub(super) fn new() -> SetRegion {
        SetRegion {
            rc: vec![0; UB_SET_SLOTS],
            bump: 0,
            free_sets: Vec::new(),
            free_lists: Vec::new(),
            full: false,
        }
    }

    pub(super) fn counts(&mut self) -> *mut u32 {
        self.rc.as_mut_ptr()
    }

    /// Nothing is given out: a block freed by the run before is not free in this one, whose `bump` starts again.
    pub(super) fn reset(&mut self) {
        self.rc[..self.bump].fill(0);
        self.bump = 0;
        self.free_sets.iter_mut().for_each(Vec::clear);
        self.free_lists.iter_mut().for_each(Vec::clear);
        self.full = false;
    }

    /// How many blocks are in use.
    #[cfg(test)]
    pub(super) fn held(&self) -> usize {
        self.rc.iter().filter(|rc| **rc > 0).count()
    }

    /// A block of `slots` slots with a count of 1, from `free` if one is there: its index in the region.
    fn take(&mut self, free: Option<u32>, slots: usize) -> Option<usize> {
        let at = match free {
            Some(at) => at as usize,
            None if self.bump + slots <= UB_SET_SLOTS => {
                self.bump += slots;
                self.bump - slots
            }
            None => {
                self.full = true;
                return None;
            }
        };
        self.rc[at] = 1;
        Some(at)
    }

    /// One owner less for the block at the arena slot `base`: whether that was the last one. A slot outside the
    /// region, and a block nobody owns, are left alone.
    fn drop_one(&mut self, base: i64) -> bool {
        let at = base.checked_sub(UB_SET_FIRST).map(usize::try_from);
        let Some(rc) = at.and_then(Result::ok).and_then(|at| self.rc.get_mut(at)) else {
            return false;
        };
        let last = *rc == 1;
        *rc = rc.saturating_sub(1);
        last
    }

    fn free(lists: &mut Vec<Vec<u32>>, size: usize, base: i64) {
        if lists.len() <= size {
            lists.resize_with(size + 1, Vec::new);
        }
        lists[size].push((base - UB_SET_FIRST) as u32);
    }
}

impl UbCtx {
    /// Whether a set was refused for want of room, and whether a list was or most of the other slots are taken: a
    /// map needs its slots in one piece, so it can be refused before the last one is.
    pub(in crate::jit) fn what_is_full(&self) -> (bool, bool) {
        (
            self.sets.full,
            self.lists_full || (self.bump - self.free_top) * 4 > self.cap * 3,
        )
    }

    /// A zeroed block for a table of `1 << log2` buckets: its first slot. `None`: no room.
    pub(super) fn new_set_block(&mut self, log2: u32) -> Option<i64> {
        let bytes = 16usize << log2;
        let slots = bytes.div_ceil(UB_SLOT_SIZE);
        let lists = &mut self.sets.free_sets;
        let free = lists.get_mut(log2 as usize).and_then(Vec::pop);
        let at = self.sets.take(free, slots)?;
        let base = UB_SET_FIRST + at as i64;
        let off = base as usize * UB_SLOT_SIZE;
        self.buf_storage[off..off + bytes].fill(0);
        Some(base)
    }

    fn release_set(&mut self, set: i64) {
        let base = set & UB_IDX_MASK;
        if self.sets.drop_one(base) {
            let log2 = (set >> UB_MAP_LOG_SHIFT) & 0x1F;
            SetRegion::free(&mut self.sets.free_sets, log2 as usize, base);
        }
    }
}

/// One owner less for `h`, a set or a list of sets; the last one frees the block, a list its elements first. Any
/// other word is left alone, and so is an empty list's: it owns nothing, and its base may be the first slot here.
pub(in crate::jit) extern "C" fn rt_u_set_release(ctx: *mut UbCtx, h: i64) {
    let ctx = unsafe { &mut *ctx };
    match h & UB_TAG_FLAT_SET {
        UB_TAG_FLAT_SET => ctx.release_set(h),
        UB_TAG_FLAT => {
            let (n, base) = (((h >> 40) & 0xF_FFFF) as usize, h & UB_IDX_MASK);
            if n == 0 || !ctx.sets.drop_one(base) {
                return;
            }
            for i in 0..n {
                let element = ctx.word_at((base as usize + i) * UB_SLOT_SIZE);
                ctx.release_set(element);
            }
            SetRegion::free(&mut ctx.sets.free_lists, n, base);
        }
        _ => {}
    }
}

/// A list of `n` sets, its elements still to be written (one word at the start of each slot). -1: no room.
pub(in crate::jit) extern "C" fn rt_u_set_list(ctx: *mut UbCtx, n: i64) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let len = n as usize;
    let free = ctx.sets.free_lists.get_mut(len).and_then(Vec::pop);
    match ctx.sets.take(free, len) {
        Some(at) => UB_TAG_FLAT | (n << 40) | (UB_SET_FIRST + at as i64),
        None => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ctx: &mut UbCtx, keys: &[i64]) -> i64 {
        rt_u_set_build(ctx, keys.as_ptr(), keys.len() as i64)
    }

    fn count(ctx: &UbCtx, h: i64) -> u32 {
        ctx.sets.rc[((h & UB_IDX_MASK) - UB_SET_FIRST) as usize]
    }

    #[test]
    fn a_block_is_freed_once_and_given_out_again() {
        let mut ctx = UbCtx::new(&[]);
        let a = set(&mut ctx, &[1, 2, 3]);
        let b = set(&mut ctx, &[4, 5, 6]);
        rt_u_set_release(&mut ctx, a);
        assert_eq!((count(&ctx, a), count(&ctx, b)), (0, 1));
        rt_u_set_release(&mut ctx, a);
        assert_eq!(count(&ctx, a), 0, "a count never falls below 0");
        let c = set(&mut ctx, &[7, 8, 9]);
        let d = set(&mut ctx, &[7, 8, 9]);
        assert_eq!(c, a, "the freed block is used first");
        assert!(d != a && d != b, "and it was on the free list once");
    }

    #[test]
    fn a_block_given_out_again_is_empty() {
        let mut ctx = UbCtx::new(&[]);
        let used = set(&mut ctx, &[1, 2, 3]);
        let log2 = ((used >> UB_MAP_LOG_SHIFT) & 0x1F) as u32;
        rt_u_set_release(&mut ctx, used);
        let base = ctx.new_set_block(log2);
        assert_eq!(base, Some(used & UB_IDX_MASK));
        let off = (used & UB_IDX_MASK) as usize * UB_SLOT_SIZE;
        let bytes = 16usize << log2;
        assert!(ctx.buf_storage[off..off + bytes].iter().all(|b| *b == 0));
    }

    #[test]
    fn an_empty_set_owns_a_block() {
        let mut ctx = UbCtx::new(&[]);
        let (a, b) = (set(&mut ctx, &[1]), set(&mut ctx, &[1, 2]));
        let empty = rt_u_set_op(&mut ctx, a, b, SET_DIFFERENCE);
        assert_eq!((empty >> UB_MAP_CNT_SHIFT) & 0xFFF, 0);
        rt_u_set_release(&mut ctx, empty);
        assert_eq!((count(&ctx, empty), ctx.sets.held()), (0, 2));
    }

    #[test]
    fn a_list_frees_its_elements_with_itself() {
        let mut ctx = UbCtx::new(&[]);
        let (a, b) = (set(&mut ctx, &[1]), set(&mut ctx, &[2]));
        let list = rt_u_set_list(&mut ctx, 2);
        for (i, word) in [a, b].into_iter().enumerate() {
            let off = ((list & UB_IDX_MASK) as usize + i) * UB_SLOT_SIZE;
            ctx.set_word_at(off, word);
        }
        ctx.sets.rc[((a & UB_IDX_MASK) - UB_SET_FIRST) as usize] = 2;
        rt_u_set_release(&mut ctx, list);
        assert_eq!((count(&ctx, a), count(&ctx, b), ctx.sets.held()), (1, 0, 1));
        assert_eq!(rt_u_set_list(&mut ctx, 2), list);
    }

    #[test]
    fn a_word_that_owns_no_block_frees_nothing() {
        let mut ctx = UbCtx::new(&[]);
        let first = set(&mut ctx, &[1]);
        assert_eq!(first & UB_IDX_MASK, UB_SET_FIRST);
        let others = [
            UB_TAG_FLAT | UB_SET_FIRST,  // an empty list at the end of a full arena
            UB_TAG_FLAT | (3 << 40) | 7, // a list of integers
            UB_TAG_FLAT_SET | (1 << 40) | (2 << 52) | 7, // a map
            UB_TAG_SLOT | UB_TAG_OWNED | UB_SET_FIRST, // a string
            UB_SET_FIRST,                // a boxed value
            UB_TAG_FLAT_SET | (UB_SET_FIRST + 4096), // past the region
        ];
        for word in others {
            rt_u_set_release(&mut ctx, word);
        }
        assert_eq!((count(&ctx, first), ctx.sets.held()), (1, 1));
    }

    #[test]
    fn a_full_region_refuses_and_a_reset_forgets_everything() {
        let mut ctx = UbCtx::new(&[]);
        let list = rt_u_set_list(&mut ctx, 1);
        rt_u_set_release(&mut ctx, list);
        let last = std::iter::from_fn(|| Some(set(&mut ctx, &[1])))
            .take(4095)
            .last();
        assert_eq!(last.map(|h| h & UB_IDX_MASK), Some(UB_SET_FIRST + 4095));
        assert!(!ctx.sets.full);
        let again = rt_u_set_list(&mut ctx, 1);
        assert_eq!(again, list, "the freed list's block");
        assert_eq!((set(&mut ctx, &[1]), rt_u_set_list(&mut ctx, 1)), (-1, -1));
        assert!(ctx.sets.full);
        rt_u_set_release(&mut ctx, last.unwrap_or(0));
        // A list's elements go with it, and this one was never given any.
        ctx.set_word_at((again & UB_IDX_MASK) as usize * UB_SLOT_SIZE, 0);
        rt_u_set_release(&mut ctx, again);
        ctx.reset_for_run();
        assert_eq!((ctx.sets.held(), ctx.sets.full), (0, false));
        assert_eq!(set(&mut ctx, &[1]) & UB_IDX_MASK, UB_SET_FIRST);
        assert_eq!(rt_u_set_list(&mut ctx, 1) & UB_IDX_MASK, UB_SET_FIRST + 1);
    }
}
