//! `Core.Toml`, second fragment: the reader's cursor, statements, headers, keys, arrays and inline
//! tables. The rules follow `tomllib` (CPython), which reads the ported application's file.
pub(crate) const READER: &str = r#"
// A cursor over the text, read once as characters and as codepoints (indexing a `List` is O(1) on
// every leg). CRLF is read as LF, as `tomllib` does; a bare CR is then an illegal character.
class TomlReader {
  constructor(
    public List<string> ch,
    public List<int> cp,
    public int n,
    public mutable int i,
    public TomlNode root,
    public TomlFlag flags,
    public mutable List<string> header,
    public mutable List<List<string>> pending
  ) {}

  static function of(string text): TomlReader {
    string t = String.replace(text, "\r\n", "\n");
    List<string> ch = String.characters(t);
    return new TomlReader(ch, String.codepoints(t), List.length(ch), 0, TomlNode.table(), TomlFlag.empty(), new List<string>(), new List<List<string>>());
  }

  function peek(): int { return if (this.i < this.n) { this.cp[this.i] } else { -1 }; }
  function at(int k): int { return if (k >= 0 && k < this.n) { this.cp[k] } else { -1 }; }
  function text(int a, int b): string { return String.join(List.slice(this.ch, a, b - a), ""); }

  function fail(string what): TomlError {
    mutable int line = 1;
    mutable int col = 1;
    mutable int k = 0;
    while (k < this.i && k < this.n) {
      if (this.cp[k] == 10) { line = line + 1; col = 1; } else { col = col + 1; }
      k = k + 1;
    }
    return new TomlError("line {line}, column {col}: {what}");
  }

