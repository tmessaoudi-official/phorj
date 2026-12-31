//! `Core.Json` — JSON parse / stringify over a compiler-injected `Json` enum value model
//! (`docs/specs/2026-06-26-core-json-design.md`). The `Json` enum is injected by
//! `cli::inject_core_modules` (`Core.Json` row) when a program imports `Core.Json`, and its values are
//! [`JsonNode`]s, which these natives make and take.
//!
//! The one `eval` body per native is shared by both Rust backends (the parity guarantee). The PHP
//! transpile of each native delegates to a `__phorj_json_*` helper (`transpile/program.rs`) that
//! walks the same enum hierarchy — kept byte-identical with the kernels here: floats render via the
//! shortest-round-trip positional formatter (`format!("{}")` / `__phorj_float`, NOT json's
//! scientific notation), strings escape to match PHP `json_encode`'s default, objects keep Map
//! insertion order, and number decoding distinguishes `Int` from `Float` exactly as `json_decode`.
//!
//! The encode tree walkers live in the sibling `encode` module; the parser (eager + lazy) in
//! `parser`. This file owns the native wrappers and the registry.

use super::encode::{encode, encode_pretty, written, Esc};
use super::parser::{json_fault, parse_json, parse_level};
use crate::native::*;
use crate::types::Ty;
use crate::value::{alloc, library, EnumVal, Payload, Value};
use std::rc::Rc;

thread_local! {
    /// The names of a `Result`, made once: every parse makes one.
    static RESULT_NAMES: [Rc<str>; 3] = ["Result", "Success", "Failure"].map(Rc::from);
}

// ---- encode (stringify) natives -----------------------------------------------------------------

fn json_stringify(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [j] => written(|out| encode(j, Esc::php(), out)),
        _ => Err("Json.stringify expects (Json)".into()),
    }
}

/// `Json.stringifyWith(value, options)` (DEC-657): `stringify` under a `JsonOptions` instance's two
/// escape flags. `new JsonOptions()` gives `stringify`'s bytes.
fn json_stringify_with(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [j, Value::Instance(o)] => {
            // By place, and those are in the order of the names: this is asked for each text that is made.
            let [Some(Value::Bool(slashes)), Some(Value::Bool(unicode))] = o.fields.borrow()[..]
            else {
                return Err("Json.stringifyWith: a JsonOptions holds two bools".into());
            };
            let stack = crate::limits::NativeStack::here();
            let esc = Esc {
                unicode,
                slashes,
                stack,
            };
            written(|out| encode(j, esc, out))
        }
        _ => Err("Json.stringifyWith expects (Json, JsonOptions)".into()),
    }
}

// NDJSON (JSON Lines): one JSON value per line. `parseLines` parses each non-empty (trimmed) line;
// the first malformed line fails the whole parse, its offset counted from the start of the text. `stringifyLines` encodes
// each value and joins with `\n` (no trailing newline). Both backends and the transpiled-PHP
// `__phorj_json_{parse,stringify}_lines` helpers split/join identically, so byte-identity holds.
pub(super) fn json_parse_lines(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => {
            let mut out: Vec<Value> = Vec::new();
            let mut start = 0; // of the current line, in the whole text
            for line in s.split('\n') {
                let line_start = start;
                start += line.len() + 1;
                // Trim exactly PHP `trim()`'s default set (space, \t, \r, \v, \0 — \n already split
                // out), NOT Rust's Unicode `.trim()`, so the transpiled `__phorj_json_parse_lines`
                // (which passes this list to PHP `trim` explicitly — 8.6 added `\f` to the default) is
                // byte-identical on exotic-whitespace input too.
                let trimmed = [' ', '\t', '\r', '\u{0b}', '\0'];
                let t = line.trim_matches(trimmed);
                if t.is_empty() {
                    continue;
                }
                match parse_json(t)? {
                    Some(v) => alloc::push(&mut out, Value::Json(v))?,
                    None => {
                        let lead = line.len() - line.trim_start_matches(trimmed).len();
                        return failure(t, line_start + lead);
                    }
                }
            }
            Ok(success(Value::List(Rc::new(out))))
        }
        _ => Err("Json.parseLines expects (string)".into()),
    }
}

pub(super) fn json_stringify_lines(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::List(xs)] => written(|out| {
            let esc = Esc::php();
            for (i, x) in xs.iter().enumerate() {
                if i > 0 {
                    alloc::push_str(out, "\n")?;
                }
                encode(x, esc, out)?;
            }
            Ok(())
        }),
        _ => Err("Json.stringifyLines expects (List<Json>)".into()),
    }
}

fn json_stringify_pretty(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [j] => written(|out| encode_pretty(j, out)),
        _ => Err("Json.stringifyPretty expects (Json)".into()),
    }
}

// ---- decode (parse) natives ---------------------------------------------------------------------

fn success(v: Value) -> Value {
    result_value(true, v)
}

/// The `Result.Failure(JsonError)` of the malformed text `s` (DEC-503); `base` = where `s` starts in
/// the text the caller was given.
fn failure(s: &str, base: usize) -> Result<Value, String> {
    let (at, reason) = json_fault(s)
        .ok_or("Core.Json: a text was refused but no fault was found in it (internal error)")?;
    Ok(json_error(base + at, reason))
}

