//! R9d — the placement rules of `Toml.render(root, original: text)` by hand, byte for byte, on the
//! three legs (`docs/specs/2026-12-12-toml.md` § Render with `original:`; DEC-734, DEC-735, and the
//! meanwhile choices PENDING as DEC-739). Each output is printed as a JSON string, so every byte shows.

use super::patch_kit::run;

/// In place (key spelling and trailing comment kept, other spellings kept), a removed key with the
/// comment lines above it, a new key after its table's last key, a removed table with its section, a
/// new table at the end, and a type change written as a removal plus an addition.
#[test]
fn a_changed_value_is_rewritten_in_place_and_removed_keys_take_their_comments() {
    let body = r##"
string t1 = "# top\n\ntitle = \"x\" # keep\nport = 0x10\nbig = 1_000\nlit = 'raw'\n\n# about db\n[db]\nhost = 'h'\n# about user\n# two lines\nuser = \"u\"\n\n# next\n[next]\nk = 1\n";
pt(t1, put(parsed(t1), ["port"], int1(17)));
pt(t1, put(parsed(t1), ["db", "user"], removed()));
pt(t1, put(parsed(t1), ["db", "added"], str1("a")));
pt(t1, put(parsed(t1), ["db"], removed()));
pt(t1, put(parsed(t1), ["fresh", "z"], int1(1)));
pt(t1, put(parsed(t1), ["title"], one("t", int1(1))));
"##;
    let expected = [
        r##""# top\n\ntitle = \"x\" # keep\nport = 17\nbig = 1_000\nlit = 'raw'\n\n# about db\n[db]\nhost = 'h'\n# about user\n# two lines\nuser = \"u\"\n\n# next\n[next]\nk = 1\n""##,
        r##""# top\n\ntitle = \"x\" # keep\nport = 0x10\nbig = 1_000\nlit = 'raw'\n\n# about db\n[db]\nhost = 'h'\n\n# next\n[next]\nk = 1\n""##,
        r##""# top\n\ntitle = \"x\" # keep\nport = 0x10\nbig = 1_000\nlit = 'raw'\n\n# about db\n[db]\nhost = 'h'\n# about user\n# two lines\nuser = \"u\"\nadded = \"a\"\n\n# next\n[next]\nk = 1\n""##,
        r##""# top\n\ntitle = \"x\" # keep\nport = 0x10\nbig = 1_000\nlit = 'raw'\n\n# next\n[next]\nk = 1\n""##,
        r##""# top\n\ntitle = \"x\" # keep\nport = 0x10\nbig = 1_000\nlit = 'raw'\n\n# about db\n[db]\nhost = 'h'\n# about user\n# two lines\nuser = \"u\"\n\n# next\n[next]\nk = 1\n\n[fresh]\nz = 1\n""##,
        r##""# top\n\nport = 0x10\nbig = 1_000\nlit = 'raw'\n\n# about db\n[db]\nhost = 'h'\n# about user\n# two lines\nuser = \"u\"\n\n# next\n[next]\nk = 1\n\n[title]\nt = 1\n""##,
    ];
    assert_eq!(run(body).lines().collect::<Vec<_>>(), expected);
}

/// Array-of-tables entries matched by position (added after the last, the last removed); a key or a
/// table added under an entry lands inside that entry, nested arrays of tables included.
#[test]
fn arrays_of_tables_match_by_position_and_new_tables_stay_in_their_entry() {
    let body = r##"
string t2 = "[[srv]]\nname = \"a\"\n\n[[srv]]\nname = \"b\"\n\n[other]\nx = 1\n";
string t8 = "[[a]]\nn = 0\n[[a.b]]\nm = 0\n[[a]]\nn = 1\n[[a.b]]\nm = 1\n";
string t9 = "[[x]]\n[x.a.b]\nc = 1\n[[x]]\nq = 2\n";
pt(t2, put(parsed(t2), ["srv", "#+"], one("name", str1("c"))));
pt(t2, put(parsed(t2), ["srv", "#-"], removed()));
pt(t2, put(parsed(t2), ["srv", "#0", "port"], int1(8)));
pt(t8, put(parsed(t8), ["a", "#1", "b", "#0", "m"], int1(5)));
pt(t8, put(parsed(t8), ["a", "#0", "k"], int1(7)));
pt(t8, put(parsed(t8), ["a", "#0", "c", "d"], int1(7)));
pt(t9, put(parsed(t9), ["x", "#0", "a", "k"], int1(7)));
"##;
    let expected = [
        r##""[[srv]]\nname = \"a\"\n\n[[srv]]\nname = \"b\"\n\n[[srv]]\nname = \"c\"\n\n[other]\nx = 1\n""##,
        r##""[[srv]]\nname = \"a\"\n\n[other]\nx = 1\n""##,
        r##""[[srv]]\nname = \"a\"\nport = 8\n\n[[srv]]\nname = \"b\"\n\n[other]\nx = 1\n""##,
        r##""[[a]]\nn = 0\n[[a.b]]\nm = 0\n[[a]]\nn = 1\n[[a.b]]\nm = 5\n""##,
        r##""[[a]]\nn = 0\nk = 7\n[[a.b]]\nm = 0\n[[a]]\nn = 1\n[[a.b]]\nm = 1\n""##,
        r##""[[a]]\nn = 0\n[[a.b]]\nm = 0\n\n[a.c]\nd = 7\n[[a]]\nn = 1\n[[a.b]]\nm = 1\n""##,
        r##""[[x]]\n[x.a.b]\nc = 1\n\n[x.a]\nk = 7\n[[x]]\nq = 2\n""##,
    ];
    assert_eq!(run(body).lines().collect::<Vec<_>>(), expected);
}

