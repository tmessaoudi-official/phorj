//! `Core.Time` — the zone fragment (R2a, DEC-708, ruled by DEC-721..726): `Zone`, `ZoneError` and the
//! two readers behind them, the zone-file (TZif, RFC 8536) reader and the POSIX `TZ` rule reader.
//!
//! Both readers are pure Phorj, so the three legs agree by construction; the only native is the seam
//! in `time_zone.rs` (which file `TZ` names, and its bytes). They are TOTAL: every byte read is
//! bounds-checked first, so a truncated or hostile file is a `ZoneError`, never a fault. A rule is read
//! as codepoints, never sliced as a string, so no input can split a multibyte character.
//!
//! Injected as the second `srcs` fragment of `Core.Time`; the first (`TIME_PRELUDE`) carries the
//! imports for both.
pub(crate) const PRELUDE: &str = r#"
// DEC-723: thrown when no zone can be named — `TZ` neither a zone file nor a rule, an unreadable or
// malformed zone file, Windows before R5's Windows half — and by `Zone.rule`/`Zone.fixed` on bad input.
class ZoneError implements Error {
  constructor(public string message) {}
}

// A POSIX `TZ` rule: `std offset [dst [offset] ,start[/time],end[/time]]`. Offsets are stored as
// UTC offsets in seconds, east positive (POSIX writes them west positive: `CET-1` is +01:00).
// `start`/`end` are `[kind, a, b, c, seconds]`: kind 0 = `Jn` (1..365, Feb 29 never counted),
// 1 = `n` (0..365, counted), 2 = `Mm.w.d` (week 5 = the last); `seconds` is the local wall time.
class ZoneRule {
  constructor(public int std, public int dst, public bool hasDst, public List<int> start, public List<int> end) {}

  // The UTC offset in force at epoch second `t`. The year is `t`'s in standard time; a change to
  // daylight time is written in standard time, the change back in daylight time. `start` after
  // `end` in the year is the southern hemisphere: daylight time spans the new year.
  function offsetAt(int t): int {
    if (!this.hasDst) { return this.std; }
    int year = Date.civil(ZoneRule.floorDiv(t + this.std, 86400))[0];
    int begin = ZoneRule.local(year, this.start) - this.std;
    int finish = ZoneRule.local(year, this.end) - this.dst;
    bool daylight = if (begin < finish) { t >= begin && t < finish } else { t < finish || t >= begin };
    return if (daylight) { this.dst } else { this.std };
  }

  static function floorDiv(int a, int b): int {
    int q = a / b;
    return if (a % b != 0 && (a < 0) != (b < 0)) { q - 1 } else { q };
  }

  // The local wall time, in seconds since the epoch, at which `r` falls in `year`.
  static function local(int year, List<int> r): int {
    int jan1 = Date.daysFromCivil(year, 1, 1);
    bool leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    mutable int day = jan1;
    if (r[0] == 0) {
      day = jan1 + r[1] - 1 + (if (leap && r[1] >= 60) { 1 } else { 0 });
    } else {
      if (r[0] == 1) {
        day = jan1 + r[1];
      } else {
        int first = Date.daysFromCivil(year, r[1], 1);
        int next = if (r[1] == 12) { Date.daysFromCivil(year + 1, 1, 1) } else { Date.daysFromCivil(year, r[1] + 1, 1) };
        // Day 0 of the epoch was a Thursday; a rule counts 0 = Sunday.
        int weekday = ((first + 4) % 7 + 7) % 7;
        day = first + ((r[3] - weekday) % 7 + 7) % 7 + (r[2] - 1) * 7;
        while (day >= next) { day = day - 7; }
      }
    }
    return day * 86400 + r[4];
  }

  // `null` when `c` (the rule's codepoints) is not a rule this reader takes. A daylight name with no
  // `,start,end` is refused rather than given a guessed rule.
  static function parse(List<int> c): ZoneRule? {
    ZoneRuleReader r = new ZoneRuleReader(c, 0);
    if (!r.name()) { return null; }
    if (var std = r.clock(2, 24)) {
      if (std <= -86400 || std >= 86400) { return null; }
      if (r.done()) { return new ZoneRule(-std, -std, false, new List<int>(), new List<int>()); }
      if (!r.name()) { return null; }
      mutable int dst = 3600 - std;
      if (r.peek() != 44) {
        if (var o = r.clock(2, 24)) {
          if (o <= -86400 || o >= 86400) { return null; }
          dst = -o;
        } else {
          return null;
        }
      }
      if (!r.eat(44)) { return null; }
      if (var a = r.when()) {
        if (r.eat(44)) {
          if (var b = r.when()) {
            if (r.done()) { return new ZoneRule(-std, dst, true, a, b); }
          }
        }
      }
    }
    return null;
  }
}

