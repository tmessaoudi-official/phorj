//! PHP builtins the lifter has no phorj counterpart for.
//!
//! An unmapped `strrev($s)` is copied into the draft verbatim as `strrev(s)`, and `phg check` then reports
//! a bare "unknown function" the reader must trace back to PHP. The lifter's contract is that what it
//! cannot do is said LOUDLY, so each such call is named in a `// CANNOT LIFT:` note (the same discipline
//! as an unmapped exception class, an unresolved attribute or a dropped `implements`).
//!
//! The scan runs over the LIFTED draft rather than the PHP AST, so it needs no knowledge of which builtins
//! the lifter mapped: whatever survives as a free call to a PHP internal function is, by construction,
//! unmapped. `php_internal_functions.txt` is `get_defined_functions()["internal"]` from the php-8.5.11
//! oracle (every extension that build loads) plus the PHP 8.6.0 build's additions and `iconv` (compiled
//! into the official php images, absent from the 8.5.11 build), 1643 names, read
//! through [`crate::php_names::php_internal_function_names`] (the transpiler's DEC-420 mangle reads the
//! same set); a user cannot declare a function with one of these names in PHP, so a free call to one
//! that is not declared in the draft is never a user function.

use crate::token::TokenKind;
use std::collections::HashSet;
use std::sync::OnceLock;

/// PHP internal function names (lowercase), plus the `empty` language construct, which is not a function
/// but lifts to a call of the same shape.
fn internal_functions() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        let mut set = crate::php_names::php_internal_function_names().clone();
        set.insert("empty");
        set
    })
}

/// Lex `src` into `out`, descending into every `"{…}"` interpolation hole (a lifted `"{strrev(s)}"` holds
/// its call in a string segment, not in the token stream). `false` when the source does not lex.
fn flatten(src: &str, out: &mut Vec<TokenKind>) -> bool {
    let Ok(tokens) = crate::tokenizer::lex(src) else {
        return false;
    };
    for t in tokens {
        if let TokenKind::Str(segs) = &t.kind {
            for seg in segs {
                if let crate::token::StrSeg::Interp(hole, ..) = seg {
                    // A hole that does not lex is skipped, never a reason to drop the whole scan.
                    let _ = flatten(hole, out);
                }
            }
        }
        out.push(t.kind);
    }
    true
}

