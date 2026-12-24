//! What hover shows of a local binding: its declaration as it is written, on one line.

use crate::token::{Span, Token, TokenKind};

/// Longer than this, a declaration is cut and ends in `…`.
const LONGEST: usize = 200;

/// The text of the binding at `span`, up to what ends it: a `;`, or a `,` or a closing bracket that is not its own. So
/// `var x = f(1, 2);` shows `var x = f(1, 2)` and a parameter `int n` shows `int n`. One that opens a block is cut
/// there and ends in `…`.
///
/// The text is read as tokens: a delimiter in a string, in a hole of one or in a comment ends nothing. One that does
/// not lex, which a file being typed may not, is shown up to the end of its line.
pub fn local_signature_text(text: &str, span: Span) -> String {
    let rest = &text[span.start.min(text.len())..];
    let (mut cut, mut more) = match crate::tokenizer::lex(rest) {
        Ok(tokens) => end_of(&tokens, rest.len()),
        Err(_) => (rest.find('\n').unwrap_or(rest.len()), false),
    };
    if cut > LONGEST {
        more = true;
        cut = (0..=LONGEST)
            .rev()
            .find(|i| rest.is_char_boundary(*i))
            .unwrap_or(0);
    }
    let text = rest[..cut].split_whitespace().collect::<Vec<_>>().join(" ");
    if more {
        format!("{text} …")
    } else {
        text
    }
}

fn ends_a_value(k: &TokenKind) -> bool {
    matches!(
        k,
        TokenKind::Int(_)
            | TokenKind::Float(_)
            | TokenKind::Decimal(..)
            | TokenKind::Str(_)
            | TokenKind::Ident(_)
            | TokenKind::True
            | TokenKind::False
            | TokenKind::Null
            | TokenKind::This
            | TokenKind::RParen
            | TokenKind::RBracket
    )
}

fn starts_a_statement(k: &TokenKind) -> bool {
    matches!(
        k,
        TokenKind::Ident(_)
            | TokenKind::Mutable
            | TokenKind::Return
            | TokenKind::If
            | TokenKind::For
            | TokenKind::While
            | TokenKind::This
    )
}

/// Where the declaration `tokens` start with ends, and whether it goes on after that.
fn end_of(tokens: &[Token], len: usize) -> (usize, bool) {
    let mut depth = 0usize;
    // `<` and `>` are brackets in the type alone; after `=` they compare.
    let mut in_type = true;
    let mut last: Option<&Token> = None;
    for t in tokens {
        // The `;` is not typed yet, and the next statement has begun.
        let next = depth == 0
            && last.is_some_and(|l| l.span.line < t.span.line && ends_a_value(&l.kind))
            && starts_a_statement(&t.kind);
        if next {
            return (t.span.start, false);
        }
        last = Some(t);
        match &t.kind {
            TokenKind::LBrace => return (t.span.start, true),
            TokenKind::Semicolon | TokenKind::Eof => return (t.span.start.min(len), false),
            TokenKind::Comma | TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace
                if depth == 0 =>
            {
                return (t.span.start, false);
            }
            TokenKind::LParen | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBracket => depth -= 1,
            TokenKind::Lt if in_type => depth += 1,
            TokenKind::Gt if in_type => depth = depth.saturating_sub(1),
            TokenKind::Eq => in_type = false,
            _ => {}
        }
    }
    (len, false)
}
