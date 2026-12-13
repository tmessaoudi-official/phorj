//! `Core.Toml`, fourth fragment: integers, floats and the four date-time kinds. Each reader returns
//! `null` when the text at the cursor is not its kind (moving nothing), and a `TomlError` when it is
//! its kind but wrong (a 13th month day, an integer out of range).
pub(crate) const SCALAR: &str = r#"
class TomlScalar {
  // The value of `count` decimal digits at `k`, or -1 when they are not all there.
  static function digits(TomlReader r, int k, int count): int {
    mutable int v = 0;
    mutable int j = 0;
    while (j < count) {
      int c = r.at(k + j);
      if (!TomlReader.digit(c)) { return -1; }
      v = v * 10 + (c - 48);
      j = j + 1;
    }
    return v;
  }

  static function leap(int y): bool { return (y % 4 == 0 && y % 100 != 0) || y % 400 == 0; }

  static function monthDays(int y, int m): int {
    if (m == 2) { return if (TomlScalar.leap(y)) { 29 } else { 28 }; }
    if (m == 4 || m == 6 || m == 9 || m == 11) { return 30; }
    return 31;
  }

  // The end of a time `HH:MM:SS[.fraction]` at `j`, or -1.
  static function timeEnd(TomlReader r, int j): int {
    int h = TomlScalar.digits(r, j, 2);
    int mi = TomlScalar.digits(r, j + 3, 2);
    int s = TomlScalar.digits(r, j + 6, 2);
    if (h < 0 || h > 23 || r.at(j + 2) != 58 || mi < 0 || mi > 59 || r.at(j + 5) != 58 || s < 0 || s > 59) { return -1; }
    mutable int k = j + 8;
    if (r.at(k) == 46 && TomlReader.digit(r.at(k + 1))) {
      k = k + 1;
      while (TomlReader.digit(r.at(k))) { k = k + 1; }
    }
    return k;
  }

  // The milliseconds of a fraction at `k` (just after the dot): its first three digits, cut, not rounded.
  static function millis(TomlReader r, int k): int {
    mutable int v = 0;
    mutable int j = 0;
    mutable bool more = true;
    while (j < 3) {
      int c = r.at(k + j);
      if (more && TomlReader.digit(c)) { v = v * 10 + (c - 48); } else {
        more = false;
        v = v * 10;
      }
      j = j + 1;
    }
    return v;
  }

  // A local date, a local date-time or an offset date-time.
  static function dateTime(TomlReader r): TomlValue? throws TomlError {
    int a = r.i;
    int y = TomlScalar.digits(r, a, 4);
    int mo = TomlScalar.digits(r, a + 5, 2);
    int d = TomlScalar.digits(r, a + 8, 2);
    if (y < 0 || r.at(a + 4) != 45 || mo < 1 || mo > 12 || r.at(a + 7) != 45 || d < 1 || d > 31) { return null; }
    int j = a + 10;
    int sep = r.at(j);
    int tEnd = if (sep == 84 || sep == 116 || sep == 32) { TomlScalar.timeEnd(r, j + 1) } else { -1 };
    if (y == 0 || d > TomlScalar.monthDays(y, mo)) { throw r.fail("invalid date"); }
    if (tEnd < 0) {
      r.i = j;
      return new TomlValue.LocalDate(Date.of(y, mo, d));
    }
    mutable int k = tEnd;
    mutable bool hasOffset = false;
    mutable int offset = 0;
    int z = r.at(k);
    if (z == 90 || z == 122) {
      hasOffset = true;
      k = k + 1;
    } else if (z == 43 || z == 45) {
      int oh = TomlScalar.digits(r, k + 1, 2);
      int om = TomlScalar.digits(r, k + 4, 2);
      if (oh >= 0 && oh <= 23 && r.at(k + 3) == 58 && om >= 0 && om <= 59) {
        hasOffset = true;
        offset = if (z == 45) { 0 - (oh * 3600 + om * 60) } else { oh * 3600 + om * 60 };
        k = k + 6;
      }
    }
    string text = r.text(a, k);
    r.i = k;
    if (!hasOffset) { return new TomlValue.LocalDateTime(text); }
    int h = TomlScalar.digits(r, j + 1, 2);
    int mi = TomlScalar.digits(r, j + 4, 2);
    int s = TomlScalar.digits(r, j + 7, 2);
    int ms = if (r.at(j + 9) == 46) { TomlScalar.millis(r, j + 10) } else { 0 };
    int epoch = Instant.ofCivil(y, mo, d, h, mi, s).epochMilliseconds() + ms - offset * 1000;
    return new TomlValue.OffsetDateTime(new OffsetDateTime(Instant.ofEpochMilliseconds(epoch), offset), text);
  }

