//! `Core.Toml`, seventh fragment: `Toml.render(root, original: text)`, the original text with only the
//! differences applied (`docs/specs/2026-12-12-toml.md` § Render with `original:`).
pub(crate) const PATCH: &str = r#"
// A change to the original: the characters `start`..`end` (CRLF read as LF) become `text`. At one
// place, new key lines (`rank` 0) go before new sections (1), and both before a removal or rewrite (2).
class TomlEdit {
  constructor(public int start, public int end, public string text, public int rank, public int seq) {}
}

// The state of one patch: the statements, the changes decided so far, and where the text still
// holds each place once the removals are made.
class TomlSplice {
  constructor(
    public TomlValue root,
    public TomlValue old,
    public List<TomlStmt> stmts,
    public int n,
    public string nl,
    public mutable List<TomlEdit> edits,
    public mutable Map<string, bool> live,
    public mutable Map<string, bool> frozen,
    public mutable Map<string, int> anchor,
    public mutable Map<string, int> dotted,
    public mutable Map<string, int> dottedFrom,
    public mutable Map<string, int> under,
    public mutable int rootLast,
    public mutable int firstLead
  ) {}

  function put(int a, int b, string text, int rank): void {
    this.edits = List.append(this.edits, new TomlEdit(a, b, text, rank, List.length(this.edits)));
  }

  // New lines at `at` (a line start): key lines (`rank` 0) or sections (1). A leading blank line is
  // dropped at the very start of the text.
  function insert(int at, List<string> lines, int rank): void {
    List<string> ls = if (at == 0 && List.length(lines) > 0 && lines[0] == "") { List.slice(lines, 1, List.length(lines) - 1) } else { lines };
    if (List.length(ls) > 0) { this.put(at, at, String.join(ls, this.nl) + this.nl, rank); }
  }

  // Each statement kept, rewritten in place, or removed with the comment lines directly above it; a
  // removed header takes its section, up to the next header's comment lines.
  function decide(): void throws TomlError {
    mutable bool dead = false;
    int count = List.length(this.stmts);
    for (mutable int j = 0; j < count; j = j + 1) {
      TomlStmt st = this.stmts[j];
      if (st.kind > 0) {
        dead = !this.headerLives(st);
        if (dead) {
          st.gone = true;
          this.put(st.lead, this.nextLead(j), "", 2);
        }
      } else if (dead) {
        st.gone = true;
      } else {
        TomlValue? nv = st.loc.find(this.root);
        TomlValue? ov = st.loc.find(this.old);
        if (var x = nv) {
          if (var o = ov) {
            if (TomlPatch.isTable(o) != TomlPatch.isTable(x)) {
              st.gone = true;
              this.put(st.lead, st.end, "", 2);
            } else if (!TomlPatch.same(o, x, true)) {
              this.put(st.vs, st.ve, TomlRender.inline(x, st.loc.keys(0), st.loc.size())?, 2);
            }
          }
        } else {
          st.gone = true;
          this.put(st.lead, st.end, "", 2);
        }
      }
    }
  }

  function headerLives(TomlStmt st): bool {
    if (!TomlPatch.isTable(st.loc.find(this.root) ?? new TomlValue.Bool(false))) { return false; }
    if (st.kind == 1) { return true; }
    return TomlPatch.isAot(st.loc.prefix(st.loc.size() - 1).find(this.root) ?? new TomlValue.Bool(false));
  }

  function nextLead(int j): int {
    for (mutable int k = j + 1; k < List.length(this.stmts); k = k + 1) {
      if (this.stmts[k].kind > 0) { return this.stmts[k].lead; }
    }
    return this.n;
  }

