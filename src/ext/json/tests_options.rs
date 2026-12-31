//! `Json.stringifyWith` escaping (DEC-657): the `Esc` matrix against PHP `json_encode` with
//! `JSON_UNESCAPED_UNICODE` / `JSON_UNESCAPED_SLASHES`. Every expected string below is PHP's own
//! output for the same input (8.6 and 8.5 agree, probed 2026-12-10), so the Rust kernel is held to
//! the PHP leg byte for byte.

use super::encode::{encode, Esc};
use super::parser::parse_level;
use super::tests::jnode;
use crate::value::{JsonNode, Payload, Value};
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
    encode(v, esc, &mut s).expect("encode");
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
    encode(&v, Esc::php(), &mut plain).unwrap();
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

/// The containers of a parsed document are not read yet (DEC-294): the options reach the values below them too.
#[test]
fn a_parsed_document_takes_the_options() {
    let doc = "{\"p/a\":[\"é\",{\"q\":\"/\"}]}";
    let doc = parse_level(&doc.into()).unwrap().unwrap();
    let JsonNode::Object(members) = &doc else {
        panic!("the outermost level is read at once");
    };
    assert!(members
        .iter()
        .all(|(_, v)| matches!(v, Value::Json(JsonNode::Later(_)))));
    let doc = Value::Json(doc);
    assert_eq!(
        enc_with(&doc, false, false),
        "{\"p/a\":[\"é\",{\"q\":\"/\"}]}"
    );
}

/// Each character alone, between others and twice in a row, against the rules written one by one.
#[test]
fn every_character_is_escaped_by_its_own_rule() {
    let units = |c: char| -> String {
        let hex = |u: &u16| format!("\\u{u:04x}");
        c.encode_utf16(&mut [0; 2]).iter().map(hex).collect()
    };
    let one = |c: char, unicode: bool, slashes: bool| match c {
        '"' | '\\' => format!("\\{c}"),
        '/' if slashes => "\\/".to_string(),
        '\u{08}' => "\\b".to_string(),
        '\u{0c}' => "\\f".to_string(),
        '\n' => "\\n".to_string(),
        '\r' => "\\r".to_string(),
        '\t' => "\\t".to_string(),
        '\0'..='\u{1f}' | '\u{2028}' | '\u{2029}' => units(c),
        c if unicode && !c.is_ascii() => units(c),
        c => c.to_string(),
    };
    let chars = (0..0x3000)
        .chain(0xd700..0xe100)
        .chain(0xff00..0x1_0100)
        .chain(0x10_ff00..0x11_0000)
        .filter_map(char::from_u32);
    for c in chars {
        for (unicode, slashes) in [(true, true), (true, false), (false, true), (false, false)] {
            let e = one(c, unicode, slashes);
            assert_eq!(
                enc_with(&jstr(&format!("{c}ab{c}{c}é")), unicode, slashes),
                format!("\"{e}ab{e}{e}{}\"", one('é', unicode, slashes)),
                "{c:?} {unicode} {slashes}"
            );
        }
    }
}

/// Texts are looked through sixteen bytes at a time: every place in and around such a run.
#[test]
fn a_character_is_escaped_wherever_it_stands() {
    for c in [
        '"', '\\', '/', '\n', '\u{01}', 'é', '日', '😀', '\u{2028}', 'â', '~', ' ',
    ] {
        for (unicode, slashes) in [(true, true), (true, false), (false, true), (false, false)] {
            let whole = enc_with(&jstr(&c.to_string()), unicode, slashes);
            let e = &whole[1..whole.len() - 1];
            for before in 0..36 {
                for after in [0, 1, 15, 16, 17] {
                    let (a, b) = ("x".repeat(before), "y".repeat(after));
                    assert_eq!(
                        enc_with(&jstr(&format!("{a}{c}{b}{c}")), unicode, slashes),
                        format!("\"{a}{e}{b}{e}\""),
                        "{c:?} after {before}, before {after}"
                    );
                }
            }
        }
    }
}
