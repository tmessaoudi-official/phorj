//! How PHP spells names: a variable's may hold any character above ASCII, and its reserved words are read in
//! any case.

use super::lexer::{PTok, PTokenSpanned};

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
    Err(format!(
        "`${name}`: a phorj name holds ASCII letters, digits and `_` only; rename the variable in the PHP"
    ))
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

/// Spell every reserved word in lower case, but where PHP takes a word for a name: a member, a method or a
/// constant being declared, an enum case and a named argument.
pub(super) fn settle_case(toks: &mut [PTokenSpanned]) {
    for i in 0..toks.len() {
        let PTok::Ident(word) = &toks[i].tok else {
            continue;
        };
        let low = word.to_ascii_lowercase();
        if low == *word || !RESERVED.contains(&low.as_str()) {
            continue;
        }
        let before = i.checked_sub(1).map(|j| &toks[j].tok);
        let after = toks.get(i + 1).map(|t| &t.tok);
        let named = match before {
            Some(PTok::Arrow | PTok::NullArrow | PTok::DoubleColon | PTok::Backslash) => true,
            Some(PTok::Ident(w)) => matches!(w.as_str(), "function" | "const" | "case"),
            Some(PTok::LParen | PTok::Comma) => after == Some(&PTok::Colon),
            _ => false,
        };
        // `case NULL:` tests a value; `case Null;` declares one.
        let tested = after == Some(&PTok::Colon) && matches!(before, Some(PTok::Ident(_)));
        if !named || tested {
            toks[i].tok = PTok::Ident(low);
        }
    }
}
