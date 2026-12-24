//! Token kinds + `Span` (byte range plus line/col), produced by the tokenizer and consumed by the
//! parser. `Span` is the single source of source-position truth threaded into
//! `diagnostic::Diagnostic` for every front-end stage.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize, // byte offset into source
    pub len: usize,
    pub line: u32, // 1-based
    pub col: u32,  // 1-based
}

/// Injected (Core prelude) source is re-based to offsets `>= INJECTED_SPAN_BASE`, so a span there can
/// never equal a user-file span (DEC-252) and user-facing rules can tell the two apart (DEC-459).
/// Lives here rather than in `cli` so the checker can consult it without a `cli` dependency.
pub const INJECTED_SPAN_BASE: usize = 1 << 28;

impl Span {
    /// Whether this span belongs to an injected prelude fragment rather than a user file.
    pub fn is_injected(&self) -> bool {
        self.start >= INJECTED_SPAN_BASE
    }
}

/// A source comment, captured by the tokenizer's [`crate::tokenizer::lex_with_comments`] side-channel (the
/// formatter `phg format` needs comments, which the normal token stream discards). `text` is the raw
/// comment including its `//` or `/* */` markers (trailing whitespace trimmed for a line comment).
/// `own_line` is true when only whitespace precedes the comment on its source line (an own-line
/// comment formats above the following node; otherwise it is a trailing comment on the prior node).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub span: Span,
    pub text: String,
    pub kind: CommentKind,
    pub own_line: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentKind {
    /// `// …` to end of line.
    Line,
    /// `/* … */` (may span lines) — an ordinary comment, carrying no documentation meaning.
    Block,
    /// `/** … */` — a DOC comment (DEC-419), the documentation attached to the declaration that
    /// follows it. Distinct from [`CommentKind::Block`] so tooling can tell "documentation" from "a
    /// note to the next reader"; `phg lsp` renders it on hover.
    ///
    /// PHPDoc's spelling on purpose: phorj transpiles to PHP, where `/** … */` IS the docblock, so the
    /// same bytes mean the same thing on both sides of the boundary (and a PHP→phorj lift can read them
    /// back). `///` was considered and rejected — it has no PHPDoc counterpart, so it would need
    /// translating in both directions.
    Doc,
}

/// Where the source of one `{…}` of a tagged template starts: `at` is the index of its `{` in the body
/// (escapes expanded), the rest is the place of the byte after it in the file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HolePlace {
    pub at: usize,
    pub start: usize,
    pub line: u32,
    pub col: u32,
}