/// The `// CANNOT LIFT:` notes for every PHP internal function the draft still calls, one per name, in
/// first-seen order (Invariant 10 — a lifted draft must not vary run to run).
pub(in crate::lift::lifter) fn unmapped_builtin_notes(draft: &str) -> String {
    let mut owned: Vec<TokenKind> = Vec::new();
    if !flatten(draft, &mut owned) {
        return String::new();
    }
    let kinds: Vec<&TokenKind> = owned.iter().collect();
    // Names the draft declares itself (`function name(`) are never the PHP builtin.
    let declared: HashSet<&str> = kinds
        .windows(2)
        .filter_map(|w| match (w[0], w[1]) {
            (TokenKind::Function, TokenKind::Ident(n)) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    let known = internal_functions();
    let mut seen: Vec<&str> = Vec::new();
    for (i, w) in kinds.windows(2).enumerate() {
        let (TokenKind::Ident(name), TokenKind::LParen) = (w[0], w[1]) else {
            continue;
        };
        // `x.name(` and `x?.name(` are method calls; `function name(` / `new name(` are not free calls.
        let prev = i.checked_sub(1).map(|p| kinds[p]);
        if matches!(
            prev,
            Some(TokenKind::Dot | TokenKind::QuestionDot | TokenKind::Function | TokenKind::New)
        ) {
            continue;
        }
        if declared.contains(name.as_str()) || !known.contains(name.to_ascii_lowercase().as_str()) {
            continue;
        }
        if !seen.contains(&name.as_str()) {
            seen.push(name.as_str());
        }
    }
    let mut notes: Vec<String> = seen
        .iter()
        .map(|name| {
            format!(
                "// CANNOT LIFT: PHP function `{name}()` has no phorj counterpart, so the call was copied \
                 verbatim and `phg check` reports an unknown function. Port it (a helper function) or use \
                 the `Core.*` equivalent.\n"
            )
        })
        .collect();
    if draft.contains("import Core.File;") {
        stream_notes(&kinds, &mut notes);
    }
    notes.concat()
}

/// A draft that imports `Core.File` and holds a stream name anywhere may pass one to the other.
fn stream_notes(kinds: &[&TokenKind], out: &mut Vec<String>) {
    for k in kinds {
        let TokenKind::Str(segs) = k else { continue };
        let Some(crate::token::StrSeg::Lit(text)) = segs.first() else {
            continue;
        };
        // `data:` alone is an ordinary start of a text.
        if text.contains("://") && names_a_stream(text) && !text.starts_with("http") {
            let note = format!(
                "// verify: PHP opens a stream for `{}`; a `File` call that gets it here reads it as a \
                 file name.\n",
                text.split_whitespace().next().unwrap_or_default()
            );
            if !out.contains(&note) {
                out.push(note);
            }
        }
    }
}

/// PHP opens a stream for a name such as `php://stderr`, where phorj names a file.
fn names_a_stream(path: &str) -> bool {
    let scheme = path
        .find(|c: char| !(c.is_ascii_alphanumeric() || "+-.".contains(c)))
        .unwrap_or(path.len());
    (scheme > 1 && path[scheme..].starts_with("://"))
        || path
            .get(..5)
            .is_some_and(|p| p.eq_ignore_ascii_case("data:"))
}

/// Appends the text `e` starts with, as far as the source says it; whether that is all of `e`.
fn literal_start(e: &crate::lift::ast::PhpExpr, out: &mut String) -> bool {
    use crate::lift::ast::{PhpBinOp, PhpExpr, PhpStrPart};
    match e {
        PhpExpr::Str(s) => {
            out.push_str(s);
            true
        }
        PhpExpr::Interp(parts) => parts.iter().all(|p| match p {
            PhpStrPart::Lit(s) => {
                out.push_str(s);
                true
            }
            _ => false,
        }),
        PhpExpr::Binary {
            op: PhpBinOp::Concat,
            left,
            right,
        } => literal_start(left, out) && literal_start(right, out),
        _ => false,
    }
}

/// The stream a value of `e` may name: the start of its text, or of one of the values it chooses from.
fn stream_in(e: &crate::lift::ast::PhpExpr) -> Option<String> {
    use crate::lift::ast::{PhpBinOp, PhpExpr as E};
    let mut start = String::new();
    literal_start(e, &mut start);
    if names_a_stream(&start) {
        return Some(start);
    }
    match e {
        E::Binary {
            op: PhpBinOp::Concat,
            left,
            ..
        } => stream_in(left),
        E::Binary {
            op: PhpBinOp::Coalesce,
            left,
            right,
        } => stream_in(left).or_else(|| stream_in(right)),
        E::Ternary { cond, then, els } => {
            stream_in(then.as_deref().unwrap_or(cond)).or_else(|| stream_in(els))
        }
        E::Match { arms, .. } => arms.iter().find_map(|a| stream_in(&a.body)),
        E::Cast { value, .. } | E::Assign { value, .. } | E::NamedArg { value, .. } => {
            stream_in(value)
        }
        E::Call { callee, args } => match (&**callee, &args[..]) {
            (E::Name(n), [format, ..]) if n.trim_start_matches('\\') == "sprintf" => {
                stream_in(format)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Refuses a file builtin given a stream name the call spells: its phorj twin would touch a file of that
/// name. One that comes from a variable or a constant is named by [`stream_notes`].
pub(in crate::lift::lifter) fn refuse_stream(
    builtin: &str,
    nat: &crate::native::NativeFn,
    args: &[crate::lift::ast::PhpExpr],
) -> Result<(), String> {
    if nat.module != "Core.File" {
        return Ok(());
    }
    // `write`'s second argument is the text.
    let paths = if nat.name == "write" {
        &args[..1]
    } else {
        args
    };
    for path in paths {
        if let Some(start) = stream_in(path) {
            return Err(format!(
                "lift: `{builtin}(\"{start}\")` names a PHP stream, and `File.{}` reads it as a file name \
                 (use `Output`, `Log`, `Input` or `HttpClient`)",
                nat.name
            ));
        }
    }
    Ok(())
}
