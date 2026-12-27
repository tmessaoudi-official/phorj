//! Recursive-descent + Pratt parser: turns the tokenizer's token stream into the AST.

use crate::ast::{
    Attribute, BinaryOp, ClassDecl, ClassMember, CtorParam, EnumDecl, EnumVariant, Expr, FieldPat,
    FunctionDecl, Item, LambdaBody, MatchArm, Modifier, Param, Pattern, Program, Stmt, StrPart,
    Type, UnaryOp, Visibility,
};
use crate::diagnostic::{Diagnostic, Stage};
use crate::nesting::{Nesting, TooDeep};
use crate::token::{Span, Token, TokenKind};

/// Set the declaration-level visibility on a freshly parsed top-level item. Only the four declaration
/// kinds carry visibility; any other item is returned unchanged (imports/type aliases are guarded
/// against a visibility prefix in `parse_item` before this is reached).
fn stamp_visibility(item: Item, vis: Visibility) -> Item {
    match item {
        Item::Function(mut f) => {
            f.vis = vis;
            Item::Function(f)
        }
        Item::Class(mut c) => {
            c.vis = vis;
            Item::Class(c)
        }
        Item::Enum(mut e) => {
            e.vis = vis;
            Item::Enum(e)
        }
        Item::Interface(mut i) => {
            i.vis = vis;
            Item::Interface(i)
        }
        other => other,
    }
}

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    /// How deep the program nests at the cursor, bounded by `crate::limits` (`depth.rs`).
    nesting: Nesting,
    /// What was read and copied so far (`depth.rs`).
    copies: depth::Copies,
    /// Restriction flag suppressing the `as`-cast fold at the *top level* of a `foreach` iterable
    /// (M4 casting). `as` is contextual — both the `foreach (EXPR as NAME)` separator and the cast
    /// operator — so while reading the iterable we must not let `parse_binary` greedily consume the
    /// separator `as` as a cast. It is set only by [`parse_foreach`] and **reset by every
    /// [`parse_expr`]** (parens/call-args/index/list-map all re-enter there), so a cast *inside* the
    /// iterable still parses; a top-level cast needs explicit parens (and is meaningless anyway — a
    /// cast yields `T?`, not an iterable). Mirrors Rust's no-struct-literal restriction in `if cond`.
    no_as_cast: bool,
    /// Items produced by a desugaring that yields MORE than one top-level item from a single parse
    /// step — currently only a grouped import `import Core.Result.{ A, B as C };`, which expands to N
    /// `Item::Import`. `parse_import` returns the first and stashes the rest here; `parse_program`
    /// drains this after each `parse_item`, preserving source order. `parse_item` is called only from
    /// `parse_program`, so the buffer never leaks across parsing contexts.
    pending_items: Vec<crate::ast::Item>,
    /// DEC-239: true while parsing a pipe's right-hand side, where a bare `%` in operand position
    /// parses as [`crate::ast::Expr::PipePlaceholder`] (`x |> f(%, 2)`). Everywhere else `%` stays
    /// infix-only (modulo), so a stray placeholder is a plain parse error. Saved/restored around
    /// each RHS parse, so nesting (a pipe inside a pipe's argument) binds each `%` to its own pipe.
    pipe_rhs: bool,
}

