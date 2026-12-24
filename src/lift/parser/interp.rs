//! PHP parser — the INTERPOLATION cluster (C-1): a raw double-quoted token is scanned into literal
//! runs and embedded `$`-rooted access chains. Split out of `exprs.rs` under Invariant 13 (lane
//! L1c, 2026-09-07).

use super::*;
use crate::lift::escapes::{decode_escape, finish, push_char};
use crate::lift::words::{name_part, name_start, variable};
use crate::limits::MAX_NESTED_STRINGS;

/// Parse the raw (undecoded) body of an interpolating double-quoted string into literal runs and
/// embedded access-chain expressions. `outer` strings stand around it.
pub(super) fn parse_interp(raw: &str, outer: usize) -> Result<Vec<PhpStrPart>, String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut parts: Vec<PhpStrPart> = Vec::new();
    let mut lit: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // Escape: the SAME decoder as the lexer's plain-`Str` path (row 5n). `\{` is NOT an escaped
        // hole — PHP has none: the backslash stays and a following `$x` still interpolates, measured
        // (`"a\{$x}b"` is `a\{X}b`); this path used to decode it to `{`.
        if c == '\\' && i + 1 < chars.len() {
            i += decode_escape(&chars, i, true, &mut lit)?;
            continue;
        }
        // `${…}` — variable-variable interpolation, removed in PHP 8.2. Reject loudly.
        if c == '$' && chars.get(i + 1) == Some(&'{') {
            return Err(
                "lift parse error: `${…}` interpolation was removed in PHP 8.2 (Tier-2)".into(),
            );
        }
        // Complex form `{$…}` — a full access chain up to the matching `}`.
        if c == '{' && chars.get(i + 1) == Some(&'$') {
            flush_lit(&mut lit, &mut parts)?;
            let (inner, consumed) = scan_braced(&chars[i..])?;
            parts.push(PhpStrPart::Expr(Box::new(parse_interp_chain(
                &inner,
                outer + 1,
            )?)));
            i += consumed;
            continue;
        }
        // Simple form `$name[...]?` / `$name->prop?` — one optional access step (PHP simple syntax).
        if c == '$' && chars.get(i + 1).is_some_and(|n| name_start(*n)) {
            flush_lit(&mut lit, &mut parts)?;
            let (expr, consumed) = parse_simple_interp(&chars[i..])?;
            parts.push(PhpStrPart::Expr(Box::new(expr)));
            i += consumed;
            continue;
        }
        push_char(&mut lit, c);
        i += 1;
    }
    flush_lit(&mut lit, &mut parts)?;
    if parts.is_empty() {
        parts.push(PhpStrPart::Lit(String::new()));
    }
    Ok(parts)
}

pub(super) fn flush_lit(lit: &mut Vec<u8>, parts: &mut Vec<PhpStrPart>) -> Result<(), String> {
    if !lit.is_empty() {
        let run = finish(std::mem::take(lit)).map_err(|e| format!("lift parse error: {e}"))?;
        parts.push(PhpStrPart::Lit(run));
    }
    Ok(())
}

