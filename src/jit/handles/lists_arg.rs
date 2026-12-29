//! Lists read through a parameter: the caller's own storage, in whatever form it has.

use super::*;

/// The first element and the end of a boxed list of integers; `first` 0: not one.
#[repr(C)]
pub(in crate::jit) struct UbIntWalk {
    first: i64,
    end: i64,
}

/// The bytes from one element of a boxed list to the next.
pub(in crate::jit) const BOXED_STEP: i64 = std::mem::size_of::<Value>() as i64;

/// Where a walk of the boxed list `list` of integers starts and ends. The address points at the integer
/// inside each `Value`; it stays valid while the list is neither freed nor written.
pub(in crate::jit) extern "C" fn rt_u_int_walk(ctx: *mut UbCtx, list: i64) -> UbIntWalk {
    let ctx = unsafe { &mut *ctx };
    let Some(Value::List(xs)) = ctx.handles.get(list as usize) else {
        return UbIntWalk { first: 0, end: 0 };
    };
    if !xs.iter().all(|x| matches!(x, Value::Int(_))) {
        return UbIntWalk { first: 0, end: 0 };
    }
    // An empty list needs an address too: any but 0, never read.
    let first = match xs.first() {
        Some(Value::Int(n)) => std::ptr::from_ref(n) as i64,
        _ => BOXED_STEP,
    };
    UbIntWalk {
        first,
        end: first + xs.len() as i64 * BOXED_STEP,
    }
}

/// `List.contains` on the boxed list `list` of integers: 1 or 0, looking no further than the first hit; -1:
/// not such a list.
pub(in crate::jit) extern "C" fn rt_u_boxed_contains(
    ctx: *mut UbCtx,
    list: i64,
    needle: i64,
) -> i64 {
    let ctx = unsafe { &mut *ctx };
    let Some(Value::List(xs)) = ctx.handles.get(list as usize) else {
        return -1;
    };
    for x in xs.iter() {
        match x {
            Value::Int(n) if *n == needle => return 1,
            Value::Int(_) => {}
            _ => return -1,
        }
    }
    0
}

/// Up to eight bytes as one word, the first byte lowest and zeros above the last.
#[inline(always)]
fn text_piece(bytes: &[u8]) -> u64 {
    let n = bytes.len();
    if let Some(all) = bytes.first_chunk::<8>() {
        u64::from_le_bytes(*all)
    } else if let (Some(head), Some(tail)) = (bytes.first_chunk::<4>(), bytes.last_chunk::<4>()) {
        let tail = u64::from(u32::from_le_bytes(*tail));
        u64::from(u32::from_le_bytes(*head)) | tail << (8 * (n - 4))
    } else {
        let at = |i: usize| bytes.get(i).map_or(0, |b| u64::from(*b) << (8 * i));
        at(0) | at(1) | at(2)
    }
}

/// A text of at most 22 bytes as a slot holds it.
#[derive(Clone, Copy)]
pub(super) struct SlotText {
    pub(super) len: u8,
    /// Its bytes, eight in each.
    pub(super) pieces: [u64; 3],
}

impl SlotText {
    /// The pieces stay in registers: an array filled in a loop is read back from the stack in larger parts
    /// than it was written in, which takes longer than all the rest.
    #[inline(always)]
    pub(super) fn new(bytes: &[u8]) -> SlotText {
        let (first, rest) = bytes.split_at(bytes.len().min(8));
        let (second, third) = rest.split_at(rest.len().min(8));
        SlotText {
            len: bytes.len() as u8,
            pieces: [text_piece(first), text_piece(second), text_piece(third)],
        }
    }
}

impl UbCtx {
    /// A word that owns `s`: a slot for a short string (the registered one, borrowed, when there is one),
    /// else a boxed value. -1: the arena is full.
    pub(super) fn string_word(&mut self, s: Value) -> i64 {
        match &s {
            Value::Str(t) if t.len() <= crate::phstr::INLINE_CAP => {
                match self.interned.get(t.as_bytes()) {
                    Some(slot) => UB_TAG_SLOT | i64::from(*slot),
                    // A slot that is recycled later must not be registered: canon 0.
                    None => self
                        .alloc_slot_bytes(t.as_bytes(), t.cached_hash(), 0)
                        .unwrap_or(-1),
                }
            }
            _ => self.alloc(s),
        }
    }

    /// `list[idx]` of a record of strings: a word of its own, since the record keeps its. -1: out of range.
    pub(super) fn string_record_index(&mut self, list: i64, idx: i64, free_list: bool) -> i64 {
        let rec = (list & UB_IDX_MASK) as usize;
        let len = self.acc_recs.get(rec).map_or(0, |r| r.len as i64 / 8);
        if !(0..len).contains(&idx) {
            return -1;
        }
        let at = idx as usize * 8;
        let mut word = [0u8; 8];
        word.copy_from_slice(&self.acc_bufs[rec][at..at + 8]);
        let word = i64::from_le_bytes(word);
        if word & (UB_TAG_FLAT_MAP | UB_TAG_OWNED) == UB_TAG_SLOT | UB_TAG_OWNED {
            // The registered slot of the text when this one names it, else a copy: to look for it costs more than most
            // texts are worth (a lookup with the copy does, see `name_registered`).
            let from = (word & UB_IDX_MASK) as usize * UB_SLOT_SIZE;
            let own = match self.word_at(from + UB_SLOT_CANON_OFF) {
                canon @ 1.. => UB_TAG_SLOT | (canon - 1),
                _ => {
                    let Some(copy) = self.alloc_slot() else {
                        return -1;
                    };
                    let to = copy as usize * UB_SLOT_SIZE;
                    self.buf_storage
                        .copy_within(from..from + UB_SLOT_CANON_OFF + 8, to);
                    UB_TAG_SLOT | UB_TAG_OWNED | copy as i64
                }
            };
            if free_list {
                self.release(list);
            }
            return own;
        }
        let Some(s) = self.string_value(word) else {
            return -1;
        };
        if free_list {
            self.release(list);
        }
        self.string_word(Value::Str(s))
    }
}
