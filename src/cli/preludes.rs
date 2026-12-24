//! The injected `Core.*` virtual modules: prelude sources, the CORE_MODULES registry
//! (UA-L2 — one row per module), and import-gated injection.

use super::prelude_spans::lex_parse_injected;
use super::*;

/// Type-check + de-alias an already-parsed program (the gate, minus lex/parse). De-aliases so every
/// backend sees alias-free types (aliases are front-end sugar; the checker validated them, including
/// cycles + built-in shadowing). Non-fatal warnings (the lint channel, M3 S2.5) render to stderr and
/// never gate the build. `diag_src` is the source used to render error carets — the single file for a
/// loose program, or `""` for a merged multi-file unit (where no single source aligns, so diagnostics
/// print message + position without a source line).
/// The canonical `Core.Json` value model, injected (below) when a program imports `Core.Json`. A
/// recursive enum over the JSON shapes; `Int`/`Float` are distinct (PHP-faithful, design-locked).
///
/// `JsonOptions` (DEC-657) is `Json.stringifyWith`'s knobs: a promoted constructor with defaults, the
/// `Process.ProcessOptions` shape, whose defaults are PHP `json_encode`'s (`/` and every non-ASCII
/// character escaped), so `new JsonOptions()` encodes exactly as `Json.stringify` does. Import-gated
/// like its siblings: `import Core.Json.JsonOptions;` (the row's `bare_types`).
///
/// `JsonError` (DEC-503) is what `Json.parse`, `Json.parseLines` and a request's `body.json()` give for
/// malformed text: `offset` counts bytes from the start of the text, `reason` says what stood there and
/// `message` holds both. The prelude imports `Core.Result`, which those calls return.
pub(super) const JSON_PRELUDE: &str = "import Core.Result; \
     enum Json { Null(), Bool(bool value), Int(int value), \
     Float(float value), String(string value), Array(List<Json> items), Object(Map<string, Json> entries) } \
     class JsonOptions { constructor(public bool escapeUnicode = true, public bool escapeSlashes = true) {} } \
     class JsonError implements Error { \
     constructor(public string message, public string reason, public int? offset = null) {} }";

/// The canonical `RoundingMode` enum, injected (below) when a program imports `Core.Decimal`
/// (M-NUM S2). Zero-payload variants — constructed `new HalfUp()` and matched `HalfUp()`, the
/// project's zero-payload variant convention — read by `Decimal.div`/`Decimal.round` via the
/// variant name. The seven modes mirror `value::RoundMode`. (Same [[core-json-and-injected-types]]
/// injected-type pattern as `Json`.)
pub(super) const ROUNDING_MODE_PRELUDE: &str =
    "enum RoundingMode { HalfUp(), HalfDown(), HalfEven(), Up(), Down(), Ceiling(), Floor() }";

/// The canonical `Charset` enum, injected when a program imports `Core.Encoding` (DEC-468, and
/// DEC-494 for the implementation strategy). Zero-payload variants — constructed
/// `new Charset.Windows1252()`, the project's zero-payload variant convention — read by
/// `Encoding.decode`/`encode` via the variant name, exactly as `Core.Decimal` reads
/// [`ROUNDING_MODE_PRELUDE`]. The seven variants mirror `ext::encoding::charset::Charset`.
///
/// UTF-16 ships as `Utf16Le`/`Utf16Be` with **no** bare `Utf16` (developer-ruled 2026-09-04): byte
/// order is not recoverable from the bytes without a BOM, so the caller states it and decode stays
/// total. Adding a BOM-sniffing `Utf16()` later is purely additive.
pub(crate) const CHARSET_PRELUDE: &str = "enum Charset { Utf8(), Utf16Le(), Utf16Be(), Latin1(), \
     Latin9(), Windows1252(), Ascii() }";

/// True if the program imports the module `module` (e.g. `["Core", "Http"]`) either as a whole
/// (`import Core.Http`) OR via a **member-import** of one of its types, one segment deeper
/// (`import Core.Http.Router`). Import-redesign S2: a member-import must also pull in the injected
/// prelude, since the leaf type it names is one of that prelude's classes/enums.
pub(super) fn imports_module_or_member(prog: &Program, module: &[&str]) -> bool {
    prog.items.iter().any(|it| {
        matches!(it, crate::ast::Item::Import { path, .. }
            if (path.len() == module.len() || path.len() == module.len() + 1)
                && path.iter().zip(module).all(|(a, b)| a == b))
    })
}

/// The canonical `Core.Option<T>` value model (DEC-182, Wave B foundation), injected (below) when a
/// program imports `Core.Option`. The opt-in rich absence type — distinct from the built-in `T?`
/// (lightweight built-in absence + what stdlib returns); interconvert explicitly, never implicitly.
/// The FIRST *generic* injected enum: `T` is checked as `Ty::Param` (the inject chain runs before
/// `check_resolutions`) then erased by the downstream `erase_generics` — identical discipline to a
/// user-declared `enum Option<T>`. Matches the canonical shape in `examples/guide/generic-enums.phg`.
pub(super) const OPTION_PRELUDE: &str = "enum Option<T> { None, Some(T value) }";

/// The canonical `Core.Result<T, E>` value model (DEC-182, Wave B foundation), injected (below) when
/// a program imports `Core.Result`. Error-as-value: `Success(T)` or `Failure(E)`, where the error
/// payload `E` is a user enum. Pairs with the built-in `Error` marker + typed multi-catch; faults
/// stay uncatchable (bugs only). A generic injected enum like [`OPTION_PRELUDE`] — `T`/`E` are
/// erased downstream. Matches the canonical shape in `examples/guide/generic-enums.phg`.
pub(super) const RESULT_PRELUDE: &str = "enum Result<T, E> { Success(T value), Failure(E error) }";

// DEC-273 wave 2: the debug prelude source moved to `crate::ext::debug_prelude` (colocation).

/// `Core.Input` (DEC-281) — the stdin module, `Core.Output`'s twin: piped/redirected data
/// (`cat file | phg run s.phg`, `phg run s.phg < file`) becomes readable. Impure (quarantined
/// from the byte-identity differential like `Core.Process`; validated by `tests/stdin.rs` on both
/// backends under the override seam) but FULLY transpilable — the PHP legs read `php://stdin`
/// via the CLI `STDIN` constant. Under `phg serve`, stdin is disabled before workers run (web
/// input is the `Request`): reads behave as an already-exhausted pipe. `readLine` strips the
/// trailing newline and returns `null` at EOF; `lines()` is a DEC-257 `Iterator<string>` —
/// foreach-able, hydrating one line per pull.
pub(super) const INPUT_PRELUDE: &str = r#"
import Core.Native.Input as NativeInput;
import Core.IteratorModule;

class Input {
  static function readAll(): string { return NativeInput.readAll(); }
  static function readAllBytes(): bytes { return NativeInput.readAllBytes(); }
  static function readLine(): string? { return NativeInput.readLine(); }
  static function isInteractive(): bool { return NativeInput.isInteractive(); }
  static function lines(): InputLines { return new InputLines(); }
}

// The pull-iterator over stdin lines (DEC-257 protocol): `hasNext()` reads one line ahead and
// caches it; `next()` hands it over, or FAULTS "iterator exhausted" past the end (the misuse
// contract — foreach never triggers it).
class InputLines implements Iterator<string> {
  private mutable string? ahead;
  constructor() {}
  function hasNext(): bool {
    if (var cached = this.ahead) { return true; }
    string? l = NativeInput.readLine();
    if (var line = l) {
      this.ahead = line;
      return true;
    }
    return false;
  }
  function next(): string {
    bool has = this.hasNext();
    if (has) {
      if (var l = this.ahead) {
        this.ahead = null;
        return l;
      }
    }
    panic("iterator exhausted");
  }
}
"#;

// DEC-273 wave 3: the session prelude source moved to `crate::ext::session_prelude` (colocation).

// DEC-331 S3.3c: `HTTP_RESPOND_BRIDGE` — the synthesized `respond(bytes): bytes` wrapper around a
// `handle(Request): Response` entry — is DELETED. `Http.serve(cfg, handler)` is now the only way a
// program registers a handler, and its 400-on-unparseable policy moved VERBATIM into
// `cli::http_serve_prelude`, which is still phorj source for the same reason this was: all three
// legs then see one definition by construction.

