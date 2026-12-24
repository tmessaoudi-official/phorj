//! How deep a source file may nest, counted while it is parsed — one definition for the Phorj parser
//! (`crate::parser`) and the PHP parser of the lifter (`crate::lift::parser`).
//!
//! Every walker of a syntax tree (checker, printer, compiler, interpreter, transpiler, the tree's own
//! `Drop`) recurses along it, so a tree without a bound ends the process instead of failing with a
//! message. A tree grows along a path in three ways, and each has its counter here:
//!
//! * the parser itself recurses (parentheses, blocks, types, patterns): [`Nesting::enter`];
//! * a loop of the parser wraps what it has already read — `a.b.c`, `1 + 1 + 1`, `f()()` — which costs
//!   the parser no stack but gives the tree one level per link: [`Nesting::link`];
//! * an `else if` chain, which is written flat and stored nested: [`Nesting::else_if`].

use crate::limits::{MAX_ELSE_IF_CHAIN, MAX_EXPR_DEPTH, MAX_NEST_DEPTH};

/// The limit that was passed.
#[derive(Debug, PartialEq)]
pub(crate) struct TooDeep(pub(crate) usize);

#[derive(Default)]
pub(crate) struct Nesting {
    /// Open parser recursions.
    depth: usize,
    /// An upper bound of the height of every expression read in the current scope (see [`Self::open`]).
    height: usize,
    /// `else if` links above the cursor, over all the `if` statements it is inside.
    else_ifs: usize,
}

impl Nesting {
    /// Go one parser recursion deeper. Pair with [`Self::leave`] on every path that got an `Ok`.
    pub(crate) fn enter(&mut self) -> Result<(), TooDeep> {
        if self.depth >= MAX_NEST_DEPTH {
            return Err(TooDeep(MAX_NEST_DEPTH));
        }
        self.depth += 1;
        Ok(())
    }

    pub(crate) fn leave(&mut self) {
        self.depth -= 1;
    }

    /// Start measuring one chain: links count from the height of what THIS chain wraps, not from a
    /// sibling's. Returns the enclosing scope's height for [`Self::close`].
    pub(crate) fn open(&mut self) -> usize {
        std::mem::take(&mut self.height)
    }

    /// The chain is read: the enclosing scope is as high as its highest part.
    pub(crate) fn close(&mut self, outer: usize) {
        self.height = self.height.max(outer);
    }

    /// The expression just read becomes the child of a new node.
    pub(crate) fn link(&mut self) -> Result<(), TooDeep> {
        self.height += 1;
        if self.height > MAX_EXPR_DEPTH {
            return Err(TooDeep(MAX_EXPR_DEPTH));
        }
        Ok(())
    }

    /// One more `else if` below the ones already open. Pair with [`Self::leave_else_ifs`].
    pub(crate) fn else_if(&mut self) -> Result<(), TooDeep> {
        if self.else_ifs >= MAX_ELSE_IF_CHAIN {
            return Err(TooDeep(MAX_ELSE_IF_CHAIN));
        }
        self.else_ifs += 1;
        Ok(())
    }

    pub(crate) fn leave_else_ifs(&mut self, count: usize) {
        self.else_ifs -= count;
    }

    /// The counters of a parser that reads a part of this one's source (an interpolation), so nesting
    /// cannot start again from zero inside a string.
    pub(crate) fn inner(&self) -> Self {
        Nesting {
            depth: self.depth,
            height: 0,
            else_ifs: self.else_ifs,
        }
    }

    /// Take back what [`Self::inner`]'s parser measured.
    pub(crate) fn absorb(&mut self, inner: &Self) {
        self.close(inner.height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recursion_and_else_if_limits_are_exact_and_released() {
        let mut n = Nesting::default();
        for _ in 0..MAX_NEST_DEPTH {
            n.enter().unwrap();
        }
        assert_eq!(n.enter(), Err(TooDeep(MAX_NEST_DEPTH)));
        assert_eq!(n.inner().enter(), Err(TooDeep(MAX_NEST_DEPTH)));
        n.leave();
        n.enter().unwrap();
        for _ in 0..MAX_ELSE_IF_CHAIN {
            n.else_if().unwrap();
        }
        assert_eq!(n.else_if(), Err(TooDeep(MAX_ELSE_IF_CHAIN)));
        n.leave_else_ifs(MAX_ELSE_IF_CHAIN);
        n.else_if().unwrap();
    }

    #[test]
    fn siblings_share_a_height_and_links_add_to_it() {
        let mut n = Nesting::default();
        let outer = n.open();
        for _ in 0..1000 {
            // a thousand sibling chains of three links each
            let o = n.open();
            for _ in 0..3 {
                n.link().unwrap();
            }
            n.close(o);
        }
        for _ in 0..MAX_EXPR_DEPTH - 3 {
            n.link().unwrap();
        }
        assert_eq!(n.link(), Err(TooDeep(MAX_EXPR_DEPTH)));
        n.close(outer);
    }
}
