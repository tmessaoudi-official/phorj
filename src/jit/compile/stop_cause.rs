//! What the context of a stopped run still shows of the reason ([`Compiled::stop_cause`]).

use super::*;

impl Compiled {
    /// Why the last run stopped, as far as its context tells: native code has one exit for every case it does not
    /// take. Asked before the next run, which resets the context.
    pub(crate) fn stop_cause(&self) -> &'static str {
        let (sets, slots) = match &*self.ub_ctx_cache.borrow() {
            Some(ctx) => ctx.what_is_full(),
            None => (false, false),
        };
        match (sets, slots) {
            (true, _) => "no room left for its sets",
            (_, true) => "an exception, a fault, an overflow or a case native code does not take; little or no space is left for its lists and maps",
            _ => "an exception, a fault, an overflow or a case native code does not take",
        }
    }
}