// The opaque compiled-`Regex` value model, injected when a program imports `Core.Regex` (Fork A,
// `docs/specs/2026-06-28-core-regex-design.md`). A `Regex` value is built only by `Regex.compile`
// (which validates via the `regex` crate); the `pattern` field is the **bare** pattern.
// The Regex prelude doc + source moved to `crate::ext::regex_prelude` (DEC-273 colocation): the
// class carries `pattern` so the transpiled `__phorj_regex_*` helpers can read `$re->pattern`;
// injected via the `Core.Regex` registry row, a no-op unless `Core.Regex` is imported.

// DEC-273 wave 3: the mail prelude source moved to `crate::ext::mail_prelude` (colocation).

// DEC-348.1: the FS prelude source moved to `crate::native::fs_prelude` (colocation with the FS
// natives it wraps, same pattern as the database/mail/http_client preludes). `preludes.rs` is a
// grandfathered Invariant-13 file — split it, never grow it.

// DEC-273 wave 3: the http_client prelude source moved to `crate::ext::http_client_prelude` (colocation).

/// and read only through `expose()` — the `value` field is private, and a `Secret` instance is not a
/// `string`, so printing/interpolating it is a clean type error (the primary, loud guarantee; no
/// runtime `***`). Reuses the generic-class machinery (`Box<T>`) wholesale — no new `Op`/`Value`/`Ty`.
/// Injected by [`inject_core_modules`] via the `Core.Secret` registry row — a no-op unless
/// `Core.Secret` is imported and no `Secret` class is already declared. The transpiler adds `final`
/// + `#[\SensitiveParameter]` for this class by name.
pub(super) const SECRET_PRELUDE: &str =
    "class Secret<T> { constructor(private T value) {} function expose(): T { return this.value; } }";

/// `Core.Deque` (DEC-300, collections breadth) — a generic double-ended queue, `class Deque<T>`,
/// backed by a `List<T>` so it is byte-identical across all three backends by construction (its
/// method bodies transpile to the same array ops PHP would use; there is no native and no ladder
/// quarantine). Constructed from an initial backing list (`new Deque(new List<int>())` for empty),
/// consistent with the mandatory-`new` + inferred-`T` rule (a no-arg constructor could not infer
/// `T`). Chosen OVER a faithful map of PHP `SplDoublyLinkedList`/`SplStack`/`SplQueue` (DEC-300,
/// fork-rule AUTO): those throw `RuntimeException` when you pop an empty container — a normal
/// condition modelled as an exception. Phorj's `pop*`/`peek*` return `T?` (null on empty) instead:
/// safer, more OOP, and impossible to forget to guard. The idiomatic-PHP transpile target is a
/// plain array (what real PHP code uses; the `Spl*` classes are rarely reached for).
pub(super) const DEQUE_PRELUDE: &str = r#"
import Core.List;

// `items` holds the elements from `__phorj_from` on. Taking the first one moves that index, and the
// slots before it go once they are two thirds of the list; `pushFront` doubles the list when it has no
// such slot. The two bounds are far apart on purpose: a queue pushed and popped in turn at its front
// must not move its elements on every call.
// `==` and `Debug.dump` read `items` from the index (`Instance::own_fields`).
class Deque<T> {
  private mutable int __phorj_from = 0;
  constructor(private mutable List<T> items) {}
  function pushBack(T x): void { this.items = List.append(this.items, x); }
  function pushFront(T x): void {
    int free = this.__phorj_from;
    if (free == 0) {
      int room = List.length(this.items) + 4;
      this.items = List.concat(List.fill(x, room), this.items);
      this.__phorj_from = room - 1;
      return;
    }
    // Out of the field first, so that the write finds one owner.
    mutable List<T> items = this.items;
    this.items = new List<T>();
    items[free - 1] = x;
    this.items = items;
    this.__phorj_from = free - 1;
  }
  function popBack(): T? {
    int n = List.length(this.items);
    if (n == this.__phorj_from) { return null; }
    T tail = this.items[n - 1];
    this.items = List.take(this.items, n - 1);
    return tail;
  }
  function popFront(): T? {
    int at = this.__phorj_from;
    int n = List.length(this.items);
    if (n == at) { return null; }
    T head = this.items[at];
    if (at < 2 * (n - at) + 8) {
      this.__phorj_from = at + 1;
    } else {
      this.items = List.drop(this.items, at + 1);
      this.__phorj_from = 0;
    }
    return head;
  }
  function peekBack(): T? {
    int n = List.length(this.items);
    if (n == this.__phorj_from) { return null; }
    return this.items[n - 1];
  }
  function peekFront(): T? {
    if (List.length(this.items) == this.__phorj_from) { return null; }
    return this.items[this.__phorj_from];
  }
  function size(): int { return List.length(this.items) - this.__phorj_from; }
  function isEmpty(): bool { return List.length(this.items) == this.__phorj_from; }
  function toList(): List<T> {
    if (this.__phorj_from == 0) { return this.items; }
    return List.drop(this.items, this.__phorj_from);
  }
}
"#;

/// `Core.PriorityQueue` (DEC-301, collections breadth) — a generic MAX-priority queue, `class
/// PriorityQueue<T>`, with EXPLICIT integer priorities (like PHP `SplPriorityQueue`, `extract`
/// returns the highest-priority element). Pure-Phorj over two parallel `List`s (values +
/// priorities, index-aligned) and two kernels of `Core.Native.List` — no ladder. Chosen OVER PHP `SplPriorityQueue` with the SAME two "better than PHP"
/// departures as `Core.Deque` (DEC-300, fork-rule AUTO): `extractMax`/`peekMax` return `T?` (null
/// on empty) rather than throwing `RuntimeException`; the API is uniform and typed. Parallel lists
/// (not a `List<(T, int)>` of tuples) keep the element type `T` free of any tuple-key coercion
/// concern and lean only on the mature `Core.List` kernel. Constructed from an initial value list
/// (`new PriorityQueue(new List<int>())` empty) for `T` inference per the mandatory-`new` rule;
/// any seed values enter at priority 0 (a defined behaviour, `List.fill(0, len)` — never a
/// misaligned pair). Ties resolve to the FIRST element scanned at the max priority (deterministic;
/// PHP `SplPriorityQueue` is unspecified on ties, so this is stricter, not weaker). `insert` is O(1);
/// `extractMax`/`peekMax` look at every priority, in one native pass, and `extractMax` moves the
/// entries after the one it takes. A heap would be O(log n), but its order of storage depends on the
/// history of the queue, and `==` compares the entries in the order they were inserted.
pub(super) const PRIORITY_QUEUE_PRELUDE: &str = r#"
import Core.List;
import Core.Native.List as NativeList;

class PriorityQueue<T> {
  private mutable List<T> values;
  private mutable List<int> priorities;
  constructor(List<T> seed) {
    this.values = seed;
    this.priorities = List.fill(0, List.length(seed));
  }
  function insert(T value, int priority): void {
    this.values = List.append(this.values, value);
    this.priorities = List.append(this.priorities, priority);
  }
  function peekMax(): T? {
    int idx = NativeList.indexOfMax(this.priorities);
    if (idx < 0) { return null; }
    return this.values[idx];
  }
  function extractMax(): T? {
    int idx = NativeList.indexOfMax(this.priorities);
    if (idx < 0) { return null; }
    T v = this.values[idx];
    this.values = NativeList.removeAt(this.values, idx);
    this.priorities = NativeList.removeAt(this.priorities, idx);
    return v;
  }
  function size(): int { return List.length(this.values); }
  function isEmpty(): bool { return List.length(this.values) == 0; }
}
"#;

/// `Core.UriModule` (DEC-240) — one immutable RFC 3986 `Uri` class with the typed `UriError` taxonomy.
/// The instance state is a single validated RAW string; every accessor/wither/operation calls a
/// `Core.Native.Uri` native over it (`src/ext/uri/`), whose Rust kernel is pinned byte-for-byte to
/// the transpile twin — PHP 8.5's always-on `Uri\Rfc3986\Uri` (probe record:
/// `docs/research/2026-07-16-uri-twin-probes.md`) — so byte-identity holds with NO ladder
/// quarantine. Fallible natives return the new raw form or a `<<E>>`-sentinel message (`<` is
/// malformed anywhere in a URI, so the sentinel is collision-free); `UriError.fail` classifies
/// the message into the per-component taxonomy (richer than PHP's single `InvalidUriException`,
/// while the MESSAGES stay twin-identical). Getters are the NORMALIZED view (lowercased
/// scheme/host, dot-segments removed, unreserved percent-escapes decoded); the `raw*` family
/// returns the form as written.
#[path = "preludes_iterator.rs"]
mod iterator_prelude;
#[path = "preludes_mutable.rs"]
mod mutable_prelude;
pub(super) use iterator_prelude::ITERATOR_PRELUDE;
pub(super) use mutable_prelude::MUTABLE_PRELUDE;

