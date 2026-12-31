//! The one check for an allocation whose size the program chose (DEC-778).
//!
//! Rust's `Vec`, `String` and `vec![x; n]` abort the whole process when the machine refuses the memory,
//! so one request could end a `phg serve` process. A native that sizes its result from a number, or
//! multiplies its inputs, asks here first and returns [`FAULT_OUT_OF_MEMORY`] instead. There is no fixed
//! ceiling: a large value the machine can hold is built.
//!
//! `try_reserve` alone is not enough on Linux: the kernel grants more memory than it has and kills the
//! process once the pages are written. So each request is taken from what this thread may still use
//! before it looks at the memory that is available ([`fits`]).
//!
//! What a program builds piece by piece (objects, short texts, small lists) asks nobody. Each statement,
//! loop round and call pays a flat [`ROUND`] for it ([`round`]), and what a native or a constructor made
//! without asking is taken off afterwards ([`note`]): the next round finds out.

mod tables;
mod texts;

pub use tables::{map_room, push_back, queue_room, set_room};
pub use texts::*;

use super::faults::FAULT_OUT_OF_MEMORY;
use super::Value;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// The step in which a container grows that may not double any more.
const LARGE: usize = 64 << 20;

/// The same when [`LARGE`] does not fit either.
const LAST: usize = 1 << 20;

/// What a round may build without asking.
const ROUND: usize = 1024;

/// What stays free for the ways to use memory that nobody counts.
const SPARE: u64 = 16 << 20;

/// The part of the available memory a thread may use before it looks again: other threads use it too.
/// Half of what is there is shared out when there are many of them.
const PART: u64 = 16;

/// A machine that does not say how much memory it has is asked again after this many bytes.
const UNKNOWN: usize = 1 << 30;

/// The threads that have looked: each may hold its part at the same time as the others.
static THREADS: AtomicU64 = AtomicU64::new(0);

/// Counts its thread in [`THREADS`].
struct Here;

impl Here {
    fn new() -> Here {
        THREADS.fetch_add(1, Relaxed);
        Here
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        THREADS.fetch_sub(1, Relaxed);
    }
}

thread_local! {
    /// What this thread may still use before it looks at the memory of the machine again.
    static LEFT: Cell<usize> = const { Cell::new(0) };
    /// Set by a test: what the machine still has, instead of what it says.
    static MACHINE: Cell<Option<fn() -> usize>> = const { Cell::new(None) };
    static HERE: Here = Here::new();
}

#[cfg(debug_assertions)]
thread_local! {
    /// The largest request since [`requested`] was last asked.
    static ASKED: Cell<usize> = const { Cell::new(0) };
}

/// For `tests/asked_first.rs`: the largest request since the last call, of which `rest` still counts.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn requested(rest: impl FnOnce(usize) -> usize) {
    ASKED.set(rest(ASKED.get()));
}

fn refused<E>(_: E) -> String {
    FAULT_OUT_OF_MEMORY.to_string()
}

/// Whether `bytes` more can be written, and they are taken off what this thread may use.
#[inline]
pub fn fits(bytes: usize) -> bool {
    #[cfg(debug_assertions)]
    ASKED.set(ASKED.get().max(bytes));
    LEFT.with(|left| match left.get().checked_sub(bytes) {
        Some(rest) => {
            left.set(rest);
            true
        }
        None => look(left, bytes),
    })
}

/// Ask the machine: the read of `/proc` costs about as much as writing 100 KB.
#[cold]
fn look(left: &Cell<usize>, bytes: usize) -> bool {
    let need = SPARE.saturating_add(bytes as u64);
    let free = || match MACHINE.get() {
        Some(free) => Some(SPARE.saturating_add(free() as u64)),
        None => crate::mem::available_bytes(),
    };
    let Some(mut now) = free() else {
        left.set(UNKNOWN);
        return true;
    };
    if now < need && MACHINE.get().is_none() {
        tidy();
        now = free().unwrap_or(now);
    }
    let Some(rest) = now.checked_sub(need) else {
        return false;
    };
    // A thread that is ending no longer counts itself.
    let _ = HERE.try_with(|_| ());
    let part = PART.max(THREADS.load(Relaxed) * 2);
    left.set(usize::try_from(rest / part).unwrap_or(usize::MAX));
    true
}

