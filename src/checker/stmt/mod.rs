//! `impl Checker` — stmt cluster, split by statement family.

use super::*;

mod core;
mod destructure;
mod flow;
mod iter_elem;
pub(super) mod jumps;
mod literals;
mod narrow;
mod using;
mod var_decl;

/// The signature a call without arguments runs: `for` and `using` call `hasNext()`, `next()` and
/// `close()`, whatever other overloads the class declares beside them.
fn plain_sig(set: &[FnSig]) -> Option<&FnSig> {
    set.iter()
        .find(|s| s.params.is_empty())
        .or_else(|| set.first())
}
