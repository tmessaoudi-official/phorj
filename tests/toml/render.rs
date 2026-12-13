//! R9c — `Toml.render(root)`, fresh text (`docs/specs/2026-12-12-toml.md` § Render): property 3
//! over every valid suite case, and the layout, spelling and refusal rules by hand, on the three legs.

use super::render_kit::run;
use super::{cases, suite};

/// Property 3: `Toml.parse(Toml.render(v))` equals `v` for every valid case of the suite.
#[test]
fn render_reads_back_as_the_same_value_for_every_valid_case() {
    let valid: Vec<String> = cases()
        .into_iter()
        .filter(|n| n.starts_with("valid/"))
        .collect();
    assert_eq!(valid.len(), 208);
    let root = suite();
    let mut failures = Vec::new();
    let mut ran = 0;
    for chunk in valid.chunks(52) {
        let body: String = chunk
            .iter()
            .map(|n| format!("cycle(\"{}\");\n", root.join(n).display()))
            .collect();
        let out = run(&body);
        let mut lines = out.lines();
        for n in chunk {
            assert_eq!(
                lines.next().unwrap_or_default(),
                format!("CASE {}", root.join(n).display())
            );
            let line = lines.next().unwrap_or_default();
            ran += 1;
            if line != "SAME" {
                failures.push(format!("{n}: {line}"));
            }
        }
    }
    assert_eq!(ran, 208, "every valid case ran");
    assert!(
        failures.is_empty(),
        "{} of 208 cases do not read back:\n{}",
        failures.len(),
        failures
            .iter()
            .take(30)
            .map(|f| format!("  {f}\n"))
            .collect::<String>()
    );
}

/// Property 3 for hand values a parse never yields in this shape: empty tables, empty arrays,
/// nested empty tables, tables inside arrays.
#[test]
fn hand_values_with_empty_parts_read_back_on_every_leg() {
    let body = r#"
same(emptyTable());
same(one("a", emptyTable()));
same(one("a", one("b", emptyTable())));
same(one("a", new TomlValue.Array(new List<TomlValue>())));
same(one("a", new TomlValue.Array([new TomlValue.Array(new List<TomlValue>())])));
same(one("a", new TomlValue.Array([emptyTable()])));
same(one("a", one("b", new TomlValue.Array([emptyTable(), one("c", emptyTable())]))));
same(one("a", new TomlValue.Array([new TomlValue.Int(1), emptyTable(), one("c", one("d", emptyTable()))])));
renderOk(emptyTable());
"#;
    let out = run(body);
    let expected = [
        "SAME", "SAME", "SAME", "SAME", "SAME", "SAME", "SAME", "SAME", "EMPTY",
    ];
    assert_eq!(out.lines().collect::<Vec<_>>(), expected);
}