/// Dotted keys changed and removed in place, a new key of a dotted table after its last line, written
/// dotted; a new root key before the first header and the comment lines above it.
#[test]
fn dotted_keys_and_new_root_keys_land_where_the_rules_say() {
    let body = r##"
string t3 = "name.first = \"A\" # f\nname.last = \"D\"\n\n[t]\nx = 1\n";
string t4 = "# lead of a\n[a]\nx = 1\n";
pt(t3, put(parsed(t3), ["name", "first"], str1("B")));
pt(t3, put(parsed(t3), ["name", "last"], removed()));
pt(t3, put(parsed(t3), ["name", "mid"], str1("M")));
pt(t4, put(parsed(t4), ["k"], int1(1)));
"##;
    let expected = [
        r##""name.first = \"B\" # f\nname.last = \"D\"\n\n[t]\nx = 1\n""##,
        r##""name.first = \"A\" # f\n\n[t]\nx = 1\n""##,
        r##""name.first = \"A\" # f\nname.last = \"D\"\nname.mid = \"M\"\n\n[t]\nx = 1\n""##,
        r##""k = 1\n\n# lead of a\n[a]\nx = 1\n""##,
    ];
    assert_eq!(run(body).lines().collect::<Vec<_>>(), expected);
}

/// CRLF kept (new lines use it too); a text with no final newline keeps none; an empty original.
#[test]
fn line_endings_and_a_missing_final_newline_are_kept() {
    let body = r##"
string t5 = "a = 1\r\nb = 2\r\n";
string t6 = "a = 1\nb = 2";
pt(t5, put(parsed(t5), ["c"], int1(3)));
pt(t5, put(parsed(t5), ["b"], int1(9)));
pt(t6, put(parsed(t6), ["c"], int1(3)));
pt(t6, put(parsed(t6), ["b"], removed()));
pt(t6, put(parsed(t6), ["b"], int1(5)));
pt("", put(parsed(""), ["a"], int1(1)));
pt("", put(parsed(""), ["t", "a"], int1(1)));
"##;
    let expected = [
        r##""a = 1\r\nb = 2\r\nc = 3\r\n""##,
        r##""a = 1\r\nb = 9\r\n""##,
        r##""a = 1\nb = 2\nc = 3""##,
        r##""a = 1""##,
        r##""a = 1\nb = 5""##,
        r##""a = 1\n""##,
        r##""[t]\na = 1\n""##,
    ];
    assert_eq!(run(body).lines().collect::<Vec<_>>(), expected);
}

/// A change inside an inline table or array rewrites that value whole (a multi-line array's comments
/// go: the fallback); `-0.0` and `0.0` differ, NaN equals NaN; an unchanged value gives the text back;
/// removing every key of a section and adding one; an original that is not TOML.
#[test]
fn inline_values_floats_and_errors_follow_the_fallback_and_float_rules() {
    let body = r##"
string t7 = "t = \{ a = 1, b = [1, 2] \} # inline\narr = [\{ x = 1 \}, \{ x = 2 \}]\nml = [\n  1, # one\n  2,\n]\n";
string t10 = "[s]\na = 1\nb = 2\n\n[u]\nc = 3\n";
string t11 = "f = -0.0\ng = nan\nh = 1.0\n";
string t12 = "a   =   'x'   # spaced\n";
pt(t7, put(parsed(t7), ["t", "c"], int1(3)));
pt(t7, put(parsed(t7), ["arr", "#+"], one("x", int1(3))));
pt(t7, put(parsed(t7), ["ml", "#1"], int1(9)));
pt(t10, put(put(put(parsed(t10), ["s", "a"], removed()), ["s", "b"], removed()), ["s", "z"], int1(0)));
pt(t11, put(parsed(t11), ["f"], new TomlValue.Float(0.0)));
pt(t11, put(parsed(t11), ["h"], new TomlValue.Float(2.5)));
pt(t12, parsed(t12));
pt("a = [", parsed("a = 1"));
"##;
    let expected = [
        r##""t = { a = 1, b = [1, 2], c = 3 } # inline\narr = [{ x = 1 }, { x = 2 }]\nml = [\n  1, # one\n  2,\n]\n""##,
        r##""t = { a = 1, b = [1, 2] } # inline\narr = [{ x = 1 }, { x = 2 }, { x = 3 }]\nml = [\n  1, # one\n  2,\n]\n""##,
        r##""t = { a = 1, b = [1, 2] } # inline\narr = [{ x = 1 }, { x = 2 }]\nml = [1, 9]\n""##,
        r##""[s]\nz = 0\n\n[u]\nc = 3\n""##,
        r##""f = 0.0\ng = nan\nh = 1.0\n""##,
        r##""f = -0.0\ng = nan\nh = 2.5\n""##,
        r##""a   =   'x'   # spaced\n""##,
        r##"ERR render: the original is not TOML: line 1, column 6: invalid value"##,
    ];
    assert_eq!(run(body).lines().collect::<Vec<_>>(), expected);
}

