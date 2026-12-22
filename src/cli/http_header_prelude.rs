//! The first `Core.Http` prelude fragment: the header-safety policy (`HeaderSafety`, DEC-363) and the
//! cookie value type (`Cookie`, `SameSite`, DEC-242). Split from `http_prelude.rs` per Invariant 13, content
//! unchanged and kept FIRST in `Core.Http`'s `srcs`, so the injected items keep their order (and the
//! transpiled PHP its class order). The imports serve every `Core.Http` fragment: fragments are parsed one
//! by one but injected into one program.

pub(crate) const HEADER_PRELUDE: &str = r#"
import Core.Bytes;
import Core.String;
import Core.List;
import Core.Regex;
// DEC-242 — the cookie VALUE type (developer-ruled: class ONLY, no flat twin). Immutable
// builders (the Response precedent; named args don't exist, so the approved `partitioned = true`
// spelling maps to `.partitioned(true)` — disclosed in the register). Secure defaults ON,
// HttpOnly ON, SameSite Lax, Path "/" — the safe-by-default posture; `Partitioned` (CHIPS) is
// the ruled opt-in.
enum SameSite { Lax, Strict, NoValue }
// DEC-363 (P1 SECURITY) — the header-safety POLICY, in phorj so all three legs (`run`,
// `run --tree-walker`, transpiled PHP) share ONE definition of "forbidden" by construction.
//
// Reproduced before this shipped: `Response.text(200,"ok").withHeader("X-User", evil)` where `evil`
// carried CRLF emitted a response whose `Content-Length: 2` still described "ok" while ~30 further
// bytes followed — an injected header, an early head terminator and a second body. That is a
// request-smuggling / desync primitive, not merely response splitting.
//
// The forbidden set mirrors the REQUEST-side gate (`ext/http_client/natives.rs`) exactly, so the two
// directions cannot drift: CR, LF and NUL anywhere, plus `:` in a name (a `:` would forge a second
// header on the same line). NUL is included on both sides per the ruling — PHP's own `header()`
// rejects it, and it is a known header-truncation trick.
//
// These are PUBLIC on purpose: a violation is a 500, so a handler holding user-derived input needs a
// way to check first and return a clean 400 instead. That is what makes the panic-class choice
// tolerable without making the builders throw.
class HeaderSafety {
  static function forbidden(): List<string> {
    string cr = Bytes.toString(b"\x0d") ?? "";
    string lf = Bytes.toString(b"\x0a") ?? "";
    string nul = Bytes.toString(b"\x00") ?? "";
    return [cr, lf, nul];
  }
  static function hasForbidden(string s): bool {
    for (string bad in HeaderSafety.forbidden()) {
      if (String.contains(s, bad)) { return true; }
    }
    return false;
  }
  // A header NAME additionally may not contain `:` (it would forge a second header on the line), start
  // with a space or a tab, or be one the server writes itself: `requireShape`.
  static function isValidName(string name): bool {
    return !HeaderSafety.hasForbidden(name) && !String.contains(name, ":")
      && !HeaderSafety.startsBlank(name) && !HeaderSafety.isFraming(name);
  }
  // A line that starts with a space or a tab continues the previous header for a parser that still
  // reads folded lines.
  static function startsBlank(string s): bool {
    return String.startsWith(s, " ") || String.startsWith(s, "\t");
  }
  // The two headers that say where the body ends. `serialize` writes the length itself; a second word on
  // it lets a proxy and a client split the same bytes differently.
  static function isFraming(string name): bool {
    string n = String.lowerCase(String.trimEnd(name));
    return n == "content-length" || n == "transfer-encoding";
  }
  static function isValidValue(string value): bool {
    return !HeaderSafety.hasForbidden(value);
  }
  // The single wording, mirroring the request-side gate's message.
  static function reject(string what): void {
    NativeHttp.headerFault("header `{what}` contains a forbidden character");
  }
  static function requireName(string name): void {
    if (HeaderSafety.hasForbidden(name) || String.contains(name, ":")) { HeaderSafety.reject(name); }
  }
  static function requireValue(string name, string value): void {
    if (!HeaderSafety.isValidValue(value)) { HeaderSafety.reject(name); }
  }
  static function requireShape(string name): void {
    if (HeaderSafety.startsBlank(name)) {
      NativeHttp.headerFault("header `{name}` starts with a space or a tab");
    }
    if (HeaderSafety.isFraming(name)) {
      NativeHttp.headerFault("header `{name}` is written by the server, a response cannot set it");
    }
  }
  // A whole `Name: value` line, as the public `Response` constructor accepts it. Its first `:` is the
  // separator; every fault names the text before it.
  static function requireLine(string line): void {
    string name = String.split(line, ":")[0];
    if (!HeaderSafety.isValidValue(line)) { HeaderSafety.reject(name); }
    if (name == line) { NativeHttp.headerFault("header line `{line}` has no `:`"); }
    HeaderSafety.requireShape(name);
  }
}
class Cookie {
  constructor(
    public string name,
    public string value,
    public string cookiePath = "/",
    public bool isSecure = true,
    public bool isHttpOnly = true,
    public bool isPartitioned = false
  ) {
    // DEC-363: the constructor, not `render()`, because every builder (`path`/`secure`/`httpOnly`/
    // `partitioned`) re-constructs through here — one chokepoint covers all three string fields AND
    // all four builders. `isSecure`/`isHttpOnly`/`isPartitioned` are `bool` and cannot carry CR/LF/NUL,
    // so only three of the six fields need guarding.
    HeaderSafety.requireName(name);
    HeaderSafety.requireValue(name, value);
    HeaderSafety.requireValue(name, cookiePath);
  }
  function path(string p): Cookie {
    return new Cookie(this.name, this.value, p, this.isSecure, this.isHttpOnly, this.isPartitioned);
  }
  function secure(bool b): Cookie {
    return new Cookie(this.name, this.value, this.cookiePath, b, this.isHttpOnly, this.isPartitioned);
  }
  function httpOnly(bool b): Cookie {
    return new Cookie(this.name, this.value, this.cookiePath, this.isSecure, b, this.isPartitioned);
  }
  function partitioned(bool b): Cookie {
    return new Cookie(this.name, this.value, this.cookiePath, this.isSecure, this.isHttpOnly, b);
  }
  // The Set-Cookie header VALUE, canonical attribute order: Path; Secure; HttpOnly; SameSite;
  // Partitioned. (SameSite is fixed Lax this slice — a `sameSite(SameSite)` builder joins when
  // a real Strict/None consumer lands; YAGNI over speculative surface.)
  function render(): string {
    string base = "{this.name}={this.value}; Path={this.cookiePath}";
    string s1 = if (this.isSecure) { "{base}; Secure" } else { base };
    string s2 = if (this.isHttpOnly) { "{s1}; HttpOnly" } else { s1 };
    string s3 = "{s2}; SameSite=Lax";
    return if (this.isPartitioned) { "{s3}; Partitioned" } else { s3 };
  }
}
"#;
