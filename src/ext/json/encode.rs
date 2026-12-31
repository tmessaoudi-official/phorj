//! JSON encoding (stringify): the compact/pretty tree walkers + PHP-matching string escaping,
//! kept byte-identical with the `__phorj_json_*` transpile helpers.

use crate::limits::NativeStack;
use crate::phstr::PhStr;
use crate::scan::{first, high, is, special};
use crate::value::alloc::{self, push_str, reserve_str};
use crate::value::{HKey, JsonNode, Value};
use std::cell::Cell;
use std::fmt::{NumBuffer, Write as _};

/// The longest text whose buffer the thread keeps for the next one.
const KEPT: usize = 4096;

thread_local! {
    static BUFFER: Cell<String> = const { Cell::new(String::new()) };
}

/// The text `write` appends to an empty buffer, in an allocation of its own size: a short one is built in the
/// buffer of the thread, so that it does not grow step by step each time.
pub(super) fn written(
    write: impl FnOnce(&mut String) -> Result<(), String>,
) -> Result<Value, String> {
    let mut out = BUFFER.take();
    out.clear();
    write(&mut out)?;
    if out.len() > KEPT {
        return Ok(Value::Str(out.into()));
    }
    let made = alloc::text(&out);
    BUFFER.set(out);
    made
}

fn as_json(v: &Value) -> Result<&JsonNode, String> {
    match v {
        Value::Json(node) => Ok(node),
        _ => Err(format!("Json value expected, got {}", v.type_name())),
    }
}

/// An object key (typed `Map<string, Json>`, so always a string `HKey`).
fn key_str(k: &HKey) -> Result<&PhStr, String> {
    match k {
        HKey::Str(s) => Ok(s),
        _ => Err("Json object key must be a string".into()),
    }
}

/// What a string escapes beyond what JSON requires (DEC-657, `Json.stringifyWith`'s `JsonOptions`).
/// [`Esc::php`] is PHP `json_encode`'s default, which `stringify` uses: `/` and every non-ASCII
/// character escaped. Clearing a flag is `JSON_UNESCAPED_UNICODE` / `JSON_UNESCAPED_SLASHES`.
#[derive(Clone, Copy)]
pub(super) struct Esc {
    pub(super) unicode: bool,
    pub(super) slashes: bool,
    pub(super) stack: NativeStack,
}

impl Esc {
    pub(super) fn php() -> Esc {
        Esc {
            unicode: true,
            slashes: true,
            stack: NativeStack::here(),
        }
    }
}

/// Compact encoding under `esc` — matches `__phorj_json_encode($j, $flags)` byte-for-byte.
pub(super) fn encode(v: &Value, esc: Esc, out: &mut String) -> Result<(), String> {
    node(as_json(v)?, esc, out)
}

/// [`node`], without a call for what most members are.
#[inline(always)]
fn member(j: &JsonNode, esc: Esc, out: &mut String) -> Result<(), String> {
    match j {
        JsonNode::Int(n) => push_str(out, n.format_into(&mut NumBuffer::new())),
        JsonNode::Bool(true) => push_str(out, "true"),
        JsonNode::Bool(false) => push_str(out, "false"),
        JsonNode::Str(s) => encode_str(s, esc, out),
        other => node(other, esc, out),
    }
}

fn node(j: &JsonNode, esc: Esc, out: &mut String) -> Result<(), String> {
    match j {
        JsonNode::Str(s) => return encode_str(s, esc, out),
        JsonNode::Int(n) => push_str(out, n.format_into(&mut NumBuffer::new()))?,
        JsonNode::Bool(b) => push_str(out, if *b { "true" } else { "false" })?,
        JsonNode::Null => push_str(out, "null")?,
        JsonNode::Float(f) => {
            reserve_str(out, 400)?; // `f64::MIN_POSITIVE` has 326 digits
            let _ = write!(out, "{f}");
        }
        JsonNode::Object(m) => {
            esc.stack.check()?;
            push_str(out, "{")?;
            for (i, (k, val)) in m.iter().enumerate() {
                if i > 0 {
                    push_str(out, ",")?;
                }
                quoted(key_str(k)?, "\":", esc, out)?;
                member(as_json(val)?, esc, out)?;
            }
            push_str(out, "}")?;
        }
        JsonNode::Array(xs) => {
            esc.stack.check()?;
            push_str(out, "[")?;
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    push_str(out, ",")?;
                }
                member(as_json(x)?, esc, out)?;
            }
            push_str(out, "]")?;
        }
        JsonNode::Later(_) => {
            esc.stack.check()?;
            node(j.opened()?, esc, out)?;
        }
    }
    Ok(())
}

