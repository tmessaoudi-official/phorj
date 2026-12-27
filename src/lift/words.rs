//! How PHP spells names: a variable's may hold any character above ASCII, and its reserved words are read in
//! any case.

use super::ast::PhpNameKind;
use super::lexer::{PTok, PTokenSpanned};
use super::name_refs;
use std::collections::HashMap;

pub(super) fn name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || !c.is_ascii()
}

pub(super) fn name_part(c: char) -> bool {
    name_start(c) || c.is_ascii_digit()
}

/// The variable name `chars` starts with, refused when phorj cannot write it.
pub(super) fn variable(chars: &[char]) -> Result<String, String> {
    let name: String = chars.iter().take_while(|c| name_part(**c)).collect();
    if name.is_ascii() {
        return Ok(name);
    }
    Err(cannot_write(&format!("${name}")))
}

fn cannot_write(name: &str) -> String {
    format!("`{name}`: a phorj name holds ASCII letters, digits and `_` only; rename it in the PHP")
}

/// Words that name nothing of a program's own, so any spelling of them is the word. `enum`, and the names of
/// types, are left out: PHP lets a class be called `Enum` and a function `int`.
pub(super) const RESERVED: &[&str] = &[
    "abstract",
    "and",
    "array",
    "as",
    "break",
    "callable",
    "case",
    "catch",
    "class",
    "clone",
    "const",
    "continue",
    "declare",
    "default",
    "do",
    "echo",
    "else",
    "elseif",
    "empty",
    "extends",
    "false",
    "final",
    "finally",
    "fn",
    "for",
    "foreach",
    "function",
    "global",
    "goto",
    "if",
    "implements",
    "include",
    "include_once",
    "instanceof",
    "insteadof",
    "interface",
    "isset",
    "list",
    "match",
    "namespace",
    "new",
    "null",
    "or",
    "parent",
    "print",
    "private",
    "protected",
    "public",
    "readonly",
    "require",
    "require_once",
    "return",
    "self",
    "static",
    "switch",
    "throw",
    "trait",
    "true",
    "try",
    "unset",
    "use",
    "var",
    "while",
    "xor",
    "yield",
];

/// PHP's own types, which no class may be called: any spelling of one is the type.
pub(super) const TYPES: &[&str] = &[
    "bool", "false", "float", "int", "iterable", "mixed", "never", "null", "object", "string",
    "true", "void",
];

/// A type's name as phorj spells it.
pub(super) fn type_name(name: String) -> String {
    let low = name.to_ascii_lowercase();
    match TYPES.contains(&low.as_str()) {
        true => low,
        false => name,
    }
}

/// The methods PHP calls by itself that a lift knows, as it spells them.
const MAGIC: &[&str] = &["__construct", "__toString", "__invoke"];

fn is_word(toks: &[PTokenSpanned], at: usize, word: &str) -> bool {
    matches!(&toks[at].tok, PTok::Ident(w) if w == word)
}

/// Whether a class, interface, trait or enum starts at `at`.
fn starts_class(toks: &[PTokenSpanned], at: usize) -> bool {
    let before = at.checked_sub(1);
    let unnamed = before.is_some_and(|b| is_word(toks, b, "new")) && is_word(toks, at, "class");
    let named = ["class", "interface", "trait", "enum"]
        .iter()
        .any(|w| is_word(toks, at, w))
        && matches!(toks.get(at + 1).map(|t| &t.tok), Some(PTok::Ident(_)))
        && !before.is_some_and(|b| matches!(toks[b].tok, PTok::DoubleColon | PTok::Arrow));
    unnamed || named
}

/// Where the class that starts at `at` ends: the functions in it are methods.
fn class_body_end(toks: &[PTokenSpanned], at: usize) -> Option<usize> {
    // The arguments of an unnamed class may hold closures.
    let (mut parens, mut braces) = (0usize, 0usize);
    for (i, t) in toks.iter().enumerate().skip(at) {
        match t.tok {
            PTok::LParen if braces == 0 => parens += 1,
            PTok::RParen if braces == 0 => parens = parens.saturating_sub(1),
            PTok::LBrace if parens == 0 => braces += 1,
            PTok::RBrace if parens == 0 && braces <= 1 => return Some(i),
            PTok::RBrace if parens == 0 => braces -= 1,
            _ => {}
        }
    }
    None
}