// impl-cluster cohesion split (M-Decomp W3.1): one `impl Parser` block per cluster file.
mod depth;
mod exprs;
mod guards;
mod items;
mod member_names;
mod patterns;
mod stmts;
mod stmts_loops;
mod tuple_labels;
mod types;

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        // The tokenizer always terminates the stream with Eof, so `tokens` is non-empty.
        Parser {
            tokens,
            pos: 0,
            nesting: Nesting::default(),
            copies: depth::Copies::default(),
            no_as_cast: false,
            pending_items: Vec::new(),
            pipe_rhs: false,
        }
    }

    /// The kind of the current token. At/after the end, this is `Eof`.
    fn peek(&self) -> &TokenKind {
        &self.tokens[self.pos.min(self.tokens.len() - 1)].kind
    }

    /// The kind of the next-but-one token (one beyond `peek`). `Eof` at/after the end. Used to
    /// recognize shift-right `>>` as two adjacent `Gt` tokens in expression position (primitives P2).
    fn peek2(&self) -> &TokenKind {
        &self.tokens[(self.pos + 1).min(self.tokens.len() - 1)].kind
    }

    /// The kind of the token two beyond `peek`. `Eof` at/after the end. Used to recognize the
    /// contextually-typed pipe lambda head `( ident =>` in pipe-RHS position (DEC-239).
    fn peek3(&self) -> &TokenKind {
        &self.tokens[(self.pos + 2).min(self.tokens.len() - 1)].kind
    }

    /// Span of the current token (or the final Eof's span at the end).
    fn peek_span(&self) -> Span {
        self.tokens[self.pos.min(self.tokens.len() - 1)].span
    }

    /// Consume and return the current token; clamps at the final Eof.
    fn advance(&mut self) -> Token {
        let i = self.pos.min(self.tokens.len() - 1);
        let tok = self.tokens[i].clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        self.copies.read(&tok.kind);
        tok
    }

    /// Is the current token the given kind? Compares by variant, ignoring payload.
    fn check(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(self.peek()) == std::mem::discriminant(kind)
    }

    /// If the current token matches `kind`, consume it and return true.
    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    /// Consume a token of the expected kind or produce a Diagnostic.
    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<Token, Diagnostic> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            Err(self.error(what))
        }
    }

    /// Build a Diagnostic at the current position.
    fn error(&self, what: &str) -> Diagnostic {
        let sp = self.peek_span();
        Diagnostic::new(
            Stage::Parse,
            format!("expected {}, found {}", what, self.peek().describe()),
            sp.line,
            sp.col,
        )
    }

    /// Build a Diagnostic with a *verbatim* message at the current position — no `expected … found …`
    /// wrapper. Use for full-sentence rejections that must read as prose (e.g. the wildcard-import
    /// bans), where `error`'s wrapping would garble the sentence.
    fn error_msg(&self, msg: impl Into<String>) -> Diagnostic {
        let sp = self.peek_span();
        Diagnostic::new(Stage::Parse, msg, sp.line, sp.col)
    }

    /// Consume an identifier token, returning its name, or error with `what`.
    fn expect_ident(&mut self, what: &str) -> Result<String, Diagnostic> {
        match self.peek().clone() {
            TokenKind::Ident(n) => {
                self.advance();
                Ok(n)
            }
            _ => Err(self.error(what)),
        }
    }

    /// True if the current token is the contextual keyword `kw` (an identifier with that exact text).
    /// Phorj's contextual keywords (`var`, `foreach`, `as`, `when`) live as ordinary identifiers in
    /// the token stream and are recognized only in the positions where they are meaningful, so the
    /// same word stays usable as a value / field / parameter name everywhere else.
    fn at_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), TokenKind::Ident(s) if s == kw)
    }

    /// True when a leading `var` opens a declaration/binding rather than naming a value: `var IDENT`
    /// (an inferred binding, or the head of a `var Type { … }` struct destructure) or `var [` (a list
    /// destructure). `var` followed by anything else (`=`, `.`, `(`, an operator, `;`) is an ordinary
    /// identifier — a reassignment or expression — so the same word is a usable value name.
    fn at_var_decl(&self) -> bool {
        // `var IDENT …` (binding / struct destructure), `var [a, b] …` (list destructure), or
        // `var (a, b) …` (tuple destructure, DEC-288).
        self.at_kw("var")
            && matches!(
                self.peek2(),
                TokenKind::Ident(_) | TokenKind::LBracket | TokenKind::LParen
            )
    }

    /// `discard` is a contextual statement keyword (M-must-use): it opens `discard <expr>;` only when
    /// it leads a statement *and* the next token begins an expression and cannot go on with a value of
    /// that name: `discard = e`, `discard.f`, `discard(…)`, `discard[i]`, `discard - 1`, `discard!` all
    /// fall through to the expression path. `<` opens a return-overload selector (`discard <Type>f(…)`,
    /// Slice C1).
    fn at_discard(&self) -> bool {
        // `discard!` unwraps a value of that name, and no value stands right behind it.
        let negated = || {
            matches!(self.peek2(), TokenKind::Bang)
                && matches!(
                    self.peek3(),
                    TokenKind::Ident(_)
                        | TokenKind::This
                        | TokenKind::True
                        | TokenKind::False
                        | TokenKind::Match
                        | TokenKind::If
                        | TokenKind::Bang
                )
        };
        self.at_kw("discard")
            && (matches!(
                self.peek2(),
                TokenKind::Ident(_)
                    | TokenKind::New
                    | TokenKind::Lt
                    | TokenKind::This
                    | TokenKind::Match
                    | TokenKind::Function
                    | TokenKind::If
                    | TokenKind::Tilde
                    | TokenKind::Int(_)
                    | TokenKind::Float(_)
                    | TokenKind::Decimal(..)
                    | TokenKind::Str(_)
                    | TokenKind::Bytes(_)
                    | TokenKind::TaggedTemplate(..)
                    | TokenKind::True
                    | TokenKind::False
                    | TokenKind::Null
            ) || negated())
    }

    /// `using` is a contextual scope-guard keyword (DEC-364 / DEC-364.1) — it reserves NOTHING, so
    /// BOTH of these must parse, and each has a test:
    ///
    /// ```text
    /// int using = 1;                      // still an ordinary identifier
    /// using (Connection db = open()) { }  // the scope guard
    /// ```
    ///
    /// DEC-364.1 ruled the gate as "significant only immediately before `(`". Taken literally that
    /// would also claim a *call* statement to a function named `using` (`using(x);`) — precisely the
    /// misfire [`Self::at_discard`] documents itself as avoiding — so this gate is one step tighter
    /// and additionally requires the header's `Type name =` shape, found by scanning for a top-level
    /// `=` before the matching `)`. That discriminator is exact: `=` cannot appear at the top level
    /// of an argument list (assignment is a *statement* here, and named arguments use `:`), so every
    /// `using` header has one and no call ever does. It therefore accepts every program the ruling
    /// accepts, while leaving `using(x);` the call it looks like.
    fn at_using(&self) -> bool {
        if !(self.at_kw("using") && matches!(self.peek2(), TokenKind::LParen)) {
            return false;
        }
        let mut depth: i32 = 0;
        for t in &self.tokens[(self.pos + 1).min(self.tokens.len() - 1)..] {
            match &t.kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return false; // the header's own `)`, reached with no `=`
                    }
                }
                TokenKind::Eq if depth == 1 => return true,
                TokenKind::Eof => return false,
                _ => {}
            }
        }
        false
    }

    /// `parent` is a contextual super-dispatch keyword (M-RT super/parent), recognized ONLY as a call
    /// head — `parent.m(…)` (immediate) or `parent(A).m(…)` (qualified ancestor). A bare `parent` not
    /// followed by `.`/`(` stays an ordinary identifier (no `.phg` uses it as a value). The checker
    /// rejects it outside an instance method/constructor (`E-PARENT-OUTSIDE-METHOD`).
    fn at_parent_call(&self) -> bool {
        // DEC-207: `parent::m(…)` is accepted alongside `parent.m(…)` and `parent(A)…`.
        self.at_kw("parent")
            && matches!(
                self.peek2(),
                TokenKind::Dot | TokenKind::ColonColon | TokenKind::LParen
            )
    }

    /// `spawn` is a contextual concurrency keyword (M6 W4), recognized ONLY as the prefix of a call —
    /// `spawn <call>` — when followed by an identifier (the call's callee, e.g. `spawn work(x)`). A
    /// bare `spawn` followed by `;`, `.`, `(`, `=`, or an operator stays an ordinary identifier (so the
    /// same word is usable as a value/field/parameter name), per [[contextual-var-and-reserved-names]].
    fn at_spawn(&self) -> bool {
        self.at_kw("spawn") && matches!(self.peek2(), TokenKind::Ident(_) | TokenKind::This)
    }

    /// Consume the contextual keyword `kw` (its presence already established by the caller) or error.
    fn eat_kw(&mut self, kw: &str, what: &str) -> Result<(), Diagnostic> {
        if self.at_kw(kw) {
            self.advance();
            Ok(())
        } else {
            Err(self.error(what))
        }
    }
}

/// Map a compound-assignment operator token to the `BinaryOp` it desugars to (M-mut.2).
/// `x op= e` lowers to `x = x op e`; `??=` lowers to `x = x ?? e` (`Coalesce`). Returns `None`
/// for any non-compound token so the caller falls through to a plain expression statement.
fn compound_op(k: &TokenKind) -> Option<BinaryOp> {
    Some(match k {
        TokenKind::PlusEq => BinaryOp::Add,
        TokenKind::MinusEq => BinaryOp::Sub,
        TokenKind::StarEq => BinaryOp::Mul,
        TokenKind::SlashEq => BinaryOp::Div,
        TokenKind::PercentEq => BinaryOp::Rem,
        TokenKind::QuestionQuestionEq => BinaryOp::Coalesce,
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
