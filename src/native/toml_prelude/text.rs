//! `Core.Toml`, third fragment: strings (basic, literal and their multi-line forms) and their escapes.
pub(crate) const TEXT: &str = r#"
class TomlText {
  // Whether the text at the cursor spells `w`.
  static function word(TomlReader r, string w): bool {
    List<int> c = String.codepoints(w);
    mutable int j = 0;
    while (j < List.length(c)) {
      if (r.at(r.i + j) != c[j]) { return false; }
      j = j + 1;
    }
    return true;
  }

  // A basic string from just after its opening quote; `multi` reads up to `"""`.
  static function basic(TomlReader r, bool multi): string throws TomlError {
    mutable List<string> out = new List<string>();
    mutable int start = r.i;
    while (r.i < r.n) {
      int c = r.cp[r.i];
      if (c == 34) {
        if (!multi) {
          out = List.append(out, r.text(start, r.i));
          r.i = r.i + 1;
          return String.join(out, "");
        }
        if (r.at(r.i + 1) == 34 && r.at(r.i + 2) == 34) {
          out = List.append(out, r.text(start, r.i));
          r.i = r.i + 3;
          return String.join(out, "");
        }
        r.i = r.i + 1;
      } else if (c == 92) {
        out = List.append(out, r.text(start, r.i));
        out = List.append(out, TomlText.escape(r, multi)?);
        start = r.i;
      } else {
        if (TomlReader.control(c) && !(multi && c == 10)) { throw r.fail("illegal character in a string"); }
        r.i = r.i + 1;
      }
    }
    throw r.fail("unterminated string");
  }

  static function escape(TomlReader r, bool multi): string throws TomlError {
    int e = r.at(r.i + 1);
    if (multi && (e == 32 || e == 9 || e == 10)) {
      r.i = r.i + 2;
      if (e != 10) {
        r.skipWs();
        if (r.i >= r.n) { return ""; }
        if (r.cp[r.i] != 10) { throw r.fail("a line-ending backslash must end its line"); }
        r.i = r.i + 1;
      }
      r.skipWsNl();
      return "";
    }
    r.i = r.i + 2;
    if (e == 98) { return "\u{8}"; }
    if (e == 116) { return "\t"; }
    if (e == 110) { return "\n"; }
    if (e == 102) { return "\u{c}"; }
    if (e == 114) { return "\r"; }
    if (e == 34) { return "\""; }
    if (e == 92) { return "\\"; }
    if (e == 117) { return TomlText.unicode(r, 4)?; }
    if (e == 85) { return TomlText.unicode(r, 8)?; }
    r.i = r.i - 2;
    throw r.fail("invalid escape in a string");
  }

  static function unicode(TomlReader r, int k): string throws TomlError {
    mutable int v = 0;
    mutable int j = 0;
    while (j < k) {
      int d = TomlText.hex(r.at(r.i + j));
      if (d < 0) {
        r.i = r.i - 2;
        throw r.fail("invalid unicode escape");
      }
      v = v * 16 + d;
      j = j + 1;
    }
    if (v > 1114111 || (v >= 55296 && v <= 57343)) {
      r.i = r.i - 2;
      throw r.fail("an escape must name a Unicode scalar value");
    }
    r.i = r.i + k;
    return TomlText.char(v);
  }

  static function hex(int c): int {
    if (c >= 48 && c <= 57) { return c - 48; }
    if (c >= 65 && c <= 70) { return c - 55; }
    if (c >= 97 && c <= 102) { return c - 87; }
    return -1;
  }

  // The character with codepoint `v`, through the JSON reader (`\uXXXX`, a surrogate pair above U+FFFF).
  static function char(int v): string {
    string esc = if (v < 65536) { "\\u" + TomlText.hex4(v) } else {
      "\\u" + TomlText.hex4(55296 + (v - 65536) / 1024) + "\\u" + TomlText.hex4(56320 + (v - 65536) % 1024)
    };
    if (var j = Json.parse("\"" + esc + "\"")) {
      return match (j) { Json.String(s) => s, default => "" };
    }
    return "";
  }

  static function hex4(int v): string {
    List<string> h = String.characters("0123456789abcdef");
    return h[(v / 4096) % 16] + h[(v / 256) % 16] + h[(v / 16) % 16] + h[v % 16];
  }

  // A literal string from its opening quote: no escapes, one line.
  static function literal(TomlReader r): string throws TomlError {
    r.i = r.i + 1;
    int a = r.i;
    while (r.i < r.n) {
      int c = r.cp[r.i];
      if (c == 39) {
        string s = r.text(a, r.i);
        r.i = r.i + 1;
        return s;
      }
      if (TomlReader.control(c)) { throw r.fail("illegal character in a string"); }
      r.i = r.i + 1;
    }
    throw r.fail("unterminated string");
  }

  // A multi-line string from its opening delimiter. A newline right after the delimiter is dropped;
  // up to two quotes may stand just before the closing delimiter.
  static function multiline(TomlReader r, bool lit): string throws TomlError {
    r.i = r.i + 3;
    if (r.peek() == 10) { r.i = r.i + 1; }
    int q = if (lit) { 39 } else { 34 };
    string d = if (lit) { "'" } else { "\"" };
    mutable string s = "";
    if (lit) {
      int a = r.i;
      mutable bool closed = false;
      while (!closed) {
        if (r.i >= r.n) { throw r.fail("unterminated string"); }
        int c = r.cp[r.i];
        if (c == 39 && r.at(r.i + 1) == 39 && r.at(r.i + 2) == 39) {
          closed = true;
        } else {
          if (TomlReader.control(c) && c != 10) { throw r.fail("illegal character in a string"); }
          r.i = r.i + 1;
        }
      }
      s = r.text(a, r.i);
      r.i = r.i + 3;
    } else {
      s = TomlText.basic(r, true)?;
    }
    if (r.peek() != q) { return s; }
    r.i = r.i + 1;
    if (r.peek() != q) { return s + d; }
    r.i = r.i + 1;
    return s + d + d;
  }
}
"#;