/// `Result.Failure(JsonError)` for a fault at byte `at`.
fn json_error(at: usize, reason: &str) -> Value {
    let offset = i64::try_from(at).unwrap_or(i64::MAX);
    let error = library!(JsonError {
        message: Value::Str(format!("byte {at}: {reason}").into()),
        offset: Value::Int(offset),
        reason: Value::Str(reason.into()),
    });
    result_value(false, error)
}

fn result_value(ok: bool, payload: Value) -> Value {
    RESULT_NAMES.with(|[ty, success, failure]| {
        Value::Enum(Rc::new(EnumVal {
            ty: Rc::clone(ty),
            variant: Rc::clone(if ok { success } else { failure }),
            payload: Payload::One(payload),
        }))
    })
}

fn json_parse(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(s)] => match parse_level(s)? {
            Some(root) => Ok(success(Value::Json(root))),
            None => failure(s, 0),
        },
        _ => Err("Json.parse expects (string)".into()),
    }
}

/// `Json.parse` over raw bytes for `Core.Native.Http.jsonParse` (the rich Request's `body.json()`,
/// DEC-331 slice 2): the same acceptance and the same errors; a body that is not UTF-8 fails at its
/// first bad byte.
pub(crate) fn json_parse_result(b: &[u8]) -> Result<Value, String> {
    match std::str::from_utf8(b) {
        Ok(s) => json_parse(&[alloc::text(s)?], &mut String::new()),
        Err(e) => Ok(json_error(e.valid_up_to(), "invalid UTF-8")),
    }
}

// ---- registry -----------------------------------------------------------------------------------

/// The `Core.Json` registry entries. `Json` is the compiler-injected enum (`cli::inject_core_modules`)
/// — referenced here as a bare `Ty::Named`; the type resolves because a *call* to one of these natives
/// requires `import Core.Json;`, which triggers the injection before the checker runs.
/// `Json.decode` / `Json.encode`: reached only if a call was not expanded, which the checker rules out.
fn json_codec_unexpanded(_: &[Value], _: &mut String) -> Result<Value, String> {
    Err("Json.decode and Json.encode are expanded before the program runs (internal error)".into())
}

pub fn json_natives() -> Vec<NativeFn> {
    let json = || Ty::Named("Json".to_string(), vec![]);
    let result = |ok: Ty| {
        Ty::Named(
            "Result".into(),
            vec![ok, Ty::Named("JsonError".into(), vec![])],
        )
    };
    vec![
        NativeFn {
            module: "Core.Json",
            name: "parse",
            params: vec![Ty::String],
            ret: result(json()),
            pure: true,
            eval: NativeEval::Pure(json_parse),
            lift_from: &[],
            php: |a| format!("__phorj_json_parse({})", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Json",
            name: "parseLines",
            params: vec![Ty::String],
            ret: result(Ty::List(Box::new(json()))),
            pure: true,
            eval: NativeEval::Pure(json_parse_lines),
            lift_from: &[],
            php: |a| format!("__phorj_json_parse_lines({})", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Json",
            name: "stringifyLines",
            params: vec![Ty::List(Box::new(json()))],
            ret: Ty::String,
            pure: true,
            eval: NativeEval::Pure(json_stringify_lines),
            lift_from: &[],
            php: |a| format!("__phorj_json_stringify_lines({})", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Json",
            name: "stringify",
            params: vec![json()],
            ret: Ty::String,
            pure: true,
            eval: NativeEval::Pure(json_stringify),
            lift_from: &[],
            php: |a| format!("__phorj_json_encode({})", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Json",
            name: "stringifyWith",
            params: vec![json(), Ty::Named("JsonOptions".to_string(), vec![])],
            ret: Ty::String,
            pure: true,
            eval: NativeEval::Pure(json_stringify_with),
            lift_from: &[],
            php: |a| format!("__phorj_json_encode_with({}, {})", parg(a, 0), parg(a, 1)),
        },
        NativeFn {
            module: "Core.Json",
            name: "stringifyPretty",
            params: vec![json()],
            ret: Ty::String,
            pure: true,
            eval: NativeEval::Pure(json_stringify_pretty),
            lift_from: &[],
            php: |a| format!("__phorj_json_encode_pretty({})", parg(a, 0)),
        },
        // DEC-760: both calls become a call of a generated function before any backend
        // (`checker/json_codec.rs`), so neither body can run; the rows give the names, the signatures
        // and the editors' completion.
        NativeFn {
            module: "Core.Json",
            name: "decode",
            params: vec![Ty::String],
            ret: result(Ty::Param("T".into())),
            pure: true,
            eval: NativeEval::Pure(json_codec_unexpanded),
            lift_from: &[],
            php: |_| String::new(),
        },
        NativeFn {
            module: "Core.Json",
            name: "encode",
            params: vec![Ty::Param("T".into())],
            ret: Ty::String,
            pure: true,
            eval: NativeEval::Pure(json_codec_unexpanded),
            lift_from: &[],
            php: |_| String::new(),
        },
    ]
}