/// `Core.ClosableModule` (DEC-364) — the release protocol behind `using (T h = …) { … }`. An
/// implementor becomes usable as a scope guard: the checker requires this interface before it will
/// emit the release call, which is what makes that call total (nothing probes for `close()` at
/// runtime).
///
/// **Named `ClosableModule`, not `Closable`, by DEC-278**: a module whose leaf equals the single
/// type it binds takes the `Module` suffix, so `import Core.ClosableModule.Closable;` is fully
/// explicit — the same shape as `Core.IteratorModule`/`Iterator` directly above.
///
/// `close()` declares no `throws`, so the common implementor needs nothing discharged at the `using`
/// site. Conformance does not compare `throws` (only params + return), so an implementor *may* still
/// declare them — `checker::stmt::using` requires those to be caught or declared, exactly as DEC-257
/// does for a throwing iterator's `foreach`.
pub(super) const CLOSABLE_PRELUDE: &str = r#"
interface Closable {
    function close(): void;
}
"#;

// DEC-273 wave 2: the uri prelude source moved to `crate::ext::uri_prelude` (colocation).

/// The compiler-known bounds, `<T: Ordered>` (DEC-826) and `<T: Key>` (DEC-691). Interfaces with no member
/// and no implementer: the checker decides what satisfies one (`checker::order_bound`,
/// `checker::set_element`), and none reaches a backend.
pub(super) const BOUND_PRELUDE: &str = "interface Ordered {}\ninterface Key {}\n";