  // Where the kept statements leave each place: which places still exist, which are written inline (a
  // key's value, rewritten whole), and the line after which a new key or table of each one goes.
  function mark(): void {
    for (TomlStmt st in this.stmts) {
      if (st.kind > 0 && this.firstLead < 0) { this.firstLead = st.lead; }
      if (!st.gone) {
        for (mutable int len = 1; len <= st.loc.size(); len = len + 1) {
          TomlLoc p = st.loc.prefix(len);
          this.live = this.live.set(p.id(), true);
          if (p.nums[len - 1] >= 0) { this.under = this.under.set(p.id(), st.end); }
        }
        if (st.kind > 0) {
          this.anchor = this.anchor.set(st.loc.id(), st.end);
        } else {
          this.frozen = this.frozen.set(st.loc.id(), true);
          string sid = st.section.id();
          if (st.section.size() == 0) { this.rootLast = st.end; }
          if (this.anchor.has(sid)) { this.anchor = this.anchor.set(sid, st.end); }
          for (mutable int d = 1; d < st.keys; d = d + 1) {
            string tid = st.loc.prefix(st.section.size() + d).id();
            this.dotted = this.dotted.set(tid, st.end);
            this.dottedFrom = this.dottedFrom.set(tid, st.section.size());
          }
        }
      }
    }
  }

  // The original with the changes applied, in order; a change inside a removed span is dropped.
  function assemble(List<string> och, List<int> pos): string {
    List<TomlEdit> sorted = List.sortWith(this.edits, function(TomlEdit a, TomlEdit b): int => TomlPatch.order(a, b));
    mutable List<string> out = new List<string>();
    mutable int cur = 0;
    for (TomlEdit e in sorted) {
      if (e.start >= cur) {
        out = List.append(out, String.join(List.slice(och, pos[cur], pos[e.start] - pos[cur]), ""));
        out = List.append(out, e.text);
        cur = e.end;
      }
    }
    out = List.append(out, String.join(List.slice(och, pos[cur], pos[this.n] - pos[cur]), ""));
    return String.join(out, "");
  }
}

class TomlPatch {
  static function render(TomlValue root, string original): string throws TomlError {
    if (!TomlPatch.isTable(root)) { throw new TomlError("render: the root must be a table"); }
    TomlValue old = TomlPatch.read(original)?;
    if (TomlPatch.same(old, root, true)) { return original; }
    string out = TomlPatch.splice(root, old, original)?;
    // A text that does not read back as `root` is never returned: the whole document is written fresh.
    try {
      if (TomlPatch.same(Toml.parse(out)?, root, false)) { return out; }
    } catch (TomlError e) {
      discard e.message;
    }
    return TomlRender.document(root)?;
  }

  static function read(string original): TomlValue throws TomlError {
    try {
      return Toml.parse(original)?;
    } catch (TomlError e) {
      throw new TomlError("render: the original is not TOML: " + e.message);
    }
  }

  // The text, worked on with a final line break (taken off again when the original has none), its
  // characters mapped back from the reader's CRLF-as-LF positions so every line break survives.
  static function splice(TomlValue root, TomlValue old, string original): string throws TomlError {
    List<string> raw = String.characters(original);
    int rawLen = List.length(raw);
    string nl = TomlPatch.lineBreak(raw);
    bool unended = rawLen > 0 && raw[rawLen - 1] != "\n";
    string src = if (unended) { original + nl } else { original };
    List<string> och = String.characters(src);
    List<int> pos = TomlPatch.places(och);
    List<TomlStmt> stmts = TomlScan.statements(src, old)?;
    TomlSplice s = new TomlSplice(root, old, stmts, List.length(pos) - 1, nl, new List<TomlEdit>(), new Map<string, bool>(),
      new Map<string, bool>(), new Map<string, int>(), new Map<string, int>(), new Map<string, int>(), new Map<string, int>(), -1, -1);
    s.decide()?;
    s.mark();
    if (var m = TomlRender.tableOf(root)) { TomlGrow.table(s, TomlLoc.root(), m)?; }
    string out = s.assemble(och, pos);
    if (!unended) { return out; }
    string cut = String.removeSuffix(out, "\r\n");
    return if (cut != out) { cut } else { String.removeSuffix(out, "\n") };
  }

