use super::encode::{encode, encode_pretty, written, Esc};
use super::natives::*;
use super::parser::{parse_json, parse_level, validate_json};
use crate::value::{JsonCase, JsonNode, Payload, Value};

/// The `Json` value that `new Json.<variant>(…)` makes.
pub(super) fn jnode(variant: &str, payload: Payload) -> Value {
    let case = JsonCase::named(variant).expect("a variant of Json");
    let node = JsonNode::made(case, payload.first().cloned());
    Value::Json(node.expect("its payload"))
}

/// Encode a `Json` value to its compact string (the `stringify` kernel).
fn enc(v: &Value) -> String {
    let mut s = String::new();
    encode(v, Esc::php(), &mut s).expect("encode");
    s
}
/// Pretty-encode (the `stringifyPretty` kernel).
fn pretty(v: &Value) -> String {
    let mut s = String::new();
    encode_pretty(v, &mut s).expect("encode_pretty");
    s
}
/// Parse a JSON string, then re-encode it compactly (round-trip through both kernels).
fn roundtrip(src: &str) -> Option<String> {
    parse_json(src).unwrap().map(|v| enc(&Value::Json(v)))
}

#[test]
fn encode_scalars() {
    assert_eq!(enc(&jnode("Null", crate::value::Payload::Zero)), "null");
    assert_eq!(
        enc(&jnode(
            "Bool",
            crate::value::Payload::One(Value::Bool(true))
        )),
        "true"
    );
    assert_eq!(
        enc(&jnode(
            "Bool",
            crate::value::Payload::One(Value::Bool(false))
        )),
        "false"
    );
    assert_eq!(
        enc(&jnode("Int", crate::value::Payload::One(Value::Int(42)))),
        "42"
    );
    assert_eq!(
        enc(&jnode("Int", crate::value::Payload::One(Value::Int(-7)))),
        "-7"
    );
    // Integral float renders without a trailing `.0` (Rust `{}` / __phorj_float).
    assert_eq!(
        enc(&jnode(
            "Float",
            crate::value::Payload::One(Value::Float(42.0))
        )),
        "42"
    );
    assert_eq!(
        enc(&jnode(
            "Float",
            crate::value::Payload::One(Value::Float(3.5))
        )),
        "3.5"
    );
    for n in [i64::MIN, -100, -1, 0, 9, 10, 99, 257, i64::MAX] {
        let node = jnode("Int", crate::value::Payload::One(Value::Int(n)));
        assert_eq!(enc(&node), n.to_string());
    }
}

/// Each text begins empty, whatever the one before it was or how it ended.
#[test]
fn a_text_holds_nothing_of_the_one_before() {
    for len in [0, 5, 22, 23, 300, 4095, 4096, 4097, 9000, 3, 0] {
        let text = "é".repeat(len / 2);
        let made = written(|out| {
            assert_eq!(out, "");
            out.push_str(&text);
            Ok(())
        });
        assert!(matches!(made, Ok(Value::Str(s)) if s.as_str() == text));
        let refused = written(|out| {
            out.push_str("half");
            Err("no".into())
        });
        assert_eq!(refused.unwrap_err(), "no");
    }
}

/// What is not a `Json` is refused, also when it holds what a `Json` could.
#[test]
fn only_a_json_is_encoded() {
    let other = Value::Enum(std::rc::Rc::new(crate::value::EnumVal {
        ty: "Result".into(),
        variant: "Success".into(),
        payload: crate::value::Payload::One(Value::Int(1)),
    }));
    for v in [other, Value::Int(1)] {
        assert!(encode(&v, Esc::php(), &mut String::new()).is_err());
        assert!(encode_pretty(&v, &mut String::new()).is_err());
    }
}

#[test]
fn encode_strings_match_php_json_encode_default() {
    let s = |t: &str| {
        enc(&jnode(
            "String",
            crate::value::Payload::One(Value::Str(t.into())),
        ))
    };
    assert_eq!(s("hi"), "\"hi\"");
    assert_eq!(s("a/b"), "\"a\\/b\""); // forward slash escaped (PHP default)
    assert_eq!(s("café"), "\"caf\\u00e9\""); // non-ASCII → lowercase \u
    assert_eq!(s("😀"), "\"\\ud83d\\ude00\""); // surrogate pair for >0xFFFF
    assert_eq!(s("\u{01}\u{08}\u{0c}\n\r\t"), "\"\\u0001\\b\\f\\n\\r\\t\"");
    assert_eq!(s("quote\"back\\"), "\"quote\\\"back\\\\\"");
}