// A cursor over a rule's codepoints; `peek()` is -1 past the end.
class ZoneRuleReader {
  constructor(private List<int> c, private mutable int i) {}
  function peek(): int { return if (this.i < List.length(this.c)) { this.c[this.i] } else { -1 }; }
  function done(): bool { return this.i >= List.length(this.c); }
  function eat(int ch): bool {
    if (this.peek() == ch) { this.i = this.i + 1; return true; }
    return false;
  }
  // `<` [A-Za-z0-9+-]{3,} `>`, or [A-Za-z]{3,}.
  function name(): bool {
    if (this.eat(60)) {
      int from = this.i;
      while (ZoneRuleReader.isAlpha(this.peek()) || ZoneRuleReader.isDigit(this.peek()) || this.peek() == 43 || this.peek() == 45) {
        this.i = this.i + 1;
      }
      return this.i - from >= 3 && this.eat(62);
    }
    int from = this.i;
    while (ZoneRuleReader.isAlpha(this.peek())) { this.i = this.i + 1; }
    return this.i - from >= 3;
  }
  static function isAlpha(int ch): bool { return (ch >= 65 && ch <= 90) || (ch >= 97 && ch <= 122); }
  static function isDigit(int ch): bool { return ch >= 48 && ch <= 57; }
  // Up to `most` digits; -1 when there is none.
  function number(int most): int {
    mutable int n = 0;
    mutable int k = 0;
    while (k < most && ZoneRuleReader.isDigit(this.peek())) {
      n = n * 10 + this.peek() - 48;
      this.i = this.i + 1;
      k = k + 1;
    }
    return if (k == 0) { -1 } else { n };
  }
  // `[+-]h[h…][:mm[:ss]]` in seconds, hours at most `maxHour`.
  function clock(int hourDigits, int maxHour): int? {
    mutable int sign = 1;
    if (this.peek() == 45) {
      sign = -1;
      this.i = this.i + 1;
    } else {
      if (this.peek() == 43) { this.i = this.i + 1; }
    }
    int h = this.number(hourDigits);
    if (h < 0 || h > maxHour) { return null; }
    mutable int secs = h * 3600;
    if (this.eat(58)) {
      int m = this.number(2);
      if (m < 0 || m > 59) { return null; }
      secs = secs + m * 60;
      if (this.eat(58)) {
        int s = this.number(2);
        if (s < 0 || s > 59) { return null; }
        secs = secs + s;
      }
    }
    return sign * secs;
  }
  // A change date, `Jn` | `n` | `Mm.w.d`, then `/time` (default 02:00, -167..167 hours, RFC 8536).
  function when(): List<int>? {
    mutable List<int> d = new List<int>();
    if (this.eat(74)) {
      int n = this.number(3);
      if (n < 1 || n > 365) { return null; }
      d = [0, n, 0, 0];
    } else {
      if (this.eat(77)) {
        int m = this.number(2);
        if (m < 1 || m > 12 || !this.eat(46)) { return null; }
        int w = this.number(1);
        if (w < 1 || w > 5 || !this.eat(46)) { return null; }
        int wd = this.number(1);
        if (wd < 0 || wd > 6) { return null; }
        d = [2, m, w, wd];
      } else {
        int n = this.number(3);
        if (n < 0 || n > 365) { return null; }
        d = [1, n, 0, 0];
      }
    }
    if (this.eat(47)) {
      if (var t = this.clock(3, 167)) { return [d[0], d[1], d[2], d[3], t]; }
      return null;
    }
    return [d[0], d[1], d[2], d[3], 7200];
  }
}

