//! How many elements the `Update` natives copied because their collection was shared: the measure the
//! in-place tests assert (`vm::tests_reuse`), since a clock would not tell a copy from a slow machine.
//! Outside tests it counts nothing.

#[cfg(test)]
thread_local! {
    static COPIED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// An `Update` native copied `n` elements.
#[inline]
pub fn note_copy(n: usize) {
    #[cfg(test)]
    COPIED.with(|c| c.set(c.get() + n as u64));
    #[cfg(not(test))]
    let _ = n;
}

/// Elements copied on this thread so far.
#[cfg(test)]
pub fn copied() -> u64 {
    COPIED.with(std::cell::Cell::get)
}
