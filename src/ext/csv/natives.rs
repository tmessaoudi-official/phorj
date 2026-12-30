//! `Core.Csv` — single-row CSV parse/format (native-stdlib wave, Tier A).
//!
//! Pure, deterministic, std-only. Two natives over one logical CSV *record* (row):
//!   * `parse(string) -> List<string>` — split a row into fields, mirroring PHP
//!     `str_getcsv($s, ",", "\"", "")` (escape **disabled** — the forward-compatible RFC-4180 mode,
//!     no PHP proprietary backslash-escape, no 8.4+ deprecation noise);
//!   * `format(List<string>) -> string` — join fields into a row, quoting a field iff it contains
//!     the separator, the enclosure, or a line break, doubling any internal quote.
//!
//! The parser replicates `str_getcsv`'s exact quirks (verified against `php -n` 8.6 and 8.5): it cuts one
//! line ending (`\r\n`, `\n` or `\r`) off the row and one more off every unquoted field, and skips any
//! C `isspace` byte before an opening quote (R9-CJ-4). **One** documented deviation: a row that is
//! empty, or only a line ending, yields `[]` (zero fields) rather than PHP's `[null]`, so the return
//! type stays a clean `List<string>` — the PHP emission maps `[null]` to `[]` to match.
//! Multi-row parsing (a `List<List<string>>`) is deferred (embedded newlines make line-splitting its
//! own problem). Every quoting edge is pinned to real `php -n` output in the unit tests.

use crate::native::*;
use crate::types::Ty;
use crate::value::{alloc, Value};

const SEP: u8 = b',';
const QUOTE: u8 = b'"';

/// The end of `b` once ONE line ending is cut off: a trailing `\r\n`, `\n` or `\r` (PHP's
/// `php_fgetcsv_lookup_trailing_spaces`, which despite its name cuts only a line ending). `str_getcsv`
/// cuts one from the whole row, then one more from every unquoted field (R9-CJ-4: `a\r` parsed to
/// `a\r` natively and to `a` on PHP).
fn cut_line_end(b: &[u8]) -> usize {
    match b {
        [.., b'\r', b'\n'] => b.len() - 2,
        [.., b'\n' | b'\r'] => b.len() - 1,
        _ => b.len(),
    }
}

/// The bytes C's `isspace` accepts, which `str_getcsv` skips before an enclosure.
fn is_c_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0B' | b'\x0C' | b'\r')
}

/// Parse a single CSV row, mirroring PHP `str_getcsv($s, ",", "\"", "")`. Only ASCII control bytes
/// are ever inspected or cut on, so every field slice falls on a UTF-8 boundary.
fn parse_row(s: &str) -> Result<Vec<Value>, String> {
    let b = s.as_bytes();
    // The row's own line ending is not part of it. Empty input, or a row that is only a line
    // ending, gives zero fields (an empty list); `str_getcsv` would give `[null]`, and the PHP
    // emission special-cases both to agree.
    let lim = cut_line_end(b);
    let mut fields: Vec<Value> = Vec::new();
    if lim == 0 {
        return Ok(fields);
    }
    // Where `c` is next in the row, from `from` on.
    let next = |c: u8, from: usize| {
        let at = b[from..lim].iter().position(|x| *x == c);
        at.map(|p| from + p)
    };
    let mut i = 0usize;
    loop {
        // Peek past leading whitespace (C `isspace`, never the separator): an enclosure there opens a
        // *quoted* field (the whitespace is discarded); anything else means the field is unquoted
        // (and that whitespace is part of it).
        let mut j = i;
        while j < lim && b[j] != SEP && is_c_space(b[j]) {
            j += 1;
        }
        let end = if j < lim && b[j] == QUOTE {
            let mut field = String::new();
            let mut k = j + 1;
            let end = loop {
                let Some(q) = next(QUOTE, k) else {
                    // Unterminated quote: the content runs to the end of the input, the line ending
                    // put back (as `str_getcsv` does).
                    alloc::push_str(&mut field, &s[k..])?;
                    break lim;
                };
                if q + 1 < lim && b[q + 1] == QUOTE {
                    alloc::push_str(&mut field, &s[k..=q])?; // doubled quote → one literal quote
                    k = q + 2;
                    continue;
                }
                alloc::push_str(&mut field, &s[k..q])?;
                // After the closing quote, any trailing bytes up to the separator are appended
                // literally (str_getcsv quirk: `"a" b` → `a b`).
                let end = next(SEP, q + 1).unwrap_or(lim);
                alloc::push_str(&mut field, &s[q + 1..end])?;
                break end;
            };
            alloc::push(&mut fields, Value::Str(field.into()))?;
            end
        } else {
            // Unquoted field: read from `i` (leading whitespace kept) to the separator or the end,
            // then cut one trailing line ending from it.
            let end = next(SEP, i).unwrap_or(lim);
            let kept = i + cut_line_end(&b[i..end]);
            alloc::push(&mut fields, alloc::text(&s[i..kept])?)?;
            end
        };
        if end >= lim {
            return Ok(fields);
        }
        i = end + 1; // consume the separator and parse one more field
    }
}