// A zone: the offsets it has had and the rule it keeps (DEC-721). `times` (epoch seconds, rising)
// start `offsets`; before `times[0]` the zone is at `first`; from the last change on, `tail` decides
// when there is one.
class Zone {
  constructor(private List<int> times, private List<int> offsets, private int first, private ZoneRule? tail) {}

  // DEC-726: a test pins the system zone the way `Time.freeze` pins the clock.
  private mutable static Zone? frozen = null;
  // The last zone read, by what named it: a changed `TZ` is read again, a changed file is not
  // (as Python and glibc keep what they read).
  private mutable static string cachedSource = "";
  private mutable static Zone? cached = null;

  // A zone that is always `offset` ahead of UTC (negative: behind). Whole seconds, under 24 hours.
  static function fixed(Duration offset): Zone throws ZoneError {
    int ms = offset.toMilliseconds();
    if (ms % 1000 != 0 || ms <= -86400000 || ms >= 86400000) {
      throw new ZoneError("a fixed offset is whole seconds, less than 24 hours either way");
    }
    return new Zone(new List<int>(), new List<int>(), ms / 1000, null);
  }

  // A zone from a POSIX `TZ` rule, e.g. `CET-1CEST,M3.5.0,M10.5.0/3` (DEC-726).
  static function rule(string text): Zone throws ZoneError {
    if (var r = ZoneRule.parse(String.codepoints(text))) { return new Zone(new List<int>(), new List<int>(), r.std, r); }
    throw new ZoneError("not a TZ rule: {text}");
  }

  // The machine's zone (DEC-651, DEC-721): `TZ`, else `/etc/localtime`, read as glibc reads them.
  // Impure: outside the byte-identity-gated examples unless frozen (Invariant 10).
  static function system(): Zone throws ZoneError {
    if (var f = Zone.frozen) { return f; }
    string source = NativeTime.zoneSource();
    if (var c = Zone.cached) {
      if (source == Zone.cachedSource) { return c; }
    }
    Zone z = Zone.resolve(source)?;
    Zone.cached = z;
    Zone.cachedSource = source;
    return z;
  }

  static function freezeSystem(Zone zone): void { Zone.frozen = zone; }
  static function unfreezeSystem(): void { Zone.frozen = null; }

  // The offset from UTC in force at `at`.
  function offsetAt(Instant at): Duration { return Duration.seconds(this.offsetSecondsAt(at)); }

  function offsetSecondsAt(Instant at): int {
    int t = ZoneRule.floorDiv(at.epochMilliseconds(), 1000);
    int n = List.length(this.times);
    if (n == 0 || t < this.times[0]) {
      if (n == 0) {
        if (var r = this.tail) { return r.offsetAt(t); }
      }
      return this.first;
    }
    // The rule decides strictly AFTER the last change (RFC 8536, and zoneinfo); at it, the change.
    if (t >= this.times[n - 1]) {
      if (t > this.times[n - 1]) {
        if (var r = this.tail) { return r.offsetAt(t); }
      }
      return this.offsets[n - 1];
    }
    mutable int lo = 0;
    mutable int hi = n - 1;
    while (lo < hi) {
      int mid = (lo + hi + 1) / 2;
      if (this.times[mid] <= t) { lo = mid; } else { hi = mid - 1; }
    }
    return this.offsets[lo];
  }

  // What `NativeTime.zoneSource()` said: `utc`, `error:<why>`, `rule:<text>` or `file:<path>`.
  private static function resolve(string source): Zone throws ZoneError {
    if (source == "utc") { return new Zone(new List<int>(), new List<int>(), 0, null); }
    if (String.startsWith(source, "error:")) { throw new ZoneError(String.removePrefix(source, "error:")); }
    if (String.startsWith(source, "rule:")) {
      string text = String.removePrefix(source, "rule:");
      // A UTC name with no zone file (a slim image with no tzdata) is UTC, as glibc reads it.
      string bare = String.removePrefix(text, "Etc/");
      if (bare == "UTC" || bare == "GMT" || bare == "UCT") { return new Zone(new List<int>(), new List<int>(), 0, null); }
      if (var r = ZoneRule.parse(String.codepoints(text))) { return new Zone(new List<int>(), new List<int>(), r.std, r); }
      throw new ZoneError("TZ is neither a zone file nor a TZ rule: {text}");
    }
    string path = String.removePrefix(source, "file:");
    List<int> bytes = NativeTime.zoneFile(path);
    if (List.isEmpty(bytes)) { throw new ZoneError("cannot read the zone file {path}"); }
    if (var z = Zone.fromTzif(bytes)) { return z; }
    throw new ZoneError("not a valid zone file: {path}");
  }