/// A file shaped like the ported application's `lab.toml`: mostly comments and commented-out keys.
#[test]
fn a_lab_toml_shaped_file_keeps_its_comments() {
    let body = r##"
string lab = "# Copy to ./lab.toml and adjust.\n# Precedence: defaults < this file < env < flags.\n\n# host = \"127.0.0.1\"   # LAB_HOST\n# port = 8765          # LAB_PORT\n\n# [[tracks]]\n# name = \"cert\"\n\n# Decks replace the default list.\n\n[[decks]]\nname = \"fixture\"\nadapter = \"native\"\npath = \"decks/fixture.json\"\n\n# A second deck, when you have access:\n# [[decks]]\n# name = \"other\"\n";
pt(lab, put(parsed(lab), ["port"], int1(9000)));
pt(lab, put(parsed(lab), ["decks", "#0", "path"], str1("decks/mine.json")));
pt(lab, put(parsed(lab), ["tracks"], new TomlValue.Array([put(one("name", str1("cert")), ["decks"], new TomlValue.Array([str1("fixture")]))])));
pt(lab, put(parsed(lab), ["decks", "#+"], put(one("name", str1("b")), ["adapter"], str1("native"))));
"##;
    let expected = [
        r##""# Copy to .\/lab.toml and adjust.\n# Precedence: defaults < this file < env < flags.\n\n# host = \"127.0.0.1\"   # LAB_HOST\n# port = 8765          # LAB_PORT\n\n# [[tracks]]\n# name = \"cert\"\n\n# Decks replace the default list.\n\nport = 9000\n\n[[decks]]\nname = \"fixture\"\nadapter = \"native\"\npath = \"decks\/fixture.json\"\n\n# A second deck, when you have access:\n# [[decks]]\n# name = \"other\"\n""##,
        r##""# Copy to .\/lab.toml and adjust.\n# Precedence: defaults < this file < env < flags.\n\n# host = \"127.0.0.1\"   # LAB_HOST\n# port = 8765          # LAB_PORT\n\n# [[tracks]]\n# name = \"cert\"\n\n# Decks replace the default list.\n\n[[decks]]\nname = \"fixture\"\nadapter = \"native\"\npath = \"decks\/mine.json\"\n\n# A second deck, when you have access:\n# [[decks]]\n# name = \"other\"\n""##,
        r##""# Copy to .\/lab.toml and adjust.\n# Precedence: defaults < this file < env < flags.\n\n# host = \"127.0.0.1\"   # LAB_HOST\n# port = 8765          # LAB_PORT\n\n# [[tracks]]\n# name = \"cert\"\n\n# Decks replace the default list.\n\n[[decks]]\nname = \"fixture\"\nadapter = \"native\"\npath = \"decks\/fixture.json\"\n\n# A second deck, when you have access:\n# [[decks]]\n# name = \"other\"\n\n[[tracks]]\nname = \"cert\"\ndecks = [\"fixture\"]\n""##,
        r##""# Copy to .\/lab.toml and adjust.\n# Precedence: defaults < this file < env < flags.\n\n# host = \"127.0.0.1\"   # LAB_HOST\n# port = 8765          # LAB_PORT\n\n# [[tracks]]\n# name = \"cert\"\n\n# Decks replace the default list.\n\n[[decks]]\nname = \"fixture\"\nadapter = \"native\"\npath = \"decks\/fixture.json\"\n\n[[decks]]\nname = \"b\"\nadapter = \"native\"\n\n# A second deck, when you have access:\n# [[decks]]\n# name = \"other\"\n""##,
    ];
    assert_eq!(run(body).lines().collect::<Vec<_>>(), expected);
}

/// Entries match by position (PENDING DEC-739 (7)): removing the middle of three entries shifts the
/// last value up into the middle entry's line, keeping that line's comment, and the last entry goes.
#[test]
fn removing_a_middle_entry_shifts_the_later_values_up() {
    let body = r##"
string md = "[[d]]\nn = 1  # one\n[[d]]\nn = 2  # two\n[[d]]\nn = 3  # three\n";
pt(md, put(put(parsed(md), ["d", "#1", "n"], int1(3)), ["d", "#-"], removed()));
"##;
    let expected = [r##""[[d]]\nn = 1  # one\n[[d]]\nn = 3  # two\n""##];
    assert_eq!(run(body).lines().collect::<Vec<_>>(), expected);
}
