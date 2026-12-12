//! `Core.Time` — `OffsetDateTime` (R2a, DEC-722): an instant plus the UTC offset it is read at, what
//! `Instant.at(zone)` and the offset ISO-8601 parse return. Its fields are the LOCAL wall clock; its
//! `date()` is the local calendar day. The third `srcs` fragment of `Core.Time` (Invariant 13 split).
pub(crate) const PRELUDE: &str = r#"
class OffsetDateTime {
  constructor(private Instant instant, private int offsetSeconds) {}

  // The local wall clock, as the UTC instant that reads the same.
  private function wall(): Instant { return new Instant(this.instant.epochMilliseconds() + this.offsetSeconds * 1000); }

  function toInstant(): Instant { return this.instant; }
  function offset(): Duration { return Duration.seconds(this.offsetSeconds); }
  function year(): int { return this.wall().year(); }
  function month(): int { return this.wall().month(); }
  function day(): int { return this.wall().day(); }
  function hour(): int { return this.wall().hour(); }
  function minute(): int { return this.wall().minute(); }
  function second(): int { return this.wall().second(); }
  function milliseconds(): int { return this.wall().milliseconds(); }
  // 1 = Monday … 7 = Sunday (ISO-8601), of the local day.
  function dayOfWeek(): int { return this.wall().dayOfWeek(); }
  // The local calendar day (floored, so a pre-1970 instant lands on the right day).
  function date(): Date { return this.wall().toDate(); }

  // The same instant, read in `zone`.
  function at(Zone zone): OffsetDateTime { return this.instant.at(zone); }
  // A duration moves the instant and keeps the offset, as Python's aware datetime + timedelta does;
  // `at(zone)` reads the moved instant in a zone again.
  function plus(Duration d): OffsetDateTime { return new OffsetDateTime(this.instant.plus(d), this.offsetSeconds); }
  function minus(Duration d): OffsetDateTime { return new OffsetDateTime(this.instant.minus(d), this.offsetSeconds); }
  function durationSince(OffsetDateTime o): Duration { return this.instant.durationSince(o.instant); }
  // Ordered by instant: the same instant at two offsets compares equal.
  function isBefore(OffsetDateTime o): bool { return this.instant.isBefore(o.instant); }
  function isAfter(OffsetDateTime o): bool { return this.instant.isAfter(o.instant); }
  function compareTo(OffsetDateTime o): int { return this.instant.compareTo(o.instant); }

  // `YYYY-MM-DDTHH:MM:SS±HH:MM`, what Python's `isoformat(timespec="seconds")` writes: a zero offset
  // is `+00:00` (DEC-724), an offset with seconds `±HH:MM:SS`, sub-seconds dropped.
  function toIso(): string {
    Instant w = this.wall();
    string date = "{Date.pad4(w.year())}-{Date.pad2(w.month())}-{Date.pad2(w.day())}";
    string time = "{Date.pad2(w.hour())}:{Date.pad2(w.minute())}:{Date.pad2(w.second())}";
    return "{date}T{time}{OffsetDateTime.offsetText(this.offsetSeconds)}";
  }

  private static function offsetText(int s): string {
    string sign = if (s < 0) { "-" } else { "+" };
    int a = if (s < 0) { -s } else { s };
    string hm = "{sign}{Date.pad2(a / 3600)}:{Date.pad2(a % 3600 / 60)}";
    return if (a % 60 == 0) { hm } else { "{hm}:{Date.pad2(a % 60)}" };
  }

  // DEC-725: what `isoformat(timespec="seconds")` writes, and `Z`: `YYYY-MM-DDTHH:MM:SS` then `Z`,
  // `±HH:MM` or `±HH:MM:SS`. Fixed positions, ASCII digits only; `null` for anything else — no offset,
  // a fraction, a space for `T`, a day the month lacks, year 0, an offset of 24 hours or more.
  static function parse(string s): OffsetDateTime? {
    List<int> c = String.codepoints(s);
    int n = List.length(c);
    if (n != 20 && n != 25 && n != 28) { return null; }
    if (c[4] != 45 || c[7] != 45 || c[10] != 84 || c[13] != 58 || c[16] != 58) { return null; }
    int y = OffsetDateTime.digits(c, 0, 4);
    int mo = OffsetDateTime.digits(c, 5, 2);
    int d = OffsetDateTime.digits(c, 8, 2);
    int h = OffsetDateTime.digits(c, 11, 2);
    int mi = OffsetDateTime.digits(c, 14, 2);
    int sec = OffsetDateTime.digits(c, 17, 2);
    if (y < 1 || mo < 1 || mo > 12 || d < 1 || d > 31 || h < 0 || h > 23 || mi < 0 || mi > 59 || sec < 0 || sec > 59) {
      return null;
    }
    Date day = Date.of(y, mo, d);
    if (day.month() != mo || day.day() != d) { return null; }
    mutable int offset = 0;
    if (n == 20) {
      if (c[19] != 90) { return null; }
    } else {
      if ((c[19] != 43 && c[19] != 45) || c[22] != 58) { return null; }
      int oh = OffsetDateTime.digits(c, 20, 2);
      int om = OffsetDateTime.digits(c, 23, 2);
      mutable int os = 0;
      if (n == 28) {
        if (c[25] != 58) { return null; }
        os = OffsetDateTime.digits(c, 26, 2);
      }
      if (oh < 0 || oh > 23 || om < 0 || om > 59 || os < 0 || os > 59) { return null; }
      offset = oh * 3600 + om * 60 + os;
      if (c[19] == 45) { offset = -offset; }
    }
    Instant local = Instant.ofCivil(y, mo, d, h, mi, sec);
    return new OffsetDateTime(Instant.ofEpochMilliseconds(local.epochMilliseconds() - offset * 1000), offset);
  }

  // The `count` ASCII digits at `at` as a number, -1 when one is not a digit.
  private static function digits(List<int> c, int at, int count): int {
    mutable int v = 0;
    mutable int k = 0;
    while (k < count) {
      int ch = c[at + k];
      if (ch < 48 || ch > 57) { return -1; }
      v = v * 10 + ch - 48;
      k = k + 1;
    }
    return v;
  }
}
"#;