  // TOML forbids every control character but tab (and, in multi-line strings, LF).
  static function control(int c): bool { return (c >= 0 && c < 32 && c != 9) || c == 127; }
  static function bare(int c): bool {
    return (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || (c >= 48 && c <= 57) || c == 95 || c == 45;
  }
  static function digit(int c): bool { return c >= 48 && c <= 57; }

  function skipWs(): void { while (this.peek() == 32 || this.peek() == 9) { this.i = this.i + 1; } }
  function skipWsNl(): void { while (this.peek() == 32 || this.peek() == 9 || this.peek() == 10) { this.i = this.i + 1; } }

  function skipComment(): void throws TomlError {
    if (this.peek() != 35) { return; }
    this.i = this.i + 1;
    while (this.i < this.n && this.cp[this.i] != 10) {
      if (TomlReader.control(this.cp[this.i])) { throw this.fail("illegal character in a comment"); }
      this.i = this.i + 1;
    }
  }

  function skipArrayWs(): void throws TomlError {
    mutable int before = -1;
    while (before != this.i) {
      before = this.i;
      this.skipWsNl();
      this.skipComment()?;
    }
  }

  // The statement loop: a key/value pair, a header, a comment or a blank line, each ended by a newline.
  function document(): TomlValue throws TomlError {
    while (this.i < this.n) {
      this.skipWs();
      int c = this.peek();
      if (c == 10) {
        this.i = this.i + 1;
      } else {
        if (TomlReader.bare(c) || c == 34 || c == 39) {
          this.keyValue()?;
          this.skipWs();
        } else if (c == 91) {
          for (List<string> p in this.pending) { this.flags.mark(p, true, false); }
          this.pending = new List<List<string>>();
          if (this.at(this.i + 1) == 91) { this.header = this.arrayHeader()?; } else { this.header = this.tableHeader()?; }
          this.skipWs();
        } else if (c != 35 && c != -1) {
          throw this.fail("invalid statement");
        }
        this.skipComment()?;
        int e = this.peek();
        if (e != -1 && e != 10) { throw this.fail("expected a newline or the end of the document after a statement"); }
        if (e == 10) { this.i = this.i + 1; }
      }
    }
    return this.root.toValue();
  }

  function keyValue(): void throws TomlError {
    List<string> k = this.key()?;
    int kl = List.length(k);
    if (this.peek() != 61) { throw this.fail("expected '=' after a key"); }
    this.i = this.i + 1;
    this.skipWs();
    int depth = List.length(this.header) + kl - 1;
    if (depth > 512) { throw this.fail("nesting deeper than 512"); }
    TomlValue v = this.value(depth)?;
    mutable int j = 1;
    while (j < kl) {
      List<string> cont = List.concat(this.header, List.slice(k, 0, j));
      if (this.flags.isExplicit(cont)) { throw this.fail("cannot add keys to a table defined elsewhere"); }
      this.pending = List.append(this.pending, cont);
      j = j + 1;
    }
    List<string> parent = List.concat(this.header, List.slice(k, 0, kl - 1));
    if (this.flags.isFrozen(parent)) { throw this.fail("cannot extend an array or an inline table"); }
    string stem = k[kl - 1];
    if (var nest = this.root.nest(parent, true)) {
      if (nest.kids.has(stem)) { throw this.fail("cannot overwrite a value"); }
      if (TomlNode.container(v)) { this.flags.mark(List.concat(this.header, k), false, true); }
      nest.kids = nest.kids.set(stem, TomlNode.leaf(v));
    } else {
      throw this.fail("cannot overwrite a value");
    }
  }


  function tableHeader(): List<string> throws TomlError {
    this.i = this.i + 1;
    this.skipWs();
    List<string> k = this.key()?;
    if (List.length(k) > 512) { throw this.fail("nesting deeper than 512"); }
    if (this.flags.isExplicit(k) || this.flags.isFrozen(k)) { throw this.fail("cannot define a table twice"); }
    this.flags.mark(k, true, false);
    if (var t = this.root.nest(k, true)) { t.kind = 0; } else { throw this.fail("cannot overwrite a value"); }
    if (this.peek() != 93) { throw this.fail("expected ']' at the end of a table header"); }
    this.i = this.i + 1;
    return k;
  }

  function arrayHeader(): List<string> throws TomlError {
    this.i = this.i + 2;
    this.skipWs();
    List<string> k = this.key()?;
    int kl = List.length(k);
    if (kl > 512) { throw this.fail("nesting deeper than 512"); }
    if (this.flags.isFrozen(k)) { throw this.fail("cannot extend an array or an inline table"); }
    this.flags.clear(k);
    this.flags.mark(k, true, false);
    string stem = k[kl - 1];
    if (var p = this.root.nest(List.slice(k, 0, kl - 1), true)) {
      if (var existing = p.kids.get(stem)) {
        if (existing.kind != 1) { throw this.fail("cannot overwrite a value"); }
        existing.items = List.append(existing.items, TomlNode.table());
      } else {
        mutable List<TomlNode> first = new List<TomlNode>();
        first = List.append(first, TomlNode.table());
        p.kids = p.kids.set(stem, new TomlNode(1, new Map<string, TomlNode>(), first, null));
      }
    } else {
      throw this.fail("cannot overwrite a value");
    }
    if (this.peek() != 93 || this.at(this.i + 1) != 93) { throw this.fail("expected ']]' at the end of an array-of-tables header"); }
    this.i = this.i + 2;
    return k;
  }

  // A key: parts joined by dots, with optional whitespace around each dot.
  function key(): List<string> throws TomlError {
    mutable List<string> parts = new List<string>();
    parts = List.append(parts, this.keyPart()?);
    this.skipWs();
    while (this.peek() == 46) {
      this.i = this.i + 1;
      this.skipWs();
      parts = List.append(parts, this.keyPart()?);
      this.skipWs();
    }
    return parts;
  }

  function keyPart(): string throws TomlError {
    int c = this.peek();
    if (TomlReader.bare(c)) {
      int a = this.i;
      while (TomlReader.bare(this.peek())) { this.i = this.i + 1; }
      return this.text(a, this.i);
    }
    if (c == 39) { return TomlText.literal(this)?; }
    if (c == 34) {
      this.i = this.i + 1;
      return TomlText.basic(this, false)?;
    }
    throw this.fail("invalid character at the start of a key");
  }

  // A value whose container sits `depth` levels below the root.
  function value(int depth): TomlValue throws TomlError {
    int c = this.peek();
    if (c == 34) {
      if (this.at(this.i + 1) == 34 && this.at(this.i + 2) == 34) { return new TomlValue.String(TomlText.multiline(this, false)?); }
      this.i = this.i + 1;
      return new TomlValue.String(TomlText.basic(this, false)?);
    }
    if (c == 39) {
      if (this.at(this.i + 1) == 39 && this.at(this.i + 2) == 39) { return new TomlValue.String(TomlText.multiline(this, true)?); }
      return new TomlValue.String(TomlText.literal(this)?);
    }
    if (TomlText.word(this, "true")) {
      this.i = this.i + 4;
      return new TomlValue.Bool(true);
    }
    if (TomlText.word(this, "false")) {
      this.i = this.i + 5;
      return new TomlValue.Bool(false);
    }
    if (c == 91) { return this.array(depth + 1)?; }
    if (c == 123) { return this.inline(depth + 1)?; }
    TomlValue? stamp = TomlScalar.dateTime(this)?;
    if (var s = stamp) { return s; }
    if (var t = TomlScalar.localTime(this)) { return t; }
    TomlValue? num = TomlScalar.number(this)?;
    if (var x = num) { return x; }
    if (var f = TomlScalar.special(this)) { return f; }
    throw this.fail("invalid value");
  }


  function array(int depth): TomlValue throws TomlError {
    if (depth > 512) { throw this.fail("nesting deeper than 512"); }
    this.i = this.i + 1;
    mutable List<TomlValue> xs = new List<TomlValue>();
    this.skipArrayWs()?;
    if (this.peek() == 93) {
      this.i = this.i + 1;
      return new TomlValue.Array(xs);
    }
    while (this.i <= this.n) {
      xs = List.append(xs, this.value(depth)?);
      this.skipArrayWs()?;
      int c = this.peek();
      if (c == 93) {
        this.i = this.i + 1;
        return new TomlValue.Array(xs);
      }
      if (c != 44) { throw this.fail("unclosed array"); }
      this.i = this.i + 1;
      this.skipArrayWs()?;
      if (this.peek() == 93) {
        this.i = this.i + 1;
        return new TomlValue.Array(xs);
      }
    }
    throw this.fail("unclosed array");
  }

  // An inline table: one line, no trailing comma, frozen once read. Its keys follow the same rules as
  // a document's, inside the braces.
  function inline(int depth): TomlValue throws TomlError {
    if (depth > 512) { throw this.fail("nesting deeper than 512"); }
    this.i = this.i + 1;
    TomlNode root = TomlNode.table();
    TomlFlag flags = TomlFlag.empty();
    this.skipWs();
    if (this.peek() == 125) {
      this.i = this.i + 1;
      return root.toValue();
    }
    while (this.i <= this.n) {
      List<string> k = this.key()?;
      int kl = List.length(k);
      if (this.peek() != 61) { throw this.fail("expected '=' after a key"); }
      this.i = this.i + 1;
      this.skipWs();
      if (depth + kl - 1 > 512) { throw this.fail("nesting deeper than 512"); }
      TomlValue v = this.value(depth + kl - 1)?;
      if (flags.isFrozen(k)) { throw this.fail("cannot extend an array or an inline table"); }
      string stem = k[kl - 1];
      if (var nest = root.nest(List.slice(k, 0, kl - 1), false)) {
        if (nest.kids.has(stem)) { throw this.fail("duplicate key in an inline table"); }
        nest.kids = nest.kids.set(stem, TomlNode.leaf(v));
      } else {
        throw this.fail("cannot overwrite a value");
      }
      this.skipWs();
      int c = this.peek();
      if (c == 125) {
        this.i = this.i + 1;
        return root.toValue();
      }
      if (c != 44) { throw this.fail("unclosed inline table"); }
      if (TomlNode.container(v)) { flags.mark(k, false, true); }
      this.i = this.i + 1;
      this.skipWs();
    }
    throw this.fail("unclosed inline table");
  }
}
"#;
