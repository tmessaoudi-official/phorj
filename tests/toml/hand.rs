//! Hand-written cases: the nesting bound, error positions and the offset date-time's parts.

use super::three_legs;

/// Every kind of nesting is bounded at 512 levels (DEC-739): a table or an array may sit 512 levels
/// below the root, not 513, whether arrays, inline tables, header segments or dotted keys made it.
#[test]
fn nesting_is_bounded_at_512_levels_on_every_leg() {
    let body = r#"
attempt("a = " + String.repeat("[", 512) + String.repeat("]", 512));
attempt("a = " + String.repeat("[", 513) + String.repeat("]", 513));
attempt("a = " + String.repeat("\{b = ", 512) + "1" + String.repeat("\}", 512));
attempt("a = " + String.repeat("\{b = ", 513) + "1" + String.repeat("\}", 513));
attempt("[" + String.repeat("a.", 511) + "a]");
attempt("[" + String.repeat("a.", 512) + "a]");
attempt("[[" + String.repeat("a.", 512) + "a]]");
attempt(String.repeat("a.", 512) + "a = 1");
attempt(String.repeat("a.", 513) + "a = 1");
attempt("[" + String.repeat("a.", 510) + "a]\nb.c = 1");
attempt("[" + String.repeat("a.", 510) + "a]\nb.c = []");
attempt("a = \{" + String.repeat("b.", 511) + "b = 1\}");
attempt("a = \{" + String.repeat("b.", 512) + "b = 1\}");
"#;
    let out = three_legs(body);
    let kinds: Vec<&str> = out
        .lines()
        .map(|l| if l.starts_with("OK ") { "OK" } else { l })
        .collect();
    assert_eq!(
        kinds,
        [
            "OK",
            "ERR line 1, column 517: nesting deeper than 512",
            "OK",
            "ERR line 1, column 2565: nesting deeper than 512",
            "OK",
            "ERR line 1, column 1027: nesting deeper than 512",
            "ERR line 1, column 1028: nesting deeper than 512",
            "OK",
            "ERR line 1, column 1031: nesting deeper than 512",
            "OK",
            "ERR line 2, column 7: nesting deeper than 512",
            "OK",
            "ERR line 1, column 1034: nesting deeper than 512",
        ]
    );
}

/// The message names the line and column where reading stopped, and what was wrong.
#[test]
fn errors_name_the_line_and_column_on_every_leg() {
    let body = r#"
attempt("a = 1\nb = \n");
attempt("a = 1\na = 2");
attempt("x = \"abc");
attempt("[a]\n[a]");
attempt("n = 9223372036854775808");
attempt("n = -9223372036854775808");
attempt("n = 0x7FFFFFFFFFFFFFFF");
attempt("n = 0x8000000000000000");
attempt("\u{feff}a = 1");
attempt("d = 2023-02-29");
attempt("d = 2024-02-29");
attempt("a = 1\r\nb = 2\r\n");
attempt("a = 1\rb = 2");
attempt("s = \"\\ud800\"");
attempt("s = \"\\u12g4\"");
attempt("s = \"\\U0001F600\"");
attempt("t = 24:00:00");
attempt("t = 23:59:60");
"#;
    let out = three_legs(body);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines,
        [
            "ERR line 2, column 5: invalid value",
            "ERR line 2, column 6: cannot overwrite a value",
            "ERR line 1, column 9: unterminated string",
            "ERR line 2, column 3: cannot define a table twice",
            "ERR line 1, column 5: integer out of the 64-bit range",
            r#"OK {"n":{"type":"integer","value":"-9223372036854775808"}}"#,
            r#"OK {"n":{"type":"integer","value":"9223372036854775807"}}"#,
            "ERR line 1, column 5: integer out of the 64-bit range",
            "ERR line 1, column 1: invalid statement",
            "ERR line 1, column 5: invalid date",
            r#"OK {"d":{"type":"date-local","value":"2024-02-29"}}"#,
            r#"OK {"a":{"type":"integer","value":"1"},"b":{"type":"integer","value":"2"}}"#,
            "ERR line 1, column 6: expected a newline or the end of the document after a statement",
            "ERR line 1, column 6: an escape must name a Unicode scalar value",
            "ERR line 1, column 6: invalid unicode escape",
            r#"OK {"s":{"type":"string","value":"\ud83d\ude00"}}"#,
            // `24` reads as an integer, then the `:` ends the statement badly, as in `tomllib`.
            "ERR line 1, column 7: expected a newline or the end of the document after a statement",
            "ERR line 1, column 7: expected a newline or the end of the document after a statement",
        ]
    );
}

/// An offset date-time holds its instant cut to milliseconds (DEC-733), its offset, and its text.
#[test]
fn offset_date_times_hold_instant_offset_and_text_on_every_leg() {
    let body = r#"
printStamp("1979-05-27T07:32:00Z");
printStamp("1979-05-27t00:32:00.999999-07:00");
printStamp("1979-05-27 08:32:00.5+01:00");
printStamp("1969-12-31T23:59:59.001z");
"#;
    let out = three_legs(body);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines,
        [
            "296638320000 0 1979-05-27T07:32:00Z",
            "296638320999 -25200000 1979-05-27t00:32:00.999999-07:00",
            "296638320500 3600000 1979-05-27 08:32:00.5+01:00",
            "-999 0 1969-12-31T23:59:59.001z",
        ]
    );
}