#[test]
fn parse_distinguishes_int_and_float_like_json_decode() {
    assert_eq!(roundtrip("42").unwrap(), "42"); // int
    assert_eq!(roundtrip("42.0").unwrap(), "42"); // float, integral → "42"
    assert_eq!(roundtrip("1e3").unwrap(), "1000"); // float
    assert_eq!(roundtrip("3.14").unwrap(), "3.14");
    assert_eq!(roundtrip("-0.5").unwrap(), "-0.5");
    // i64 overflow falls back to float (matches json_decode).
    assert_eq!(
        roundtrip("9999999999999999999").unwrap(),
        "10000000000000000000"
    );
}

#[test]
fn parse_structures_and_roundtrip() {
    assert_eq!(roundtrip("[]").unwrap(), "[]");
    assert_eq!(roundtrip("{}").unwrap(), "{}");
    assert_eq!(roundtrip("[1,2,3]").unwrap(), "[1,2,3]");
    assert_eq!(roundtrip(" [ 1 , 2 ] ").unwrap(), "[1,2]"); // whitespace skipped
    assert_eq!(
        roundtrip("{\"name\":\"phorj\",\"n\":2}").unwrap(),
        "{\"name\":\"phorj\",\"n\":2}"
    );
    assert_eq!(
        roundtrip("{\"a\":[true,null],\"b\":{\"c\":1}}").unwrap(),
        "{\"a\":[true,null],\"b\":{\"c\":1}}"
    );
}

#[test]
fn parse_object_key_order_and_dup_keys() {
    // Insertion order is preserved; a duplicate key keeps its first position, last value (PHP assoc).
    assert_eq!(roundtrip("{\"b\":1,\"a\":2}").unwrap(), "{\"b\":1,\"a\":2}");
    assert_eq!(
        roundtrip("{\"a\":1,\"b\":2,\"a\":3}").unwrap(),
        "{\"a\":3,\"b\":2}"
    );
}

#[test]
fn parse_string_escapes() {
    assert_eq!(roundtrip("\"a\\/b\"").unwrap(), "\"a\\/b\"");
    assert_eq!(roundtrip("\"\\u00e9\"").unwrap(), "\"\\u00e9\""); // é round-trips
    assert_eq!(
        roundtrip("\"\\ud83d\\ude00\"").unwrap(),
        "\"\\ud83d\\ude00\""
    ); // emoji surrogate
    assert_eq!(roundtrip("\"tab\\there\"").unwrap(), "\"tab\\there\"");
}

#[test]
fn parse_malformed_is_none() {
    assert!(parse_json("").unwrap().is_none());
    assert!(parse_json("nul").unwrap().is_none());
    assert!(parse_json("[1,2").unwrap().is_none());
    assert!(parse_json("{\"a\":}").unwrap().is_none());
    assert!(parse_json("01").unwrap().is_none()); // leading zero
    assert!(parse_json("1.").unwrap().is_none()); // bare decimal point
    assert!(parse_json("42 junk").unwrap().is_none()); // trailing junk
    assert!(parse_json("\"\\ud83d\"").unwrap().is_none()); // lone surrogate
}

