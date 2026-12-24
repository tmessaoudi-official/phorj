//! The parser's use of the nesting limits (`crate::nesting`), and the bound on what or-patterns copy.

use super::*;
use crate::limits::{MAX_FINALLY_COPIES, MAX_OR_PATTERN_COPIES};

/// What a parser read and copied so far, in tokens.
#[derive(Clone, Copy, Default)]
pub(super) struct Copies {
    /// Copied by or-patterns, and by `finally` blocks.
    alternatives: usize,
    finallys: usize,
    /// Read by interpolation parsers, and the length of the literals read, in tokens of 16 bytes.
    holes: usize,
    text: usize,
    /// The ways out of the function being read: `return`, `break`, `continue`, `?`, their copies too.
    exits: usize,
}

/// A place in the text a copy would repeat.
#[derive(Clone, Copy)]
pub(super) struct Mark {
    size: usize,
    exits: usize,
}

impl Copies {
    pub(super) fn read(&mut self, token: &TokenKind) {
        self.text += match token {
            TokenKind::Str(parts) => parts
                .iter()
                .map(|p| match p {
                    crate::token::StrSeg::Lit(s) => s.len() / 16,
                    crate::token::StrSeg::Interp(..) => 0,
                })
                .sum(),
            TokenKind::Bytes(b) => b.len() / 16,
            TokenKind::TaggedTemplate(_, body, _) => body.len() / 16,
            TokenKind::Return | TokenKind::Break | TokenKind::Continue => {
                self.exits += 1;
                0
            }
            _ => 0,
        };
    }
}

impl Parser {
    /// A postfix `?` leaves its function, as a `return` does; the `?` of a type is no way out.
    pub(super) fn count_propagate(&mut self) {
        self.copies.exits += 1;
    }

    /// Run `f` one nesting level deeper. `what` names the construct in the refusal.
    pub(super) fn nested<T>(
        &mut self,
        what: &str,
        f: impl FnOnce(&mut Self) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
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
        f: impl FnOnce(&mut Self) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        let outer = self.nesting.open();
        let r = f(self);
        self.nesting.close(outer);
        r
    }

    /// The expression just read is about to become the child of a new node.
    pub(super) fn link(&mut self) -> Result<(), Diagnostic> {
        self.nesting
            .link()
            .map_err(|e| self.too_deep("expression", &e))
    }

    fn too_deep(&self, what: &str, e: &TooDeep) -> Diagnostic {
        self.error_msg(format!("{what} nests too deeply (limit {})", e.0))
    }

    /// `f`, one `else if` further down the chain.
    pub(super) fn else_if<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        if let Err(e) = self.nesting.else_if() {
            return Err(self.too_deep("`else if` chain", &e));
        }
        let r = f(self);
        self.nesting.leave_else_ifs(1);
        r
    }

    /// Parse `tokens`, the source of one interpolation of this parser's file, as one expression.
    pub(super) fn parse_hole(&mut self, tokens: Vec<Token>) -> Result<Expr, Diagnostic> {
        let mut sub = Parser::new(tokens);
        sub.nesting = self.nesting.inner();
        sub.copies = self.copies;
        let e = sub.parse_expr()?;
        sub.expect(&TokenKind::Eof, "end of interpolation expression")?;
        self.nesting.absorb(&sub.nesting);
        self.copies = sub.copies;
        self.copies.holes += sub.pos;
        Ok(e)
    }

    /// Where the cursor stands in the text a copy would repeat: its own tokens, plus what was copied
    /// or read from interpolations and literals on the way.
    pub(super) fn copy_mark(&self) -> Mark {
        let c = &self.copies;
        let copied = c.alternatives.saturating_add(c.finallys);
        Mark {
            size: copied.saturating_add(self.pos + c.holes + c.text),
            exits: c.exits,
        }
    }

    /// The tokens `times` more copies of everything read since `mark` hold, the ways out among them
    /// counted. Copies made inside that text count again, because they are copied too: that is how
    /// nested ones multiply.
    fn copies_since(&mut self, mark: Mark, times: usize) -> usize {
        let now = self.copy_mark();
        let exits = (now.exits - mark.exits).saturating_mul(times);
        self.copies.exits = self.copies.exits.saturating_add(exits);
        (now.size - mark.size).saturating_mul(times)
    }

    /// An or-pattern copies the arm read since `mark` `times` times.
    pub(super) fn count_alternatives(
        &mut self,
        mark: Mark,
        times: usize,
    ) -> Result<(), Diagnostic> {
        let size = self.copies_since(mark, times);
        self.copies.alternatives = self.copies.alternatives.saturating_add(size);
        if self.copies.alternatives > MAX_OR_PATTERN_COPIES {
            return Err(self
                .error_msg("the or-patterns of this file copy too much code")
                .with_code("E-OR-PATTERN-SIZE")
                .with_hint(
                    "every alternative of `a | b => body` gets its own copy of the body, and nested \
                     matches multiply; move the inner match into a function",
                ));
        }
        Ok(())
    }

    /// The `finally` read since `block` is written once more for each way out of its `try`, which starts
    /// at `start` and has `catches` clauses.
    pub(super) fn count_finally(
        &mut self,
        start: Mark,
        block: Mark,
        catches: usize,
    ) -> Result<(), Diagnostic> {
        let ways = (1 + 2 * catches).saturating_add(block.exits - start.exits);
        let size = self.copies_since(block, ways);
        self.copies.finallys = self.copies.finallys.saturating_add(size);
        // A long file may copy more: blocks beside each other grow with its length and do not multiply.
        if self.copies.finallys > MAX_FINALLY_COPIES.saturating_add(self.pos.saturating_mul(32)) {
            return Err(self
                .error_msg("the `finally` blocks of this file copy too much code")
                .with_code("E-FINALLY-SIZE")
                .with_hint(
                    "every way out of a `try` runs its own copy of the `finally`, and one inside \
                     another multiplies; move the inner `try` into a function",
                ));
        }
        Ok(())
    }

    /// Read a function's own body: a way out of it leaves no `try` around it.
    pub(super) fn own_exits<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        let around = self.copies.exits;
        let r = f(self);
        self.copies.exits = around;
        r
    }
}
