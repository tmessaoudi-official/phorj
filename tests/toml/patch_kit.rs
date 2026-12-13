//! The Phorj helpers of the patch tests (R9d): generated edits of a parsed value, the per-case
//! property checks, and small builders for the hand cases.

use super::render_kit::{EXTRA, IMPORTS};
use super::three_legs_with;

const PATCH_EXTRA: &str = r##"
function isTableValue(TomlValue v): bool {
  return match (v) {
    TomlValue.Table(_) => true,
    default => false,
  };
}

function isAot(List<TomlValue> xs): bool {
  if (List.length(xs) == 0) { return false; }
  for (TomlValue x in xs) {
    if (!isTableValue(x)) { return false; }
  }
  return true;
}

// A key/value a key line writes: neither a table nor an array of tables.
function isPlain(TomlValue v): bool {
  return match (v) {
    TomlValue.Table(_) => false,
    TomlValue.Array(xs) => !isAot(xs),
    default => true,
  };
}

function bump(TomlValue v): TomlValue {
  return match (v) {
    TomlValue.String(s) => new TomlValue.String(s + "!"),
    TomlValue.Int(i) => new TomlValue.Int(if (i == 9223372036854775807) { i - 1 } else { i + 1 }),
    TomlValue.Float(f) => new TomlValue.Float(f + 1.5),
    TomlValue.Bool(b) => new TomlValue.Bool(!b),
    default => v,
  };
}

// The generated edits, everywhere in a value: 0 every scalar changed, 1 every other key removed,
// 2 every plain key removed, 3 a key added to every table, 4 a key removed and one added in every
// table, 5 an entry added to every array of tables, 6 the last entry of every one removed.
function edit(TomlValue v, int how): TomlValue {
  return match (v) {
    TomlValue.Array(xs) => editList(xs, how),
    TomlValue.Table(m) => new TomlValue.Table(editTable(m, how)),
    default => if (how == 0) { bump(v) } else { v },
  };
}

function editList(List<TomlValue> xs, int how): TomlValue {
  List<TomlValue> ys = xs.map(function(TomlValue x): TomlValue => edit(x, how));
  bool aot = isAot(xs);
  if (how == 5 && aot) { return new TomlValue.Array(List.append(ys, one("zz_entry", new TomlValue.Int(1)))); }
  if (how == 6 && aot) { return new TomlValue.Array(List.slice(ys, 0, List.length(ys) - 1)); }
  return new TomlValue.Array(ys);
}

function editTable(Map<string, TomlValue> m, int how): Map<string, TomlValue> {
  mutable Map<string, TomlValue> out = new Map<string, TomlValue>();
  mutable int i = 0;
  for (string k in m.keys()) {
    TomlValue x = m.get(k) ?? new TomlValue.Bool(false);
    bool drop = (how == 1 && i % 2 == 1) || (how == 2 && isPlain(x)) || (how == 4 && i == 0);
    if (!drop) { out = out.set(k, edit(x, how)); }
    i = i + 1;
  }
  if (how == 3) { out = out.set("zz_added", new TomlValue.Int(7)); }
  if (how == 4) { out = out.set("zz_mixed", new TomlValue.String("m")); }
  return out;
}

// 7: a type change at the root: its first plain key becomes a table, its first table a plain key.
function flip(TomlValue v): TomlValue {
  return match (v) {
    TomlValue.Table(m) => new TomlValue.Table(flipTable(m)),
    default => v,
  };
}

function flipTable(Map<string, TomlValue> m): Map<string, TomlValue> {
  mutable Map<string, TomlValue> out = m;
  mutable bool plainDone = false;
  mutable bool tableDone = false;
  for (string k in m.keys()) {
    TomlValue x = m.get(k) ?? new TomlValue.Bool(false);
    if (!plainDone && isPlain(x)) {
      out = out.set(k, one("t", new TomlValue.Int(1)));
      plainDone = true;
    } else if (!tableDone && isTableValue(x)) {
      out = out.set(k, new TomlValue.Int(3));
      tableDone = true;
    }
  }
  return out;
}

// Property 2 for one edit: the patch keeps the sentinel comment (so it was not written fresh) and
// reads back as `w`. Empty when it holds.
function patchOne(string text, TomlValue w): string {
  try {
    string out = Toml.render(w, original: text);
    if (!String.contains(out, "# patch-sentinel")) { return "FRESH"; }
    try {
      TomlValue back = Toml.parse(out);
      return if (canon(back) == canon(w)) { "" } else { "DIFF " + Json.stringify(new Json.String(out)) };
    } catch (TomlError e) {
      return "REPARSE " + e.message + " " + Json.stringify(new Json.String(out));
    }
  } catch (TomlError e) {
    return "ERR " + e.message;
  }
}