/// DEC-294 lazy/eager equivalence guard. The skip-scanner (`validate_json` + the `skip_*`
/// family) and the one-walk reader (`parse_level`) must accept EXACTLY what the eager builder (`parse_json` / `value`/`string`/`number`)
/// accepts, and a lazily-parsed doc must MATERIALIZE (deeply) to byte-identical output. This guards
/// `read_level`'s `.expect("re-parse cannot fail")` against a skip-vs-build divergence on
/// adversarial input — the "two hand-written parsers must agree" risk. The per-example differential
/// only exercises well-formed inputs, so this corpus is the real coverage.
#[test]
fn lazy_matches_eager_on_corpus() {
    let valid = [
        r#"{"id":7,"qty":3,"name":"widget","tags":["a","b"],"price":9.5}"#,
        r#"[1,2,3,[4,[5,[6]]],{"x":{"y":{"z":true}}}]"#,
        "{}",
        "[]",
        "null",
        "true",
        "false",
        r#""hi""#,
        "0",
        "-0",
        "123456789012345678",
        "1e400",       // overflow -> f64 inf (both legs identical)
        "3.14159e-10", // exponent
        "99999999999999999999999999999999999999999", // i64 overflow -> Float
        r#""éA😀\n\t\\\/""#, // escapes + valid surrogate pair
        r#"{"a":1,"a":2,"a":3}"#, // duplicate keys (last wins)
        "  {  \"k\" : [ 1 , 2 ]  }  ", // whitespace everywhere
        r#"{"deep":[[[[[[[[[[1]]]]]]]]]]}"#, // deep nesting
    ];
    for s in valid {
        let eager = parse_json(s)
            .unwrap()
            .map(Value::Json)
            .unwrap_or_else(|| panic!("eager rejected a valid doc: {s}"));
        assert!(validate_json(s).is_some(), "validate rejected {s}");
        let lazy = parse_level(&s.into())
            .unwrap()
            .map(Value::Json)
            .unwrap_or_else(|| panic!("parse_level rejected a valid doc: {s}"));
        // `enc` recurses + fully materializes the lazy tree — proves deep equivalence AND that no
        // node panics inside `read_level`.
        assert_eq!(
            enc(&lazy),
            enc(&eager),
            "lazy vs eager encode mismatch for: {s}"
        );
    }
    // Acceptance must AGREE exactly (both accept or both reject) — the panic-avoidance invariant.
    let corpus = [
        "",
        "nul",
        "[1,2",
        "{\"a\":}",
        "01",
        "1.",
        "42 junk",
        "\"\\ud83d\"",
        "\"\\udc00\"",
        "\"\\uZZZZ\"",
        "tru",
        "123abc",
        "   ",
        "{\"a\":1,}",
        "[1 2]",
        "1e",
        "-",
        "{\"a\" 1}",
        "\u{1}",
        "\"\u{1}\"",
        "{}",
        "[[]]",
        "3.14",
        "\"ok\"",
    ];
    for s in corpus {
        assert_eq!(
            validate_json(s).is_some(),
            parse_json(s).unwrap().is_some(),
            "lazy/eager acceptance disagreement for: {s:?}"
        );
        assert_eq!(
            parse_level(&s.into()).unwrap().is_some(),
            parse_json(s).unwrap().is_some(),
            "one-walk/eager acceptance disagreement for: {s:?}"
        );
    }
}

/// What does not fit is refused, but a malformed text is malformed however little memory there is.
#[test]
fn a_malformed_text_is_no_lack_of_memory() {
    let numbers = "1,".repeat(100_000);
    let members: String = (0..100_000).map(|i| format!("\"{i}\":1,")).collect();
    let full = || Err(crate::value::faults::FAULT_OUT_OF_MEMORY.to_string());
    let read = |doc: &str| parse_level(&doc.into()).map(|v| v.is_some());
    crate::value::alloc::on_machine(|| 1_000_000);
    for (good, bad) in [
        (format!("[{numbers}1]"), format!("[{numbers}]")),
        (
            format!("{{{members}\"a\":1}}"),
            format!("{{{members}\"a\"}}"),
        ),
        (format!(" [{numbers}1] "), format!("[{numbers}1] x")),
    ] {
        assert_eq!(read(&good), full());
        assert_eq!(read(&bad), Ok(false));
    }
    assert_eq!(read("[1,2]"), Ok(true));
}

#[test]
fn pretty_matches_json_pretty_print_layout() {
    // {"name":"phorj","nums":[1,2],"meta":{"ok":true,"empty":[]}} pretty-printed (verified vs PHP).
    let v = parse_json("{\"name\":\"phorj\",\"nums\":[1,2],\"meta\":{\"ok\":true,\"empty\":[]}}")
        .unwrap()
        .unwrap();
    let v = Value::Json(v);
    let expected = "{\n    \"name\": \"phorj\",\n    \"nums\": [\n        1,\n        2\n    ],\n    \"meta\": {\n        \"ok\": true,\n        \"empty\": []\n    }\n}";
    assert_eq!(pretty(&v), expected);
}

#[test]
fn pretty_empty_and_scalar() {
    assert_eq!(
        pretty(&jnode(
            "Array",
            crate::value::Payload::One(Value::List(std::rc::Rc::new(vec![]))),
        )),
        "[]"
    );
    assert_eq!(
        pretty(&jnode("Int", crate::value::Payload::One(Value::Int(7)))),
        "7"
    );
}

#[test]
fn natives_registered_with_expected_signatures() {
    assert!(crate::native::index_of("Core.Json", "parse").is_some());
    assert!(crate::native::index_of("Core.Json", "stringify").is_some());
    assert!(crate::native::index_of("Core.Json", "stringifyPretty").is_some());
}

// ── NDJSON / JSON Lines (parseLines / stringifyLines) ────────────────────────────────────────────

#[test]
fn ndjson_registered() {
    assert!(crate::native::index_of("Core.Json", "parseLines").is_some());
    assert!(crate::native::index_of("Core.Json", "stringifyLines").is_some());
}

