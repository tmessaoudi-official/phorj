//! PHP-lift parser — its use of the nesting limits (`crate::nesting`), the mirror of
//! `crate::parser`'s `depth.rs`.

use super::*;
use crate::nesting::TooDeep;

impl PParser {
    /// Run `f` one nesting level deeper. `what` names the construct in the refusal.
    pub(super) fn nested<T>(
        &mut self,
        what: &str,
        f: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        if let Err(e) = self.nesting.enter() {
            return Err(self.too_deep(what, &e));
        }
        let r = f(self);
        self.nesting.leave();
        r
    }

    /// Read one chain of expression nodes: each [`Self::link`] inside `f` adds a level on top of what
    /// this chain wraps.
    pub(super) fn chain<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let outer = self.nesting.open();
        let r = f(self);
        self.nesting.close(outer);
        r
    }

    /// The expression just read is about to become the child of a new node.
    pub(super) fn link(&mut self) -> Result<(), String> {
        self.nesting
            .link()
            .map_err(|e| self.too_deep("expression", &e))
    }

    /// One more `elseif` of the chain being read: Phorj stores it nested in the `else` before it.
    /// Pair with [`Self::leave_else_ifs`].
    pub(super) fn else_if(&mut self) -> Result<(), String> {
        self.nesting
            .else_if()
            .map_err(|e| self.too_deep("`elseif` chain", &e))
    }

    pub(super) fn leave_else_ifs(&mut self, count: usize) {
        self.nesting.leave_else_ifs(count);
    }

    fn too_deep(&self, what: &str, e: &TooDeep) -> String {
        self.err(&format!("{what} nests too deeply (limit {})", e.0))
    }
}
