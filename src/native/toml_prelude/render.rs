//! `Core.Toml`, fifth fragment: `Toml.render(root)`, fresh text (`docs/specs/2026-12-12-toml.md` § Render).
pub(crate) const RENDER: &str = r#"
// Writes a value as TOML text. Every text it copies into the output (a date-time's) is read back
// with the parser's own readers first, so a value can never inject TOML; keys and strings are
// always quoted or escaped.
class TomlRender {
  static function document(TomlValue root): string throws TomlError {
    if (var m = TomlRender.tableOf(root)) {
      List<string> lines = TomlRender.table(m, new List<string>(), 0, false)?;
      if (List.length(lines) == 0) { return ""; }
      List<string> body = if (lines[0] == "") { List.slice(lines, 1, List.length(lines) - 1) } else { lines };
      return String.join(body, "\n") + "\n";
    }
    throw new TomlError("render: the root must be a table");
  }

  static function fail(string what, List<string> path): TomlError {
    return new TomlError("render: " + what + ", at key " + String.join(path, "."));
  }

  static function tableOf(TomlValue v): Map<string, TomlValue>? {
    Map<string, TomlValue>? none = null;
    return match (v) {
      TomlValue.Table(m) => m,
      default => none,
    };
  }

  // The tables of a non-empty array that holds only tables: an array of tables.
  static function tablesOf(TomlValue v): List<Map<string, TomlValue>>? {
    List<Map<string, TomlValue>>? none = null;
    return match (v) {
      TomlValue.Array(xs) => TomlRender.allTables(xs),
      default => none,
    };
  }

  static function allTables(List<TomlValue> xs): List<Map<string, TomlValue>>? {
    if (List.length(xs) == 0) { return null; }
    mutable List<Map<string, TomlValue>> out = new List<Map<string, TomlValue>>();
    for (TomlValue x in xs) {
      if (var m = TomlRender.tableOf(x)) { out = List.append(out, m); } else { return null; }
    }
    return out;
  }

  // A table's lines: its plain keys, then its tables and arrays of tables, each under its header.
  // A table with only tables under it needs no header of its own (theirs create it).
  static function table(Map<string, TomlValue> m, List<string> path, int level, bool aot): List<string> throws TomlError {
    if (level > 512) { throw TomlRender.fail("nesting deeper than 512", path); }
    mutable List<string> plain = new List<string>();
    mutable List<string> subs = new List<string>();
    for (string k in m.keys()) {
      TomlValue v = m.get(k) ?? new TomlValue.Bool(false);
      List<string> kp = List.append(path, TomlRender.key(k));
      if (var t = TomlRender.tableOf(v)) {
        subs = List.concat(subs, TomlRender.table(t, kp, level + 1, false)?);
      } else if (var ts = TomlRender.tablesOf(v)) {
        if (level + 1 > 512) { throw TomlRender.fail("nesting deeper than 512", kp); }
        for (Map<string, TomlValue> each in ts) {
          subs = List.concat(subs, TomlRender.table(each, kp, level + 2, true)?);
        }
      } else {
        plain = List.append(plain, TomlRender.key(k) + " = " + TomlRender.inline(v, kp, level + 1)?);
      }
    }
    if (level == 0) { return List.concat(plain, subs); }
    string name = String.join(path, ".");
    if (aot) { return List.concat(List.concat(["", "[[" + name + "]]"], plain), subs); }
    if (List.length(plain) == 0 && List.length(subs) > 0) { return subs; }
    return List.concat(List.concat(["", "[" + name + "]"], plain), subs);
  }

  static function inline(TomlValue v, List<string> path, int level): string throws TomlError {
    return match (v) {
      TomlValue.String(s) => TomlRender.quote(s),
      TomlValue.Int(i) => "{i}",
      TomlValue.Float(f) => TomlRender.float(f),
      TomlValue.Bool(b) => if (b) { "true" } else { "false" },
      TomlValue.OffsetDateTime(o, t) => TomlRender.offset(o, t, path)?,
      TomlValue.LocalDateTime(t) => TomlRender.check(t, 1, path)?,
      TomlValue.LocalDate(d) => TomlRender.check(d.toString(), 2, path)?,
      TomlValue.LocalTime(t) => TomlRender.check(t, 3, path)?,
      TomlValue.Array(xs) => TomlRender.array(xs, path, level)?,
      TomlValue.Table(m) => TomlRender.inlineTable(m, path, level)?,
    };
  }

  static function array(List<TomlValue> xs, List<string> path, int level): string throws TomlError {
    if (level > 512) { throw TomlRender.fail("nesting deeper than 512", path); }
    mutable List<string> parts = new List<string>();
    for (TomlValue x in xs) {
      parts = List.append(parts, TomlRender.inline(x, path, level + 1)?);
    }
    return "[" + String.join(parts, ", ") + "]";
  }

  static function inlineTable(Map<string, TomlValue> m, List<string> path, int level): string throws TomlError {
    if (level > 512) { throw TomlRender.fail("nesting deeper than 512", path); }
    if (m.size() == 0) { return "\{\}"; }
    mutable List<string> parts = new List<string>();
    for (string k in m.keys()) {
      TomlValue v = m.get(k) ?? new TomlValue.Bool(false);
      parts = List.append(parts, TomlRender.key(k) + " = " + TomlRender.inline(v, List.append(path, TomlRender.key(k)), level + 1)?);
    }
    return "\{ " + String.join(parts, ", ") + " \}";
  }

