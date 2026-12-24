//! Printer — where a comment goes: on the line it was written on, above what follows it, or at the end of
//! the block it closes.

use super::*;

/// The `{ … }` pairs of a source text, in the order they open.
pub(super) struct Braces {
    pairs: Vec<Pair>,
    /// Each attribute: where it starts, and where what stands after its `]` starts.
    attributes: Vec<(usize, usize)>,
    /// Everything before this offset is printed.
    printed_to: usize,
}

struct Pair {
    open: usize,
    close: usize,
    /// The pair around it.
    around: Option<usize>,
    /// Nothing but comments inside.
    empty: bool,
}

/// Byte offset where a member's source begins.
pub(super) fn member_start(m: &ClassMember) -> usize {
    match m {
        ClassMember::Field { span, .. }
        | ClassMember::Constructor { span, .. }
        | ClassMember::Hook { span, .. } => span.start,
        ClassMember::Method(f) => f.span.start,
    }
}

pub(super) fn resolution_start(r: &Resolution) -> usize {
    match r {
        Resolution::Use { span, .. }
        | Resolution::Rename { span, .. }
        | Resolution::Exclude { span, .. } => span.start,
    }
}

impl Braces {
    pub(super) fn of(src: &str) -> Self {
        let mut pairs: Vec<Pair> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        let mut attributes: Vec<(usize, usize)> = Vec::new();
        // The brackets that are open, and the attribute each opens.
        let mut brackets: Vec<Option<usize>> = Vec::new();
        let tokens = crate::tokenizer::lex(src).unwrap_or_default();
        for (i, t) in tokens.iter().enumerate() {
            match t.kind {
                TokenKind::LBrace => {
                    let around = open.last().copied();
                    open.push(pairs.len());
                    pairs.push(Pair {
                        open: t.span.start,
                        close: usize::MAX,
                        around,
                        empty: matches!(tokens.get(i + 1), Some(n) if n.kind == TokenKind::RBrace),
                    });
                }
                TokenKind::RBrace => {
                    if let Some(p) = open.pop() {
                        pairs[p].close = t.span.start;
                    }
                }
                TokenKind::HashBracket => {
                    brackets.push(Some(attributes.len()));
                    attributes.push((t.span.start, t.span.start));
                }
                TokenKind::LBracket => brackets.push(None),
                TokenKind::RBracket => {
                    if let (Some(Some(a)), Some(n)) = (brackets.pop(), tokens.get(i + 1)) {
                        attributes[a].1 = n.span.start;
                    }
                }
                _ => {}
            }
        }
        Self {
            pairs,
            attributes,
            printed_to: 0,
        }
    }

    /// Where what the attribute at `at` stands above starts.
    pub(super) fn after_attribute(&self, at: usize) -> Option<usize> {
        let next = self.attributes.partition_point(|(start, _)| *start <= at);
        self.attributes[..next].last().map(|(_, after)| *after)
    }

    /// A place inside the first block that opens after `at`.
    pub(super) fn first_after(&self, at: usize) -> Option<usize> {
        let first = self.pairs.get(self.pairs.partition_point(|p| p.open < at));
        first.filter(|p| !p.empty).map(|p| p.open + 1)
    }

    /// Where the block around the statement at `last` closes; for a block with nothing in it, the next
    /// such block not printed yet.
    fn close_of(&self, last: Option<usize>) -> Option<usize> {
        // The last pair that opens before `at` holds it, or one around that pair does.
        let around = |at: usize| {
            let before = self.pairs.partition_point(|p| p.open < at).checked_sub(1);
            let outward = |i: &usize| self.pairs[*i].around;
            let mut pairs = std::iter::successors(before, outward).map(|i| &self.pairs[i]);
            pairs.find(|p| at < p.close)
        };
        let next_empty = || {
            let unprinted = self.pairs.partition_point(|p| p.open < self.printed_to);
            self.pairs[unprinted..].iter().find(|p| p.empty)
        };
        last.map_or_else(next_empty, around).map(|p| p.close)
    }
}

impl Printer<'_> {
    /// Whether an own-line comment is still pending before source offset `before` (used to keep a
    /// commented import from being tightly grouped with the previous import).
    pub(super) fn has_comment_before(&self, before: usize) -> bool {
        let pending = self.comments[self.next_comment..].iter();
        pending
            .take_while(|c| c.span.start < before)
            .any(|c| c.own_line)
    }

    /// Print every comment written before source offset `before`, the start of what is printed next.
    pub(super) fn flush_comments_before(&mut self, before: usize) {
        self.flush_comments_to(before);
        self.braces.printed_to = self.braces.printed_to.max(before);
    }

    fn flush_comments_to(&mut self, end: usize) {
        let comments = self.comments;
        while let Some(c) = comments.get(self.next_comment) {
            if c.span.start >= end {
                break;
            }
            self.next_comment += 1;
            self.comment(c);
        }
    }

    /// Print the comments written after the last item.
    pub(super) fn flush_remaining_comments(&mut self) {
        self.flush_comments_to(usize::MAX);
    }

    /// End a block, the line with its `}` left to the caller: the comments after its last statement (or
    /// member), which starts at `last`, stay inside.
    pub(super) fn end_block(&mut self, last: Option<usize>) {
        if let Some(close) = self.braces.close_of(last) {
            self.flush_comments_to(close);
            self.braces.printed_to = self.braces.printed_to.max(close);
        }
        self.indent -= 1;
    }

    /// The statements of a block, between the lines of its braces.
    pub(super) fn body(&mut self, stmts: &[Stmt]) -> Result<(), String> {
        self.indent += 1;
        for s in stmts {
            self.stmt(s)?;
        }
        self.end_block(stmts.last().map(stmt_start));
        Ok(())
    }

    /// Whether a comment stands in the block printed next, which has `inside` in it (nothing for `None`).
    pub(super) fn commented_block(&self, inside: Option<usize>) -> bool {
        let next = self.comments.get(self.next_comment);
        let close = self.braces.close_of(inside);
        next.zip(close)
            .is_some_and(|(c, close)| c.span.start < close)
    }

    /// One comment: beside the code it was written beside, else on lines of its own. The lines after
    /// the first keep their place under the first.
    fn comment(&mut self, c: &Comment) {
        let start = c.span.start.min(self.src.len());
        let line = self.src[..start].rfind('\n').map_or(0, |i| i + 1);
        let lead = &self.src[line..start];
        let margin = lead.chars().take_while(|ch| ch.is_whitespace()).count();
        let mut lines = c.text.lines();
        let first = lines.next().unwrap_or_default();
        let code_end = self.out.trim_end_matches('\n').len();
        // Nothing may follow a `//` on its line.
        if c.own_line || code_end == 0 || self.line_comment_end == Some(code_end) {
            self.line(first);
        } else {
            self.out.insert_str(code_end, &format!(" {first}"));
        }
        for l in lines {
            let blanks = l.chars().take_while(|ch| ch.is_whitespace()).take(margin);
            let rest = &l[blanks.map(char::len_utf8).sum::<usize>()..];
            match rest.trim_end() {
                "" => self.out.push('\n'),
                rest => self.line(rest),
            }
        }
        if c.kind == CommentKind::Line {
            self.line_comment_end = Some(self.out.trim_end_matches('\n').len());
        }
    }
}
