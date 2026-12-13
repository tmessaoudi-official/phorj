//! `Core.Toml`, sixth fragment: the statements of an original text, each with its place, for
//! `Toml.render(root, original: text)` (`docs/specs/2026-12-12-toml.md` § Render with `original:`).
pub(crate) const SCAN: &str = r##"
// A place in a document: key steps and array-of-tables steps (`nums[j]` is the index, `-1` for a key).
class TomlLoc {
  constructor(public List<string> names, public List<int> nums) {}

  static function root(): TomlLoc { return new TomlLoc(new List<string>(), new List<int>()); }
  function key(string k): TomlLoc { return new TomlLoc(List.append(this.names, k), List.append(this.nums, -1)); }
  function index(int n): TomlLoc { return new TomlLoc(List.append(this.names, ""), List.append(this.nums, n)); }
  function size(): int { return List.length(this.nums); }
  function prefix(int len): TomlLoc { return new TomlLoc(List.slice(this.names, 0, len), List.slice(this.nums, 0, len)); }

  // A map key: each step quoted or written `#n`, so no two places share one and none reads as an integer.
  function id(): string {
    mutable List<string> parts = new List<string>();
    for (mutable int j = 0; j < this.size(); j = j + 1) {
      parts = List.append(parts, if (this.nums[j] >= 0) { "#{this.nums[j]}" } else { TomlRender.quote(this.names[j]) });
    }
    return String.join(parts, ".");
  }

  // The key steps from `from` on, quoted as a key or a header writes them.
  function keys(int from): List<string> {
    mutable List<string> out = new List<string>();
    for (mutable int j = from; j < this.size(); j = j + 1) {
      if (this.nums[j] < 0) { out = List.append(out, TomlRender.key(this.names[j])); }
    }
    return out;
  }

  // The value at this place, or `null` when a step does not lead anywhere.
  function find(TomlValue root): TomlValue? {
    mutable TomlValue cur = root;
    for (mutable int j = 0; j < this.size(); j = j + 1) {
      TomlValue? none = null;
      TomlValue? next = match (cur) {
        TomlValue.Table(m) => if (this.nums[j] < 0) { m.get(this.names[j]) } else { none },
        TomlValue.Array(xs) => if (this.nums[j] >= 0 && this.nums[j] < List.length(xs)) { xs[this.nums[j]] } else { none },
        default => none,
      };
      if (var x = next) { cur = x; } else { return null; }
    }
    return cur;
  }
}

// One statement of the original: a key/value line (kind 0), a `[table]` header (1) or a `[[table]]`
// header (2). Positions are characters of the text with CRLF read as LF: `lead` starts the comment lines
// directly above it (up to a blank line), `start` its own line, `end` follows its line break; `vs`..`ve`
// is a key/value's value. `loc` is the place it names (a header's table, a key's value).
class TomlStmt {
  constructor(public int kind, public int lead, public int start, public int end, public int keys, public int vs, public int ve,
              public TomlLoc section, public TomlLoc loc, public mutable bool gone) {}
}

class TomlScan {
  // The statements of a text that `Toml.parse` has already read as `old`.
  static function statements(string text, TomlValue old): List<TomlStmt> throws TomlError {
    TomlReader r = TomlReader.of(text);
    mutable List<TomlStmt> out = new List<TomlStmt>();
    mutable int block = -1;
    mutable TomlLoc section = TomlLoc.root();
    mutable Map<string, int> counts = new Map<string, int>();
    while (r.i < r.n) {
      int start = r.i;
      r.skipWs();
      int c = r.peek();
      if (c == 10 || c == -1) {
        block = -1;
        if (c == 10) { r.i = r.i + 1; }
      } else if (c == 35) {
        if (block < 0) { block = start; }
        r.skipComment()?;
        if (r.peek() == 10) { r.i = r.i + 1; }
      } else {
        int lead = if (block >= 0) { block } else { start };
        block = -1;
        mutable int kind = 0;
        mutable int keys = 0;
        mutable int vs = 0;
        mutable int ve = 0;
        mutable TomlLoc loc = section;
        if (c == 91) {
          bool aot = r.at(r.i + 1) == 91;
          kind = if (aot) { 2 } else { 1 };
          r.i = r.i + kind;
          r.skipWs();
          List<string> k = r.key()?;
          r.i = r.i + kind;
          loc = TomlScan.header(k, aot, old, counts);
          if (aot) {
            string arr = loc.prefix(loc.size() - 1).id();
            counts = counts.set(arr, (counts.get(arr) ?? 0) + 1);
          }
          section = loc;
        } else {
          List<string> k = r.key()?;
          keys = List.length(k);
          r.i = r.i + 1;
          r.skipWs();
          vs = r.i;
          discard r.value(0)?;
          ve = r.i;
          for (string part in k) { loc = loc.key(part); }
        }
        r.skipWs();
        r.skipComment()?;
        if (r.peek() == 10) { r.i = r.i + 1; }
        out = List.append(out, new TomlStmt(kind, lead, start, r.i, keys, vs, ve, section, loc, false));
      }
    }
    return out;
  }

  // A header's place: an array of tables on the way stands for its latest table; the last step of a
  // `[[...]]` header is the table it adds (its index is the count read so far under that very parent).
  static function header(List<string> k, bool aot, TomlValue old, Map<string, int> counts): TomlLoc {
    mutable TomlLoc loc = TomlLoc.root();
    int m = List.length(k);
    for (mutable int j = 0; j < m; j = j + 1) {
      loc = loc.key(k[j]);
      bool list = match (loc.find(old) ?? new TomlValue.Bool(false)) {
        TomlValue.Array(xs) => List.length(xs) >= 0,
        default => false,
      };
      if (list) {
        int seen = counts.get(loc.id()) ?? 0;
        loc = loc.index(if (aot && j == m - 1) { seen } else { seen - 1 });
      }
    }
    return loc;
  }
}
"##;
