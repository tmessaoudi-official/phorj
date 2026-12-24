//! Lexer: tagged templates (`html"…"`, `tag"…"`), with the place of each hole.

use super::*;

impl Lexer<'_> {
    /// Scan the body of a tagged-template literal `tag"…"` (the `tag` prefix is already consumed; the
    /// cursor sits on the opening `"`). The body is captured exactly like [`Self::scan_string`] —
    /// same escapes (`\n \t \r \\ \"`), multi-byte UTF-8 and raw newlines copied verbatim, so a
    /// tagged template spans lines for free — and `{`/`}` are preserved verbatim: the interpolation
    /// split *and* the per-tag desugar happen in the parser/checker, not here. The only difference
    /// from `scan_string` is the token kind, which carries the `tag` name alongside the raw body so
    /// the parser can route `html"…"` to the html desugarer and every other tag to `E-UNKNOWN-TAG`.
    pub(super) fn scan_tagged_template(
        &mut self,
        tag: String,
        start: usize,
        line: u32,
        col: u32,
    ) -> Result<Token, Diagnostic> {
        self.bump(); // opening quote
        let mut bytes: Vec<u8> = Vec::new();
        let mut holes = Vec::new();
        loop {
            let (el, ec) = (self.line, self.col);
            match self.bump() {
                None => {
                    return Err(Diagnostic::new(
                        Stage::Lex,
                        "unterminated tagged-template literal",
                        line,
                        col,
                    ))
                }
                Some(b'"') => break,
                Some(b'\\') => match self.bump() {
                    Some(b'n') => bytes.push(b'\n'),
                    Some(b't') => bytes.push(b'\t'),
                    Some(b'r') => bytes.push(b'\r'),
                    Some(b'\\') => bytes.push(b'\\'),
                    Some(b'"') => bytes.push(b'"'),
                    Some(other) => {
                        return Err(Diagnostic::new(
                            Stage::Lex,
                            format!("invalid escape \\{}", other as char),
                            el,
                            ec,
                        ))
                    }
                    None => {
                        return Err(Diagnostic::new(
                            Stage::Lex,
                            "unterminated tagged-template literal",
                            line,
                            col,
                        ))
                    }
                },
                Some(other) => {
                    if other == b'{' {
                        holes.push(crate::token::HolePlace {
                            at: bytes.len(),
                            start: self.pos,
                            line: self.line,
                            col: self.col,
                        });
                    }
                    bytes.push(other);
                }
            }
        }
        let value = String::from_utf8(bytes).expect("source tagged-template body is valid UTF-8");
        Ok(Token {
            kind: TokenKind::TaggedTemplate(tag, value, holes),
            span: Span {
                start,
                len: self.pos - start,
                line,
                col,
            },
        })
    }
}