/// Scan a balanced `{ … }` run (quote-aware) starting at `chars[0] == '{'`. Returns the inner text
/// (without the braces) and the number of chars consumed (including both braces).
pub(in crate::lift) fn scan_braced(chars: &[char]) -> Result<(String, usize), String> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let inner: String = chars[1..i].iter().collect();
                    return Ok((inner, i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err("lift parse error: unterminated `{…}` interpolation".into())
}

/// Parse a complex-form inner (`$o->total`, `$a[$k]`, `$o->label()`) as a `$`-rooted access chain.
/// Reuses the real PHP postfix parser, then rejects anything that isn't a pure chain (a leftover
/// operator token means a top-level operator was present). `strings` is how many strings it stands in: each
/// one reads all the text inside it again, and the printer refuses the same depth.
fn parse_interp_chain(inner: &str, strings: usize) -> Result<PhpExpr, String> {
    if strings > MAX_NESTED_STRINGS {
        return Err(too_many_strings());
    }
    let toks = lex_php(&format!("<?php {inner}"))?;
    // An expression fragment declares nothing, so it carries no PHPDoc.
    let mut p = PParser::new(toks, std::collections::HashMap::new());
    p.strings = strings;
    p.eat(&PTok::OpenTag);
    let e = p.parse_postfix()?;
    if !matches!(p.peek(), PTok::Eof) {
        return Err(format!(
            "lift parse error: interpolation `{{{inner}}}` must be a $-rooted access chain \
             (a top-level operator is Tier-2)"
        ));
    }
    if !is_php_access_chain(&e) {
        return Err(format!(
            "lift parse error: interpolation `{{{inner}}}` must be rooted at a variable \
             (dynamic/variable-variable forms are Tier-2)"
        ));
    }
    Ok(e)
}

/// What the importer says of strings nested past [`MAX_NESTED_STRINGS`].
pub(in crate::lift) fn too_many_strings() -> String {
    format!(
        "lift: strings nested more than {MAX_NESTED_STRINGS} deep inside one another cannot be \
         written as a draft; assign the inner ones to variables first"
    )
}

/// Parse a simple-form interpolation starting at `chars[0] == '$'`: a variable, then at most ONE
/// `->prop` or `[idx]` step (PHP simple syntax). A bare name between the brackets is a string key there.
pub(super) fn parse_simple_interp(chars: &[char]) -> Result<(PhpExpr, usize), String> {
    let name = variable(&chars[1..]).map_err(|e| format!("lift parse error: {e}"))?;
    let mut i = 1 + name.len();
    let mut expr = if name == "this" {
        PhpExpr::Var("this".into())
    } else {
        PhpExpr::Var(name)
    };
    // One optional `->prop` (single level in simple syntax).
    if chars.get(i) == Some(&'-') && chars.get(i + 1) == Some(&'>') {
        let ps = i + 2;
        let mut j = ps;
        while j < chars.len() && name_part(chars[j]) {
            j += 1;
        }
        if j > ps {
            let prop: String = chars[ps..j].iter().collect();
            expr = PhpExpr::Member {
                recv: Box::new(expr),
                name: prop,
                nullsafe: false,
            };
            i = j;
        }
        // No name after `->` ⇒ the `->` is literal text (PHP prints the value then `->`).
    } else if chars.get(i) == Some(&'[') {
        // One optional `[idx]`.
        let sub_start = i + 1;
        let mut j = sub_start;
        while j < chars.len() && chars[j] != ']' {
            j += 1;
        }
        if j >= chars.len() {
            return Err("lift parse error: unterminated `[…]` in interpolation".into());
        }
        let sub: String = chars[sub_start..j].iter().collect();
        let sub = sub.trim();
        let index = if let Some(var) = sub.strip_prefix('$') {
            if !var.starts_with(name_start) {
                return Err("lift parse error: malformed `[$…]` subscript in interpolation".into());
            }
            PhpExpr::Var(var.to_string())
        } else if let Some(n) = int_key(sub) {
            PhpExpr::Int(n)
        } else if sub.starts_with(name_start) && sub.chars().all(name_part)
            || sub
                .trim_start_matches('-')
                .starts_with(|c: char| c.is_ascii_digit())
        {
            PhpExpr::Str(sub.to_string())
        } else {
            return Err(format!(
                "lift parse error: `[{sub}]` is no subscript inside a string; PHP takes a number, a \
                 name or a variable there, and anything else in `{{$…[…]}}`"
            ));
        };
        expr = PhpExpr::Index {
            base: Box::new(expr),
            index: Box::new(index),
        };
        i = j + 1;
    }
    Ok((expr, i))
}

/// The int a subscript of the simple form stands for. PHP keeps `"$a[01]"`, `"$a[-0]"` and `"$a[0x1]"` as the
/// text they are written with, so only what an int prints as is one.
fn int_key(sub: &str) -> Option<i64> {
    let n = sub.parse::<i64>().ok()?;
    (n.to_string() == sub).then_some(n)
}

/// A `$`-rooted access chain: a variable optionally followed by property / index / method-call
/// steps. Method-call arguments and index expressions are not part of the spine (they are lifted
/// independently), so only the receiver spine must bottom out at a variable.
pub(super) fn is_php_access_chain(e: &PhpExpr) -> bool {
    match e {
        PhpExpr::Var(_) => true,
        PhpExpr::Member { recv, .. } | PhpExpr::MethodCall { recv, .. } => {
            is_php_access_chain(recv)
        }
        PhpExpr::Index { base, .. } => is_php_access_chain(base),
        _ => false,
    }
}
