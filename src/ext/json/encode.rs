//! JSON encoding (stringify): the compact/pretty tree walkers + PHP-matching string escaping,
//! kept byte-identical with the `__phorj_json_*` transpile helpers.

use super::parser::materialize_lazy;
use crate::limits::NativeStack;
use crate::value::alloc::{push_str, reserve_str};
use crate::value::{EnumVal, HKey, Value};
use std::fmt::Write as _;

/// The bytes that end a run of text written as it is, for [`Esc::unicode`] and [`Esc::slashes`]. Without
/// `unicode` only the first byte of U+2028 and U+2029 does.
static STOPS: [[[bool; 256]; 2]; 2] = [
    [stops(false, false), stops(false, true)],
    [stops(true, false), stops(true, true)],
];

const fn stops(unicode: bool, slashes: bool) -> [bool; 256] {
    let mut t = [false; 256];
    let mut b = 0;
    while b < 256 {
        t[b] = b < 0x20
            || b == b'"' as usize
            || b == b'\\' as usize
            || (slashes && b == b'/' as usize)
            || (unicode && b >= 0x80)
            || b == 0xE2;
        b += 1;
    }
    t
}

fn as_json(v: &Value) -> Result<&EnumVal, String> {
    match v {
        Value::Enum(e) if e.ty.as_ref() == "Json" => Ok(e),
        _ => Err(format!("Json value expected, got {}", v.type_name())),
    }
}

/// An object key (typed `Map<string, Json>`, so always a string `HKey`).
fn key_str(k: &HKey) -> Result<&str, String> {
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

/// Compact encoding — matches `__phorj_json_encode` byte-for-byte.
pub(super) fn encode(v: &Value, out: &mut String) -> Result<(), String> {
    encode_with(v, Esc::php(), out)
}

/// Compact encoding under `esc` — matches `__phorj_json_encode($j, $flags)` byte-for-byte.
pub(super) fn encode_with(v: &Value, esc: Esc, out: &mut String) -> Result<(), String> {
    esc.stack.check()?;
    if let Value::JsonLazy(l) = v {
        // DEC-294: materialize one level, then encode
        return encode_with(&materialize_lazy(l)?, esc, out);
    }
    let e = as_json(v)?;
    reserve_str(out, 32)?; // the longest integer, or a word, with what stands around it
    match (e.variant.as_ref(), e.payload.as_slice()) {
        ("Null", []) => out.push_str("null"),
        ("Bool", [Value::Bool(b)]) => out.push_str(if *b { "true" } else { "false" }),
        // Write integers/floats straight into the buffer (no throwaway `to_string()`/`format!` alloc).
        ("Int", [Value::Int(n)]) => {
            let _ = write!(out, "{n}");
        }
        ("Float", [Value::Float(f)]) => {
            reserve_str(out, 400)?; // `f64::MIN_POSITIVE` has 326 digits
            let _ = write!(out, "{f}");
        }
        ("String", [Value::Str(s)]) => encode_str(s, esc, out)?,
        ("Array", [Value::List(xs)]) => {
            out.push('[');
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    push_str(out, ",")?;
                }
                encode_with(x, esc, out)?;
            }
            push_str(out, "]")?;
        }
        ("Object", [Value::Map(m)]) => {
            out.push('{');
            for (i, (k, val)) in m.iter().enumerate() {
                if i > 0 {
                    push_str(out, ",")?;
                }
                encode_str(key_str(k)?, esc, out)?;
                push_str(out, ":")?;
                encode_with(val, esc, out)?;
            }
            push_str(out, "}")?;
        }
        _ => return Err(format!("malformed Json node `{}`", e.variant)),
    }
    Ok(())
}

/// Pretty encoding (`JSON_PRETTY_PRINT` layout: 4-space indent, `": "` after a key, empty `[]`/`{}`
/// inline). `indent` is the current leading-space count. Matches `__phorj_json_pretty`.
pub(super) fn encode_pretty(v: &Value, out: &mut String) -> Result<(), String> {
    pretty(v, 0, Esc::php(), out)
}

fn pretty(v: &Value, indent: usize, esc: Esc, out: &mut String) -> Result<(), String> {
    esc.stack.check()?;
    if let Value::JsonLazy(l) = v {
        return pretty(&materialize_lazy(l)?, indent, esc, out); // DEC-294
    }
    let e = as_json(v)?;
    match (e.variant.as_ref(), e.payload.as_slice()) {
        ("Array", [Value::List(xs)]) if !xs.is_empty() => {
            let inner = indent + 4;
            push_str(out, "[\n")?;
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    push_str(out, ",\n")?;
                }
                spaces(inner, out)?;
                pretty(x, inner, esc, out)?;
            }
            push_str(out, "\n")?;
            spaces(indent, out)?;
            push_str(out, "]")?;
        }
        ("Object", [Value::Map(m)]) if !m.is_empty() => {
            let inner = indent + 4;
            push_str(out, "{\n")?;
            for (i, (k, val)) in m.iter().enumerate() {
                if i > 0 {
                    push_str(out, ",\n")?;
                }
                spaces(inner, out)?;
                encode_str(key_str(k)?, esc, out)?;
                push_str(out, ": ")?;
                pretty(val, inner, esc, out)?;
            }
            push_str(out, "\n")?;
            spaces(indent, out)?;
            push_str(out, "}")?;
        }
        // Scalars and empty containers render compactly (one line) — matches PHP.
        _ => encode_with(v, esc, out)?,
    }
    Ok(())
}

fn spaces(n: usize, out: &mut String) -> Result<(), String> {
    reserve_str(out, n)?;
    out.extend(std::iter::repeat_n(' ', n));
    Ok(())
}

/// JSON string escaping matching PHP `json_encode`'s default: escapes `"` `\` `/`, the named control
/// escapes, other control chars (`<0x20`) as `\u00xx`, and every non-ASCII (`>0x7f`) code point as
/// `\uxxxx` (a surrogate pair for `>0xFFFF`). Lowercase hex (PHP's convention). `esc` clears the `/`
/// and non-ASCII escapes as PHP's flags do; U+2028 and U+2029 stay escaped either way, as under
/// `JSON_UNESCAPED_UNICODE` without `JSON_UNESCAPED_LINE_TERMINATORS` (DEC-682 PENDING).
fn encode_str(s: &str, esc: Esc, out: &mut String) -> Result<(), String> {
    let stops = &STOPS[usize::from(esc.unicode)][usize::from(esc.slashes)];
    push_str(out, "\"")?;
    let mut rest = s;
    while let Some(at) = rest.bytes().position(|b| stops[usize::from(b)]) {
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
                        out.push(char::from(
                            b"0123456789abcdef"[usize::from(*unit >> shift & 15)],
                        ));
                    }
                }
            }
        }
    }
    push_str(out, rest)?;
    push_str(out, "\"")
}