/// PHP reads the name of a function in any case: a call of one of its own is spelled as PHP documents it, one of
/// the file's as the file declares it.
fn settle_calls(toks: &mut [PTokenSpanned]) {
    let mut declared: HashMap<String, String> = HashMap::new();
    let mut at = 0;
    while at < toks.len() {
        let next = toks.get(at + 1).map(|t| &t.tok);
        if let (true, Some(PTok::Ident(name))) = (is_word(toks, at, "function"), next) {
            declared.insert(name.to_ascii_lowercase(), name.clone());
        }
        if starts_class(toks, at) {
            // A class that never ends is no PHP. The parser says so.
            let Some(end) = class_body_end(toks, at) else {
                break;
            };
            at = end;
        }
        at += 1;
    }
    let own = crate::php_names::php_internal_function_names();
    for i in 0..toks.len() {
        let PTok::Ident(word) = &toks[i].tok else {
            continue;
        };
        let low = word.to_ascii_lowercase();
        let before = i.checked_sub(1).map(|j| &toks[j].tok);
        let member = matches!(
            before,
            Some(PTok::Arrow | PTok::NullArrow | PTok::DoubleColon)
        );
        let defined = matches!(before, Some(PTok::Ident(w)) if w == "function");
        if member || defined {
            if let Some(m) = MAGIC.iter().find(|m| m.eq_ignore_ascii_case(word)) {
                toks[i].tok = PTok::Ident(m.to_string());
            }
            continue;
        }
        let built = matches!(before, Some(PTok::Ident(w)) if w == "new");
        let called = toks.get(i + 1).map(|t| &t.tok) == Some(&PTok::LParen);
        if !called || built || RESERVED.contains(&low.as_str()) {
            continue;
        }
        match declared.get(&low) {
            Some(name) => toks[i].tok = PTok::Ident(name.clone()),
            None if own.contains(low.as_str()) => toks[i].tok = PTok::Ident(low),
            None => {}
        }
    }
}

/// PHP reads the name of a class in any case too: one the file declares or imports is spelled as it is there, where
/// only a class can stand. A bare word elsewhere may be a constant, whose case counts.
fn settle_classes(toks: &mut [PTokenSpanned]) {
    let word = |t: Option<&PTokenSpanned>| match t.map(|t| &t.tok) {
        Some(PTok::Ident(w)) => Some(w.clone()),
        _ => None,
    };
    let mut declared: HashMap<String, String> = HashMap::new();
    for i in 0..toks.len() {
        // `Foo::class` declares nothing.
        let member = i > 0 && toks[i - 1].tok == PTok::DoubleColon;
        if let (Some(kw), Some(name)) = (word(toks.get(i)), word(toks.get(i + 1))) {
            if !member && matches!(kw.as_str(), "class" | "interface" | "trait" | "enum") {
                declared.insert(name.to_ascii_lowercase(), name);
            }
        }
    }
    // The name a `use` gives counts too: the last one before `;`, `,` or the end of a group.
    let mut importing = false;
    for i in 0..toks.len() {
        match &toks[i].tok {
            PTok::Ident(k) if k == "use" => {
                let before = i.checked_sub(1).map(|j| &toks[j].tok);
                importing = !matches!(
                    before,
                    Some(PTok::RParen | PTok::Arrow | PTok::NullArrow | PTok::DoubleColon)
                ) && !matches!(before, Some(PTok::Ident(_)))
            }
            PTok::Ident(name) if importing => {
                let last = matches!(
                    toks.get(i + 1).map(|t| &t.tok),
                    Some(PTok::Semi | PTok::Comma | PTok::RBrace)
                );
                if last {
                    declared
                        .entry(name.to_ascii_lowercase())
                        .or_insert_with(|| name.clone());
                }
            }
            PTok::Semi => importing = false,
            _ => {}
        }
    }
    for f in name_refs::scan(toks) {
        if f.kind == PhpNameKind::Class && !f.rooted && f.segs.len() == 1 {
            if let Some(name) = declared.get(&f.segs[0].to_ascii_lowercase()) {
                toks[f.at].tok = PTok::Ident(name.clone());
            }
        }
    }
}

/// Spell every reserved word in lower case, but where PHP takes a word for a name: a member, a method or a
/// constant being declared, an enum case and a named argument. Then the names of functions and classes. A name
/// phorj cannot write is refused.
pub(super) fn settle_case(toks: &mut [PTokenSpanned]) -> Result<(), String> {
    for i in 0..toks.len() {
        let PTok::Ident(word) = &toks[i].tok else {
            continue;
        };
        if !word.is_ascii() {
            return Err(cannot_write(word));
        }
        let low = word.to_ascii_lowercase();
        let before = i.checked_sub(1).map(|j| &toks[j].tok);
        let after = toks.get(i + 1).map(|t| &t.tok);
        let opens = matches!(
            toks.get(i + 2).map(|t| &t.tok),
            Some(PTok::LBrace | PTok::Colon)
        ) || matches!(toks.get(i + 2).map(|t| &t.tok), Some(PTok::Ident(w)) if w.eq_ignore_ascii_case("implements"));
        let an_enum = low == "enum" && matches!(after, Some(PTok::Ident(_))) && opens;
        if low == *word || !(an_enum || RESERVED.contains(&low.as_str())) {
            continue;
        }
        let named = match before {
            Some(PTok::Arrow | PTok::NullArrow | PTok::DoubleColon | PTok::Backslash) => true,
            // A constant, after its type or not.
            _ if after == Some(&PTok::Assign) => true,
            Some(PTok::Ident(w)) => matches!(w.as_str(), "function" | "case"),
            Some(PTok::LParen | PTok::Comma) => after == Some(&PTok::Colon),
            _ => false,
        };
        // `case NULL:` tests a value; `case Null;` declares one.
        let tested = after == Some(&PTok::Colon) && matches!(before, Some(PTok::Ident(_)));
        if !named || tested {
            toks[i].tok = PTok::Ident(low);
        }
    }
    settle_calls(toks);
    settle_classes(toks);
    Ok(())
}