/// Give what small values left behind back to the machine. glibc puts freed small pieces together only when
/// something large is asked for, and returns the end of a heap when something large is freed there: 100 KB
/// is large for both, and small enough to come from the heap.
pub fn tidy() {
    let mut large: Vec<u8> = Vec::new();
    let _ = large.try_reserve_exact(100_000); // refused: then there is nothing to put together
    drop(std::hint::black_box(large));
}

/// One more round of a loop, call or statement: the fault when what the program built since the last look
/// has used up the memory.
#[inline]
pub fn round() -> Result<(), String> {
    if fits(ROUND) {
        Ok(())
    } else {
        Err(refused(()))
    }
}

/// For `tests/native_memory.rs`: from now on this thread takes what `free` says for what the machine has.
#[doc(hidden)]
pub fn on_machine(free: fn() -> usize) {
    MACHINE.set(Some(free));
    LEFT.set(0);
}

/// `bytes` were used without asking.
#[inline]
pub fn note(bytes: usize) {
    LEFT.with(|left| left.set(left.get().saturating_sub(bytes)));
}

/// An object with `fields` fields was made.
#[inline]
pub fn note_object(fields: usize) {
    note(fields * std::mem::size_of::<Option<Value>>() + HEADERS);
}

/// `unused` of what was asked for is still there. The thread gets no more than it had `before` the request or
/// has now: with more it would not look in time.
fn give_back(before: usize, unused: usize) {
    let now = LEFT.get();
    LEFT.set(now.saturating_add(unused).min(now.max(before)));
}

/// What a native made without asking, when it is new: a value another place holds as well was there before.
#[inline]
pub fn note_made(v: &Value) {
    let bytes = match v {
        Value::Str(s) => s.len(),
        Value::Bytes(b) if Rc::strong_count(b) == 1 => b.len(),
        Value::List(xs) if Rc::strong_count(xs) == 1 => xs.held(),
        Value::Map(m) if Rc::strong_count(m) == 1 => m.held(),
        Value::Set(s) if Rc::strong_count(s) == 1 => s.held(),
        _ => 0,
    };
    note(bytes);
}

/// A container whose copy takes [`Held::held`] bytes.
pub trait Held: Clone {
    fn held(&self) -> usize;
}

impl<T: Clone> Held for Vec<T> {
    fn held(&self) -> usize {
        std::mem::size_of_val(self.as_slice())
    }
}

/// `rc`'s container to change: its own when nobody else holds it, else a copy, or the fault when there is
/// no room for one (`Rc::make_mut`).
#[inline]
pub fn own<T: Held>(rc: &mut Rc<T>) -> Result<&mut T, String> {
    if Rc::strong_count(rc) != 1 && !fits(rc.held()) {
        return Err(refused(()));
    }
    Ok(Rc::make_mut(rc))
}

/// Refuse `count` more elements of `T` when they cannot fit, or when no size can hold them.
pub fn admit<T>(count: usize) -> Result<(), String> {
    if fits(product(count, std::mem::size_of::<T>())?) {
        Ok(())
    } else {
        Err(refused(()))
    }
}

/// The `n` items of `xs`, each with `inner` bytes of its own outside its place.
pub fn collect<T>(
    n: usize,
    inner: usize,
    xs: impl IntoIterator<Item = T>,
) -> Result<Vec<T>, String> {
    collect_of(n, product(n, inner)?, xs)
}

/// The `n` items of `xs`, which have `inner` bytes together outside their places. One request for all of
/// it: two requests with nothing written between them would each see the same free memory.
pub fn collect_of<T>(
    n: usize,
    inner: usize,
    xs: impl IntoIterator<Item = T>,
) -> Result<Vec<T>, String> {
    let places = product(n, std::mem::size_of::<T>())?;
    admit::<u8>(places.checked_add(inner).ok_or_else(|| refused(()))?)?;
    let mut out = Vec::new();
    out.try_reserve_exact(n).map_err(refused)?;
    out.extend(xs);
    Ok(out)
}

/// What the counts of an `Rc`, the length of a `Vec` and the hash of a text take around the contents.
pub const HEADERS: usize = 64;

/// What a list of two values takes outside its place: a pair of `List.zip` or `Map.entries`.
pub const PAIR: usize = std::mem::size_of::<[Value; 2]>() + HEADERS;

/// What an enum value takes outside its place.
pub const ENUM: usize = std::mem::size_of::<super::EnumVal>() + HEADERS;

/// What a map takes outside its place, besides its entries.
pub const MAP: usize = std::mem::size_of::<super::ValueMap<super::Value>>() + HEADERS;

