//! Recursive-descent parser — the iteration loops: `for (T x in xs)`, the tuple loop pattern and
//! `foreach` (split out of `stmts.rs`, Invariant 13). The C-style `for`, `while` and `do` stay there.

use super::*;

impl Parser {
    /// `for (Type name in iter) BLOCK` (for-in) **or** C-style `for (init; cond; step) BLOCK`. The
    /// two are disambiguated by scanning the header at paren/bracket-depth 0: whichever of `in` /
    /// `;` appears first decides (a for-in header has no `;`; a C-for header has no top-level `in`).
    pub(super) fn parse_for(&mut self) -> Result<Stmt, Diagnostic> {
        let sp = self.peek_span();
        self.expect(&TokenKind::For, "'for'")?;
        self.expect(&TokenKind::LParen, "'(' after 'for'")?;
        if self.for_header_is_classic() {
            return self.parse_cfor_rest(sp);
        }
        // A leading `(` opens either a parenthesized TYPE — `for ((int) => int f in fs)`,
        // `for ((int, string) pair in ps)` — or a tuple loop pattern `for ((k, v) in iter)` (DEC-288,
        // lowered to a synthetic per-iteration binder + a tuple destructure at the body head). Only the
        // type is followed by a binder name, so the typed binding is tried first; it restores the
        // cursor when it does not fit.
        let (ty, name) = if self.check(&TokenKind::LParen) {
            match self.try_typed_binding() {
                Some(binding) => binding,
                None => return self.parse_for_tuple_destructure(sp),
            }
        } else {
            let ty = self.parse_type()?;
            (ty, self.expect_ident("a loop variable name")?)
        };
        // B1 Map iteration: an optional second binding `for (K k, V v in map)`. When present, `ty`/`name`
        // is the key and `val` the value; the checker requires a `Map<K, V>` source.
        let val = if self.eat(&TokenKind::Comma) {
            let vty = self.parse_type()?;
            let vname = self.expect_ident("a value binding name after ','")?;
            Some((vty, vname))
        } else {
            None
        };
        self.expect(&TokenKind::In, "'in' in for-loop header")?;
        let iter = self.parse_expr()?;
        self.expect(&TokenKind::RParen, "')' after for-loop header")?;
        let body = self.parse_block()?;
        Ok(Stmt::For {
            ty,
            name,
            val,
            iter,
            body,
            span: sp,
        })
    }