  static function localTime(TomlReader r): TomlValue? {
    int e = TomlScalar.timeEnd(r, r.i);
    if (e < 0) { return null; }
    string text = r.text(r.i, e);
    r.i = e;
    return new TomlValue.LocalTime(text);
  }

  static function radixDigit(int c, int radix): int {
    int v = TomlText.hex(c);
    return if (v >= 0 && v < radix) { v } else { -1 };
  }

  // An integer or a float: `0x`/`0o`/`0b`, or decimal with an optional fraction and exponent.
  // Underscores must sit between two digits.
  static function number(TomlReader r): TomlValue? throws TomlError {
    int a = r.i;
    int c = r.peek();
    int x = r.at(a + 1);
    if (c == 48 && (x == 120 || x == 111 || x == 98)) {
      int radix = if (x == 120) { 16 } else { if (x == 111) { 8 } else { 2 } };
      mutable int j = a + 2;
      if (TomlScalar.radixDigit(r.at(j), radix) < 0) { throw r.fail("invalid integer"); }
      mutable int v = 0;
      mutable bool more = true;
      while (more) {
        int dg = TomlScalar.radixDigit(r.at(j), radix);
        if (dg < 0) {
          more = false;
        } else {
          if (v > (9223372036854775807 - dg) / radix) {
            r.i = a;
            throw r.fail("integer out of the 64-bit range");
          }
          v = v * radix + dg;
          j = j + 1;
          if (r.at(j) == 95 && TomlScalar.radixDigit(r.at(j + 1), radix) >= 0) { j = j + 1; }
        }
      }
      r.i = j;
      return new TomlValue.Int(v);
    }
    mutable int j = a;
    if (c == 43 || c == 45) { j = j + 1; }
    if (!TomlReader.digit(r.at(j))) { return null; }
    if (r.at(j) == 48) { j = j + 1; } else { j = TomlScalar.run(r, j); }
    mutable bool isFloat = false;
    if (r.at(j) == 46 && TomlReader.digit(r.at(j + 1))) {
      j = TomlScalar.run(r, j + 1);
      isFloat = true;
    }
    if (r.at(j) == 101 || r.at(j) == 69) {
      mutable int e = j + 1;
      if (r.at(e) == 43 || r.at(e) == 45) { e = e + 1; }
      if (TomlReader.digit(r.at(e))) {
        j = TomlScalar.run(r, e);
        isFloat = true;
      }
    }
    string s = String.replace(String.removePrefix(r.text(a, j), "+"), "_", "");
    if (isFloat) {
      if (var f = String.parseFloat(s)) {
        r.i = j;
        return new TomlValue.Float(f);
      }
      throw r.fail("invalid float");
    }
    if (var v = String.parseInt(s)) {
      r.i = j;
      return new TomlValue.Int(v);
    }
    throw r.fail("integer out of the 64-bit range");
  }

  // Digits from `j` (a digit), each underscore between two digits.
  static function run(TomlReader r, int j): int {
    mutable int k = j;
    mutable bool more = true;
    while (more) {
      if (TomlReader.digit(r.at(k))) {
        k = k + 1;
      } else if (r.at(k) == 95 && TomlReader.digit(r.at(k + 1))) {
        k = k + 1;
      } else {
        more = false;
      }
    }
    return k;
  }

  // `inf` and `nan`, signed or not. `parseFloat` refuses the words, so they are built: infinity from
  // an overflowing literal, NaN as infinity times zero.
  static function special(TomlReader r): TomlValue? {
    float inf = String.parseFloat("1e400") ?? 0.0;
    mutable int k = r.i;
    mutable bool minus = false;
    if (r.at(k) == 43 || r.at(k) == 45) {
      minus = r.at(k) == 45;
      k = k + 1;
    }
    int save = r.i;
    r.i = k;
    bool isInf = TomlText.word(r, "inf");
    bool isNan = TomlText.word(r, "nan");
    r.i = save;
    if (!isInf && !isNan) { return null; }
    r.i = k + 3;
    float f = if (isNan) { inf * 0.0 } else { inf };
    return new TomlValue.Float(if (minus) { 0.0 - f } else { f });
  }
}
"#;