/// `Vec::push` with a refused growth as the fault.
#[inline]
pub fn push<T>(out: &mut Vec<T>, item: T) -> Result<(), String> {
    if out.len() == out.capacity() {
        reserve(out, 4)?;
    }
    out.push(item);
    Ok(())
}

/// How much room to ask for so that `more` elements fit after `len`, given `cap`: `None` when they fit
/// already. It doubles while that fits, then grows by steps large enough to be compared with what is left.
pub(crate) fn growth<T>(len: usize, cap: usize, more: usize) -> Result<Option<usize>, String> {
    let need = len.checked_add(more).ok_or_else(|| refused(()))?;
    if need <= cap {
        return Ok(None);
    }
    let double = need.max(cap.saturating_mul(2)) - len;
    if admit::<T>(double).is_ok() {
        return Ok(Some(double));
    }
    let size = std::mem::size_of::<T>().max(1);
    for step in [LARGE, LAST].map(|bytes| more.max(bytes / size)) {
        if admit::<T>(step).is_ok() {
            return Ok(Some(step));
        }
    }
    Err(refused(()))
}

/// An empty `Vec` with room for exactly `count` elements.
pub fn vec<T>(count: usize) -> Result<Vec<T>, String> {
    let mut v = Vec::new();
    admit::<T>(count)?;
    v.try_reserve_exact(count).map_err(refused)?;
    Ok(v)
}

/// `count` copies of `value`.
pub fn filled<T: Clone>(value: &T, count: usize) -> Result<Vec<T>, String> {
    let mut v = vec(count)?;
    v.resize(count, value.clone());
    Ok(v)
}

/// `a * b`, or the fault when no size can hold it.
pub fn product(a: usize, b: usize) -> Result<usize, String> {
    a.checked_mul(b).ok_or_else(|| refused(()))
}

/// So many bytes are moved to another block to grow. The allocator keeps blocks of this size at hand, but to make one
/// larger it takes a way that costs several times as much.
const SMALL: usize = 512;

/// Room for `more` elements after what `out` holds: `Vec::reserve` with a refused growth as the fault.
pub fn reserve<T>(out: &mut Vec<T>, more: usize) -> Result<(), String> {
    let Some(extra) = growth::<T>(out.len(), out.capacity(), more)? else {
        return Ok(());
    };
    if out.is_empty() || out.capacity() * std::mem::size_of::<T>() > SMALL {
        return out.try_reserve_exact(extra).map_err(refused);
    }
    let mut larger = Vec::new();
    larger
        .try_reserve_exact(out.len() + extra)
        .map_err(refused)?;
    larger.append(out);
    *out = larger;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small block is moved to a larger one by hand, a large one by the allocator: the elements are the same.
    #[test]
    fn a_growing_list_keeps_its_elements() {
        let (mut xs, mut grown) = (Vec::new(), 0);
        for i in 0..5_000u64 {
            let before = xs.capacity();
            push(&mut xs, Box::new(i)).expect("room");
            grown += usize::from(xs.capacity() != before);
        }
        assert!(xs.iter().map(|x| **x).eq(0..5_000));
        assert!((5..40).contains(&grown), "{grown}");
    }

    /// More than any machine's address space holds.
    const ABSURD: usize = 1 << 62;

    #[test]
    fn a_size_no_machine_holds_is_the_fault_not_an_abort() {
        let oom = Err(FAULT_OUT_OF_MEMORY.to_string());
        assert_eq!(string(ABSURD).map(|_| ()), oom);
        assert_eq!(vec::<u8>(ABSURD).map(|_| ()), oom);
        assert_eq!(vec::<[u8; 32]>(usize::MAX / 2).map(|_| ()), oom);
        assert_eq!(filled(&0u8, ABSURD).map(|_| ()), oom);
        assert_eq!(repeated("ab", ABSURD).map(|_| ()), oom);
        assert_eq!(product(ABSURD, 8), Err(FAULT_OUT_OF_MEMORY.to_string()));
    }

    #[test]
    fn a_request_above_the_available_memory_is_refused_before_it_is_written() {
        let Some(free) = crate::mem::available_bytes() else {
            return; // no `/proc`: only the allocator's own answer applies
        };
        assert!(admit::<u8>(free as usize * 2).is_err());
        assert!(admit::<u8>(LARGE / 2).is_ok());
    }
}
