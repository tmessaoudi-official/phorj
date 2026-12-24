//! The variables the code being lifted has declared so far.

use std::collections::HashSet;

/// A set of names that gives back what a block added when the block ends, without a copy for each block.
#[derive(Default)]
pub(in crate::lift::lifter) struct Locals {
    names: HashSet<String>,
    /// The names in the order they were added.
    added: Vec<String>,
}

impl Locals {
    /// Add `name`; false when it is there already.
    pub(in crate::lift::lifter) fn insert(&mut self, name: String) -> bool {
        let new = self.names.insert(name.clone());
        if new {
            self.added.push(name);
        }
        new
    }

    pub(in crate::lift::lifter) fn contains(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub(in crate::lift::lifter) fn names(&self) -> &[String] {
        &self.added
    }

    /// Where a block starts, for [`Locals::end`].
    pub(in crate::lift::lifter) fn begin(&self) -> usize {
        self.added.len()
    }

    /// Forget what was added since `start`.
    pub(in crate::lift::lifter) fn end(&mut self, start: usize) {
        for name in self.added.drain(start..) {
            self.names.remove(&name);
        }
    }
}