#[test]
fn ndjson_stringify_lines_joins_with_newline() {
    let mut out = String::new();
    let xs = Value::List(std::rc::Rc::new(vec![
        jnode("Int", crate::value::Payload::One(Value::Int(1))),
        jnode("Bool", crate::value::Payload::One(Value::Bool(true))),
        jnode("Null", crate::value::Payload::Zero),
    ]));
    let s = json_stringify_lines(&[xs], &mut out).unwrap();
    assert!(
        matches!(s, Value::Str(ref t) if t == "1\ntrue\nnull"),
        "{s:?}"
    );
}

/// The payload of a `Result` value, as (variant, payload).
fn unwrap_result(v: Value) -> (String, Value) {
    match v {
        Value::Enum(e) if e.ty.as_ref() == "Result" => {
            (e.variant.to_string(), e.payload.first().unwrap().clone())
        }
        other => panic!("expected a Result, got {other:?}"),
    }
}

#[test]
fn ndjson_parse_lines_skips_blank_and_builds() {
    let mut out = String::new();
    // Leading blank + trailing whitespace line are skipped; two values parsed.
    let v = json_parse_lines(&[Value::Str("\n1\n  \ntrue\n".into())], &mut out).unwrap();
    match unwrap_result(v) {
        (v, Value::List(xs)) => assert_eq!((v.as_str(), xs.len()), ("Success", 2)),
        other => panic!("expected a list, got {other:?}"),
    }
}

#[test]
fn ndjson_parse_lines_names_the_malformed_line_in_the_whole_text() {
    let mut out = String::new();
    let v = json_parse_lines(&[Value::Str("true\n \t[1 2]".into())], &mut out).unwrap();
    let (variant, Value::Instance(e)) = unwrap_result(v) else {
        panic!("expected an error object");
    };
    assert_eq!(variant, "Failure");
    let (Some(Value::Int(offset)), Some(Value::Str(message))) =
        (e.get_field("offset"), e.get_field("message"))
    else {
        panic!("a JsonError holds an int offset and a message");
    };
    assert_eq!(
        (offset, message.as_str()),
        (10, "byte 10: expected `,` or `]`")
    );
}

#[test]
fn ndjson_round_trips_through_both_kernels() {
    let mut out = String::new();
    let src = "{\"a\":1}\n[2,3]\ntrue";
    let parsed = json_parse_lines(&[Value::Str(src.into())], &mut out).unwrap();
    let (_, parsed) = unwrap_result(parsed);
    let redumped = json_stringify_lines(&[parsed], &mut out).unwrap();
    assert!(
        matches!(redumped, Value::Str(ref t) if t == src),
        "{redumped:?}"
    );
}

/// A text is written the same whether it is a value, a key or a member, and byte by byte as the rules say: the writer
/// looks at eight bytes at once, so each place in such a group and each kind of byte is tried.
#[test]
fn every_character_is_written_by_its_rule_wherever_it_is() {
    let rule = |c: char, all: bool| match c {
        '"' => "\\\"".to_string(),
        '\\' => "\\\\".to_string(),
        '/' if all => "\\/".to_string(),
        '\u{08}' => "\\b".to_string(),
        '\u{0c}' => "\\f".to_string(),
        '\n' => "\\n".to_string(),
        '\r' => "\\r".to_string(),
        '\t' => "\\t".to_string(),
        c if (' '..='\u{7f}').contains(&c) => c.to_string(),
        c if !all && c > '\u{7f}' && !matches!(c, '\u{2028}' | '\u{2029}') => c.to_string(),
        c => c
            .encode_utf16(&mut [0; 2])
            .iter()
            .map(|unit| format!("\\u{unit:04x}"))
            .collect(),
    };
    let plain = Esc {
        slashes: false,
        unicode: false,
        ..Esc::php()
    };
    let odd = [
        '"',
        '\\',
        '/',
        '\u{0}',
        '\u{1f}',
        '\u{7f}',
        '\u{80}',
        '\u{e9}',
        '\u{2027}',
        '\u{2028}',
        '\u{2029}',
        '\u{1f600}',
        '\n',
        '\t',
    ];
    for c in odd.into_iter().chain('\u{0}'..='\u{ff}') {
        for at in 0..19 {
            let text: String = "a".repeat(at) + &c.to_string() + &"b".repeat(18 - at);
            for (esc, all) in [(Esc::php(), true), (plain, false)] {
                let want: String = text.chars().map(|c| rule(c, all)).collect();
                let v = jnode("String", Payload::One(Value::Str(text.as_str().into())));
                let mut out = String::new();
                encode(&v, esc, &mut out).expect("room");
                assert_eq!(out, format!("\"{want}\""));
            }
        }
    }
}