  // The line break the first line ends with (LF when there is none).
  static function lineBreak(List<string> raw): string {
    for (mutable int i = 0; i < List.length(raw); i = i + 1) {
      if (raw[i] == "\n") { return if (i > 0 && raw[i - 1] == "\r") { "\r\n" } else { "\n" }; }
    }
    return "\n";
  }

  // For each character the reader sees (CRLF read as one LF), where it starts in the text; then the length.
  static function places(List<string> och): List<int> {
    mutable List<int> pos = new List<int>();
    int m = List.length(och);
    mutable int i = 0;
    while (i < m) {
      pos = List.append(pos, i);
      i = i + (if (och[i] == "\r" && i + 1 < m && och[i + 1] == "\n") { 2 } else { 1 });
    }
    return List.append(pos, m);
  }

  // By place, then by rank, then in the order they were made.
  static function order(TomlEdit a, TomlEdit b): int {
    if (a.start != b.start) { return a.start - b.start; }
    if (a.rank != b.rank) { return a.rank - b.rank; }
    return a.seq - b.seq;
  }

  static function isTable(TomlValue v): bool {
    return match (v) {
      TomlValue.Table(m) => m.size() >= 0,
      default => false,
    };
  }

  static function isAot(TomlValue v): bool {
    if (var ts = TomlRender.tablesOf(v)) { return List.length(ts) > 0; }
    return false;
  }

  // Unchanged: equal, with every NaN equal to every NaN, floats compared by how they print (so `-0.0`
  // is not `0.0`), and an offset date-time's text compared too when `text` is set.
  static function same(TomlValue a, TomlValue b, bool text): bool {
    return match (a) {
      TomlValue.Float(f) => TomlPatch.sameFloat(f, b),
      TomlValue.OffsetDateTime(o, t) => TomlPatch.sameOffset(o, t, b, text),
      TomlValue.Array(xs) => TomlPatch.sameList(xs, b, text),
      TomlValue.Table(m) => TomlPatch.sameMap(m, b, text),
      default => a == b,
    };
  }

  static function sameFloat(float f, TomlValue b): bool {
    return match (b) {
      TomlValue.Float(g) => (f != f && g != g) || (f == g && TomlRender.float(f) == TomlRender.float(g)),
      default => false,
    };
  }

  static function sameOffset(OffsetDateTime o, string? t, TomlValue b, bool text): bool {
    return match (b) {
      TomlValue.OffsetDateTime(p, u) => o.toInstant().epochMilliseconds() == p.toInstant().epochMilliseconds()
        && o.offset().toMilliseconds() == p.offset().toMilliseconds() && (!text || t == u),
      default => false,
    };
  }

  static function sameList(List<TomlValue> xs, TomlValue b, bool text): bool {
    List<TomlValue> ys = match (b) {
      TomlValue.Array(zs) => zs,
      default => new List<TomlValue>(),
    };
    if (!TomlPatch.isList(b) || List.length(xs) != List.length(ys)) { return false; }
    for (mutable int i = 0; i < List.length(xs); i = i + 1) {
      if (!TomlPatch.same(xs[i], ys[i], text)) { return false; }
    }
    return true;
  }

  static function isList(TomlValue v): bool {
    return match (v) {
      TomlValue.Array(xs) => List.length(xs) >= 0,
      default => false,
    };
  }

  static function sameMap(Map<string, TomlValue> m, TomlValue b, bool text): bool {
    if (var other = TomlRender.tableOf(b)) {
      if (m.size() != other.size()) { return false; }
      for (string k in m.keys()) {
        TomlValue? y = other.get(k);
        if (var x = m.get(k)) {
          if (var z = y) {
            if (!TomlPatch.same(x, z, text)) { return false; }
          } else {
            return false;
          }
        }
      }
      return true;
    }
    return false;
  }
}
"#;