// One new root key: the output is the original with that one line added, every other byte copied.
function probe(string text, TomlValue v, string nl): string {
  TomlValue w = match (v) {
    TomlValue.Table(m) => new TomlValue.Table(m.set("zz_probe", new TomlValue.Int(1))),
    default => v,
  };
  try {
    string out = Toml.render(w, original: text);
    string line = "zz_probe = 1";
    bool kept = String.replace(out, line + nl + nl, "") == text || String.replace(out, line + nl, "") == text
      || String.replace(out, nl + line, "") == text;
    return if (kept) { "" } else { "probe " + Json.stringify(new Json.String(out)) };
  } catch (TomlError e) {
    return "probe ERR " + e.message;
  }
}

function checkText(string text, string nl): void {
  try {
    TomlValue v = Toml.parse(text);
    mutable List<string> bad = new List<string>();
    string p = probe(text, v, nl);
    if (p != "") { bad = List.append(bad, p); }
    if (Toml.render(v, original: text) != text) { bad = List.append(bad, "unchanged"); }
    for (int how in [0, 1, 2, 3, 4, 5, 6, 7]) {
      TomlValue w = if (how == 7) { flip(v) } else { edit(v, how) };
      string r = patchOne(text, w);
      if (r != "") { bad = List.append(bad, "{how}: " + r); }
    }
    Output.printLine(if (List.length(bad) == 0) { "PASS" } else { "FAIL " + String.join(bad, " | ") });
  } catch (TomlError e) {
    Output.printLine("PARSE " + e.message);
  }
}

// A suite case, as written (LF) and with every LF turned into CRLF, behind a sentinel comment that
// no edit removes (a blank line keeps it from being the comment above the first statement).
function patchCase(string path): void {
  Output.printLine("CASE {path}");
  try {
    if (var raw = Bytes.toString(FileSystem.readBytes(path))) {
      string lf = "# patch-sentinel\n\n" + raw;
      checkText(lf, "\n");
      if (String.contains(raw, "\r")) { Output.printLine("SKIP-CRLF"); } else { checkText(String.replace(lf, "\n", "\r\n"), "\r\n"); }
    } else {
      Output.printLine("DECODE-NULL");
    }
  } catch (FileSystemError e) {
    Output.printLine("READ-ERROR");
  }
}

// Hand-case builders: `put(v, path, x)` sets (or, with `null`, removes) the value at `path`; a step
// `#0`..`#3` is an array index, `#+` appends `x`, `#-` drops the last entry.
function put(TomlValue v, List<string> path, TomlValue? x): TomlValue {
  if (List.length(path) == 0) { return x ?? v; }
  List<string> rest = List.slice(path, 1, List.length(path) - 1);
  return match (v) {
    TomlValue.Table(m) => new TomlValue.Table(putIn(m, path[0], rest, x)),
    TomlValue.Array(xs) => new TomlValue.Array(putAt(xs, path[0], rest, x)),
    default => v,
  };
}

function putIn(Map<string, TomlValue> m, string k, List<string> rest, TomlValue? x): Map<string, TomlValue> {
  if (List.length(rest) == 0) {
    if (var y = x) { return m.set(k, y); }
    return m.remove(k);
  }
  return m.set(k, put(m.get(k) ?? emptyTable(), rest, x));
}

function putAt(List<TomlValue> xs, string head, List<string> rest, TomlValue? x): List<TomlValue> {
  if (head == "#+") { return List.append(xs, x ?? emptyTable()); }
  if (head == "#-") { return List.slice(xs, 0, List.length(xs) - 1); }
  int at = match (head) {
    "#0" => 0,
    "#1" => 1,
    "#2" => 2,
    "#3" => 3,
    default => -1,
  };
  mutable List<TomlValue> out = new List<TomlValue>();
  for (mutable int j = 0; j < List.length(xs); j = j + 1) {
    out = List.append(out, if (j == at) { put(xs[j], rest, x) } else { xs[j] });
  }
  return out;
}

function parsed(string text): TomlValue {
  try {
    return Toml.parse(text);
  } catch (TomlError e) {
    Output.printLine("PARSE " + e.message);
    return emptyTable();
  }
}

function int1(int n): TomlValue { return new TomlValue.Int(n); }
function str1(string v): TomlValue { return new TomlValue.String(v); }
function removed(): TomlValue? { return null; }

// Prints the patched text as a JSON string (every byte visible), or the error.
function pt(string text, TomlValue w): void {
  try {
    Output.printLine(Json.stringify(new Json.String(Toml.render(w, original: text))));
  } catch (TomlError e) {
    Output.printLine("ERR " + e.message);
  }
}
"##;

pub(super) fn run(body: &str) -> String {
    three_legs_with(IMPORTS, &format!("{EXTRA}{PATCH_EXTRA}"), body)
}
