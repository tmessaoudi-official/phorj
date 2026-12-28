//! PHP-lift parser — root-qualified names and primitive casts (Lane R-3, 2026-09-05).
//!
//! Both were measured on a real app before being built: scout writes `\Scout\Rent\Config\X::m()`
//! and `\count(…)` inline in 16 of its 120 files and `(float) $x`-style casts in 38.
//!
//! A root-qualified inline name is, in PHP, exactly a `use` plus a reference to its last segment —
//! it binds no local name and resolves the same way. So the parser records it as an IMPLICIT `use`
//! and hands the lifter the last segment; `parse_program` merges the implicit list into the explicit
//! one, and the lifter's single import mechanism (LIFT-NS: emit only what the draft references,
//! refuse two imports under one local name) covers both. A single-segment `\count` / `\Closure` only
//! loses the root marker. Where the last word already means something else in the file or its namespace, the lift is
//! refused (`lifter/project_names.rs`).

use super::*;

impl PParser {
    /// `(int)` / `(integer)` / `(float)` / … at the cursor — the C-style cast shape `( type )`.
    pub(super) fn at_cast(&self) -> bool {
        self.at(&PTok::LParen)
            && matches!(self.peek_at(1), PTok::Ident(t) if CAST_TYPES.contains(&t.to_ascii_lowercase().as_str()))
            && matches!(self.peek_at(2), PTok::RParen)
    }

    /// `(T) operand` → [`PhpExpr::Cast`] for the four primitives (aliases folded); `(array)`,
    /// `(object)` and the rest stay Tier-2 by name. The operand binds like a unary operator.
    pub(super) fn parse_cast(&mut self) -> Result<PhpExpr, String> {
        self.advance(); // `(`
        let PTok::Ident(t) = self.peek().clone() else {
            unreachable!("at_cast checked the token")
        };
        let ty = match t.to_ascii_lowercase().as_str() {
            "int" | "integer" => "int",
            "float" | "double" => "float",
            "string" => "string",
            "bool" | "boolean" => "bool",
            other => {
                return Err(self.err(&format!(
                    "a `({other})` cast is Tier-2 — only `(int)`, `(float)`, `(string)` and `(bool)` lift"
                )))
            }
        }
        .to_string();
        self.advance();
        self.expect(&PTok::RParen, "`)` after the cast type")?;
        let value = Box::new(self.parse_unary()?);
        Ok(PhpExpr::Cast { ty, value })
    }

    /// A `\`-rooted name in expression position: `\A\B\C` → `Name("C")` plus an implicit `use A\B\C`;
    /// `\count` → `Name("count")`.
    pub(super) fn parse_root_qualified(&mut self) -> Result<PhpExpr, String> {
        Ok(PhpExpr::Name(self.root_qualified_local()?))
    }

    /// The same, in TYPE position (`private \Closure $f`, `\App\Money $m`).
    pub(super) fn parse_root_qualified_type(&mut self) -> Result<PhpType, String> {
        Ok(PhpType::Named(self.root_qualified_local()?))
    }

    pub(super) fn root_qualified_local(&mut self) -> Result<String, String> {
        let full = self.parse_qualified_name()?;
        Ok(self.local_of(segments(&full)))
    }

    /// The name this file has for what is at `path`, imported when it is not yet. Whether that word means something
    /// else here is asked of the whole file, once it is read (`project_names::refuse_two_meanings`).
    fn local_of(&mut self, path: Vec<String>) -> String {
        // The draft has PHP's own classes by their own names (`use Exception as Base;` renames none of them).
        let of_php = path.len() == 1 && crate::php_names::is_php_builtin_class_name(&path[0]);
        let aliased = self.aliases.iter().find(|(p, _)| *p == path);
        if let Some((_, alias)) = aliased.filter(|_| !of_php) {
            return alias.clone();
        }
        let local = path.last().cloned().unwrap_or_default();
        if path.len() > 1 {
            self.note_implicit_use(path);
        }
        local
    }

    /// The class after `new` or in a `catch`, by the name this file has for it.
    pub(super) fn parse_class_name(&mut self) -> Result<String, String> {
        let written = self.parse_qualified_name()?;
        Ok(self.local_name(&written))
    }

    /// The same for a class a docblock names.
    pub(super) fn doc_class_name(&mut self, name: &str) -> String {
        if !super::super::words::TYPES.contains(&name.to_ascii_lowercase().as_str()) {
            self.doc_names.push(PhpName {
                segs: segments(name),
                rooted: name.starts_with('\\'),
                kind: PhpNameKind::Class,
                line: self.line(),
            });
        }
        self.local_name(name)
    }

