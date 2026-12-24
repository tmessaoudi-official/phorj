//! The parser's use of the nesting limits (`crate::nesting`), and the bound on what or-patterns copy.

use super::*;
use crate::limits::MAX_OR_PATTERN_COPIES;

impl Parser {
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
        sub.copied = self.copied;
        let e = sub.parse_expr()?;
        sub.expect(&TokenKind::Eof, "end of interpolation expression")?;
        self.nesting.absorb(&sub.nesting);
        self.copied = sub.copied;
        self.hole_tokens += sub.hole_tokens + sub.pos;
        Ok(e)
    }

    /// Where the cursor stands in the text a copy would repeat: its own tokens, plus what was copied
    /// or read from interpolations on the way.
    pub(super) fn copy_mark(&self) -> usize {
        self.pos + self.hole_tokens + self.copied
    }

    /// `times` more copies of everything read since `mark`. Copies made inside that text count again,
    /// because they are copied too: that is how nested or-patterns multiply.
    pub(super) fn count_copies(&mut self, mark: usize, times: usize) -> Result<(), Diagnostic> {
        let size = self.copy_mark() - mark;
        self.copied = self.copied.saturating_add(size.saturating_mul(times));
        if self.copied > MAX_OR_PATTERN_COPIES {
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
}
