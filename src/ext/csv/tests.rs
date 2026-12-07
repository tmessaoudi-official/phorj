use super::natives::*;
use crate::value::Value;

/// Parse a row and extract `Vec<String>` (panics on a non-string element — the kernel never makes one).
fn p(input: &str) -> Vec<String> {
    match csv_parse(&[Value::Str(input.into())], &mut String::new()).unwrap() {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Str(s) => s.as_str().to_string(),
                other => panic!("non-string field: {other:?}"),
            })
            .collect(),
        other => panic!("expected list, got {other:?}"),
    }
}

fn f(fields: &[&str]) -> String {
    let list = Value::List(std::rc::Rc::new(
        fields.iter().map(|s| Value::Str((*s).into())).collect(),
    ));
    match csv_format(&[list], &mut String::new()).unwrap() {
        Value::Str(s) => s.into(),
        other => panic!("expected string, got {other:?}"),
    }
}

// Every expected value is pinned to `php -n` 8.5 `str_getcsv($s, ",", "\"", "")` output, except the
// rows that are empty or only a line ending (documented `[]` deviation from PHP's `[null]`).
#[test]
fn parse_matches_php_str_getcsv() {
    assert_eq!(p("a,b,c"), ["a", "b", "c"]);
    assert_eq!(p("a,\"b,c\",d"), ["a", "b,c", "d"]);
    assert_eq!(
        p("a,\"he said \"\"hi\"\"\",d"),
        ["a", "he said \"hi\"", "d"]
    );
    assert!(p("").is_empty()); // deviation: PHP returns [null]; we return [] (zero fields)
    assert_eq!(p("a,,c"), ["a", "", "c"]);
    assert_eq!(p("\"\""), [""]);
    assert_eq!(p(" \"a\""), ["a"]); // leading space before quote is discarded
    assert_eq!(p("\"a\"b"), ["ab"]); // junk after closing quote is appended
    assert_eq!(p("\"a\" b"), ["a b"]);
    assert_eq!(p("\"a\" "), ["a "]);
    assert_eq!(p("a\"b"), ["a\"b"]); // quote mid unquoted field is literal
    assert_eq!(p(" a"), [" a"]); // leading space on unquoted field is kept
    assert_eq!(p("\"a\nb\""), ["a\nb"]); // embedded newline inside quotes
    assert_eq!(p("a,"), ["a", ""]);
    assert_eq!(p(","), ["", ""]);
    assert_eq!(p("\"unterminated"), ["unterminated"]);
    assert_eq!(p("x,\"un,term"), ["x", "un,term"]);
    assert_eq!(p("\"\"\"\""), ["\""]); // four quotes → one literal quote
}

// R9-CJ-4: `str_getcsv` cuts ONE line ending (`\r\n`, `\n` or `\r`) off the row, then one more off
// every unquoted field, and skips any C `isspace` byte before an opening quote. Pinned to `php -n`
// 8.6 and 8.5 (identical), 2026-12-06.
#[test]
fn parse_cuts_line_endings_like_php() {
    assert_eq!(p("a\r"), ["a"]);
    assert_eq!(p("a,b\r\n"), ["a", "b"]);
    assert_eq!(p("a\r\r"), ["a"]); // one off the row, one off the field
    assert_eq!(p("a\r\r\r,b"), ["a\r\r", "b"]); // one off an inner unquoted field
    assert_eq!(p("a\n,b"), ["a", "b"]);
    assert_eq!(p("a\r ,b"), ["a\r ", "b"]); // not trailing: kept
    assert_eq!(p("a\r\nb,c"), ["a\r\nb", "c"]);
    assert_eq!(p("a,\r"), ["a", ""]);
    assert_eq!(p("a,b\r\r\n"), ["a", "b"]);
    assert_eq!(p("\r\r"), [""]);
    assert_eq!(p("\n\r"), [""]);
    assert_eq!(p("é\r"), ["é"]);
    assert_eq!(p("a\0\r"), ["a\0"]);
    // Quoted: only the row's line ending goes; the bytes after the closing quote stay.
    assert_eq!(p("\"a\"\r"), ["a"]);
    assert_eq!(p("\"a\"\r,b"), ["a\r", "b"]);
    assert_eq!(p("\"a\"\n\r"), ["a\n"]);
    assert_eq!(p("\"a\r\n\"\r\n"), ["a\r\n"]);
    // An unterminated quote keeps the row's line ending.
    assert_eq!(p("\"a\r"), ["a\r"]);
    assert_eq!(p("\"a\r\n"), ["a\r\n"]);
    assert_eq!(p("x,\"a\n"), ["x", "a\n"]);
    // A row that is only a line ending: zero fields, like "" (PHP gives [null] for both).
    assert!(p("\r").is_empty());
    assert!(p("\n").is_empty());
    assert!(p("\r\n").is_empty());
}

#[test]
fn parse_skips_any_c_space_before_a_quote() {
    assert_eq!(p("\r\"a\",b"), ["a", "b"]);
    assert_eq!(p("\u{b}\"a\""), ["a"]);
    assert_eq!(p("\u{c}\"a\",b"), ["a", "b"]);
    assert_eq!(p("\n\"a\",b"), ["a", "b"]);
    assert_eq!(p(" \r \"a\""), ["a"]);
    assert_eq!(p("a , \u{b}\","), ["a ", ","]); // the quote opens an unterminated field
    assert_eq!(p("\u{b}"), ["\u{b}"]); // no quote follows: the bytes stay
}

#[test]
fn format_matches_php() {
    assert_eq!(f(&["a", "b", "c"]), "a,b,c");
    assert_eq!(f(&["a,b", "c"]), "\"a,b\",c");
    assert_eq!(f(&["he \"q\"", "x"]), "\"he \"\"q\"\"\",x");
    assert_eq!(f(&[""]), "");
    assert_eq!(f(&["a", ""]), "a,");
    assert_eq!(f(&["line1\nline2"]), "\"line1\nline2\"");
}

#[test]
fn parse_then_format_round_trips() {
    for row in [
        vec!["a", "b,c", "d"],
        vec!["x\"y", "z"],
        vec!["", ""],
        vec!["a"],
        vec!["a\nb", "c"],
    ] {
        let formatted = f(&row);
        assert_eq!(p(&formatted), row, "round-trip of {row:?}");
    }
}
