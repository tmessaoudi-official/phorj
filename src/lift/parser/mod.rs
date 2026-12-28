//! M-Lift L2 — a recursive-descent + precedence-climbing parser for the **Tier-1 PHP** subset,
//! turning the [`super::lexer`] token stream into a [`super::ast::PhpProgram`].
//!
//! Mirrors the house parser style (`src/parser/`): cursor helpers, precedence climbing via
//! [`infix_op`], the shared nesting limits (`depth.rs`; the input is untrusted PHP). Errors are
//! line-numbered `lift parse error:` strings, like the lexer — and anything outside Tier-1 is
//! rejected *loudly* rather than represented and guessed at (the never-guess contract).
//!
//! Precedence follows **PHP 8**: concatenation `.` binds *looser* than `+`/`-` but *tighter* than the
//! comparison operators — a real 8.0 change, pinned by tests.

use super::ast::{
    PhpArrayElem, PhpAttribute, PhpBinOp, PhpCatch, PhpClass, PhpEnum, PhpEnumCase, PhpExpr,
    PhpForeachValue, PhpFunction, PhpInterface, PhpItem, PhpMatchArm, PhpMember, PhpMethod,
    PhpName, PhpNameKind, PhpParam, PhpProgram, PhpStmt, PhpStrPart, PhpType, PhpUnOp, PhpUse,
    PhpVisibility,
};
use super::lexer::{lex_php, PTok, PTokenSpanned};
use crate::nesting::Nesting;
use selfref::resolve_self;

/// Keywords that exist in PHP but are outside the Tier-1 subset. Encountered in statement-leading
/// position they produce a clear "not supported" error rather than being misread as an expression.
const UNSUPPORTED_KW: &[&str] = &[
    // `try`/`catch`/`finally` (LIFT-TRY) and `throw` are now IN the subset — both removed from this list.
    "switch", "do",
    // `namespace`, `use` and `declare` are now IN the subset (LIFT-NS) — all removed from this list. They are
    // FILE-level, not statement-level, so `parse_program` consumes them before item dispatch; reaching
    // one in statement position (a braced `namespace A { … }` body, or a `use` inside a function) is
    // still refused, by an explicit error that names the reason rather than this generic list.
    "trait", "global", "goto", "const", "static",
    "function", // a *nested* function is a closure-ish construct; top-level fns are caught earlier
                // `fn` is NOT here: an arrow closure is an expression and the expression parser owns it (Lane R).
];

/// PHP cast type names (`(int)$x`). Detected to reject casts loudly (Tier-2) instead of misparsing.
const CAST_TYPES: &[&str] = &[
    "int", "integer", "float", "double", "string", "bool", "boolean", "array", "object",
];

struct PParser {
    toks: Vec<PTokenSpanned>,
    pos: usize,
    /// How deep the PHP nests at the cursor, bounded by `crate::limits` (`depth.rs`).
    nesting: Nesting,
    /// How many strings with holes stand around the text being read.
    strings: usize,
    /// PHPDoc by the token index it precedes (DEC-419) — read at item boundaries only.
    docs: std::collections::HashMap<usize, String>,
    /// `use`s implied by root-qualified inline names (`\A\B\C::m()`, a `\A\B` type) — Lane R-3;
    /// merged into the program's explicit `use`s by `parse_program` (`names.rs`).
    implicit_uses: Vec<PhpUse>,
    /// The classes the docblocks name with a path.
    doc_names: Vec<PhpName>,
    /// Every `use A\B;` read so far and the name it gives here: `\A\B` written out means that name too.
    aliases: Vec<(Vec<String>, String)>,
    /// The class whose body is being parsed, so `new self(…)` can name it. `resolve_self`
    /// (Lane R-7) rewrites `self` in TYPE position after the body is parsed; an expression cannot
    /// wait for that without a total walk of the PHP expression tree, and the name is already known
    /// here — a class's name is read before its members.
    current_class: Option<String>,
    /// The file's own `namespace A\B;`, recorded as it is parsed (PHP requires it before any code,
    /// so it is always known by the time a body mentions a name). A root-qualified reference INTO
    /// this same namespace must not become an import of the file's own symbols — see
    /// [`PParser::note_implicit_use`].
    namespace: Vec<String>,
    /// While a docblock is being APPLIED (after its declaration was parsed), the line of the
    /// declaration it documents — so a refusal names that declaration, not the parser's current
    /// token, which by then is the NEXT member (row 4c). Set only by [`PParser::with_doc`].
    doc_line: Option<usize>,
}

/// A docblock and the line of the declaration it documents (row 4c).
pub(super) struct Doc {
    pub(super) text: String,
    pub(super) line: usize,
}

impl PParser {
    /// One construction site for the parser state, so a new field cannot be forgotten at the other.
    fn new(toks: Vec<PTokenSpanned>, docs: std::collections::HashMap<usize, String>) -> Self {
        PParser {
            toks,
            pos: 0,
            nesting: Nesting::default(),
            strings: 0,
            docs,
            implicit_uses: Vec::new(),
            doc_names: Vec::new(),
            aliases: Vec::new(),
            current_class: None,
            namespace: Vec::new(),
            doc_line: None,
        }
    }

    /// Run `f` with `doc`'s text and with [`PParser::doc_line`] pointing at its declaration,
    /// restoring the previous value after (a docblock is applied after nested ones were).
    fn with_doc<T>(
        &mut self,
        doc: Option<&Doc>,
        f: impl FnOnce(&mut Self, Option<&str>) -> T,
    ) -> T {
        let prev = std::mem::replace(&mut self.doc_line, doc.map(|d| d.line));
        let r = f(self, doc.map(|d| d.text.as_str()));
        self.doc_line = prev;
        r
    }
}

/// Parse a Tier-1 PHP token stream into a [`PhpProgram`]. The stream must end in [`PTok::Eof`]
/// (the lexer guarantees this).
pub fn parse_php(toks: Vec<PTokenSpanned>) -> Result<PhpProgram, String> {
    parse_php_with_docs(toks, std::collections::HashMap::new())
}

/// [`parse_php`] with the lexer's PHPDoc side channel (DEC-419), so top-level declarations keep their
/// documentation. `parse_php` is this with an empty map.
pub fn parse_php_with_docs(
    toks: Vec<PTokenSpanned>,
    docs: std::collections::HashMap<usize, String>,
) -> Result<PhpProgram, String> {
    let mut p = PParser::new(toks, docs);
    p.parse_program()
}

mod attrs;
mod closures;
mod construct;
mod depth;
mod doc_callable;
mod doc_shape;
mod doc_types;
mod docblock;
mod enums;
mod exprs;
mod file_decls;
mod interfaces;
pub(in crate::lift) mod interp;
mod items;
mod names;
mod refusals;
mod selfref;
mod stmts;
mod targets;