/// One segment of a lexed string literal. The tokenizer splits interpolation (`{expr}`) from literal
/// runs because only the tokenizer knows whether a `{` is a real interpolation brace or a `\{` literal
/// escape — a parser-side split on a flat, escape-expanded value couldn't tell them apart (a literal
/// `\{` and a `\\{` collapse to the same bytes). Literal runs have their escapes already expanded
/// (`\n`, `\u{…}`, `\{`→`{`, …); interpolation segments carry the **raw** inner expression source,
/// re-lexed + parsed by the parser. A raw string (`r"…"`) is a single `Lit` with no escapes.
#[derive(Debug, Clone, PartialEq)]
pub enum StrSeg {
    /// An escape-expanded literal run.
    Lit(String),
    /// The raw source between `{` and `}` — a Phorj expression the parser re-lexes and parses — plus
    /// the **absolute byte offset** of that inner source in the original file. The parser adds this
    /// offset to every re-lexed token's `Span.start`, so an interpolated expression's nodes carry
    /// globally-unique source positions (a fresh sub-tokenizer would otherwise restart spans at 0, making
    /// two interpolations' nodes collide — fatal for any span-keyed rewrite, e.g. UFCS Slice 6). Only
    /// `start` is offset; `line`/`col` keep the sub-tokenizer's values (diagnostics inside interpolation
    /// are unchanged). With an escaped char before a token the offset is approximate but still unique.
    /// DEC-486-adjacent fix (INTERP-LINE-RESET / W0-5, 2026-09-02): the third and fourth fields are the
    /// 1-based LINE and COLUMN of that inner source's first byte, so the parser can re-base the re-lexed
    /// tokens' `line`/`col` too — before this only `start` was re-based, so every diagnostic and VM
    /// fault raised inside an interpolation reported line 1.
    Interp(String, usize, u32, u32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // literals
    Int(i64),
    Float(f64),
    /// A `decimal` literal `19.99d` (M-NUM S1), carrying its text-parsed `(unscaled, scale)` so
    /// trailing zeros set the scale. Lexed when a numeric literal is immediately followed by `d` (no
    /// space, no exponent — `1e3d` is rejected).
    Decimal(i128, u8),
    /// A string literal, pre-split into literal + interpolation segments (the tokenizer owns the split
    /// so `\{` literal braces are unambiguous). Empty vec = the empty string `""`.
    Str(Vec<StrSeg>),
    Bytes(Vec<u8>), // `b"…"` raw byte-string literal (no interpolation)
    /// A tagged-template literal `tag"…body…"` — ANY identifier immediately followed by `"` (no
    /// whitespace): `html"…"`, `sql"…"`, … . Carries `(tag, body)`; the body's interpolation split
    /// and the per-tag desugar are deferred to the parser/checker (the tokenizer only captures the
    /// raw body, exactly as the former `html"…"` special-case did). The two reserved string prefixes
    /// `r"…"` (raw) and `b"…"` (bytes) are lexed earlier and are NOT tags. Third, where the source of
    /// each `{` starts, in the order they stand in the body.
    TaggedTemplate(String, String, Vec<HolePlace>),
    Ident(String),
    // keywords
    Function,
    Class,
    Enum,
    Constructor,
    Trait,
    Const,
    /// `open` — the extensibility opt-in (M-RT S6). A class is `open class` to allow `extends`; a
    /// method is `open function` to allow override. Final-by-default everywhere else, so the `final`
    /// keyword is retired (redundant). Mirrors the `mutable`/immutable-default house rule.
    Open,
    /// `abstract` — a class with unimplemented methods (M-RT S6b). An `abstract class` cannot be
    /// instantiated (`E-ABSTRACT-INSTANTIATE`) and may declare bodyless `abstract function` methods a
    /// concrete subclass must implement (`E-ABSTRACT-UNIMPL`); an abstract method is implicitly `open`.
    /// Abstract implies extensible (sets `open`).
    Abstract,
    /// `sealed` on a class or interface (W5-3) — a **closed hierarchy**: its permitted subtypes are
    /// exactly those declared in the whole program, so a `match` over the sealed base type is
    /// exhaustiveness-checked with no `_` (DEC-179; model = XL-003, "none beyond a keyword"). A sealed
    /// class is extensible (implies `open`); the modifier itself is compile-time-only (PHP has no
    /// sealed classes — it erases, like a type alias).
    Sealed,
    Public,
    Private,
    Protected,
    /// `internal` — package-level declaration visibility (visibility modifiers). Distinct from the
    /// member modifiers above; recognized as a top-level declaration prefix.
    Internal,
    Return,
    If,
    Else,
    For,
    While,
    Do,
    Break,
    Continue,
    In,
    Match,
    Import,
    Package,
    This,
    True,
    False,
    Null,
    New,
    Instanceof,
    Interface,
    Implements,
    Extends,
    // (`var` is a contextual keyword — it lexes as `Ident("var")`, not a dedicated token; see the
    // tokenizer keyword table and `Parser::at_var_decl`.)
    Mutable,
    Static,
    With,
    TypeKw,
    // M-faults Slice 2b — exception keywords.
    Throw,
    Try,
    Catch,
    Finally,
    /// `throws T (| T)*` clause on a function signature (M-faults 2b). Distinct from `throw` (the
    /// statement); the tokenizer matches the full word so `throws` never lexes as `throw` + `s`.
    Throws,
    // punctuation / operators
    Dot,
    DotDot,    // `..` exclusive range
    DotDotEq,  // `..=` inclusive range
    DotDotDot, // `...` variadic param (`int ...nums`) + spread call-arg (`f(...list)`) — DEC-298/299
    Semicolon,
    Comma,
    Colon,
    /// `::` — the class/type-level member-access separator (DEC-207). Accepted, preserved, and
    /// rendered as an alternative to `.` for static/class-level access; purely syntactic (the
    /// `Expr::Member.sep` field records which was written). No enforcement in this scaffold.
    ColonColon,
    Question,
    QuestionQuestion, // `??` null-coalesce
    QuestionDot,      // `?.` safe (nullsafe) access
    Arrow,
    FatArrow,
    Pipe,
    /// A lone `|` — the union-type separator `A | B` (M-RT S4). Distinct from `|>` (`Pipe`) and
    /// `||` (`OrOr`); the tokenizer's two-char dispatch claims those first, so a bare `|` falls through
    /// to this single-char token.
    Bar,
    /// A lone `&` — the intersection-type separator `A & B` (M-RT S5). Distinct from `&&` (`AndAnd`),
    /// which the tokenizer's two-char dispatch claims first, so a bare `&` falls through to this
    /// single-char token. Binds tighter than `|` in `parse_type` (`A | B & C` ≡ `A | (B & C)`).
    /// In *expression* position `&` is bitwise-AND (primitives P2); type-vs-expr is decided by the
    /// parsing context, never the token.
    Amp,
    /// `^` — bitwise XOR (primitives P2); expression-only.
    Caret,
    /// `~` — unary bitwise NOT (primitives P2); expression-only.
    Tilde,
    /// `<<` — bitwise shift-left (primitives P2). Shift-*right* `>>` is intentionally NOT a token: it
    /// is two adjacent `Gt` handled in `parse_binary`, so nested generics (`List<List<int>>`) still
    /// close with two `>`.
    Shl,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    /// `#[` — opens a PHP-8-style attribute group (`#[Route("GET", "/p")]`, M6 W2). The matching close
    /// reuses `RBracket`. A bare `#` is not a token (raw-string `r#"…"#` is lexed in the string path).
    HashBracket,
    Lt,
    Gt,
    Le,
    Ge,
    /// `<=>` three-way comparison (DEC-505, as amended by DEC-512). Claimed by the THREE-char
    /// maximal-munch block, ahead of the two-char `<=` — otherwise `a <=> b` lexes as `Le` then `Gt`
    /// and the parser reports `expected an expression, found `>``.
    Spaceship,
    EqEq,
    NotEq,
    Eq,
    Bang,
    Plus,
    Minus,
    Star,
    /// `**` power operator (Phase 1 operators slice). Right-associative, binds tighter than `*`.
    StarStar,
    Slash,
    Percent,
    AndAnd,
    OrOr,
    // compound-assignment + increment/decrement (M-mut.2). Each desugars in the parser into the
    // `Stmt::Assign` from M-mut.1 (`x += e` ⟶ `x = x + e`), so no backend learns a new form.
    PlusEq,             // `+=`
    MinusEq,            // `-=`
    StarEq,             // `*=`
    SlashEq,            // `/=`  (routes through __phorj_div on transpile, via BinaryOp::Div)
    PercentEq,          // `%=`  (routes through __phorj_rem on transpile, via BinaryOp::Rem)
    PlusPlus,           // `++`  (statement form `x++` only)
    MinusMinus,         // `--`  (statement form `x--` only)
    QuestionQuestionEq, // `??=` null-coalesce-assign (three-char; longest-match ahead of `??`)
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Does a `/*`-comment starting at `at` open a DOC comment (`/** … */`) rather than a plain block?
///
/// THE single source of this rule (DEC-419): the tokenizer calls it to pick [`CommentKind`], and the
/// LSP calls it to find the doc text above a declaration. Two independent spellings of "is this a doc
/// comment" would drift, and the drift would be invisible — highlighted as documentation in the editor
/// while hover showed nothing.
///
/// True iff the bytes at `at` are `/**` AND the byte after is not `/`. That exclusion is what keeps
/// `/**/` an ordinary EMPTY block comment rather than an unterminated doc comment. `/***/` does count
/// as a doc comment whose body is `*` — a harmless corner, called out so it is a decision and not an
/// accident.
pub fn opens_doc_comment(src: &[u8], at: usize) -> bool {
    src.get(at) == Some(&b'/')
        && src.get(at + 1) == Some(&b'*')
        && src.get(at + 2) == Some(&b'*')
        && src.get(at + 3) != Some(&b'/')
}

impl TokenKind {
    /// The token as a USER sees it in their own source — `` `;` ``, not `Semicolon`.
    ///
    /// `Parser::error` used to format the found token with `{:?}`, so the most common diagnostic in
    /// the language read *"expected an expression, found Semicolon"*. `Semicolon` is the name of a
    /// Rust enum variant; it appears nowhere in the user's file, and nothing tells them it means `;`.
    /// Measured 2026-08-08 while auditing uncoded diagnostics — the lexer/parser class is both
    /// codeless and, until now, spoke in the compiler's vocabulary rather than the language's.
    ///
    /// Punctuation and keywords render as their exact source spelling. Literal-bearing variants
    /// render as a CATEGORY (`a string literal`) rather than their contents, because the span already
    /// points at the text and echoing it twice adds nothing. The `_ =>` fallback keeps this total
    /// without pinning every future variant: an unmapped token degrades to today's debug rendering
    /// rather than failing to compile, which is the right trade for a message-formatting helper.
    pub fn describe(&self) -> String {
        let s = match self {
            TokenKind::Int(_) => "an integer literal",
            TokenKind::Float(_) => "a float literal",
            TokenKind::Decimal(..) => "a decimal literal",
            TokenKind::Str(_) => "a string literal",
            TokenKind::Bytes(_) => "a bytes literal",
            TokenKind::TaggedTemplate(..) => "a tagged template",
            TokenKind::Ident(name) => return format!("`{name}`"),
            TokenKind::Eof => "end of file",
            TokenKind::Semicolon => "`;`",
            TokenKind::Comma => "`,`",
            TokenKind::Colon => "`:`",
            TokenKind::ColonColon => "`::`",
            TokenKind::Dot => "`.`",
            TokenKind::Arrow => "`->`",
            TokenKind::FatArrow => "`=>`",
            TokenKind::LParen => "`(`",
            TokenKind::RParen => "`)`",
            TokenKind::LBrace => "`{`",
            TokenKind::RBrace => "`}`",
            TokenKind::LBracket => "`[`",
            TokenKind::RBracket => "`]`",
            TokenKind::HashBracket => "`#[`",
            TokenKind::Eq => "`=`",
            TokenKind::EqEq => "`==`",
            TokenKind::Question => "`?`",
            TokenKind::Bang => "`!`",
            TokenKind::Plus => "`+`",
            TokenKind::Minus => "`-`",
            TokenKind::Star => "`*`",
            TokenKind::Slash => "`/`",
            TokenKind::Lt => "`<`",
            TokenKind::Gt => "`>`",
            other => return format!("{other:?}"),
        };
        s.to_string()
    }
}

impl Token {
    /// Shift this token's `Span.start` by `by` — and, for a string literal, the absolute offset each
    /// interpolation segment carries, so the sub-expressions the parser re-lexes from it move WITH the
    /// token. Every path that rebases a token stream (per-file span windows, injected preludes, the
    /// parser's interpolation re-lex) MUST go through this: shifting `span.start` alone leaves the
    /// segment offsets behind, and an interpolated call then shares a span key with an unrelated site
    /// (KNOWN_ISSUES §interpolation-spans — checker rewrite maps key on `Span.start` alone).
    pub fn shift_start(&mut self, by: usize) {
        self.span.start += by;
        if let TokenKind::Str(segs) = &mut self.kind {
            for seg in segs {
                if let StrSeg::Interp(_, off, _, _) = seg {
                    *off += by;
                }
            }
        }
        if let TokenKind::TaggedTemplate(_, _, holes) = &mut self.kind {
            for hole in holes {
                hole.start += by;
            }
        }
    }

    /// Move this token, lexed on its own from line 1, column 1, to where its source starts, with the
    /// places of the holes inside it: their tokens are lexed later, from there.
    pub fn move_to(&mut self, start: usize, line: u32, col: u32) {
        self.shift_start(start);
        (self.span.line, self.span.col) = placed(self.span.line, self.span.col, line, col);
        if let TokenKind::Str(segs) = &mut self.kind {
            for seg in segs {
                if let StrSeg::Interp(_, _, l, c) = seg {
                    (*l, *c) = placed(*l, *c, line, col);
                }
            }
        }
        if let TokenKind::TaggedTemplate(_, _, holes) = &mut self.kind {
            for h in holes {
                (h.line, h.col) = placed(h.line, h.col, line, col);
            }
        }
    }
}

/// The place in the file of `line`, `col` of a text that starts at `at_line`, `at_col`.
pub fn placed(line: u32, col: u32, at_line: u32, at_col: u32) -> (u32, u32) {
    let col = if line == 1 {
        col + at_col.saturating_sub(1)
    } else {
        col
    };
    (line + at_line.saturating_sub(1), col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_records_position() {
        let t = Token {
            kind: TokenKind::Semicolon,
            span: Span {
                line: 3,
                col: 7,
                start: 42,
                len: 1,
            },
        };
        assert_eq!(t.span.line, 3);
        assert_eq!(t.span.col, 7);
        assert!(matches!(t.kind, TokenKind::Semicolon));
    }
}
