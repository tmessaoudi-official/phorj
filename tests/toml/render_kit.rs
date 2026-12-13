//! Shared by the render tests (R9c) and the patch tests (R9d): the Phorj helper functions that
//! compare, print and round-trip `TomlValue`s on the three legs.

use super::three_legs_with;

pub(super) const IMPORTS: &str =
    "import Core.Time.Date;\nimport Core.Time.Instant;\nimport Core.Time.OffsetDateTime;\n";

pub(super) const EXTRA: &str = r#"
// A value with every table's keys sorted, so two values compare whatever order their keys came in.
function canon(TomlValue v): string {
  return match (v) {
    TomlValue.Table(m) => canonTable(m),
    TomlValue.Array(xs) => "[" + String.join(xs.map(function(TomlValue x): string => canon(x)), ",") + "]",
    default => Json.stringify(tagged(v)),
  };
}

function canonTable(Map<string, TomlValue> m): string {
  List<string> ks = List.sort(m.keys());
  return "\{" + String.join(ks.map(function(string k): string => Json.stringify(new Json.String(k)) + ":" + canon(m.get(k) ?? new TomlValue.Bool(false))), ",") + "\}";
}

function one(string k, TomlValue v): TomlValue {
  return new TomlValue.Table(new Map<string, TomlValue>().set(k, v));
}

// Renders `v`, then prints the text and a `--` line, or the error.
function renderValue(TomlValue v): void {
  try {
    string out = Toml.render(v);
    Output.printLine(out + "--");
  } catch (TomlError e) {
    Output.printLine("ERR " + e.message);
  }
}

function renderOk(TomlValue v): void {
  try {
    string out = Toml.render(v);
    Output.printLine(if (out == "") { "EMPTY" } else { "OK" });
  } catch (TomlError e) {
    Output.printLine("ERR " + e.message);
  }
}

function showParsed(string text): void {
  try {
    renderValue(Toml.parse(text));
  } catch (TomlError e) {
    Output.printLine("PARSE " + e.message);
  }
}

// Property 3 for one value: what render writes reads back as the same value.
function same(TomlValue v): void {
  try {
    string out = Toml.render(v);
    try {
      TomlValue w = Toml.parse(out);
      Output.printLine(if (canon(v) == canon(w)) { "SAME" } else { "DIFF " + Json.stringify(new Json.String(out)) });
    } catch (TomlError e) {
      Output.printLine("REPARSE " + e.message + " " + Json.stringify(new Json.String(out)));
    }
  } catch (TomlError e) {
    Output.printLine("ERR " + e.message);
  }
}

function cycle(string path): void {
  Output.printLine("CASE {path}");
  try {
    if (var text = Bytes.toString(FileSystem.readBytes(path))) {
      try {
        same(Toml.parse(text));
      } catch (TomlError e) {
        Output.printLine("PARSE " + e.message);
      }
    } else {
      Output.printLine("DECODE-NULL");
    }
  } catch (FileSystemError e) {
    Output.printLine("READ-ERROR");
  }
}

function emptyTable(): TomlValue { return new TomlValue.Table(new Map<string, TomlValue>()); }
"#;

pub(super) fn run(body: &str) -> String {
    three_legs_with(IMPORTS, EXTRA, body)
}
