//! `Core.Ini` — a small, legible INI config parser: `key = value` lines, `[section]` headers, and
//! `;` / `#` comment lines, into an ordered `Map<string, string>`.
//!
//! Deliberately **not** PHP's `parse_ini_string`: no type coercion (`on`/`yes`/`true`/`1` all stay
//! strings), no quoted-value or backtick magic, no reserved words — Phorj removes PHP's surprises
//! rather than inheriting them. A `[section]` header dots the keys under it (`[db]` + `host = x` →
//! `db.host`). Blank lines and comment lines are skipped; keys and values are trimmed; a value may
//! contain `=` (only the first `=` splits); a later duplicate key overwrites (first position kept,
//! PHP-map semantics via `build_map`); a line that is neither a comment, a `[section]`, nor a
//! `key=value` is skipped.
//!
//! Byte-identical interp/VM/transpiled-PHP: the transpiler emits a matching hand-rolled
//! `__phorj_ini_parse` (never `parse_ini_string`); per-line trim uses the pre-8.6 default set on both
//! legs, passed to PHP's `trim()` EXPLICITLY (8.6 added `\f` to the default).

use crate::native::*;
use crate::types::Ty;
use crate::value::{alloc, HKey, Value, ValueMap};
use std::rc::Rc;

/// PHP `trim()`'s default set (`\n` is already split out).
fn trimmed(t: &str) -> &str {
    t.trim_matches([' ', '\t', '\r', '\u{0b}', '\0'])
}

pub(super) fn ini_parse(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            let mut out = ValueMap::with_room(0)?;
            let mut section = "";
            for line in s.split('\n') {
                let t = trimmed(line);
                if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
                    continue;
                }
                if t.starts_with('[') && t.ends_with(']') {
                    section = trimmed(&t[1..t.len() - 1]);
                    continue;
                }
                if let Some((key, val)) = t.split_once('=') {
                    // A long section is there again for each of its keys.
                    let dot = if section.is_empty() { "" } else { "." };
                    let key = alloc::joined(&[section, trimmed(key)], dot)?;
                    out.insert(HKey::Str(key.into()), alloc::text(trimmed(val))?)?;
                }
                // else: not a comment / section / key=value → skipped
            }
            Ok(Value::Map(Rc::new(out)))
        }
        _ => Err("Ini.parse expects (string)".into()),
    }
}

pub fn ini_natives() -> Vec<NativeFn> {
    vec![NativeFn {
        module: "Core.Ini",
        name: "parse",
        params: vec![Ty::String],
        ret: Ty::Map(Box::new(Ty::String), Box::new(Ty::String)),
        pure: true,
        eval: NativeEval::Pure(ini_parse),
        lift_from: &[],
        php: |a| format!("__phorj_ini_parse({})", parg(a, 0)),
    }]
}
