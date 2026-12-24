//! Symbol resolution for LSP hover + go-to-definition (Item D). A lightweight, robust v1: rather than
//! a full position→type index over the checker, it finds the **identifier token** at the cursor (via
//! the tokenizer's spans) and resolves that *name* to a top-level declaration (function / class / enum /
//! interface / trait / type alias). This covers the high-value cases — jump to / hover a named symbol
//! — without instrumenting the checker. Locals and field-vs-name collisions are a v2 refinement.
//!
//! Hover renders the declaration's signature by **slicing the source** from the decl's span to the
//! first `{`/`;`, so it shows exactly what the user wrote (no AST type renderer needed).

use super::scope;
use crate::ast::{ClassMember, Item, Program};
use crate::token::{Span, TokenKind};
use crate::tokenizer::lex;

/// Convert an LSP 0-based `(line, character)` to a byte offset into `text`. `character` is counted in
/// Unicode scalars (correct for ASCII/BMP code; astral-plane columns may differ from a UTF-16 client,
/// a documented v1 simplification). Clamps to the line end; `None` if the line is out of range.
pub fn offset_at(text: &str, line: u32, character: u32) -> Option<usize> {
    let mut byte = 0usize;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i as u32 == line {
            for (chars, (boff, _)) in l.char_indices().enumerate() {
                if chars as u32 == character {
                    return Some(byte + boff);
                }
            }
            return Some(byte + l.trim_end_matches(['\r', '\n']).len());
        }
        byte += l.len();
    }
    None
}

/// The identifier name whose token span contains `offset`, if any. Lexes `text` (a lex error ⇒ no
/// symbol — the diagnostics path already reports it).
pub fn ident_at(text: &str, offset: usize) -> Option<String> {
    let tokens = lex(text).ok()?;
    for (i, t) in tokens.iter().enumerate() {
        if offset >= t.span.start && offset < t.span.start + t.span.len {
            // DEC-531: a reserved word in member position is a name too (`r.match`).
            return super::names::name_at(&tokens, i).map(str::to_string);
        }
    }
    None
}

/// The span of the token whose range *starts at* `offset` (LSP v2 true end-ranges) — used to widen a
/// diagnostic's single-caret position to the full token. Prefers an exact start match (a diagnostic's
/// `(line, col)` points at the offending token's start); falls back to a token that merely contains
/// `offset`. `None` on a lex error or when no token aligns (the caller keeps the caret+1 fallback).
pub fn token_span_at(text: &str, offset: usize) -> Option<Span> {
    let tokens = lex(text).ok()?;
    let mut containing: Option<Span> = None;
    for t in &tokens {
        if t.span.start == offset {
            return Some(t.span);
        }
        if offset > t.span.start && offset < t.span.start + t.span.len {
            containing = Some(t.span);
        }
    }
    containing
}

/// The span of the first identifier token named `name` at or after byte offset `from` — the precise
/// name range of a declaration (whose own span covers the keyword), for a document-symbol
/// `selectionRange`. `None` if not found (the caller falls back to the keyword span).
pub fn name_token_span(text: &str, from: usize, name: &str) -> Option<Span> {
    let tokens = lex(text).ok()?;
    // DEC-531: a member may be NAMED with a reserved word (`function match`, `int type;`).
    (0..tokens.len()).find_map(|i| {
        let t = &tokens[i];
        (t.span.start >= from && super::names::name_at(&tokens, i) == Some(name)).then_some(t.span)
    })
}