  // Bare when every character is a letter, a digit, `_` or `-`; else basic-quoted.
  static function key(string k): string {
    List<int> cp = String.codepoints(k);
    mutable bool bare = List.length(cp) > 0;
    for (int c in cp) {
      if (!TomlReader.bare(c)) { bare = false; }
    }
    return if (bare) { k } else { TomlRender.quote(k) };
  }

  static function quote(string s): string {
    List<string> ch = String.characters(s);
    List<int> cp = String.codepoints(s);
    mutable List<string> out = new List<string>();
    for (mutable int i = 0; i < List.length(cp); i = i + 1) {
      int c = cp[i];
      string piece = match (c) {
        8 => "\\b",
        9 => "\\t",
        10 => "\\n",
        12 => "\\f",
        13 => "\\r",
        34 => "\\\"",
        92 => "\\\\",
        default => if (c < 32 || c == 127) { "\\u" + TomlText.hex4(c) } else { ch[i] },
      };
      out = List.append(out, piece);
    }
    return "\"" + String.join(out, "") + "\"";
  }

  // As Python's `repr`: the shortest digits that read back, in fixed notation when the decimal
  // exponent is in -4..15, else as `d.ddde±XX`; always with a `.` or an exponent.
  static function float(float f): string {
    if (f != f) { return "nan"; }
    if (f > 1.7976931348623157e308) { return "inf"; }
    if (f < -1.7976931348623157e308) { return "-inf"; }
    string fixed = "{f}";
    string body = String.removePrefix(fixed, "-");
    string sign = if (body == fixed) { "" } else { "-" };
    List<string> ch = String.characters(body);
    int n = List.length(ch);
    mutable int dot = n;
    for (mutable int i = 0; i < n; i = i + 1) {
      if (ch[i] == ".") { dot = i; }
    }
    List<string> all = if (dot == n) { ch } else { List.concat(List.slice(ch, 0, dot), List.slice(ch, dot + 1, n - dot - 1)) };
    mutable int lead = 0;
    while (lead < List.length(all) && all[lead] == "0") { lead = lead + 1; }
    mutable int end = List.length(all);
    while (end > lead && all[end - 1] == "0") { end = end - 1; }
    if (end == lead) { return sign + "0.0"; }
    List<string> digits = List.slice(all, lead, end - lead);
    int count = List.length(digits);
    int point = dot - lead;
    int exp = point - 1;
    if (exp < -4 || exp >= 16) {
      string rest = if (count > 1) { "." + String.join(List.slice(digits, 1, count - 1), "") } else { "" };
      int mag = if (exp < 0) { 0 - exp } else { exp };
      string es = if (mag < 10) { "0{mag}" } else { "{mag}" };
      return sign + digits[0] + rest + "e" + (if (exp < 0) { "-" } else { "+" }) + es;
    }
    string ds = String.join(digits, "");
    if (point <= 0) { return sign + "0." + String.repeat("0", 0 - point) + ds; }
    if (point >= count) { return sign + ds + String.repeat("0", point - count) + ".0"; }
    return sign + String.join(List.slice(digits, 0, point), "") + "." + String.join(List.slice(digits, point, count - point), "");
  }

  // Its own text when that still reads as the same instant and offset, else a text built from the value.
  static function offset(OffsetDateTime o, string? text, List<string> path): string throws TomlError {
    if (var t = text) {
      if (TomlRender.denotes(t, o)) { return t; }
    }
    if (o.offset().toMilliseconds() % 60000 != 0) { throw TomlRender.fail("an offset with seconds has no TOML form", path); }
    string iso = o.toIso();
    int ms = ((o.toInstant().epochMilliseconds() % 1000) + 1000) % 1000;
    List<string> ch = String.characters(iso);
    int n = List.length(ch);
    string frac = if (ms < 10) { ".00{ms}" } else { if (ms < 100) { ".0{ms}" } else { ".{ms}" } };
    string built = if (ms == 0 || n < 19) { iso } else {
      String.join(List.slice(ch, 0, 19), "") + frac + String.join(List.slice(ch, 19, n - 19), "")
    };
    if (TomlRender.denotes(built, o)) { return built; }
    throw TomlRender.fail("an offset date-time outside TOML's range", path);
  }

  static function denotes(string t, OffsetDateTime o): bool {
    TomlReader r = TomlReader.of(t);
    try {
      TomlValue? v = TomlScalar.dateTime(r);
      if (var x = v) {
        bool atSame = match (x) {
          TomlValue.OffsetDateTime(p, _) => p.toInstant().epochMilliseconds() == o.toInstant().epochMilliseconds()
            && p.offset().toMilliseconds() == o.offset().toMilliseconds(),
          default => false,
        };
        return atSame && r.i == r.n;
      }
      return false;
    } catch (TomlError e) {
      return false;
    }
  }

  // A local date-time (1), local date (2) or local time (3) text, when it is exactly that kind's TOML form.
  static function check(string t, int kind, List<string> path): string throws TomlError {
    if (TomlRender.reads(t, kind)) { return t; }
    string what = if (kind == 1) { "local date-time" } else { if (kind == 2) { "local date" } else { "local time" } };
    throw TomlRender.fail("not a TOML " + what, path);
  }

  static function reads(string t, int kind): bool {
    TomlReader r = TomlReader.of(t);
    try {
      TomlValue? v = if (kind == 3) { TomlScalar.localTime(r) } else { TomlScalar.dateTime(r) };
      if (var x = v) {
        int got = match (x) {
          TomlValue.LocalDateTime(_) => 1,
          TomlValue.LocalDate(_) => 2,
          TomlValue.LocalTime(_) => 3,
          default => 0,
        };
        return got == kind && r.i == r.n;
      }
      return false;
    } catch (TomlError e) {
      return false;
    }
  }
}
"#;
