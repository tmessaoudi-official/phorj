//! `Core.Toml`, first fragment: the imports, the public surface and the reader's two trees.
pub(crate) const VALUE: &str = r#"
import Core.String;
import Core.List;
import Core.Map;
import Core.Json;
import Core.Result;
import Core.Time.Date;
import Core.Time.Instant;
import Core.Time.OffsetDateTime;

// DEC-731: what `Toml.parse` and `Toml.render` throw. The message names the line and column (in
// characters, 1-based) where reading stopped: "line L, column C: <what>".
class TomlError implements Error {
  constructor(public string message) {}
}

// DEC-730: a TOML value. An offset date-time keeps the text it was written with (DEC-733); a local
// date-time and a local time are kept as their checked text (Phorj has no type for them yet).
enum TomlValue {
  String(string value), Int(int value), Float(float value), Bool(bool value),
  OffsetDateTime(OffsetDateTime value, string? text),
  LocalDateTime(string text), LocalDate(Date value), LocalTime(string text),
  Array(List<TomlValue> items), Table(Map<string, TomlValue> entries)
}

class Toml {
  // The root is always a `Table`, its keys in the order the text first names them.
  static function parse(string text): TomlValue throws TomlError {
    TomlReader r = TomlReader.of(text);
    return r.document()?;
  }

  // Fresh text: plain keys first, then tables under headers; the root must be a `Table`. With
  // `original`, that text again with only the differences applied (its comments, spelling and layout kept).
  static function render(TomlValue root, string? original = null): string throws TomlError {
    if (var text = original) { return TomlPatch.render(root, text)?; }
    return TomlRender.document(root)?;
  }
}

// A node of the document being read: a table (kind 0), an array of tables (kind 1, `[[...]]`, whose
// `items` are tables) or a finished value (kind 2: a scalar, an array or an inline table, all frozen).
class TomlNode {
  constructor(public mutable int kind, public mutable Map<string, TomlNode> kids, public mutable List<TomlNode> items, public TomlValue? value) {}

  static function table(): TomlNode { return new TomlNode(0, new Map<string, TomlNode>(), new List<TomlNode>(), null); }
  static function leaf(TomlValue v): TomlNode { return new TomlNode(2, new Map<string, TomlNode>(), new List<TomlNode>(), v); }

  // The table at `path`, made as needed; `null` when a value stands in the way. With `lists`, an array
  // of tables on the path stands for its last table (as a header or a key under it means).
  function nest(List<string> path, bool lists): TomlNode? {
    mutable TomlNode cur = this;
    for (string k in path) {
      if (!cur.kids.has(k)) { cur.kids = cur.kids.set(k, TomlNode.table()); }
      if (var next = cur.kids.get(k)) { cur = next; } else { return null; }
      if (lists && cur.kind == 1) { cur = cur.items[List.length(cur.items) - 1]; }
      if (cur.kind != 0) { return null; }
    }
    return cur;
  }

  // An array or an inline table: what a key path may not reach into afterwards.
  static function container(TomlValue v): bool {
    return match (v) {
      TomlValue.Array(xs) => List.length(xs) >= 0,
      TomlValue.Table(m) => m.size() >= 0,
      default => false,
    };
  }

  function toValue(): TomlValue {
    if (this.kind == 2) { return this.value ?? new TomlValue.Bool(false); }
    if (this.kind == 1) { return new TomlValue.Array(this.items.map(function(TomlNode x): TomlValue => x.toValue())); }
    mutable Map<string, TomlValue> m = new Map<string, TomlValue>();
    for (string k in this.kids.keys()) {
      if (var c = this.kids.get(k)) { m = m.set(k, c.toValue()); }
    }
    return new TomlValue.Table(m);
  }
}

// The redefinition rules, kept per key path as `tomllib` keeps them (array-of-tables indices are not
// part of the path; `[[a]]` clears what lies under `a`). `explicit`: the table was opened by a header,
// or by dotted keys in an earlier section, so neither may open it again. `frozen`: an array or an inline
// table, which nothing may extend; it covers everything beneath it.
class TomlFlag {
  constructor(public mutable Map<string, TomlFlag> nested, public mutable bool explicit, public mutable bool frozen) {}

  static function empty(): TomlFlag { return new TomlFlag(new Map<string, TomlFlag>(), false, false); }

  function isExplicit(List<string> path): bool {
    if (List.length(path) == 0) { return false; }
    mutable TomlFlag cur = this;
    for (string k in path) {
      if (var next = cur.nested.get(k)) { cur = next; } else { return false; }
    }
    return cur.explicit;
  }

  function isFrozen(List<string> path): bool {
    mutable TomlFlag cur = this;
    for (string k in path) {
      if (var next = cur.nested.get(k)) { cur = next; } else { return false; }
      if (cur.frozen) { return true; }
    }
    return false;
  }

  function mark(List<string> path, bool explicit, bool frozen): void {
    mutable TomlFlag cur = this;
    for (string k in path) {
      if (!cur.nested.has(k)) { cur.nested = cur.nested.set(k, TomlFlag.empty()); }
      if (var next = cur.nested.get(k)) { cur = next; }
    }
    if (explicit) { cur.explicit = true; }
    if (frozen) { cur.frozen = true; }
  }

  function clear(List<string> path): void {
    int n = List.length(path);
    mutable TomlFlag cur = this;
    mutable int j = 0;
    while (j < n - 1) {
      if (var next = cur.nested.get(path[j])) { cur = next; } else { return; }
      j = j + 1;
    }
    cur.nested = cur.nested.remove(path[n - 1]);
  }
}
"#;