/// Every identifier token in `text` named `name`, by span (in source order). The raw occurrence set
/// for references/rename/highlight; the caller filters each occurrence to those resolving to the same
/// declaration (scope-accurate). `[]` on a lex error.
pub fn all_ident_spans(text: &str, name: &str) -> Vec<Span> {
    match lex(text) {
        Ok(tokens) => tokens
            .into_iter()
            .filter_map(|t| match t.kind {
                TokenKind::Ident(ref n) if n == name => Some(t.span),
                _ => None,
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// The declaration of a top-level item named `name`: its kind label, name, and span. `None` if no such
/// top-level symbol (a local/parameter/field is not resolved in v1).
pub fn definition_of<'a>(program: &'a Program, name: &str) -> Option<(&'a str, Span)> {
    for item in &program.items {
        let hit = match item {
            Item::Function(f) if f.name == name => Some(("function", f.span)),
            Item::Class(c) if c.name == name => Some(("class", c.span)),
            Item::Enum(e) if e.name == name => Some(("enum", e.span)),
            Item::Interface(i) if i.name == name => Some(("interface", i.span)),
            Item::Trait(t) if t.name == name => Some(("trait", t.span)),
            Item::TypeAlias { name: n, span, .. } if n == name => Some(("type", *span)),
            _ => None,
        };
        if hit.is_some() {
            return hit;
        }
    }
    None
}

/// The one-line signature of a declaration as the user wrote it: the source from its start to the first
/// `{` (body open) or `;` outside a string or a comment, without its comments. Capped, so a buffer that
/// is not finished yet cannot show the rest of the file.
pub fn signature_text(text: &str, span: Span) -> String {
    let mut rest = &text[span.start.min(text.len())..];
    let mut out = String::new();
    while !rest.is_empty() {
        let (piece, after) = first_piece(rest);
        if rest.starts_with(['{', ';']) || out.len() > 1000 {
            break;
        }
        out.push_str(match piece {
            Piece::Comment => " ",
            Piece::Text(s) | Piece::Code(s) => s,
        });
        rest = after;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a source text starts with: a comment, a string literal, or one character of code.
pub(super) enum Piece<'a> {
    Comment,
    Text(&'a str),
    Code(&'a str),
}

/// The first piece of `s`, which is not empty, and what follows it. Lexical: the text need not parse.
pub(super) fn first_piece(s: &str) -> (Piece<'_>, &str) {
    if s.starts_with("//") {
        return (Piece::Comment, &s[s.find('\n').unwrap_or(s.len())..]);
    }
    if s.starts_with("/*") {
        return (
            Piece::Comment,
            &s[s.find("*/").map_or(s.len(), |i| i + 2)..],
        );
    }
    if s.starts_with('"') {
        let (text, after) = s.split_at(string_len(s));
        return (Piece::Text(text), after);
    }
    let (code, after) = s.split_at(s.chars().next().map_or(0, char::len_utf8));
    (Piece::Code(code), after)
}

/// The length of the string literal `s` opens with, up to its closing quote or the end of the line.
fn string_len(s: &str) -> usize {
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        match c {
            '\n' => return i,
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return i + 1,
            _ => {}
        }
    }
    s.len()
}

/// Every top-level declaration as `(name, CompletionItemKind, is_deprecated)` for completion. Imports
/// are skipped (they bind a module qualifier, not a completable value name). CompletionItemKind:
/// Function=3, Class=7, Interface=8, Enum=13, Struct=22 (trait), TypeParameter=25 (type alias).
///
/// The third element is DEC-417: whether the declaration carries `#[Deprecated]`, so a completion item
/// can be tagged `CompletionItemTag.Deprecated` and shown struck through in the picker. Only functions
/// can carry it today (the attribute's validated targets), so every other arm is `false` — but the
/// tuple shape is uniform so widening the targets later touches only this function.
pub fn top_level_symbols(program: &Program) -> Vec<(String, u32, bool)> {
    let mut out = Vec::new();
    for it in &program.items {
        match it {
            Item::Function(f) => {
                let dep = f.attrs.iter().any(crate::ast::Attribute::is_deprecated);
                out.push((f.name.clone(), 3, dep));
            }
            Item::Class(c) => out.push((c.name.clone(), 7, false)),
            Item::Interface(i) => out.push((i.name.clone(), 8, false)),
            Item::Enum(e) => out.push((e.name.clone(), 13, false)),
            Item::Trait(t) => out.push((t.name.clone(), 22, false)),
            Item::TypeAlias { name, .. } => out.push((name.clone(), 25, false)),
            // A test's name is a string literal — not a referenceable symbol, so never a completion.
            Item::Import { .. } | Item::Test { .. } => {}
        }
    }
    out
}

/// A hierarchical `DocumentSymbol[]` outline (LSP v2). Each top-level item's `range` is
/// `[item.start .. next_item.start)` (so children are always contained, per the spec's nesting rule)
/// and its `selectionRange` is the name token. Classes/enums/interfaces/traits carry their
/// members/variants as children. SymbolKind: Function=12, Class=5, Enum=10, Interface=11, Struct=23
/// (trait), TypeParameter=26 (type alias); members Field=8, Method=6, Constructor=9, Property=7,
/// EnumMember=22.
pub fn document_symbols_json(text: &str, program: &Program) -> String {
    let items = &program.items;
    let mut out: Vec<String> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        let range_start = scope::item_span(it).start;
        let range_end = items
            .get(i + 1)
            .map_or(text.len(), |n| scope::item_span(n).start);
        let node = match it {
            Item::Function(f) => Some(symbol_node(text, &f.name, 12, range_start, range_end, &[])),
            Item::Class(c) => {
                let kids = class_children(text, &c.members);
                Some(symbol_node(text, &c.name, 5, range_start, range_end, &kids))
            }
            Item::Trait(t) => {
                let kids = class_children(text, &t.members);
                Some(symbol_node(
                    text,
                    &t.name,
                    23,
                    range_start,
                    range_end,
                    &kids,
                ))
            }
            Item::Interface(itf) => {
                let kids: Vec<String> = itf
                    .methods
                    .iter()
                    .map(|m| leaf_node(text, &m.name, 6, m.span.start))
                    .collect();
                Some(symbol_node(
                    text,
                    &itf.name,
                    11,
                    range_start,
                    range_end,
                    &kids,
                ))
            }
            Item::Enum(e) => {
                let kids: Vec<String> = e
                    .variants
                    .iter()
                    .map(|v| leaf_node(text, &v.name, 22, v.span.start))
                    .collect();
                Some(symbol_node(
                    text,
                    &e.name,
                    10,
                    range_start,
                    range_end,
                    &kids,
                ))
            }
            Item::TypeAlias { name, .. } => {
                Some(symbol_node(text, name, 26, range_start, range_end, &[]))
            }
            // DEC-486: a named test is a runnable unit — listed as a Function (12) so the outline and
            // breadcrumb reach it. Its name is a string literal, not an identifier token, so the
            // selection range falls back to the `test` keyword (see `selection_range`).
            Item::Test { name, .. } => {
                Some(symbol_node(text, name, 12, range_start, range_end, &[]))
            }
            Item::Import { .. } => None,
        };
        if let Some(n) = node {
            out.push(n);
        }
    }
    format!("[{}]", out.join(","))
}

/// The child `DocumentSymbol`s for a class/trait body (fields, constructor, methods, property hooks).
fn class_children(text: &str, members: &[ClassMember]) -> Vec<String> {
    members
        .iter()
        .map(|m| match m {
            ClassMember::Field { name, span, .. } => leaf_node(text, name, 8, span.start),
            ClassMember::Method(f) => leaf_node(text, &f.name, 6, f.span.start),
            ClassMember::Constructor { span, .. } => leaf_node(text, "constructor", 9, span.start),
            ClassMember::Hook { name, span, .. } => leaf_node(text, name, 7, span.start),
        })
        .collect()
}

/// A `DocumentSymbol` with children: `range` spans `[range_start .. range_end)`, `selectionRange` is
/// the name token (or a 1-char fallback at `range_start`).
fn symbol_node(
    text: &str,
    name: &str,
    kind: u32,
    range_start: usize,
    range_end: usize,
    children: &[String],
) -> String {
    let (sl, sc) = scope::position_at(text, range_start);
    let (el, ec) = scope::position_at(text, range_end);
    let sel = selection_range(text, range_start, name);
    format!(
        "{{\"name\":\"{}\",\"kind\":{kind},\"range\":{},\"selectionRange\":{},\"children\":[{}]}}",
        json_escape(name),
        range_obj(sl, sc, el, ec),
        sel,
        children.join(",")
    )
}

/// A leaf `DocumentSymbol` (no children): `range` == `selectionRange` == the name token (or a 1-char
/// fallback at `anchor`).
fn leaf_node(text: &str, name: &str, kind: u32, anchor: usize) -> String {
    let sel = selection_range(text, anchor, name);
    format!(
        "{{\"name\":\"{}\",\"kind\":{kind},\"range\":{sel},\"selectionRange\":{sel}}}",
        json_escape(name),
    )
}

/// The LSP `Range` of the name token at/after `anchor` (or a 1-char range at `anchor` if not found).
fn selection_range(text: &str, anchor: usize, name: &str) -> String {
    let span = name_token_span(text, anchor, name);
    let (start, len) = span.map_or((anchor, 1), |s| (s.start, s.len.max(1)));
    let (sl, sc) = scope::position_at(text, start);
    let (el, ec) = scope::position_at(text, start + len);
    range_obj(sl, sc, el, ec)
}

/// An LSP `Range` JSON object from 0-based start/end `(line, character)` pairs.
fn range_obj(sl: u32, sc: u32, el: u32, ec: u32) -> String {
    format!(
        "{{\"start\":{{\"line\":{sl},\"character\":{sc}}},\"end\":{{\"line\":{el},\"character\":{ec}}}}}"
    )
}

/// Minimal JSON string escaping for symbol names (a local copy; `mod.rs::escape` is module-private).
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Render a *local* binding's one-line text by slicing from its span to the first statement/clause
/// delimiter (`;`, `,`, `)`, `{`, or a newline) — so a `var x = expr;` hover shows `var x = expr` and a
/// parameter `int n` hover shows `int n`. Char-safe, capped at 200 bytes.
pub fn local_signature_text(text: &str, span: Span) -> String {
    let start = span.start.min(text.len());
    let rest = &text[start..];
    // The cut is DEPTH-AWARE: a `,` or `)` ends the signature only at nesting depth zero. Cutting
    // on the first one unconditionally truncated every type that CONTAINS a comma — a named tuple
    // showed as `(source: string`, the positional `(int, string)` of DEC-288 as `(int`, and
    // `Map<string, int>` as `Map<string` — an unbalanced type, shown to the reader as their own.
    // `;` ends it at any depth, and a newline outside brackets. A string is passed over whole. A text
    // over 200 bytes, or one that opens a block, ends in `…`.
    let mut cut = rest.len();
    let mut more = false;
    let mut depth = 0i32;
    let mut quoted = false;
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        if i > 200 || (c == '{' && !quoted) {
            (cut, more) = (i, true);
            break;
        }
        if quoted {
            match c {
                '\\' => _ = chars.next(),
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        if c == ';' || (depth == 0 && matches!(c, ',' | ')' | '\n')) {
            cut = i;
            break;
        }
        match c {
            '"' => quoted = true,
            '(' | '[' | '<' => depth += 1,
            ')' | ']' | '>' if depth > 0 => depth -= 1,
            _ => {}
        }
    }
    let text = rest[..cut].split_whitespace().collect::<Vec<_>>().join(" ");
    if more {
        format!("{text} …")
    } else {
        text
    }
}