/// Format one field for RFC-4180 output: quote (and double internal quotes) iff it contains the
/// separator, the enclosure, or a line break; otherwise emit it verbatim.
fn format_field(out: &mut String, f: &str) -> Result<(), String> {
    let needs_quote = f
        .bytes()
        .any(|c| c == SEP || c == QUOTE || c == b'\n' || c == b'\r');
    if needs_quote {
        alloc::push_str(out, "\"")?;
        alloc::push_str(out, &alloc::replaced(f, "\"", "\"\"")?)?;
        alloc::push_str(out, "\"")
    } else {
        alloc::push_str(out, f)
    }
}

pub(super) fn csv_parse(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => Ok(Value::List(std::rc::Rc::new(parse_row(s)?))),
        _ => Err("Csv.parse expects (string)".into()),
    }
}

pub(super) fn csv_format(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(items)] => {
            let mut out = String::new();
            for (idx, it) in items.iter().enumerate() {
                let Value::Str(f) = it else {
                    return Err(format!(
                        "Csv.format expects List<string>, found element of type {}",
                        it.type_name()
                    ));
                };
                if idx > 0 {
                    alloc::push_str(&mut out, ",")?;
                }
                format_field(&mut out, f)?;
            }
            Ok(Value::Str(out.into()))
        }
        _ => Err("Csv.format expects (List<string>)".into()),
    }
}

/// The `Core.Csv` registry entries. The PHP emission leans on `str_getcsv` (escape disabled) for
/// `parse` and a hand-written `array_map`/`implode` for `format` — both pinned byte-identical to the
/// Rust kernels in the unit tests.
pub fn csv_natives() -> Vec<NativeFn> {
    vec![
        NativeFn {
            module: "Core.Csv",
            name: "parse",
            params: vec![Ty::String],
            ret: Ty::List(Box::new(Ty::String)),
            pure: true,
            eval: NativeEval::Pure(csv_parse),
            // A row that is empty or only a line ending → `[]` to match the Rust kernel (str_getcsv
            // gives `[null]` for exactly those rows, so the RESULT is tested, not the input); the
            // scratch `$__csv` avoids double-evaluating the argument expression.
            lift_from: &[],
            php: |a| {
                format!(
                    r#"(($__csv = str_getcsv({}, ",", "\"", "")) === [null] ? [] : $__csv)"#,
                    parg(a, 0)
                )
            },
        },
        NativeFn {
            module: "Core.Csv",
            name: "format",
            params: vec![Ty::List(Box::new(Ty::String))],
            ret: Ty::String,
            pure: true,
            eval: NativeEval::Pure(csv_format),
            lift_from: &[],
            php: |a| {
                format!(
                    r#"implode(",", array_map(fn($f) => (strpbrk($f, ",\"\n\r") === false) ? $f : '"' . str_replace('"', '""', $f) . '"', {}))"#,
                    parg(a, 0)
                )
            },
        },
    ]
}
