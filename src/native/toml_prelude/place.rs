//! `Core.Toml`, eighth fragment: where `Toml.render(root, original: text)` writes what the original
//! lacks (`docs/specs/2026-12-12-toml.md` § Render with `original:`, DEC-735 and the PENDING DEC-739).
pub(crate) const PLACE: &str = r#"
// New keys, tables and array-of-tables entries, each written fresh where the rules place it.
class TomlGrow {
  // The keys of table `c` (a place the kept text still holds) that the text lacks; a table the text
  // writes inline was rewritten whole already, so nothing below it is visited.
  static function table(TomlSplice s, TomlLoc c, Map<string, TomlValue> nt): void throws TomlError {
    mutable List<string> plain = new List<string>();
    for (string k in nt.keys()) {
      TomlValue v = nt.get(k) ?? new TomlValue.Bool(false);
      TomlLoc l = c.key(k);
      string id = l.id();
      if (!s.frozen.has(id)) {
        if (var m = TomlRender.tableOf(v)) {
          if (s.live.has(id)) {
            TomlGrow.table(s, l, m)?;
          } else {
            s.insert(TomlGrow.spot(s, c), TomlRender.table(m, l.keys(0), l.size(), false)?, 1);
          }
        } else if (var ts = TomlRender.tablesOf(v)) {
          TomlGrow.entries(s, l, ts)?;
        } else {
          plain = List.append(plain, TomlRender.key(k) + " = " + TomlRender.inline(v, l.keys(0), l.size())?);
        }
      }
    }
    if (List.length(plain) > 0) { TomlGrow.plain(s, c, plain); }
  }

  // An array of tables: its kept entries are matched by position; new ones go after the last kept one.
  static function entries(TomlSplice s, TomlLoc l, List<Map<string, TomlValue>> ts): void throws TomlError {
    int count = List.length(ts);
    mutable int i = 0;
    while (i < count && s.live.has(l.index(i).id())) {
      TomlGrow.table(s, l.index(i), ts[i])?;
      i = i + 1;
    }
    if (i == count) { return; }
    int at = if (i > 0) { s.under.get(l.index(i - 1).id()) ?? s.n } else { TomlGrow.spot(s, l.prefix(l.size() - 1)) };
    mutable List<string> lines = new List<string>();
    while (i < count) {
      lines = List.concat(lines, TomlRender.table(ts[i], l.keys(0), l.size() + 1, true)?);
      i = i + 1;
    }
    s.insert(at, lines, 1);
  }

  // Where a new table under `c` goes: the end of the text, or, under an array-of-tables entry, after
  // the last statement of that entry (so its header still names that entry).
  static function spot(TomlSplice s, TomlLoc c): int {
    mutable int j = c.size() - 1;
    while (j >= 0 && c.nums[j] < 0) { j = j - 1; }
    if (j < 0) { return s.n; }
    return s.under.get(c.prefix(j + 1).id()) ?? s.n;
  }

  // New plain keys of `c`: after its section's last key (or its header); after the last dotted line
  // that defines it, written dotted; for the root, after its last key, else before the first header and
  // the comment lines above it; else under a new `[c]` header.
  static function plain(TomlSplice s, TomlLoc c, List<string> lines): void {
    string id = c.id();
    if (var at = s.anchor.get(id)) {
      s.insert(at, lines, 0);
    } else if (var at = s.dotted.get(id)) {
      string pre = String.join(c.keys(s.dottedFrom.get(id) ?? 0), ".") + ".";
      s.insert(at, lines.map(function(string line): string => pre + line), 0);
    } else if (c.size() == 0) {
      if (s.rootLast >= 0) {
        s.insert(s.rootLast, lines, 0);
      } else if (s.firstLead >= 0) {
        s.insert(s.firstLead, List.append(lines, ""), 0);
      } else {
        s.insert(s.n, lines, 0);
      }
    } else {
      s.insert(TomlGrow.spot(s, c), List.concat(["", "[" + String.join(c.keys(0), ".") + "]"], lines), 1);
    }
  }
}
"#;
