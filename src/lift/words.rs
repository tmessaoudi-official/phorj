//! How PHP spells names: a variable's may hold any character above ASCII, and its reserved words are read in
//! any case.

use super::lexer::{PTok, PTokenSpanned};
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
const RESERVED: &[&str] = &[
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
const TYPES: &[&str] = &[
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

/// PHP reads the name of a function in any case: a call of one of its own is spelled as PHP documents it, one of
/// the file's as the file declares it.
fn settle_calls(toks: &mut [PTokenSpanned]) {
    let mut declared: HashMap<String, String> = HashMap::new();
    for w in toks.windows(2) {
        if let (PTok::Ident(f), PTok::Ident(name)) = (&w[0].tok, &w[1].tok) {
            if f == "function" {
                declared.insert(name.to_ascii_lowercase(), name.clone());
            }
        }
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

/// Spell every reserved word in lower case, but where PHP takes a word for a name: a member, a method or a
/// constant being declared, an enum case and a named argument. Then the names of functions (`settle_calls`). A name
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
    Ok(())
}
