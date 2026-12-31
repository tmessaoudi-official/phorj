//! Where and why a text is malformed (DEC-503), and that the fault scan refuses exactly what the
//! validator and the builder refuse.

use super::parser::{json_fault, parse_json, parse_level, validate_json};

#[test]
fn the_fault_names_the_byte_and_the_reason() {
    let deep = "[".repeat(512);
    for (doc, at, reason) in [
        ("", 0, "unexpected end of input"),
        ("  ", 2, "unexpected end of input"),
        ("[1, 2", 5, "unexpected end of input"),
        ("[1, 2,]", 6, "expected a value"),
        ("[1 2]", 3, "expected `,` or `]`"),
        ("{\"a\":1 \"b\":2}", 7, "expected `,` or `}`"),
        ("{\"a\":1,}", 7, "expected a string key"),
        ("{a:1}", 1, "expected a string key"),
        ("{\"a\" 1}", 5, "expected `:`"),
        ("{\"a\":}", 5, "expected a value"),
        ("{\"a\"", 4, "unexpected end of input"),
        ("tru", 0, "expected a value"),
        ("nullx", 4, "unexpected text after the value"),
        ("01", 1, "unexpected text after the value"),
        ("-", 1, "unexpected end of input"),
        ("-x", 1, "expected a digit"),
        ("1.e3", 2, "expected a digit"),
        ("1e+", 3, "unexpected end of input"),
        // The offset counts bytes: `é` is two.
        ("\"é\\x\"", 3, "invalid escape"),
        ("\"\\ud800\"", 1, "invalid `\\u` escape"),
        ("\"\\ud83d\\u0041\"", 1, "invalid `\\u` escape"),
        ("\"\\u12\"", 1, "invalid `\\u` escape"),
        ("\"a\nb\"", 2, "control character in a string"),
        ("\"abc", 4, "unexpected end of input"),
        ("\"abc\\", 5, "unexpected end of input"),
        (deep.as_str(), 511, "nested deeper than 511 levels"),
    ] {
        assert_eq!(json_fault(doc), Some((at, reason)), "{doc:.40}");
    }
}

/// Every one-byte edit of some documents: the four scanners must agree on each result.
#[test]
fn the_fault_scan_refuses_exactly_what_the_parser_refuses() {
    let (mut good, mut bad) = (0, 0);
    for doc in [
        "{\"a\": [1, -2.5e+3, true, null], \"b\\n\": {\"c\": false}, \"\": \"\\ud83d\\ude00\\/\"}",
        "[[], {}, [[0]], 0.1, 10, -0, \"\\u00e9\", \"x\"]",
        " 12 ",
    ] {
        for i in 0..=doc.len() {
            for c in "\"\\[]{}:,0-+.eEutn \n\u{1}x".chars() {
                let mut edits = vec![format!("{}{c}{}", &doc[..i], &doc[i..])];
                if i < doc.len() {
                    edits.push(format!("{}{c}{}", &doc[..i], &doc[i + 1..]));
                    edits.push(format!("{}{}", &doc[..i], &doc[i + 1..]));
                }
                edits.push(doc[..i].to_string());
                for e in edits {
                    let ok = json_fault(&e).is_none();
                    assert_eq!(ok, validate_json(&e).is_some(), "validator: {e:?}");
                    assert_eq!(ok, parse_json(&e).unwrap().is_some(), "builder: {e:?}");
                    let level = parse_level(&e.as_str().into()).unwrap();
                    assert_eq!(ok, level.is_some(), "one-walk reader: {e:?}");
                    if ok {
                        good += 1;
                    } else {
                        bad += 1;
                    }
                }
            }
        }
    }
    // The comparison means something only when both answers occur often.
    assert!(good > 500 && bad > 5000, "{good} good, {bad} bad");
}