/// Pretty encoding (`JSON_PRETTY_PRINT` layout: 4-space indent, `": "` after a key, empty `[]`/`{}`
/// inline). `indent` is the current leading-space count. Matches `__phorj_json_pretty`.
pub(super) fn encode_pretty(v: &Value, out: &mut String) -> Result<(), String> {
    pretty(as_json(v)?, 0, Esc::php(), out)
}

fn pretty(j: &JsonNode, indent: usize, esc: Esc, out: &mut String) -> Result<(), String> {
    esc.stack.check()?;
    match j.opened()? {
        JsonNode::Array(xs) if !xs.is_empty() => {
            let inner = indent + 4;
            push_str(out, "[\n")?;
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    push_str(out, ",\n")?;
                }
                spaces(inner, out)?;
                pretty(as_json(x)?, inner, esc, out)?;
            }
            push_str(out, "\n")?;
            spaces(indent, out)?;
            push_str(out, "]")?;
        }
        JsonNode::Object(m) if !m.is_empty() => {
            let inner = indent + 4;
            push_str(out, "{\n")?;
            for (i, (k, val)) in m.iter().enumerate() {
                if i > 0 {
                    push_str(out, ",\n")?;
                }
                spaces(inner, out)?;
                encode_str(key_str(k)?, esc, out)?;
                push_str(out, ": ")?;
                pretty(as_json(val)?, inner, esc, out)?;
            }
            push_str(out, "\n")?;
            spaces(indent, out)?;
            push_str(out, "}")?;
        }
        // Scalars and empty containers render compactly (one line) — matches PHP.
        flat => node(flat, esc, out)?,
    }
    Ok(())
}

fn spaces(n: usize, out: &mut String) -> Result<(), String> {
    reserve_str(out, n)?;
    out.extend(std::iter::repeat_n(' ', n));
    Ok(())
}

/// Where `text` has the first byte that is not written as it is. Without `unicode` that is also the first byte of
/// U+2028 and U+2029, which other characters have too.
#[inline]
fn stop(text: &str, esc: Esc) -> Option<usize> {
    first(text.as_bytes(), |word| {
        let slash = if esc.slashes { is(word, b'/') } else { 0 };
        let wide = if esc.unicode {
            high(word)
        } else {
            is(word, 0xE2)
        };
        special(word) | slash | wide
    })
}

/// JSON string escaping matching PHP `json_encode`'s default: escapes `"` `\` `/`, the named control
/// escapes, other control chars (`<0x20`) as `\u00xx`, and every non-ASCII (`>0x7f`) code point as
/// `\uxxxx` (a surrogate pair for `>0xFFFF`). Lowercase hex (PHP's convention). `esc` clears the `/`
/// and non-ASCII escapes as PHP's flags do; U+2028 and U+2029 stay escaped either way, as under
/// `JSON_UNESCAPED_UNICODE` without `JSON_UNESCAPED_LINE_TERMINATORS` (DEC-682 PENDING).
fn encode_str(s: &PhStr, esc: Esc, out: &mut String) -> Result<(), String> {
    quoted(s, "\"", esc, out)
}

/// The same with `end`, which begins with the closing quote, behind the text.
#[inline(always)]
fn quoted(s: &PhStr, end: &str, esc: Esc, out: &mut String) -> Result<(), String> {
    let text = s.as_str();
    reserve_str(out, text.len() + 1 + end.len())?;
    out.push('"');
    match stop(text, esc) {
        None => out.push_str(text),
        Some(at) => escaped(text, at, esc, out)?,
    }
    push_str(out, end)
}

/// `text`, whose first byte to look at is at `at`.
fn escaped(text: &str, at: usize, esc: Esc, out: &mut String) -> Result<(), String> {
    let (mut rest, mut next) = (text, Some(at));
    while let Some(at) = next {
        push_str(out, &rest[..at])?;
        let mut chars = rest[at..].chars();
        let c = chars.next().unwrap_or_default();
        rest = chars.as_str();
        reserve_str(out, 12)?; // the longest escape: two units of UTF-16
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c >= ' ' && !esc.unicode && !matches!(c, '\u{2028}' | '\u{2029}') => out.push(c),
            c => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    out.push_str("\\u");
                    for shift in [12, 8, 4, 0] {
                        let digit = usize::from(*unit >> shift & 15);
                        out.push(char::from(b"0123456789abcdef"[digit]));
                    }
                }
            }
        }
        next = stop(rest, esc);
    }
    push_str(out, rest)
}