    /// Read as PHP reads a name: `\A\B` from the root, `A\B` from what a `use` calls `A`, else from the file's own
    /// namespace.
    fn local_name(&mut self, name: &str) -> String {
        let segs = segments(name);
        if name.starts_with('\\') {
            return self.local_of(segs);
        }
        if segs.len() == 1 {
            return name.to_string();
        }
        let first = |(_, local): &&(Vec<String>, String)| local.eq_ignore_ascii_case(&segs[0]);
        let used = self.aliases.iter().find(first);
        let path = match used {
            Some((path, _)) => [path, &segs[1..]].concat(),
            None => [&self.namespace[..], &segs[..]].concat(),
        };
        self.local_of(path)
    }

    /// Read `toks`, the text of a `{$…}` of a string, with what this file imports.
    pub(super) fn in_string<T>(
        &mut self,
        toks: Vec<PTokenSpanned>,
        read: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut inner = PParser::new(toks, std::collections::HashMap::new());
        inner.strings = self.strings + 1;
        inner.namespace.clone_from(&self.namespace);
        inner.current_class.clone_from(&self.current_class);
        std::mem::swap(&mut inner.aliases, &mut self.aliases);
        std::mem::swap(&mut inner.implicit_uses, &mut self.implicit_uses);
        let out = read(&mut inner);
        self.aliases = inner.aliases;
        self.implicit_uses = inner.implicit_uses;
        out
    }

    /// Record a multi-segment path as an implicit `use` (once per path). Shared with the docblock
    /// type reader, so `@return list<\\A\\B\\C>` imports `C` exactly like an inline `\\A\\B\\C`.
    fn note_implicit_use(&mut self, path: Vec<String>) {
        // `\App\Scorer` written INSIDE `namespace App` names a symbol of this very file. PHP
        // resolves it without a `use`, and lifting it to `import App.Scorer;` produced a package
        // importing itself — `E-MODULE-NOT-FOUND: no package App.Scorer (or App)`, which reads as a
        // missing dependency rather than as the self-reference it is. Found by extending
        // `examples/lift/real-shapes.php` with an `instanceof` of its own interface (2026-09-05).
        if path[..path.len() - 1] == self.namespace[..] {
            return;
        }
        if !self.implicit_uses.iter().any(|u| u.path == path) {
            let line = self.line();
            self.implicit_uses.push(PhpUse {
                path,
                alias: None,
                line,
                written: false,
            });
        }
    }

    /// One call/construction/attribute argument: `name: value` (PHP 8.0 named argument — phorj
    /// accepts them in the same positions, DEC-297 / DEC-435, so they lift 1:1) or an expression.
    /// The `name :` lookahead cannot collide with a static access — `::` is its own token.
    pub(super) fn parse_arg(&mut self) -> Result<PhpExpr, String> {
        if self.eat(&PTok::Ellipsis) {
            // PHP 8.1 `f(...)` builds a first-class callable — a different construct on the same
            // token, refused by name rather than as a baffling "found RParen". A NAMED function's
            // never gets here (`parse_postfix` lifts it, row 4f); what does is a method or a value.
            if self.at(&PTok::RParen) {
                return Err(self.err(
                    "a first-class callable of a method or a closure value (`$o->m(...)`, `C::m(...)`, \
                     `$f(...)`) is Tier-2 — write a closure with a typed parameter, \
                     `fn (int $x): int => $o->m($x)`; an `array` parameter needs a docblock type a \
                     closure cannot carry, so write a `foreach` there",
                ));
            }
            return Ok(PhpExpr::Spread(Box::new(self.parse_expr()?)));
        }
        if let PTok::Ident(n) = self.peek().clone() {
            if matches!(self.peek_at(1), PTok::Colon) {
                self.advance(); // name
                self.advance(); // `:`
                return Ok(PhpExpr::NamedArg {
                    name: n,
                    value: Box::new(self.parse_expr()?),
                });
            }
        }
        self.parse_expr()
    }

    /// Fold the implicit `use`s into the explicit list — an explicit `use` of the same path wins, so a
    /// hand-written alias is never shadowed by a synthesized plain import.
    pub(super) fn merge_implicit_uses(&mut self, uses: &mut Vec<PhpUse>) {
        for u in std::mem::take(&mut self.implicit_uses) {
            if !uses.iter().any(|x| x.path == u.path) {
                uses.push(u);
            }
        }
    }
}

/// The words of a path, without the `\` it may start with.
fn segments(name: &str) -> Vec<String> {
    let words = name.trim_start_matches('\\').split('\\');
    words.map(str::to_string).collect()
}