    /// `for ((a, b) in iter) BODY` (DEC-288) — a tuple loop pattern. Lowered to the existing for-in
    /// over a synthetic per-iteration binder plus a tuple destructure at the body head:
    /// `for (var __fortup_N in iter) { var (a, b) = __fortup_N; BODY }`. Reuses the checker/backends'
    /// for-in + tuple-destructure machinery unchanged (no `Stmt::For` shape change).
    fn parse_for_tuple_destructure(&mut self, sp: Span) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::LParen, "'(' to open a tuple loop pattern")?;
        let mut binders: Vec<(Option<Type>, String, Span)> = Vec::new();
        loop {
            let bsp = self.peek_span();
            // Each binder is `name` (inferred) or `Type name` (explicit) — DEC-288 both forms.
            let (ty_opt, name) = match self.try_typed_binding() {
                Some((ty, n)) => (Some(ty), n),
                None => (
                    None,
                    self.expect_ident("a binding name in the tuple loop pattern")?,
                ),
            };
            binders.push((ty_opt, name, bsp));
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "')' to close the tuple loop pattern")?;
        if binders.len() < 2 {
            return Err(
                self.error("a tuple loop pattern needs 2+ binders (use `for (T x in …)` for one)")
            );
        }
        self.expect(&TokenKind::In, "'in' in for-loop header")?;
        let iter = self.parse_expr()?;
        self.expect(&TokenKind::RParen, "')' after for-loop header")?;
        let mut body = self.parse_block()?;
        // A span-derived synthetic binder never collides with a user name or a nested tuple-for.
        let tmp = format!("__fortup_{}", sp.start);
        let destructure = Stmt::Destructure {
            pat: crate::ast::DestructurePat::Tuple { binders, span: sp },
            init: Expr::Ident(tmp.clone(), sp),
            else_block: None,
            span: sp,
        };
        body.insert(0, destructure);
        Ok(Stmt::For {
            ty: Type::Infer(sp),
            name: tmp,
            val: None,
            iter,
            body,
            span: sp,
        })
    }

    /// DEC-248: try to parse a `Type NAME` binding pair at the cursor (`int x`,
    /// `Map<string, int> m`). Returns `None` with the cursor FULLY RESTORED when the shape is not
    /// `type-then-identifier` — so a bare untyped name (`as x`) falls through untouched.
    /// Backtracking is clean because the parser records errors only through `Result` (the
    /// `try_turbofish` precedent).
    pub(super) fn try_typed_binding(&mut self) -> Option<(Type, String)> {
        let start = self.pos;
        let Ok(ty) = self.parse_type() else {
            self.pos = start;
            return None;
        };
        match self.peek().clone() {
            TokenKind::Ident(n) => {
                self.advance();
                Some((ty, n))
            }
            _ => {
                self.pos = start;
                None
            }
        }
    }

    /// A-6: `foreach (EXPR as NAME [with int COUNTER]) BLOCK` — PHP-familiar iteration, kept
    /// alongside the typed `for (T x in xs)` form. Desugars entirely to the existing for-in (with an
    /// **inferred** element type, resolved by the checker) so the interpreter/VM/transpiler are
    /// untouched; the for-in already emits idiomatic PHP `foreach`. An optional `with int i` counter
    /// becomes a 0-based induction variable in an enclosing block, incremented at the start of each
    /// iteration. (Key/value `as k => v` and destructure bindings are a documented follow-up — they
    /// need iteration-model changes the value form does not.)
    pub(super) fn parse_foreach(&mut self) -> Result<Stmt, Diagnostic> {
        let sp = self.peek_span();
        self.advance(); // `foreach` (contextual)
        self.expect(&TokenKind::LParen, "'(' after 'foreach'")?;
        // Read the iterable with the `as`-cast fold suppressed at the top level, so the upcoming `as`
        // is recognized as the foreach separator (not a cast). `parse_range` keeps the flag; any
        // bracketed sub-expression re-enters `parse_expr`, which re-enables casts (M4 casting).
        self.no_as_cast = true;
        let iter = self.parse_range();
        self.no_as_cast = false;
        let iter = iter?;
        if !matches!(self.peek(), TokenKind::Ident(s) if s == "as") {
            return Err(self.error("'as' after the foreach iterable (e.g. `foreach (xs as x)`)"));
        }
        self.advance(); // `as`
        if matches!(self.peek(), TokenKind::LBracket) {
            return Err(self.error(
                "foreach destructure bindings are not supported yet — bind the element \
                 (`foreach (xs as Point p)`) and destructure inside the body",
            ));
        }
        // DEC-248: typed bindings — `foreach (xs as int x)` / key-value
        // `foreach (m as string k => int v)`. A type is present when a full type parse is followed
        // by an identifier (backtracked cleanly otherwise, so the untyped `as x` still parses).
        // DEC-280: EVERY foreach binding may be untyped-inferred or typed — the key/value form
        // accepts bare bindings too (`foreach (m as k => v)`, types inferred from the Map, exactly
        // like the single-binding form; mixed typed/untyped is legal). Lowers onto the existing
        // two-binding `Stmt::For` map iteration, so the checker and every backend are untouched
        // (`bind_loop_var` already handles `Type::Infer` per binding).
        let (ty, name) = match self.try_typed_binding() {
            Some((t, n)) => (t, n),
            None => (
                Type::Infer(self.peek_span()),
                self.expect_ident("a binding name after 'as'")?,
            ),
        };
        let val = if matches!(self.peek(), TokenKind::FatArrow) {
            self.advance(); // `=>`
            match self.try_typed_binding() {
                Some((vt, vn)) => Some((vt, vn)),
                None => Some((
                    Type::Infer(self.peek_span()),
                    self.expect_ident("a value binding name after '=>'")?,
                )),
            }
        } else {
            None
        };
        // Optional `with int COUNTER` — a 0-based auto-incrementing position counter.
        let counter = if matches!(self.peek(), TokenKind::With) {
            self.advance(); // `with`
            let cty = self.parse_type()?;
            if !matches!(&cty, Type::Named { name, args, .. } if name == "int" && args.is_empty()) {
                return Err(
                    self.error("the foreach counter must be typed `int` (e.g. `with int i`)")
                );
            }
            Some(self.expect_ident("a counter name after 'with int'")?)
        } else {
            None
        };
        self.expect(&TokenKind::RParen, "')' after the foreach header")?;
        let mut body = self.parse_block()?;
        // With a counter, each pass starts with `c = c + 1;`, so one left by `continue` counts too, and an
        // enclosing block declares `c` as -1.
        if let Some(c) = &counter {
            let count = Stmt::Assign {
                target: Expr::Ident(c.clone(), sp),
                value: Expr::Binary {
                    op: BinaryOp::Add,
                    lhs: Box::new(Expr::Ident(c.clone(), sp)),
                    rhs: Box::new(Expr::Int(1, sp)),
                    span: sp,
                },
                compound: None,
                span: sp,
            };
            body.insert(0, count);
        }
        let loop_stmt = Stmt::For {
            ty,
            name,
            val,
            iter,
            body,
            span: sp,
        };
        match counter {
            None => Ok(loop_stmt),
            Some(c) => Ok(Stmt::Block(
                vec![
                    Stmt::VarDecl {
                        ty: Type::Named {
                            name: "int".to_string(),
                            args: Vec::new(),
                            span: sp,
                        },
                        name: c,
                        init: Expr::Unary {
                            op: UnaryOp::Neg,
                            expr: Box::new(Expr::Int(1, sp)),
                            span: sp,
                        },
                        mutable: true,
                        span: sp,
                    },
                    loop_stmt,
                ],
                sp,
            )),
        }
    }
}
