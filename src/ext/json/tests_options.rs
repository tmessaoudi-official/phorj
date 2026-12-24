//! `Json.stringifyWith` escaping (DEC-657): the `Esc` matrix against PHP `json_encode` with
//! `JSON_UNESCAPED_UNICODE` / `JSON_UNESCAPED_SLASHES`. Every expected string below is PHP's own
//! output for the same input (8.6 and 8.5 agree, probed 2026-12-10), so the Rust kernel is held to
//! the PHP leg byte for byte.

use super::encode::{encode, encode_with, Esc};
use super::natives::*;
use crate::value::{Payload, Value};
use std::rc::Rc;

fn jstr(t: &str) -> Value {
    jnode("String", Payload::One(Value::Str(t.into())))
}

fn enc_with(v: &Value, unicode: bool, slashes: bool) -> String {
    let mut s = String::new();
    let stack = crate::limits::NativeStack::here();
    let esc = Esc {
        unicode,
        slashes,
        stack,
    };
    encode_with(v, esc, &mut s).expect("encode_with");
    s
}

/// `/`, a two-byte and a four-byte character, both line terminators, DEL and a C0 control.
const MIXED: &str = "a/b é 😀 \u{2028}x\u{2029} \u{7f} \u{01}";

#[test]
fn each_flag_matches_php_json_encode() {
    let v = jstr(MIXED);
    assert_eq!(
        enc_with(&v, true, true),
        "\"a\\/b \\u00e9 \\ud83d\\ude00 \\u2028x\\u2029 \u{7f} \\u0001\""
    );
    assert_eq!(
        enc_with(&v, false, true),
        "\"a\\/b é 😀 \\u2028x\\u2029 \u{7f} \\u0001\""
    );
    assert_eq!(
        enc_with(&v, true, false),
        "\"a/b \\u00e9 \\ud83d\\ude00 \\u2028x\\u2029 \u{7f} \\u0001\""
    );
    assert_eq!(
        enc_with(&v, false, false),
        "\"a/b é 😀 \\u2028x\\u2029 \u{7f} \\u0001\""
    );
}

/// The defaults are `stringify`'s output exactly: `new JsonOptions()` changes nothing.
#[test]
fn the_php_defaults_are_stringify() {
    let v = jstr(MIXED);
    let mut plain = String::new();
    encode(&v, &mut plain).unwrap();
    assert_eq!(enc_with(&v, true, true), plain);
}

/// U+2028 and U+2029 stay escaped with `escapeUnicode: false`: `JSON_UNESCAPED_UNICODE` alone keeps
/// them escaped (PHP needs `JSON_UNESCAPED_LINE_TERMINATORS` too, which DEC-657 does not name;
/// PENDING as DEC-682).
#[test]
fn line_terminators_stay_escaped_without_unicode_escaping() {
    assert_eq!(
        enc_with(&jstr("\u{2028}\u{2029}"), false, false),
        "\"\\u2028\\u2029\""
    );
}

/// Keys and nested values take the same options as a top-level string.
#[test]
fn keys_and_nested_values_take_the_options() {
    let inner = jnode(
        "Array",
        Payload::One(Value::List(Rc::new(vec![jstr("v/ü")]))),
    );
    let m = crate::value::build_map(vec![(Value::Str("k/é".into()), inner)]).unwrap();
    let obj = jnode("Object", Payload::One(Value::Map(Rc::new(m))));
    assert_eq!(enc_with(&obj, false, false), "{\"k/é\":[\"v/ü\"]}");
    assert_eq!(
        enc_with(&obj, true, true),
        "{\"k\\/\\u00e9\":[\"v\\/\\u00fc\"]}"
    );
}

/// A parsed document is a lazy node (DEC-294): the options reach the values below it too.
#[test]
fn a_parsed_document_takes_the_options() {
    let lazy = json_parse_str("{\"p/a\":[\"é\",{\"q\":\"/\"}]}").unwrap();
    assert!(matches!(lazy, Value::JsonLazy(_)));
    assert_eq!(
        enc_with(&lazy, false, false),
        "{\"p/a\":[\"é\",{\"q\":\"/\"}]}"
    );
}
