//! FORMAT-UNESCAPES-STRING-ESCAPES (2026-12-10): `phg format` must write an invisible character as
//! `\u{HEX}`, never raw, in every literal form that has the escape — a plain string, a string inside
//! an interpolation hole, a match-pattern string and a `test` name. Each case also round-trips:
//! formatting is idempotent and the program's output is unchanged. A tagged-template literal has
//! no `\u{…}` escape, so a raw invisible character there stays raw and still parses.

use super::tests::{assert_idempotent, assert_meaning_preserved, fmt};

fn program(imports: &str, body: &str) -> String {
    format!(
        "package Main;\n\nimport Core.Output;\n{imports}import Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\n\
         #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n{body}\n}}\n"
    )
}

/// Formats `src` and returns the output, after checking it holds no raw invisible character, is
/// idempotent and runs the same as the source.
fn fmt_checked(src: &str) -> String {
    let out = fmt(src);
    for bad in [
        '\u{202E}', '\u{200B}', '\u{1}', '\u{2028}', '\u{FEFF}', '\u{200D}',
    ] {
        assert!(!out.contains(bad), "raw U+{:04X} in:\n{out}", bad as u32);
    }
    assert_idempotent(src);
    assert_meaning_preserved(src);
    out
}

#[test]
fn a_plain_string_keeps_its_invisible_escapes() {
    let src = program(
        "",
        r#"    Output.printLine("a\u{202E}b z\u{200B}w c\u{1}d l\u{2028}p \u{FEFF}x j\u{200D}k é");"#,
    );
    let out = fmt_checked(&src);
    assert!(
        out.contains(r#""a\u{202E}b z\u{200B}w c\u{1}d l\u{2028}p \u{FEFF}x j\u{200D}k é""#),
        "{out}"
    );
}

#[test]
fn a_string_inside_an_interpolation_hole_keeps_its_escape() {
    let src = program(
        "",
        "    string s = \"x\";\n    Output.printLine(\"[{s + \\\"\\u{202E}\\\"}]\");",
    );
    let out = fmt_checked(&src);
    // The hole's own escaping doubles the `\` and escapes the `}`; it re-lexes to `"\u{202E}"`.
    assert!(out.contains(r#"\"\\u{202E\}\""#), "{out}");
}

#[test]
fn a_match_pattern_string_keeps_its_escape() {
    let src = program(
        "",
        "    string s = \"\\u{200B}\";\n    string r = match (s) {\n        \"\\u{200B}\" => \"zw\",\n        default => \"other\",\n    };\n    Output.printLine(r);",
    );
    let out = fmt_checked(&src);
    assert_eq!(out.matches(r#""\u{200B}""#).count(), 2, "{out}");
}

#[test]
fn a_test_name_keeps_its_escape() {
    // A test-only file has no `main`, so it is not run here: idempotence is the round-trip check.
    let src = "package Main;\n\ntest \"bidi \\u{202E} name\" {\n}\n";
    let out = fmt(src);
    assert!(!out.contains('\u{202E}'), "raw U+202E in:\n{out}");
    assert_idempotent(src);
    assert!(out.contains(r#"test "bidi \u{202E} name""#), "{out}");
}

#[test]
fn a_tagged_template_writes_a_raw_invisible_character_back_raw() {
    // `html"…"` has no `\u{…}` escape: escaping here would write a file that does not parse.
    let src = program(
        "import Core.Html;\n",
        "    Output.printLine(Html.render(html\"<p>a\u{200B}b</p>\"));",
    );
    let out = fmt(&src);
    assert!(out.contains("html\"<p>a\u{200B}b</p>\""), "{out}");
    assert_idempotent(&src);
    assert_meaning_preserved(&src);
}
