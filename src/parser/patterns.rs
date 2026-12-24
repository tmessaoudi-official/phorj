//! Recursive-descent parser — patterns (M-Decomp W3.1). See parser/mod.rs for the struct + token-stream primitives.

use super::*;

impl Parser {
    /// Parse a single pattern (used in `match` arms).
    pub fn parse_pattern(&mut self) -> Result<Pattern, Diagnostic> {
        self.nested("pattern", Self::parse_pattern_inner)
    }

    fn parse_pattern_inner(&mut self) -> Result<Pattern, Diagnostic> {
        let sp = self.peek_span();
        match self.peek().clone() {
            TokenKind::Int(n) => {
                self.advance();
                Ok(Pattern::Int(n, sp))
            }
            TokenKind::Float(f) => {
                self.advance();
                Ok(Pattern::Float(f, sp))
            }
            TokenKind::Decimal(unscaled, scale) => {
                self.advance();
                Ok(Pattern::Decimal {
                    unscaled,
                    scale,
                    span: sp,
                })
            }
            TokenKind::Str(segs) => {
                self.advance();
                // A string pattern must be a plain literal — interpolation makes no sense in a
                // pattern. The tokenizer pre-split the literal; require exactly one (or zero, the empty
                // string) literal segment.
                use crate::token::StrSeg;
                match segs.as_slice() {
                    [] => Ok(Pattern::Str(String::new(), sp)),
                    [StrSeg::Lit(s)] => Ok(Pattern::Str(s.clone(), sp)),
                    _ => Err(self.error("a string pattern cannot contain interpolation `{…}`")),
                }
            }
            TokenKind::True => {
                self.advance();
                Ok(Pattern::Bool(true, sp))
            }
            TokenKind::False => {
                self.advance();
                Ok(Pattern::Bool(false, sp))
            }
            TokenKind::Null => {
                self.advance();
                Ok(Pattern::Null(sp))
            }
            TokenKind::Ident(name) => {
                self.advance();
                if name == "_" {
                    return Ok(Pattern::Wildcard(sp));
                }
                // Qualified variant pattern `Enum.Variant(binds)` (variant-qualification A2): the
                // leading ident is the enum qualifier. Only the variant form (`(fields)`, or nullary
                // with no parens) is valid after a dotted path — never a struct/type/binding pattern.
                // The checker validates the qualifier names the scrutinee's enum.
                // DEC-207: `::` is accepted as an alternative to `.` here (`Enum::Variant(…)`),
                // parsing to the identical `Pattern::Variant` — the pattern AST carries no separator.
                if self.eat(&TokenKind::Dot) || self.eat(&TokenKind::ColonColon) {
                    let variant = self.expect_ident(
                        "a variant name after `.`/`::` in a qualified pattern (`Enum.Variant(…)`)",
                    )?;
                    let mut fields = Vec::new();
                    if self.eat(&TokenKind::LParen) {
                        if !self.check(&TokenKind::RParen) {
                            loop {
                                fields.push(self.parse_pattern()?);
                                if !self.eat(&TokenKind::Comma) {
                                    break;
                                }
                                if self.check(&TokenKind::RParen) {
                                    break; // trailing comma
                                }
                            }
                        }
                        self.expect(&TokenKind::RParen, "')' to close variant pattern")?;
                    }
                    return Ok(Pattern::Variant {
                        name: variant,
                        fields,
                        enum_qualifier: Some(name),
                        span: sp,
                    });
                }
                if self.eat(&TokenKind::LParen) {
                    let mut fields = Vec::new();
                    if !self.check(&TokenKind::RParen) {
                        loop {
                            fields.push(self.parse_pattern()?);
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                            if self.check(&TokenKind::RParen) {
                                break; // trailing comma
                            }
                        }
                    }
                    self.expect(&TokenKind::RParen, "')' to close variant pattern")?;
                    Ok(Pattern::Variant {
                        name,
                        fields,
                        enum_qualifier: None,
                        span: sp,
                    })
                } else if self.check(&TokenKind::LBrace)
                    && name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                {
                    // Struct pattern `Point { x, y }` (S5.2). Gated on a PascalCase head so a bare
                    // lowercase binding can never steal a following `{`. Each entry is `field` with an
                    // optional `: <sub-pattern>`; shorthand `x` desugars to `x: x` (a `Binding`).
                    self.advance(); // `{`
                    let mut fields = Vec::new();
                    if !self.check(&TokenKind::RBrace) {
                        loop {
                            let fsp = self.peek_span();
                            let field = match self.peek().clone() {
                                TokenKind::Ident(f) => {
                                    self.advance();
                                    f
                                }
                                _ => return Err(self.error("a field name in a struct pattern")),
                            };
                            let pat = if self.eat(&TokenKind::Colon) {
                                self.parse_pattern()?
                            } else {
                                Pattern::Binding {
                                    name: field.clone(),
                                    span: fsp,
                                }
                            };
                            fields.push(FieldPat { field, pat });
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                            if self.check(&TokenKind::RBrace) {
                                break; // trailing comma
                            }
                        }
                    }
                    self.expect(&TokenKind::RBrace, "'}' to close struct pattern")?;
                    Ok(Pattern::Struct {
                        type_name: name,
                        fields,
                        span: sp,
                    })
                } else if let TokenKind::Ident(binder) = self.peek().clone() {
                    // The contextual guard keyword `when` is never a type-pattern binder — leave it
                    // for the enclosing match arm so `Circle when c => …` reads as a guard, not a
                    // binding named `when`. (A bare `Circle` stays a catch-all `Binding`, the
                    // documented footgun; use `Circle c` / `Circle _` for the type test.)
                    if binder == "when" {
                        return Ok(Pattern::Binding { name, span: sp });
                    }
                    // A second identifier in pattern position makes this a **type pattern** for
                    // match-over-union (`Circle c`, M-RT S4): `name` is the type, `binder` the bound
                    // variable (`_` binds nothing). A lone `name =>` keeps the catch-all `Binding`.
                    self.advance();
                    let binding = if binder == "_" { None } else { Some(binder) };
                    Ok(Pattern::Type {
                        type_name: name,
                        binding,
                        span: sp,
                    })
                } else if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    // A bare PascalCase name in binding position is the DEC-209 footgun: it LOOKS
                    // like a variant/type match but silently binds+catches everything (PascalCase is
                    // the type/variant namespace, never a value binding). Reject with the 3 intents.
                    Err(Diagnostic::new(
                        Stage::Parse,
                        format!("`{name}` is a PascalCase name used as a bare pattern binding — it would silently catch every value instead of matching a variant"),
                        sp.line,
                        sp.col,
                    )
                    .with_code("E-MATCH-BARE-VARIANT")
                    .with_hint(format!(
                        "did you mean the variant `{name}()`, a type-test `{name} x` / `{name} _`, a lowercase binding, or `default` for the catch-all?"
                    )))
                } else {
                    Ok(Pattern::Binding { name, span: sp })
                }
            }
            _ => Err(self.error("a pattern")),
        }
    }

    /// Parse a **top-level match-arm** pattern (DEC-209). Adds the arm-only catch-all rules over
    /// `parse_pattern`: `default` is the sole standalone catch-all keyword (→ `Wildcard`, binds
    /// nothing), and a standalone `_` arm is rejected — `_` is an ignore-placeholder only, valid as
    /// a sub-pattern (`Some(_)`) or a type-test binder (`Square _`), never the whole arm. A lowercase
    /// bare name (`x =>`) stays a catch-all `Binding`; a PascalCase bare name is the rejected footgun
    /// (handled in `parse_pattern`). Sub-patterns still go through `parse_pattern`, so `_` there is
    /// unaffected.
    pub(super) fn parse_arm_pattern(&mut self) -> Result<Pattern, Diagnostic> {
        let sp = self.peek_span();
        if let TokenKind::Ident(name) = self.peek() {
            if name == "default" {
                self.advance();
                return Ok(Pattern::Wildcard(sp));
            }
            if name == "_" {
                return Err(Diagnostic::new(
                    Stage::Parse,
                    "`_` is not the catch-all arm — it is an ignore-placeholder only".to_string(),
                    sp.line,
                    sp.col,
                )
                .with_code("E-MATCH-BARE-VARIANT")
                .with_hint(
                    "use `default` for the catch-all arm; `_` binds nothing only inside a pattern (`Some(_)`) or a type-test (`Square _`)",
                ));
            }
        }
        self.parse_pattern()
    }

    /// Is `p` an invalid alternative of an or-pattern (`a | b`)? An alternative may not be a
    /// top-level catch-all (`_` / a bare binding) nor introduce any named binding (a `Some(n)`
    /// payload binder, a `Circle c` type binder, a struct-field binder), because the shared arm
    /// body cannot know which alternative matched. Concrete patterns and `_` *sub*-patterns are
    /// fine (`Some(_) | None()`). Drives the `E-OR-PATTERN-BIND` parse error.
    pub(super) fn or_alt_invalid(p: &Pattern) -> bool {
        matches!(p, Pattern::Wildcard(_) | Pattern::Binding { .. })
            || Self::pattern_names_binding(p)
    }

    /// Does `p` (or any sub-pattern) introduce a *named* binding? A `_` wildcard binds nothing, so
    /// a wildcard sub-pattern is not a binding.
    fn pattern_names_binding(p: &Pattern) -> bool {
        match p {
            Pattern::Binding { .. } => true,
            Pattern::Type { binding, .. } => binding.is_some(),
            Pattern::Variant { fields, .. } => fields.iter().any(Self::pattern_names_binding),
            Pattern::Struct { fields, .. } => {
                fields.iter().any(|f| Self::pattern_names_binding(&f.pat))
            }
            _ => false,
        }
    }
}
