//! What a program pins for its tests: the clock (`Time.freeze`), the system zone
//! (`Zone.freezeSystem`) and the random numbers (`Random.seed`), with the lifetime of its statics
//! (DEC-789, DEC-865).
//!
//! The pins belong to one thread, as the running program does: every `phg run` starts with none
//! ([`reset`]), and a `phg serve` worker puts back, after each request, the ones its web entry made
//! ([`restore`]). A clock kept in one process-wide value let a request freeze it for every later
//! request, and for those running at the same time on the other workers.

use crate::value::Value;
use std::cell::RefCell;

/// The pinned values; `None` = the real clock, the machine's zone.
#[derive(Clone, Default)]
pub struct Pins {
    pub(super) clock: Option<i64>,
    /// The `Zone` instance of the prelude.
    pub(super) zone: Option<Value>,
    /// Where the seeded generator stands; `None` = the one the whole process shares.
    pub(super) random: Option<u64>,
}

thread_local! {
    static PINS: RefCell<Pins> = const { RefCell::new(Pins { clock: None, zone: None, random: None }) };
}

/// The pins in force.
pub fn current() -> Pins {
    PINS.with_borrow(Clone::clone)
}

/// Put `pins` in force.
pub fn restore(pins: Pins) {
    PINS.set(pins);
}

/// A program starts: nothing is pinned.
pub fn reset() {
    restore(Pins::default());
}

pub(super) fn clock() -> Option<i64> {
    PINS.with_borrow(|p| p.clock)
}

pub(super) fn set_clock(ms: Option<i64>) {
    PINS.with_borrow_mut(|p| p.clock = ms);
}

pub(super) fn zone() -> Option<Value> {
    PINS.with_borrow(|p| p.zone.clone())
}

pub(super) fn set_zone(zone: Option<Value>) {
    PINS.with_borrow_mut(|p| p.zone = zone);
}

pub(super) fn random() -> Option<u64> {
    PINS.with_borrow(|p| p.random)
}

pub(super) fn set_random(state: u64) {
    PINS.with_borrow_mut(|p| p.random = Some(state));
}

#[cfg(test)]
impl Pins {
    pub fn is_set(&self) -> bool {
        self.clock.is_some()
    }
}

#[cfg(test)]
pub fn fixed_clock(ms: i64) -> Pins {
    Pins {
        clock: Some(ms),
        ..Pins::default()
    }
}