/// Layout: a table's plain keys first, then its tables as `[a.b]` and its arrays of tables as
/// `[[a]]`; a table with only tables under it gets no header of its own; other arrays inline.
#[test]
fn render_lays_out_tables_and_arrays_on_every_leg() {
    let body = r#"
showParsed("title = \"x\"\n[owner]\nname = \"Tom\"\n[a.b]\nc = 1\n[[fruit]]\nname = \"apple\"\n[[fruit]]\nname = \"banana\"\n[fruit.color]\nx = 1\n");
showParsed("a = [\{x = 1\}, 2, []]\ne = \{\}\nt = \{ a = \{ b = [] \} \}\nx = [\{\}]\ny = [[1, 2], [\"s\"]]\n");
showParsed("");
"#;
    let expected = "title = \"x\"

[owner]
name = \"Tom\"

[a.b]
c = 1

[[fruit]]
name = \"apple\"

[[fruit]]
name = \"banana\"

[fruit.color]
x = 1
--
a = [{ x = 1 }, 2, []]
y = [[1, 2], [\"s\"]]

[e]

[t.a]
b = []

[[x]]
--
--
";
    assert_eq!(run(body), expected);
}

/// Keys are bare when they match `[A-Za-z0-9_-]+`, else basic-quoted; strings escape `\b \t \n
/// \f \r \" \\`, write other control characters and DEL as `\uXXXX`, and every other character
/// as itself.
#[test]
fn render_spells_keys_and_strings_on_every_leg() {
    let body = r#"
showParsed("\"a b\" = 1\n\"\" = 2\nbare-key_1 = 3\n\"é\" = 4\n\"a.b\" = 5\n");
renderValue(one("s", new TomlValue.String("a\u{1}\u{7f}\u{8}\t\n\u{c}\r\"\\é😀")));
"#;
    let expected = "\"a b\" = 1
\"\" = 2
bare-key_1 = 3
\"é\" = 4
\"a.b\" = 5
--
s = \"a\\u0001\\u007f\\b\\t\\n\\f\\r\\\"\\\\é😀\"
--
";
    assert_eq!(run(body), expected);
}

/// Floats as Python's `repr` writes them, so a float never reads back as an integer.
#[test]
fn render_writes_floats_as_repr_does_on_every_leg() {
    let body = r#"
showParsed("f = [1.0, 1e300, 5e-324, -0.0, 0.1, 1e16, 1e15, 0.0001, 0.00001, 123456789012345680.0, 1.5e-7, inf, -inf, nan, 2.5e-5, 1e22, 1.7976931348623157e308, 100.0, -2.5]");
"#;
    let expected = "f = [1.0, 1e+300, 5e-324, -0.0, 0.1, 1e+16, 1000000000000000.0, 0.0001, 1e-05, \
1.2345678901234568e+17, 1.5e-07, inf, -inf, nan, 2.5e-05, 1e+22, 1.7976931348623157e+308, 100.0, -2.5]
--
";
    assert_eq!(run(body), expected);
}

/// Date-times: a parsed text is written back as it was; a hand-built offset date-time whose text
/// is missing or does not denote its instant and offset is written from its value; a text that is
/// not its kind's TOML form is refused, so a value can never inject TOML.
#[test]
fn render_writes_and_checks_date_times_on_every_leg() {
    let body = r#"
showParsed("d1 = 1979-05-27T07:32:00.999999-07:00\nd2 = 1979-05-27 07:32:00z\nd3 = 1979-05-27T07:32:00\nd4 = 1979-05-27\nd5 = 07:32:00.5\n");
OffsetDateTime o = new OffsetDateTime(Instant.ofEpochMilliseconds(296638320500), 3600);
renderValue(one("d", new TomlValue.OffsetDateTime(o, null)));
renderValue(one("d", new TomlValue.OffsetDateTime(o, "hello")));
renderValue(one("d", new TomlValue.OffsetDateTime(o, "1979-05-27T07:32:00Z")));
renderValue(one("d", new TomlValue.OffsetDateTime(o, "1979-05-27T08:32:00.5+01:00")));
renderValue(one("d", new TomlValue.OffsetDateTime(o, "1979-05-27T08:32:00.5+01:00 x")));
renderValue(one("d", new TomlValue.OffsetDateTime(new OffsetDateTime(Instant.ofEpochMilliseconds(-999), 0), null)));
renderValue(one("d", new TomlValue.OffsetDateTime(new OffsetDateTime(Instant.ofEpochMilliseconds(0), 30), null)));
renderValue(one("t", new TomlValue.LocalTime("12:00:00\nx = 1")));
renderValue(one("t", new TomlValue.LocalDateTime("1979-05-27T07:32:00Z")));
renderValue(one("d", new TomlValue.LocalDate(Date.of(12345, 1, 2))));
renderValue(one("d", new TomlValue.LocalDate(Date.of(5, 1, 2))));
"#;
    let expected = "d1 = 1979-05-27T07:32:00.999999-07:00
d2 = 1979-05-27 07:32:00z
d3 = 1979-05-27T07:32:00
d4 = 1979-05-27
d5 = 07:32:00.5
--
d = 1979-05-27T08:32:00.500+01:00
--
d = 1979-05-27T08:32:00.500+01:00
--
d = 1979-05-27T08:32:00.500+01:00
--
d = 1979-05-27T08:32:00.5+01:00
--
d = 1979-05-27T08:32:00.500+01:00
--
d = 1969-12-31T23:59:59.001+00:00
--
ERR render: an offset with seconds has no TOML form, at key d
ERR render: not a TOML local time, at key t
ERR render: not a TOML local date-time, at key t
ERR render: not a TOML local date, at key d
d = 0005-01-02
--
";
    assert_eq!(run(body), expected);
}

/// The root must be a table; no table or array may sit more than 512 levels below the root.
#[test]
fn render_refuses_a_bad_root_and_deep_nesting_on_every_leg() {
    let body = r#"
renderValue(new TomlValue.Int(1));
mutable TomlValue arr = new TomlValue.Int(1);
for (mutable int n = 0; n < 512; n = n + 1) { arr = new TomlValue.Array([arr]); }
renderOk(one("a", arr));
renderOk(one("a", new TomlValue.Array([arr])));
mutable TomlValue tab = emptyTable();
for (mutable int n = 0; n < 510; n = n + 1) { tab = one("a", tab); }
renderOk(one("a", one("a", tab)));
renderOk(one("a", one("a", one("a", tab))));
renderOk(one("a", new TomlValue.Array([tab])));
renderOk(one("a", new TomlValue.Array([one("a", tab)])));
"#;
    let out = run(body);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 7, "{out}");
    assert_eq!(lines[0], "ERR render: the root must be a table");
    assert_eq!(lines[1], "OK");
    assert!(
        lines[2].starts_with("ERR render: nesting deeper than 512, at key a"),
        "{}",
        lines[2]
    );
    assert_eq!(lines[3], "OK");
    assert!(lines[4].starts_with("ERR render: nesting deeper than 512, at key a"));
    assert_eq!(lines[5], "OK");
    assert!(lines[6].starts_with("ERR render: nesting deeper than 512, at key a"));
}
