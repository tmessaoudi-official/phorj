//! DEC-684: a raw direction control is refused wherever it stands, and named where it stands.

use super::{invisible_warnings, lex, lex_with_comments};

#[test]
fn a_raw_direction_control_is_refused_everywhere() {
    for c in (0x202A..=0x202E).chain(0x2066..=0x2069) {
        let c = char::from_u32(c).unwrap();
        for (src, line, col) in [
            (format!("package Main;\n// a{c}b\n"), 2, 5),
            (format!("package Main;\n\n/* é{c} */\n"), 3, 6),
            (format!("var s = \"{c}\";"), 1, 10),
            (format!("var h = html\"<b>{c}</b>\";"), 1, 17),
            (format!("var s = \"{{f(\\\"{c}\\\")}}\";"), 1, 15),
            (format!("#!/usr/bin/env phg {c}\npackage Main;"), 1, 20),
        ] {
            let err = lex(&src).expect_err(&src);
            assert_eq!(err.code, Some("E-DIRECTION-CONTROL"), "{src:?}");
            assert_eq!((err.line, err.col), (line, col), "{src:?}");
            assert!(err.message.contains(&format!("U+{:04X}", c as u32)));
            assert!(lex_with_comments(&src).is_err(), "{src:?}");
        }
    }
}

#[test]
fn an_escape_and_the_neighbours_of_the_set_are_text() {
    for src in [
        "var s = \"\\u{202E}\";",
        "// \u{2029}\u{202F}\u{2065}\u{206A}\u{200E} é\nvar s = 1;",
    ] {
        assert!(lex(src).is_ok(), "{src:?}");
    }
}

#[test]
fn another_invisible_character_is_a_warning_at_its_place() {
    for (src, want) in [
        (
            "var a\u{200B} = 1;\n// b\u{FEFF}\u{200B}\n",
            vec![(1, 6), (2, 5)],
        ),
        ("var s = \"\u{200D}\";", vec![(1, 10)]),
        ("var s = \"é \u{200D}\";", vec![(1, 13)]),
        ("var s = \"a\u{FE0F}\";", vec![(1, 11)]),
        ("var s = \"\u{7}\";", vec![(1, 10)]),
        // A family emoji, a red heart, a Persian word, tabs, CRLF and an escape are not reported.
        (
            "var s = \"\u{1F468}\u{200D}\u{1F469} \u{2764}\u{FE0F} \u{645}\u{200C}\u{62E}\";\r\n",
            vec![],
        ),
        ("\tvar s = \"\\u{200B}\";", vec![]),
    ] {
        let got = invisible_warnings(src);
        let at: Vec<_> = got.iter().map(|d| (d.line, d.col)).collect();
        assert_eq!(at, want, "{src:?}");
        assert!(got.iter().all(|d| d.code == Some("W-INVISIBLE-CHARACTER")));
    }
}