/// The `Core.Time` value model (M-TIME, `docs/specs/2026-06-28-m-time-design.md`): the pure-Phorj
/// `Instant`, `Duration`, `Date`, and `DateTime` classes. Because the prelude is run through the same
/// backends and transpiler as user code, all calendar and formatting math is byte-identical by
/// construction; the only native is the clock seam (the `Core.Time` module in `src/native/time.rs`).
/// `Instant`, `Duration` and `Date` are UTC; the zone and the offset date-time (R2a, DEC-721..726) are
/// the second and third fragments (`native::time_zone_prelude`, `native::time_offset_prelude`), and
/// the machine's zone, like the clock, is impure and freezable (`Zone.freezeSystem`). Calendar math uses Hinnant's truncating-division-safe civil/day conversions, which port
/// verbatim since Phorj int division truncates toward zero (PHP `intdiv`).
pub(super) const TIME_PRELUDE: &str = r#"
import Core.String;
import Core.List;
import Core.Native.Time as NativeTime;
class Duration {
  constructor(public int ms) {}
  static function milliseconds(int n) -> Duration { return new Duration(n); }
  static function seconds(int n) -> Duration { return new Duration(n * 1000); }
  static function minutes(int n) -> Duration { return new Duration(n * 60000); }
  static function hours(int n) -> Duration { return new Duration(n * 3600000); }
  static function days(int n) -> Duration { return new Duration(n * 86400000); }
  function toMilliseconds() -> int { return this.ms; }
  function toSeconds() -> int { return this.ms / 1000; }
  function toMinutes() -> int { return this.ms / 60000; }
  function toHours() -> int { return this.ms / 3600000; }
  function toDays() -> int { return this.ms / 86400000; }
  function plus(Duration o) -> Duration { return new Duration(this.ms + o.ms); }
  function minus(Duration o) -> Duration { return new Duration(this.ms - o.ms); }
  function negate() -> Duration { return new Duration(-this.ms); }
  function isZero() -> bool { return this.ms == 0; }
  function isNegative() -> bool { return this.ms < 0; }
}
class Date {
  constructor(public int epochDay) {}
  // Howard Hinnant's days-from-civil / civil-from-days (truncating-division safe; Phorj int `/` is
  // truncate-toward-zero = PHP intdiv). `daysFromCivil`/`civil`/`pad2` are low-level building blocks
  // reused by `DateTime`; the everyday API is `of`/`year`/`month`/`day`/`addDays`/`toString`.
  static function daysFromCivil(int y, int m, int d) -> int {
    int yy = y - (if (m <= 2) { 1 } else { 0 });
    int era = (if (yy >= 0) { yy } else { yy - 399 }) / 400;
    int yoe = yy - era * 400;
    int doy = (153 * (if (m > 2) { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    int doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + doe - 719468;
  }
  static function civil(int z) -> List<int> {
    int zz = z + 719468;
    int era = (if (zz >= 0) { zz } else { zz - 146096 }) / 146097;
    int doe = zz - era * 146097;
    int yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    int y = yoe + era * 400;
    int doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    int mp = (5 * doy + 2) / 153;
    int d = doy - (153 * mp + 2) / 5 + 1;
    int m = if (mp < 10) { mp + 3 } else { mp - 9 };
    return [y + (if (m <= 2) { 1 } else { 0 }), m, d];
  }
  static function pad2(int n) -> string { return if (n < 10) { "0{n}" } else { "{n}" }; }
  // Zero-pad a non-negative year to 4 digits (ISO `YYYY`); proleptic negatives are emitted verbatim.
  static function pad4(int n) -> string {
    return if (n < 0) { "{n}" } else { if (n < 10) { "000{n}" } else { if (n < 100) { "00{n}" } else { if (n < 1000) { "0{n}" } else { "{n}" } } } };
  }
  static function of(int y, int m, int d) -> Date { return new Date(Date.daysFromCivil(y, m, d)); }
  static function ofEpochDay(int d) -> Date { return new Date(d); }
  // Parse an ISO date, exactly `YYYY-MM-DD`: what `toString` writes for the years 0000 to 9999, so each such
  // date round-trips. Returns null for anything else: a sign, a missing leading zero, a longer year, a month
  // out of range, or a day the month does not have (`2023-02-29`, `2026-04-31`).
  static function parse(string s) -> Date? {
    List<int> c = String.codepoints(s);
    if (List.length(c) != 10 || c[4] != 45 || c[7] != 45) { return null; }
    int y = Date.digits(c, 0, 4);
    int m = Date.digits(c, 5, 2);
    int d = Date.digits(c, 8, 2);
    if (y < 0 || m < 1 || m > 12 || d < 1 || d > 31) { return null; }
    // `of` rolls an impossible day into the next month (Feb 31 -> Mar 3): accept the date
    // only when it reads back as written (DATE-PARSE-ACCEPTS-IMPOSSIBLE-DATES).
    Date r = Date.of(y, m, d);
    if (r.month() == m && r.day() == d) { return r; }
    return null;
  }
  // The `count` ASCII digits at `at` as a number, -1 when one is not a digit.
  static function digits(List<int> c, int at, int count) -> int {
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
  function year() -> int { return Date.civil(this.epochDay)[0]; }
  function month() -> int { return Date.civil(this.epochDay)[1]; }
  function day() -> int { return Date.civil(this.epochDay)[2]; }
  function addDays(int n) -> Date { return new Date(this.epochDay + n); }
  function minusDays(int n) -> Date { return new Date(this.epochDay - n); }
  function daysUntil(Date o) -> int { return o.epochDay - this.epochDay; }
  // 1=Mon … 7=Sun (ISO-8601). epochDay 0 = 1970-01-01 = Thursday.
  function dayOfWeek() -> int {
    int w = (this.epochDay + 3) % 7;
    return (if (w < 0) { w + 7 } else { w }) + 1;
  }
  function isLeapYear() -> bool {
    int y = this.year();
    return (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
  }
  function isBefore(Date o) -> bool { return this.epochDay < o.epochDay; }
  function isAfter(Date o) -> bool { return this.epochDay > o.epochDay; }
  function compareTo(Date o) -> int {
    return if (this.epochDay < o.epochDay) { -1 } else { if (this.epochDay > o.epochDay) { 1 } else { 0 } };
  }
  function toString() -> string {
    List<int> c = Date.civil(this.epochDay);
    return "{Date.pad4(c[0])}-{Date.pad2(c[1])}-{Date.pad2(c[2])}";
  }
}
class Instant {
  constructor(public int ms) {}
  static function ofEpochMilliseconds(int m) -> Instant { return new Instant(m); }
  static function ofEpochSeconds(int s) -> Instant { return new Instant(s * 1000); }
  static function now() -> Instant { return new Instant(Time.nowMilliseconds()); }
  // Parse an ISO-8601 UTC instant, exactly `YYYY-MM-DDTHH:MM:SSZ` or the same without its `Z`: what `toIso`
  // writes for the years 0000 to 9999. Returns null for anything else, a fraction of a second included.
  static function parse(string s) -> Instant? {
    List<int> c = String.codepoints(s);
    int n = List.length(c);
    if (n != 19 && (n != 20 || c[19] != 90)) { return null; }
    if (c[10] != 84 || c[13] != 58 || c[16] != 58) { return null; }
    int h = Date.digits(c, 11, 2);
    int mi = Date.digits(c, 14, 2);
    int sec = Date.digits(c, 17, 2);
    if (h < 0 || h > 23 || mi < 0 || mi > 59 || sec < 0 || sec > 59) { return null; }
    if (var d = Date.parse(String.substring(s, 0, 10))) {
      return Instant.ofCivil(d.year(), d.month(), d.day(), h, mi, sec);
    }
    return null;
  }
  function epochMilliseconds() -> int { return this.ms; }
  function epochSeconds() -> int { return this.ms / 1000; }
  function plus(Duration d) -> Instant { return new Instant(this.ms + d.ms); }
  function minus(Duration d) -> Instant { return new Instant(this.ms - d.ms); }
  function durationSince(Instant o) -> Duration { return new Duration(this.ms - o.ms); }
  function isBefore(Instant o) -> bool { return this.ms < o.ms; }
  function isAfter(Instant o) -> bool { return this.ms > o.ms; }
  function compareTo(Instant o) -> int {
    return if (this.ms < o.ms) { -1 } else { if (this.ms > o.ms) { 1 } else { 0 } };
  }
  // Civil-date view (UTC, day-resolution): floor-divide milliseconds by a day (floor, not truncate, so a
  // pre-1970 instant maps to the right civil day).
  function toDate() -> Date {
    int day = if (this.ms >= 0) { this.ms / 86400000 } else { (this.ms - 86399999) / 86400000 };
    return Date.ofEpochDay(day);
  }
  // This instant read in `zone`: its local wall clock and offset (R2a, DEC-722).
  function at(Zone zone) -> OffsetDateTime { return new OffsetDateTime(this, zone.offsetSecondsAt(this)); }
  // ── civil (wall-time) view, UTC ──────────────────────────────────────────────────────────────
  // An `Instant` is also the human date-time: it exposes year/month/day/hour/minute/second/milliseconds and
  // an ISO-8601 string. (No separate `DateTime` class — that name collides with PHP's built-in, and
  // `Instant` already IS the point in time; fields are derived on demand.) `ofCivil` builds an instant
  // from broken-down UTC fields.
  static function ofCivil(int y, int mo, int d, int h, int mi, int s) -> Instant {
    int day = Date.daysFromCivil(y, mo, d);
    return new Instant(day * 86400000 + h * 3600000 + mi * 60000 + s * 1000);
  }
  // Milliseconds within the current UTC day, always in [0, 86399999] (uses the floored epoch-day).
  function millisecondsOfDay() -> int {
    int day = if (this.ms >= 0) { this.ms / 86400000 } else { (this.ms - 86399999) / 86400000 };
    return this.ms - day * 86400000;
  }
  function year() -> int { return this.toDate().year(); }
  function month() -> int { return this.toDate().month(); }
  function day() -> int { return this.toDate().day(); }
  function dayOfWeek() -> int { return this.toDate().dayOfWeek(); }
  function hour() -> int { return this.millisecondsOfDay() / 3600000; }
  function minute() -> int { return (this.millisecondsOfDay() / 60000) % 60; }
  function second() -> int { return (this.millisecondsOfDay() / 1000) % 60; }
  function milliseconds() -> int { return this.millisecondsOfDay() % 1000; }
  // ISO-8601 UTC: `YYYY-MM-DDTHH:MM:SSZ` (always `Z`; second-resolution, sub-second dropped). For any
  // other layout, interpolate the accessors directly (Phorj has first-class string interpolation).
  function toIso() -> string {
    List<int> c = Date.civil(this.toDate().epochDay);
    string date = "{Date.pad4(c[0])}-{Date.pad2(c[1])}-{Date.pad2(c[2])}";
    string time = "{Date.pad2(this.hour())}:{Date.pad2(this.minute())}:{Date.pad2(this.second())}";
    return "{date}T{time}Z";
  }
}
"#;

/// A virtual `Core.*` module: its import path, its optional injected prelude source, how it gates
/// (whole-module-only vs also member-imports), and the injected member-type names that must be
/// import-qualified (the `module_of` contribution). UA-L2 (registry-unification): the single source
/// for BOTH the prelude-injection fold ([`inject_core_modules`]) AND the injected-type discipline
/// ([`core_module_of`]) — so a new Core module (Connection, HTTP expansions) is ONE row here, not edits in
/// the eight `inject_*_prelude` fns plus the hand-synced `module_of` match this replaced.
pub(crate) struct VirtualModule {
    /// Import path segments `["Core","Http"]`; gates injection + qualifier root. `pub(super)`: read by `cli::module_catalog` (LSP import completion).
    pub(super) module: &'static [&'static str],
    /// The `module_of` return value for this row's `bare_types` (the dotted module below `Core.`),
    /// e.g. `"Http"`, `"Time"`, `"Runtime.Integer"`. Only meaningful when `bare_types` is non-empty.
    qualifier: &'static str,
    /// The prelude source FRAGMENTS to inject (in order) when the module is imported; empty for
    /// attribute-only modules (`Core.DependencyInjection`/`Core.Runtime*`) that contribute to
    /// `module_of` but inject no enum/class prelude. Plural since DEC-331 slice 2: `Core.Http`
    /// splits its source across two consts (Inv-13) — the fold treats the fragments as one prelude.
    pub(crate) srcs: &'static [&'static str],
    /// `true` → a member-import (`import Core.Http.Router`) also pulls the prelude in
    /// ([`imports_module_or_member`]); `false` → only a whole-module import (`import Core.Json`).
    member_gated: bool,
    /// Injected member-type names that `module_of` maps to `qualifier` — seeded EXPLICITLY to the
    /// pre-UA-L2 `module_of` set. NB: kept separate from the prelude's own declared names (the
    /// shadow-check derives those from the parsed source) — e.g. `Core.Time` injects `DateTime` too,
    /// but `DateTime` is deliberately NOT in `module_of` (see KNOWN_ISSUES). Fusing the two lists
    /// would silently change gating; `DateTime` is the proof they diverge.
    pub(crate) bare_types: &'static [&'static str],
}

// DEC-273 wave 3: the database prelude source moved to `crate::ext::database_prelude` (colocation).

/// The Core-module registry, in the SAME order as the pre-UA-L2 injection chain.
///
/// **Order no longer decides WHETHER a transitive import is honoured** (DEC-348): the fold in
/// [`inject_core_modules`] runs to a fixed point, so a prelude that `import`s another row gets it
/// injected whether that row sits earlier or later. It used to be single-pass, which made order
/// load-bearing and made an earlier-row import fail in total silence.
///
/// Order still decides the ORDER of injected items in the resulting program, so a reorder is not
/// free — it can move declarations in transpiled PHP output. `examples/web/route-constraints.phg`
/// (a regex-constrained route with no explicit `import Core.Regex`, relying on `HTTP_PRELUDE`'s
/// transitive one) remains the regression guard for the transitive-injection path itself.
/// DEC-282 (unused-import analysis) — the names an `import Core.…;` WHOLE-MODULE row binds into a
/// file: the qualifier's leaf plus every injected bare type (`Core.IteratorModule` binds
/// `Iterator`; `Core.Runtime` binds `Entry`; …). `None` for a path that is not a whole-module row
/// (member imports bind their own leaf and are scanned by it).
pub(crate) fn core_module_bound_names(path: &[String]) -> Option<Vec<String>> {
    let vm = CORE_MODULES.iter().find(|vm| {
        vm.module.len() == path.len() && vm.module.iter().zip(path).all(|(a, b)| a == b)
    })?;
    let mut names: Vec<String> = vec![vm
        .qualifier
        .rsplit('.')
        .next()
        .unwrap_or(vm.qualifier)
        .to_string()];
    names.extend(vm.bare_types.iter().map(|s| (*s).to_string()));
    Some(names)
}

pub(crate) const CORE_MODULES: &[VirtualModule] = &[
    // NOTE (DEC-331 slice 2): the `Core.Json` row sits AFTER `Core.Http` — the Http prelude is its
    // sole transitive importer (`RequestBody.json()`). That placement was REQUIRED when the
    // fold was single-pass (it could only reach later rows); since DEC-348 made the fold run to a
    // fixed point it is merely conventional, and the row is left where it is because moving it would
    // shuffle injected-item order for no gain.
    VirtualModule {
        module: &["Core", "Decimal"],
        qualifier: "Decimal",
        srcs: &[ROUNDING_MODE_PRELUDE],
        member_gated: true,
        bare_types: &["RoundingMode"],
    },
    // `Core.Encoding` (DEC-468) — the charset enum for `Encoding.decode`/`encode`. The base64/hex
    // rows of the same module are pure natives and need no prelude; this row exists solely to inject
    // `Charset`, which is why the module appears here at all.
    VirtualModule {
        module: &["Core", "Encoding"],
        qualifier: "Encoding",
        srcs: &[CHARSET_PRELUDE],
        member_gated: true,
        bare_types: &["Charset"],
    },
    // `Core.Process` (DEC-472) — the value types of `run`/`runWith`, the errors `runWith` throws and
    // the class that holds it (DEC-758); the module's other functions are natives.
    VirtualModule {
        module: &["Core", "Process"],
        qualifier: "Process",
        srcs: &[crate::native::process_prelude::PROCESS_PRELUDE],
        member_gated: true,
        bare_types: &[
            "Process",
            "ProcessError",
            "ProcessOptions",
            "ProcessOutputLimitError",
            "ProcessResult",
            "ProcessTimeoutError",
        ],
    },
    // `Core.Native.Process` — the INTERNAL native behind `Process.runWith`.
    VirtualModule {
        module: &["Core", "Native", "Process"],
        qualifier: "Native.Process",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // DEC-656: `Core.Random`'s natives need no prelude; this row injects the `Rng` class, gated like
    // `JsonOptions`: `import Core.Random.Rng;` or the qualified `Random.Rng`.
    VirtualModule {
        module: &["Core", "Random"],
        qualifier: "Random",
        srcs: &[crate::native::random_prelude::RANDOM_PRELUDE],
        member_gated: true,
        bare_types: &["Rng"],
    },
    VirtualModule {
        module: &["Core", "Option"],
        qualifier: "Option",
        srcs: &[OPTION_PRELUDE],
        member_gated: true,
        bare_types: &[],
    },
    VirtualModule {
        module: &["Core", "Result"],
        qualifier: "Result",
        srcs: &[RESULT_PRELUDE],
        member_gated: true,
        bare_types: &[],
    },
    // `Core.DebugModule` (DEC-238) — the dumper prelude (std-only, always compiled).
    VirtualModule {
        module: &["Core", "DebugModule"],
        qualifier: "DebugModule",
        srcs: &[crate::ext::debug_prelude::PRELUDE],
        member_gated: true,
        bare_types: &["Debug", "Dumped"],
    },
    // `Core.Native.Debug` — the INTERNAL renderer native.
    VirtualModule {
        module: &["Core", "Native", "Debug"],
        qualifier: "Native.Debug",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.SessionModule` (W3, TOP-20 #3) — HTTP sessions over the Core.Http value types. MUST precede
    // `Core.Http` (its `import Core.Http` transitively injects it — the forward-fold rule).
    VirtualModule {
        module: &["Core", "SessionModule"],
        qualifier: "SessionModule",
        srcs: &[crate::ext::session_prelude::PRELUDE],
        member_gated: true,
        bare_types: &["Session"],
    },
    // `Core.Native.Session` — the INTERNAL session-store natives (std-only; DEC-273: gated behind the `session` feature via the ext::session extension).
    VirtualModule {
        module: &["Core", "Native", "Session"],
        qualifier: "Native.Session",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Input` (DEC-281) — the stdin module (Output's twin); prelude over Core.Native.Input.
    VirtualModule {
        module: &["Core", "Input"],
        qualifier: "Input",
        srcs: &[INPUT_PRELUDE],
        member_gated: true,
        bare_types: &["Input", "InputLines"],
    },
    // `Core.Native.Input` — the INTERNAL stdin natives (std-only, always compiled).
    VirtualModule {
        module: &["Core", "Native", "Input"],
        qualifier: "Native.Input",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    VirtualModule {
        module: &["Core", "Http"],
        qualifier: "Http",
        // Five fragments (Inv-13 split): the header-safety policy and the cookie type (FIRST: it
        // carries the imports and keeps the items' order), the classic surface, the DEC-331 slice-2
        // rich Request, the slice-3 D4 serve configuration and the serve bridge.
        srcs: &[
            crate::cli::http_header_prelude::HEADER_PRELUDE,
            crate::cli::http_prelude::HTTP_PRELUDE,
            crate::cli::http_request_prelude::REQUEST_PRELUDE,
            crate::cli::serve_config_prelude::SERVE_CONFIG_PRELUDE,
            crate::cli::http_serve_prelude::HTTP_SERVE_PRELUDE,
        ],
        member_gated: true,
        bare_types: &[
            "AttrBag",
            "Cookie",
            // DEC-363 — the header-safety policy + the ruled public pre-check helpers.
            "HeaderSafety",
            "FileBag",
            // DEC-331 D5 (S3.3a) — the `Http.serve` receiver. A class whose name equals its own
            // module qualifier; `Core.Input`'s `class Input` is the shipped precedent.
            "Http",
            "HeaderBag",
            "MultipartPart",
            "ParamBag",
            "Request",
            "RequestBody",
            // DEC-331 slice 3 (D4 / Rich-Request D8a).
            "RequestParsing",
            "Response",
            "ServeConfig",
            "Route",
            "Router",
            "SameSite",
            "UploadedFile",
        ],
    },
    // `Core.Native.Http` — the INTERNAL rich-Request wire natives (std-only baseline, always
    // compiled; DEC-331 slice 2).
    VirtualModule {
        module: &["Core", "Native", "Http"],
        qualifier: "Native.Http",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Toml` (R9, DEC-709, DEC-736) — TOML 1.0 in Phorj. BEFORE Json and Time: its `import Core.Json`
    // and `import Core.Time.*` inject those preludes (the Http-before-Json ordering rule).
    VirtualModule {
        module: &["Core", "Toml"],
        qualifier: "Toml",
        srcs: &[
            crate::native::toml_prelude::VALUE,
            crate::native::toml_prelude::READER,
            crate::native::toml_prelude::TEXT,
            crate::native::toml_prelude::SCALAR,
            crate::native::toml_prelude::RENDER,
            crate::native::toml_prelude::SCAN,
            crate::native::toml_prelude::PATCH,
            crate::native::toml_prelude::PLACE,
        ],
        member_gated: true,
        bare_types: &["TomlValue", "TomlError"],
    },
    // `Core.Json` — AFTER Http since DEC-331 slice 2 (see the note at the array head): the Http
    // prelude's `import Core.Json` transitively injects the enum for `body.json()`.
    VirtualModule {
        module: &["Core", "Json"],
        qualifier: "Json",
        srcs: &[JSON_PRELUDE],
        // DEC-657: `import Core.Json.JsonOptions;` pulls the prelude in and binds the options class.
        member_gated: true,
        bare_types: &["JsonError", "JsonOptions"],
    },
    VirtualModule {
        module: &["Core", "Regex"],
        qualifier: "Regex",
        srcs: &[crate::ext::regex_prelude::PRELUDE],
        member_gated: false,
        bare_types: &[],
    },
    VirtualModule {
        module: &["Core", "Time"],
        qualifier: "Time",
        srcs: &[
            TIME_PRELUDE,
            crate::native::time_zone_prelude::PRELUDE,
            crate::native::time_offset_prelude::PRELUDE,
        ],
        member_gated: true,
        bare_types: &[
            "Duration",
            "Date",
            "Instant",
            "Zone",
            "ZoneError",
            "OffsetDateTime",
        ],
    },
    // `Core.UriModule` (DEC-240) — the RFC 3986 `Uri` class + `UriError` taxonomy over `Core.Native.Uri`.
    VirtualModule {
        module: &["Core", "UriModule"],
        qualifier: "UriModule",
        srcs: &[crate::ext::uri_prelude::PRELUDE],
        member_gated: true,
        bare_types: &[
            "Uri",
            "UriError",
            "UriMalformedError",
            "UriBadSchemeError",
            "UriBadUserInfoError",
            "UriBadHostError",
            "UriBadPortError",
            "UriPortOutOfRangeError",
            "UriBadPathError",
            "UriBadQueryError",
            "UriBadFragmentError",
            "UriBaseNotAbsoluteError",
        ],
    },
    // `Core.Database` (DEC-208) — the enhanced-PDO surface classes. MUST precede `Core.Native.Database` (its natives)
    // so its `import Core.Native.Database` triggers the natives being in scope (the Http→Regex ordering rule).
    VirtualModule {
        module: &["Core", "Database"],
        qualifier: "Database",
        srcs: &[crate::ext::database_prelude::PRELUDE],
        member_gated: true,
        bare_types: &[
            "Connection",
            "Statement",
            "Row",
            "DatabaseError",
            "DatabaseHandle",
            // DEC-208 item H — the streaming surfaces (untyped row cursor + typed lazy stream).
            "RowStream",
            "DatabaseStream",
            // DEC-208 slice B2 — the column naming strategy enum, member-gated so
            // `new Naming.SnakeToCamel()` resolves after `import Core.Database.Naming;` (nothing in the wind).
            "Naming",
            // DEC-208 slice C typed taxonomy — member-gated so `catch (UniqueViolationError e)` resolves
            // in user code after `import Core.Database.UniqueViolationError;` (nothing in the wind).
            "UniqueViolationError",
            "ConstraintViolationError",
            "ConnectionError",
            "SerializationFailureError",
            "TimeoutError",
            "SyntaxError",
        ],
    },
    // `Core.IteratorModule` (DEC-257) — THE pull-iteration protocol: any implementor is foreach-able.
    // Shape developer-ruled 2026-07-16: `hasNext()/next()` (nullable element types are sound —
    // null is never a termination signal); calling `next()` past exhaustion is a documented
    // FAULT contract ("iterator exhausted") for stdlib implementors. ROW ORDER MATTERS: this
    // row sits AFTER every prelude that itself imports Core.IteratorModule (Connection's streams implement
    // it) — the injection fold walks the registry once, so a dependency row must come LATER
    // than its dependents (same rule as DbSys/Result after Connection).
    VirtualModule {
        module: &["Core", "IteratorModule"],
        qualifier: "IteratorModule",
        srcs: &[ITERATOR_PRELUDE],
        member_gated: true,
        bare_types: &["Iterator", "ThrowingIterator"],
    },
    // `Core.Mutable` (DEC-368): a shared box with one public mutable `value` field, the value a lambda
    // captures when it must change state its caller sees (a captured local is a copy, DEC-357).
    VirtualModule {
        module: &["Core", "Mutable"],
        qualifier: "Mutable",
        srcs: &[MUTABLE_PRELUDE],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Mail` (DEC-223) — the native-mailer prelude (twin of `Core.Database`). MUST precede `Core.Secret`
    // (its `import Core.Secret` transitively injects it — the same forward-fold rule as Connection→Secret) and
    // `Core.Native.Mail` (its natives).
    VirtualModule {
        module: &["Core", "Mail"],
        qualifier: "Mail",
        srcs: &[crate::ext::mail_prelude::PRELUDE],
        member_gated: true,
        bare_types: &[
            "Mailer",
            "Email",
            "Address",
            "Attachment",
            "MailError",
            "MailHandle",
            "SmtpConfig",
            "SendmailTransport",
            "FileTransport",
            "NullTransport",
            // The typed taxonomy — member-gated so `catch (AuthFailedError e)` resolves after
            // `import Core.Mail.AuthFailedError;` (nothing in the wind).
            "ConnectionFailedError",
            "AuthFailedError",
            "RecipientRejectedError",
            "TlsError",
            "InvalidAddressError",
            "MessageBuildFailedError",
            "MailTimeoutError",
            "MailIoError",
        ],
    },
    // `Core.FileSystemModule` (W3) — the typed filesystem prelude (std-only, always compiled). Taxonomy names are
    // FileSystem-PREFIXED (a bare `NotFound` bare_type captured a user-space class — caught live).
    VirtualModule {
        module: &["Core", "FileSystemModule"],
        qualifier: "FileSystemModule",
        srcs: &[
            crate::native::fs_prelude::FS_PRELUDE,
            crate::native::fs_prelude_iter_lock::FS_PRELUDE_ITER_LOCK,
        ],
        member_gated: true,
        bare_types: &[
            "FileSystem",
            "FileSystemError",
            "FileSystemNotFoundError",
            "FileSystemPermissionDeniedError",
            "FileSystemAlreadyExistsError",
            "FileSystemNotADirectoryError",
            "FileSystemIsADirectoryError",
            "FileSystemDirNotEmptyError",
            "FileSystemIoError",
            // DEC-348 — the `using` subject returned by the (private) lock acquisition.
            "FileLock",
            // DEC-347 — the streaming `ThrowingIterator<string, FileSystemError>` returned by `FileSystem.lines`.
            "FileLines",
        ],
    },
    // `Core.ClosableModule` (DEC-364) — the `using` release protocol. Imported by `Core.Database`
    // (its `Connection` is `Closable`) and `Core.FileSystemModule` (its `FileLock` is).
    // ROW ORDER IS NO LONGER LOAD-BEARING (DEC-348): the fold runs to a fixed point, so a prelude's
    // import is honoured whether the imported row sits earlier or later. Before that, a single pass
    // could only reach LATER rows and an earlier one was dropped in silence — the constraint this
    // comment used to carry. `Core.Option` (an early row, imported by the FS prelude) is the case
    // that forced the fix; `gate_tests::a_prelude_import_of_an_earlier_registry_row_is_still_injected`
    // is the ratchet.
    // `Core.ErrorModule` (DEC-421) — the standard error taxonomy. Named `ErrorModule` rather than
    // `Error` because `Error` is already the built-in marker interface these six implement, and a
    // qualifier leaf of `Error` would bind that name to two things in one file.
    VirtualModule {
        module: &["Core", "ErrorModule"],
        qualifier: "ErrorModule",
        srcs: &[crate::native::error_prelude::ERROR_PRELUDE],
        member_gated: true,
        bare_types: &[
            "RuntimeError",
            "LogicError",
            "MathError",
            "TypeMismatchError",
            "InvalidValueError",
            "IoError",
        ],
    },
    VirtualModule {
        module: &["Core", "ClosableModule"],
        qualifier: "ClosableModule",
        srcs: &[CLOSABLE_PRELUDE],
        member_gated: true,
        bare_types: &["Closable"],
    },
    // `Core.Native.Time` — the INTERNAL system-zone seam of `Core.Time` (R2a, DEC-721).
    VirtualModule {
        module: &["Core", "Native", "Time"],
        qualifier: "Native.Time",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Native.List` — the kernels only `Core.PriorityQueue` calls.
    VirtualModule {
        module: &["Core", "Native", "List"],
        qualifier: "Native.List",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Native.FileSystem` — the INTERNAL filesystem natives.
    VirtualModule {
        module: &["Core", "Native", "FileSystem"],
        qualifier: "Native.FileSystem",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.HttpClientModule` (W3-2) — the sync HTTP client prelude (native-only, `http-client` feature).
    VirtualModule {
        module: &["Core", "HttpClientModule"],
        qualifier: "HttpClientModule",
        srcs: &[crate::ext::http_client_prelude::PRELUDE],
        member_gated: true,
        bare_types: &[
            "HttpClient",
            "HttpResponse",
            "HttpClientError",
            "HttpClientHandle",
            "InvalidUrlError",
            "HttpConnectionFailedError",
            "HttpTimeoutError",
            "HttpTlsError",
            "ProtocolError",
            "TooManyRedirectsError",
            "InsecureRedirectError",
            "TooLargeError",
        ],
    },
    // `Core.Secret` (Fork B) — the opaque `Secret<T>` credential wrapper. Placed AFTER `Core.Database` because
    // `Core.Database`'s `import Core.Secret` (for the `Connection.withPassword(dsn, Secret<string>)` factory, DEC-208
    // slice G) transitively injects it, and transitive injection only reaches modules that appear LATER
    // in this list (the same forward-fold rule as Http→Regex — an EARLIER module is never pulled by a
    // later importer). A direct `import Core.Secret;` in user code works from any position (user imports
    // seed the injected set), so this move does not affect standalone Secret programs. Nothing else
    // imports Core.Secret, so nothing needs it injected before this point.
    VirtualModule {
        module: &["Core", "Secret"],
        qualifier: "Secret",
        srcs: &[SECRET_PRELUDE],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Deque` (DEC-300) — the generic double-ended queue. Pure-phorj over `Core.List`; no
    // transitive Core-class import (only the native `Core.List`), so position is not load-bearing.
    VirtualModule {
        module: &["Core", "Deque"],
        qualifier: "Deque",
        srcs: &[DEQUE_PRELUDE],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.PriorityQueue` (DEC-301) — the generic max-priority queue. Pure-phorj over `Core.List`
    // (two parallel lists); like `Core.Deque`, only imports the native `Core.List` — position not
    // load-bearing.
    VirtualModule {
        module: &["Core", "PriorityQueue"],
        qualifier: "PriorityQueue",
        srcs: &[PRIORITY_QUEUE_PRELUDE],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Native.Database` — the INTERNAL DB natives (open/prepare/bind/query/exec/get*) the `Core.Database` prelude
    // wraps. Native-only (no prelude); a distinct qualifier so a prelude `class Connection` never collides with
    // the native leaf. Feature-gated (`database`): the natives only exist under `--features database`.
    VirtualModule {
        module: &["Core", "Native", "Database"],
        qualifier: "Native.Database",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Native.HttpClient` — the INTERNAL HTTP-client natives (`http-client` feature).
    VirtualModule {
        module: &["Core", "Native", "HttpClient"],
        qualifier: "Native.HttpClient",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // `Core.Native.Mail` — the INTERNAL mailer natives the `Core.Mail` prelude wraps (the `Core.Native.Database`
    // twin, DEC-223). Feature-gated (`mail`): the natives only exist under `--features mail`.
    VirtualModule {
        module: &["Core", "Native", "Mail"],
        qualifier: "Native.Mail",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
    // Attribute-only modules — no prelude to inject; they exist only to gate their `#[…]` types.
    VirtualModule {
        module: &["Core", "Runtime", "Integer"],
        qualifier: "Runtime.Integer",
        srcs: &[],
        member_gated: false,
        bare_types: &["UncheckedOverflow"],
    },
    VirtualModule {
        module: &["Core", "Runtime"],
        qualifier: "Runtime",
        srcs: &[],
        member_gated: false,
        // DEC-191: `#[Entry]` is import-gated (wind rule), like the UncheckedOverflow precedent one
        // row up; DEC-318 adds the `#[Config]` provider marker under the same gate. DEC-337 adds
        // `EntryKind` — the injected enum whose variants (`EntryKind.Cli`/`.Web`) name the entry
        // role, import-gated (`import Core.Runtime.EntryKind;`) so kinds are never "in the wind".
        bare_types: &["Attribute", "Entry", "Config", "EntryKind", "Deprecated"],
    },
    VirtualModule {
        module: &["Core", "DependencyInjection"],
        qualifier: "DependencyInjection",
        srcs: &[],
        member_gated: false,
        bare_types: &["Injectable", "Provides", "Transient"],
    },
    // `Core.Log` (DEC-220 base; DEC-317 Log-v2): leveled logging with configurable channels.
    // Qualified calls `Log.<level>/channel/configure` resolve to the `Core.Log` natives; the prelude
    // declares the pure config/handle classes (`Level`, formatters, handlers, `ChannelConfig`,
    // `LogConfig`, `Channel`) over the `Core.Native.Log` emit kernel. Impure (stderr/file side
    // effects) ⇒ an importing program is quarantined from the byte-identity differential; the PHP
    // leg emits the same content contract via the gated `__phorj_log_*` helpers.
    VirtualModule {
        module: &["Core", "Log"],
        qualifier: "Log",
        srcs: &[crate::native::log::PRELUDE],
        member_gated: false,
        bare_types: &[
            "Level",
            "LogFormatter",
            "LineFormatter",
            "JsonFormatter",
            "LogSink",
            "StreamHandler",
            "FileHandler",
            "RotatingFileHandler",
            "ChannelConfig",
            "LogConfig",
            "Logger",
        ],
    },
    VirtualModule {
        module: &["Core", "Bound"],
        qualifier: "Bound",
        srcs: &[BOUND_PRELUDE],
        member_gated: true,
        bare_types: &["Ordered", "Key"],
    },
    // `Core.Native.Log` — the INTERNAL emit kernel the `Core.Log` prelude `Channel` calls.
    VirtualModule {
        module: &["Core", "Native", "Log"],
        qualifier: "Native.Log",
        srcs: &[],
        member_gated: false,
        bare_types: &[],
    },
];

/// Feature-gated Core modules: `(module path, compiled-in?, cargo feature name)`. When such a module
/// is imported on a build WITHOUT its feature, [`unavailable_core_module`] produces ONE clean
/// `E-EXTENSION-DISABLED` diagnostic — replacing the otherwise-inevitable wall of prelude-internal
/// `E-UNKNOWN-IDENT`s (the prelude classes reference natives that do not exist in that build).
/// New gated module (e.g. `Core.Mail`) = one row here.
/// DEC-273: the gated-module table is now DERIVED from the extension registry
/// (`crate::ext::registry::EXTENSIONS` — one row per extension, each listing the Core modules it
/// provides). A new gated module = its extension row; nothing to edit here.
///
/// The dotted names of extension-provided Core modules NOT compiled into THIS build. Test
/// harnesses (the differential/example sweeps) use it to skip gated examples loudly on reduced
/// builds instead of failing on `E-EXTENSION-DISABLED` (e.g. `examples/mail/` on a build without
/// `--features mail`).
pub fn unavailable_gated_modules() -> Vec<String> {
    crate::ext::registry::disabled()
        .flat_map(|e| e.modules.iter().map(|m| (*m).to_string()))
        .collect()
}

/// If the program imports a feature-gated Core module whose feature is compiled out, the diagnostic
/// to abort with (checked on the RAW program, before any prelude injection).
/// True when the dotted import path targets `module` — the module itself or one of its members
/// (`Core.Mail` and `Core.Mail.SmtpConfig` both target `Core.Mail`; `Core.Mailer` does NOT —
/// the `.` boundary is what separates a member from an unrelated longer name). Extracted so the
/// disabled-import matching has feature-independent unit coverage (the gate body itself only
/// runs on reduced builds, which the all-features CI gate never is).
fn import_targets_module(dotted: &str, module: &str) -> bool {
    dotted == module
        || (dotted.len() > module.len()
            && dotted.starts_with(module)
            && dotted.as_bytes()[module.len()] == b'.')
}

pub(super) fn unavailable_core_module(prog: &Program) -> Option<crate::diagnostic::Diagnostic> {
    use crate::ast::Item;
    for it in &prog.items {
        let Item::Import { path, span, .. } = it else {
            continue;
        };
        let dotted = path.join(".");
        for ext in crate::ext::registry::disabled() {
            for m in ext.modules {
                if import_targets_module(&dotted, m) {
                    return Some(
                        crate::diagnostic::Diagnostic::new(
                            crate::diagnostic::Stage::Type,
                            format!(
                                "`{m}` is provided by the `{}` extension, which is not compiled into this `phg` build",
                                ext.name
                            ),
                            span.line,
                            span.col,
                        )
                        .with_code("E-EXTENSION-DISABLED")
                        .with_hint(format!(
                            "rebuild with the `{}` cargo feature — `cargo build --features {}` (default-set extensions are absent only under `--no-default-features`); `phg extensions` lists every extension and its state",
                            ext.feature, ext.feature
                        )),
                    );
                }
            }
        }
    }
    None
}

/// The injected member type → owning module qualifier (UA-L2: the registry-derived replacement for
/// the hand-synced `module_of` match). Reused by the injected-type discipline
/// (`checker::enforce_injected`) and the qualified-construction dispatch (`checker::calls`/`expr`).
pub(crate) fn core_module_of(name: &str) -> Option<&'static str> {
    CORE_MODULES
        .iter()
        .find(|m| m.bare_types.contains(&name))
        .map(|m| m.qualifier)
}

/// Inject every applicable `Core.*` prelude at the program head, in registry order. Replaces the
/// eight chained `inject_*_prelude` fns with one uniform fold (UA-L2). For each module whose import
/// is present, each prelude item is prepended only if absent (imports by path; functions by a user's
/// name; types by an already-injected copy only, DEC-686) and injected enums are marked `injected` (qualified-variant discipline). A no-op (borrowed) for a
/// program that imports no injected Core module — such programs stay byte-for-byte unchanged.
pub(super) fn inject_core_modules(prog: &Program) -> std::borrow::Cow<'_, Program> {
    use crate::ast::Item;
    let mut cur: std::borrow::Cow<'_, Program> = std::borrow::Cow::Borrowed(prog);
    // A running per-FRAGMENT counter, so every injected prelude fragment gets its own disjoint
    // offset range regardless of how many fragments each module carries (a per-module index times a
    // varying fragment count would not be injective).
    let mut frag_index = 0usize;
    // The fold runs to a FIXED POINT, not once. A prelude may itself `import Core.X`, and a single
    // pass could only honour that when `X` sat LATER in `CORE_MODULES` — an earlier row was dropped
    // SILENTLY (DEC-348: `Core.FileSystemModule` importing `Core.Option`). Each module still injects
    // at most once (`done`), so a pass that injects nothing new terminates the loop; with N rows the
    // worst case is N passes, and today the second pass is a pure no-op for every existing program.
    let mut done = [false; CORE_MODULES.len()];
    loop {
        let mut injected_this_pass = false;
        for (idx, m) in CORE_MODULES.iter().enumerate() {
            if m.srcs.is_empty() || done[idx] {
                continue;
            }
            let p = cur.as_ref();
            let gated_in = if m.member_gated {
                imports_module_or_member(p, m.module)
            } else {
                p.items.iter().any(|it| {
                    matches!(it, Item::Import { path, .. }
                    if path.len() == m.module.len()
                        && path.iter().zip(m.module).all(|(a, b)| a == b))
                })
            };
            if !gated_in {
                continue;
            }
            let mut parsed_items: Vec<Item> = Vec::new();
            for src in m.srcs {
                // Offsets rebased per fragment so an injected span can never equal a user-file span —
                // see `lex_parse_injected` for the divergence this closes.
                let parsed = lex_parse_injected(src, frag_index);
                frag_index += 1;
                let Ok(parsed) = parsed else {
                    continue; // unreachable: `every_registry_prelude_fragment_parses` keeps every fragment valid
                };
                parsed_items.extend(parsed.items);
            }
            let mut prepend: Vec<Item> = Vec::new();
            for it in parsed_items {
                let absent = match &it {
                    // DEC-459: same PATH AND same ALIAS. Comparing the path alone dropped the prelude's
                    // `import Core.Native.Http as NativeHttp;` whenever the user imported that module
                    // under any other alias, leaving the serve prelude's own calls unbound.
                    Item::Import { path, alias, .. } => !p.items.iter().any(|x| {
                        matches!(x, Item::Import { path: xp, alias: xa, .. }
                        if xp.join(".") == path.join(".") && xa == alias)
                    }),
                    // DEC-686 (a): a TYPE is injected whatever the user declares, so a user type of
                    // its name is reported (`injected_clash`, one `E-DUP-TYPE` at the user's line)
                    // instead of replacing it for the prelude, the natives and every package. Only
                    // an already-injected type of the same kind (another module's copy) is skipped.
                    Item::Enum(e) => !p.items.iter().any(|x| {
                        matches!(x, Item::Enum(y) if y.name == e.name
                            && y.span.start >= super::prelude_spans::INJECTED_SPAN_BASE)
                    }),
                    Item::Class(c) => !p.items.iter().any(|x| {
                        matches!(x, Item::Class(y) if y.name == c.name
                            && y.span.start >= super::prelude_spans::INJECTED_SPAN_BASE)
                    }),
                    Item::Function(f) => !p
                        .items
                        .iter()
                        .any(|x| matches!(x, Item::Function(y) if y.name == f.name)),
                    // DEC-257: `Core.IteratorModule` injects an INTERFACE — same rule as classes/enums.
                    Item::Interface(i) => !p.items.iter().any(|x| {
                        matches!(x, Item::Interface(y) if y.name == i.name
                            && y.span.start >= super::prelude_spans::INJECTED_SPAN_BASE)
                    }),
                    _ => false,
                };
                // Multi-fragment preludes may repeat an import across fragments — dedupe within the
                // batch too (the absent-check above only sees the pre-injection program).
                let dup_in_batch = match &it {
                Item::Import { path, .. } => prepend.iter().any(|x| {
                    matches!(x, Item::Import { path: xp, .. } if xp.join(".") == path.join("."))
                }),
                _ => false,
            };
                if absent && !dup_in_batch {
                    let mut it = it;
                    if let Item::Enum(e) = &mut it {
                        e.injected = true;
                    }
                    if let Item::Interface(i) = &mut it {
                        i.injected = true;
                    }
                    prepend.push(it);
                }
            }
            // Gated in and handled: never reconsider this row, even when it contributed no items (an
            // all-shadowed prelude), or the loop would spin on it forever.
            done[idx] = true;
            injected_this_pass = true;
            if prepend.is_empty() {
                continue;
            }
            let mut items = Vec::with_capacity(p.items.len() + prepend.len());
            items.extend(prepend);
            items.extend(p.items.iter().cloned());
            cur = std::borrow::Cow::Owned(Program {
                package: p.package.clone(),
                items,
                span: p.span,
            });
        }
        if !injected_this_pass {
            break;
        }
    }
    cur
}

#[cfg(test)]
mod gate_tests {
    use super::import_targets_module;

    /// Every INJECTED prelude span must sit above [`super::INJECTED_SPAN_BASE`], so it can never equal
    /// a user-file offset in the checker's `Span.start`-keyed rewrite tables.
    ///
    /// This is the ratchet for a divergence that was live and silent: a prelude call site colliding
    /// with a user call site made the prelude's recorded UFCS rewrite apply to the USER's node, so
    /// `phg check` passed, `--tree-walker` ran correctly, and only the VM failed to compile — flipped
    /// by nothing more than the byte length of a prelude line. Asserting the ranges are disjoint is
    /// what stops it coming back the next time a prelude gains a line.
    /// A prelude that imports an EARLIER registry row must still get that row injected (DEC-348).
    ///
    /// The fold used to be a single pass over `CORE_MODULES`, so it could only ever satisfy a
    /// prelude's import if the imported row sat LATER in the registry. An earlier row failed
    /// SILENTLY — and not with a clean "unknown type": `Option.Some(v)` parsed as a non-pattern and
    /// the user saw `unknown identifier v` pointing at their own match arm. That is why
    /// `Core.FileSystemModule` (row ~914) importing `Core.Option` (row ~678) needed the fold to run
    /// to a FIXED POINT, and why the ordering constraint documented on the `Core.ClosableModule` row
    /// is no longer load-bearing.
    #[test]
    fn a_prelude_import_of_an_earlier_registry_row_is_still_injected() {
        // `Core.FileSystemModule` imports `Core.Option`, which is an earlier row. The user program
        // does NOT import `Core.Option` — only the prelude does.
        let src = "package Main;\nimport Core.FileSystemModule;\nfunction main(): void { }\n";
        let user = crate::cli::parse_program(src).expect("the fixture parses");
        let injected = super::inject_core_modules(&user);
        let has_option_enum = injected
            .items
            .iter()
            .any(|it| matches!(it, crate::ast::Item::Enum(e) if e.name == "Option"));
        assert!(
            has_option_enum,
            "`Core.FileSystemModule`'s prelude imports `Core.Option`, an EARLIER registry row, so a \
             single-pass fold drops it; the injected program must still carry `enum Option`"
        );
    }

    #[test]
    fn injected_prelude_spans_cannot_collide_with_user_file_offsets() {
        let src = "package Main;\nimport Core.Database;\nfunction main() -> void { }\n";
        let user = crate::cli::parse_program(src).expect("the fixture parses");
        let injected = super::inject_core_modules(&user);
        let mut checked = 0usize;
        for item in &injected.items {
            let sp = match item {
                crate::ast::Item::Class(c) => c.span,
                crate::ast::Item::Interface(i) => i.span,
                crate::ast::Item::Function(f) => f.span,
                crate::ast::Item::Enum(e) => e.span,
                _ => continue,
            };
            // The user fixture's own items stay below the base; everything injected is above it.
            if sp.start < super::prelude_spans::INJECTED_SPAN_BASE {
                assert!(
                    sp.start < src.len(),
                    "a non-rebased span ({}) is outside the user source ({} bytes) — it is an \
                     injected item that escaped `lex_parse_injected`",
                    sp.start,
                    src.len()
                );
            } else {
                checked += 1;
            }
        }
        assert!(
            checked > 5,
            "expected the Database prelude to inject many items, saw {checked} rebased — \
             the test is no longer exercising injection"
        );
    }

    #[test]
    fn import_matching_covers_module_member_and_lookalike() {
        assert!(import_targets_module("Core.Mail", "Core.Mail"));
        assert!(import_targets_module("Core.Mail.SmtpConfig", "Core.Mail"));
        assert!(import_targets_module(
            "Core.Database.Connection",
            "Core.Database"
        ));
        // A LONGER unrelated name must not match (the `.` boundary).
        assert!(!import_targets_module("Core.Mailer", "Core.Mail"));
        // A shorter prefix of the module is not the module.
        assert!(!import_targets_module("Core", "Core.Mail"));
        // Unrelated entirely.
        assert!(!import_targets_module("Core.Output", "Core.Mail"));
    }
}