  // RFC 8536. Version 1 is read from its 32-bit block; version 2 and later from the 64-bit block and
  // its footer rule. `null` on anything malformed, never a fault.
  private static function fromTzif(List<int> b): Zone? {
    int n = List.length(b);
    if (!Zone.isHeader(b, 0)) { return null; }
    int v1 = Zone.dataSize(b, 0, 4);
    if (v1 < 0 || 44 + v1 > n) { return null; }
    if (b[4] == 0) { return Zone.block(b, 0, 4, false); }
    if (!Zone.isHeader(b, 44 + v1)) { return null; }
    return Zone.block(b, 44 + v1, 8, true);
  }

  private static function isHeader(List<int> b, int at): bool {
    return at + 44 <= List.length(b) && b[at] == 84 && b[at + 1] == 90 && b[at + 2] == 105 && b[at + 3] == 102
      && (b[at + 4] == 0 || b[at + 4] >= 50);
  }

  private static function count(List<int> b, int at): int {
    return ((b[at] * 256 + b[at + 1]) * 256 + b[at + 2]) * 256 + b[at + 3];
  }

  // The data block's size after the header at `h`, or -1 when its counts disagree.
  private static function dataSize(List<int> b, int h, int tsize): int {
    int isut = Zone.count(b, h + 20);
    int isstd = Zone.count(b, h + 24);
    int leap = Zone.count(b, h + 28);
    int timecnt = Zone.count(b, h + 32);
    int typecnt = Zone.count(b, h + 36);
    int charcnt = Zone.count(b, h + 40);
    if ((isut != 0 && isut != typecnt) || (isstd != 0 && isstd != typecnt)) { return -1; }
    return timecnt * tsize + timecnt + typecnt * 6 + charcnt + leap * (tsize + 4) + isstd + isut;
  }

  // A big-endian two's-complement integer of `size` bytes.
  private static function signed(List<int> b, int at, int size): int {
    mutable int v = if (b[at] >= 128) { b[at] - 256 } else { b[at] };
    mutable int k = 1;
    while (k < size) {
      v = v * 256 + b[at + k];
      k = k + 1;
    }
    return v;
  }

  private static function block(List<int> b, int h, int tsize, bool footer): Zone? {
    int n = List.length(b);
    int size = Zone.dataSize(b, h, tsize);
    int timecnt = Zone.count(b, h + 32);
    int typecnt = Zone.count(b, h + 36);
    int end = h + 44 + size;
    if (size < 0 || typecnt == 0 || end > n) { return null; }
    int indexes = h + 44 + timecnt * tsize;
    int types = indexes + timecnt;
    mutable List<int> offsetOf = new List<int>();
    mutable int k = 0;
    while (k < typecnt) {
      int off = Zone.signed(b, types + k * 6, 4);
      if (off <= -86400 || off >= 86400) { return null; }
      offsetOf = List.append(offsetOf, off);
      k = k + 1;
    }
    mutable List<int> times = new List<int>();
    mutable List<int> offsets = new List<int>();
    k = 0;
    while (k < timecnt) {
      int t = Zone.signed(b, h + 44 + k * tsize, tsize);
      int ix = b[indexes + k];
      if (ix >= typecnt || (k > 0 && t <= times[k - 1])) { return null; }
      times = List.append(times, t);
      offsets = List.append(offsets, offsetOf[ix]);
      k = k + 1;
    }
    mutable ZoneRule? tail = null;
    if (footer) {
      if (end >= n || b[end] != 10) { return null; }
      mutable int stop = end + 1;
      while (stop < n && b[stop] != 10) { stop = stop + 1; }
      if (stop >= n) { return null; }
      if (stop > end + 1) {
        if (var r = ZoneRule.parse(List.slice(b, end + 1, stop - end - 1))) { tail = r; } else { return null; }
      }
    }
    return new Zone(times, offsets, offsetOf[0], tail);
  }
}
"#;
