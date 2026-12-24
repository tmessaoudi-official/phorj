//! The `Core.Http` prelude source (split from `preludes.rs` per Invariant 13 — content unchanged).

/// The canonical `Core.Http` types, injected (below) when a program imports `Core.Http` (M6 W1 →
/// stdlib). The portable handler model — `handle(Request): Response` — at the value level: `Request`
/// and `Response` are immutable values; `Request.parse(bytes) -> Request?` and `resp.serialize()`
/// round-trip the HTTP/1.1 wire form. The bodies reuse `Core.Bytes`/`Core.String` (imported by the first
/// fragment, `http_header_prelude.rs`, which also holds `HeaderSafety` and `Cookie`), so this is the same proven logic as `examples/web/handler.phg`, promoted to the
/// stdlib behind the static-method API (slice B0). Flows through every backend as ordinary classes.
pub(crate) const HTTP_PRELUDE: &str = r#"
class Response {
  constructor(public int status, public bytes body, public List<string> headerLines) {
    Response.requireStatus(status);
  }
  // DEC-607: a client rejects a status line whose code is not three digits, 100 to 599 (RFC 9110
  // section 15). Checked where the response is built, and in `serialize` for one made by `with`.
  private static function requireStatus(int code): void {
    if (code < 100 || code > 599) { panic("an HTTP status is a number from 100 to 599"); }
  }
  static function text(int status, string body): Response {
    return new Response(status, Bytes.fromString(body), ["Content-Type: text/plain"]);
  }
  // DEC-220 S2 — ergonomic, IMMUTABLE, chainable builders (the browser-bound sink). `html`/`json`
  // are 200-status constructors setting a sensible Content-Type; chain `.status(n)` to change it.
  static function html(string body): Response {
    return new Response(200, Bytes.fromString(body), ["Content-Type: text/html; charset=utf-8"]);
  }
  static function json(string body): Response {
    return new Response(200, Bytes.fromString(body), ["Content-Type: application/json"]);
  }
  // Each returns a NEW Response (headers-before-body is structural — Response is a value, so PHP's
  // "headers already sent" is impossible). `status` renames the field-free way to set the code;
  // `withHeader`/`withCookie` append a header line (immutable, like `Router.route`).
  function status(int newStatus): Response {
    return new Response(newStatus, this.body, this.headerLines);
  }
  function withHeader(string name, string value): Response {
    // DEC-363: guard at the BUILDER so the fault names the `withHeader` call that produced the bad
    // value. `serialize()` checks every line again: it is the backstop the public constructor and
    // `status()` reach too (audit 2026-10-07, A1).
    HeaderSafety.requireName(name);
    HeaderSafety.requireValue(name, value);
    HeaderSafety.requireShape(name);
    return new Response(this.status, this.body, List.concat(this.headerLines, ["{name}: {value}"]));
  }
  function withCookie(Cookie c): Response {
    string line = c.render();
    return new Response(this.status, this.body, List.concat(this.headerLines, ["Set-Cookie: {line}"]));
  }
  function withCookies(List<Cookie> cs): Response {
    mutable Response r = this;
    for (Cookie c in cs) {
      r = r.withCookie(c);
    }
    return r;
  }
  // SERVE-REASON-PHRASE: every code of the IANA HTTP status-code registry, by its RFC 9110 section 15
  // name; an unregistered code (306 and 418 are "(Unused)", anything outside 100..599) has an EMPTY
  // phrase, the status line keeping its space (RFC 9112 section 4: `status-code SP [reason-phrase]`).
  // 200 first, then one class test, so the common response costs one comparison.
  static function reason(int s): string {
    if (s == 200) { return "OK"; }
    if (s >= 400 && s < 500) {
      if (s == 400) { return "Bad Request"; }
      if (s == 401) { return "Unauthorized"; }
      if (s == 402) { return "Payment Required"; }
      if (s == 403) { return "Forbidden"; }
      if (s == 404) { return "Not Found"; }
      if (s == 405) { return "Method Not Allowed"; }
      if (s == 406) { return "Not Acceptable"; }
      if (s == 407) { return "Proxy Authentication Required"; }
      if (s == 408) { return "Request Timeout"; }
      if (s == 409) { return "Conflict"; }
      if (s == 410) { return "Gone"; }
      if (s == 411) { return "Length Required"; }
      if (s == 412) { return "Precondition Failed"; }
      if (s == 413) { return "Content Too Large"; }
      if (s == 414) { return "URI Too Long"; }
      if (s == 415) { return "Unsupported Media Type"; }
      if (s == 416) { return "Range Not Satisfiable"; }
      if (s == 417) { return "Expectation Failed"; }
      if (s == 421) { return "Misdirected Request"; }
      if (s == 422) { return "Unprocessable Content"; }
      if (s == 423) { return "Locked"; }
      if (s == 424) { return "Failed Dependency"; }
      if (s == 425) { return "Too Early"; }
      if (s == 426) { return "Upgrade Required"; }
      if (s == 428) { return "Precondition Required"; }
      if (s == 429) { return "Too Many Requests"; }
      if (s == 431) { return "Request Header Fields Too Large"; }
      if (s == 451) { return "Unavailable For Legal Reasons"; }
      return "";
    }
    if (s >= 300 && s < 400) {
      if (s == 300) { return "Multiple Choices"; }
      if (s == 301) { return "Moved Permanently"; }
      if (s == 302) { return "Found"; }
      if (s == 303) { return "See Other"; }
      if (s == 304) { return "Not Modified"; }
      if (s == 305) { return "Use Proxy"; }
      if (s == 307) { return "Temporary Redirect"; }
      if (s == 308) { return "Permanent Redirect"; }
      return "";
    }
    if (s >= 500 && s < 600) {
      if (s == 500) { return "Internal Server Error"; }
      if (s == 501) { return "Not Implemented"; }
      if (s == 502) { return "Bad Gateway"; }
      if (s == 503) { return "Service Unavailable"; }
      if (s == 504) { return "Gateway Timeout"; }
      if (s == 505) { return "HTTP Version Not Supported"; }
      if (s == 506) { return "Variant Also Negotiates"; }
      if (s == 507) { return "Insufficient Storage"; }
      if (s == 508) { return "Loop Detected"; }
      if (s == 510) { return "Not Extended"; }
      if (s == 511) { return "Network Authentication Required"; }
      return "";
    }
    if (s >= 200 && s < 300) {
      if (s == 201) { return "Created"; }
      if (s == 202) { return "Accepted"; }
      if (s == 203) { return "Non-Authoritative Information"; }
      if (s == 204) { return "No Content"; }
      if (s == 205) { return "Reset Content"; }
      if (s == 206) { return "Partial Content"; }
      if (s == 207) { return "Multi-Status"; }
      if (s == 208) { return "Already Reported"; }
      if (s == 226) { return "IM Used"; }
      return "";
    }
    if (s >= 100 && s < 200) {
      if (s == 100) { return "Continue"; }
      if (s == 101) { return "Switching Protocols"; }
      if (s == 102) { return "Processing"; }
      if (s == 103) { return "Early Hints"; }
      return "";
    }
    return "";
  }
  function serialize(): bytes {
    string nl = Bytes.toString(b"\x0d\x0a") ?? "";
    string reason = Response.reason(this.status);
    int st = this.status;
    Response.requireStatus(st);
    string statusLine = "HTTP/1.1 {st} {reason}";
    // RFC 9110, 6.4.1: an answer of one of these statuses ends with its head.
    bool alone = st < 200 || st == 204 || st == 304;
    bytes body = if (alone || st == 205) { b"" } else { this.body };
    string length = if (alone) { "" } else { "Content-Length: {Bytes.length(body)}{nl}" };
    for (string line in this.headerLines) {
      HeaderSafety.requireLine(line);
    }
    // Each header line ends with CRLF, then one blank line ends the head — so an empty list yields
    // exactly one terminator (it used to emit two, leaving the body's first bytes outside the head).
    string userHeaders = String.join(this.headerLines, nl);
    string sep = if (List.length(this.headerLines) == 0) { "" } else { nl };
    string head = "{statusLine}{nl}{length}{userHeaders}{sep}{nl}";
    return Bytes.concat(Bytes.fromString(head), body);
  }
}
class Route {
  constructor(public string method, public string pattern, public (Request) -> Response handler) {}
}
class Router {
  // `table` = the registered routes; `mws` = middleware applied (outermost-first) to every matched
  // handler. Middleware is `(Request, next) -> Response`: it may call `next(req)` to continue the
  // chain, or short-circuit (e.g. return 401 without calling `next`).
  constructor(private List<Route> table, private List<(Request, (Request) -> Response) -> Response> mws) {}
  function route(string method, string pattern, (Request) -> Response handler): Router {
    return new Router(List.concat(this.table, [new Route(method, pattern, handler)]), this.mws);
  }
  // Append a middleware (applies to every route this router handles). Chainable, immutable.
  function use((Request, (Request) -> Response) -> Response mw): Router {
    return new Router(this.table, List.concat(this.mws, [mw]));
  }
  // Mount a sub-router under `prefix`: run `build` on a fresh empty router, then merge each sub-route
  // with `prefix` prepended to its pattern and the sub-router's own middleware composed around its
  // handler (so group-scoped middleware applies). The parent's `use` middleware still applies on top
  // in `handle`.
  function group(string prefix, (Router) -> Router build): Router {
    var builder = build;
    Router sub = builder(new Router(new List<Route>(), new List<(Request, (Request) -> Response) -> Response>()));
    mutable List<Route> merged = this.table;
    for (Route r in sub.table) {
      var h = r.handler;
      var wrapped = Router.compose(sub.mws, h);
      merged = List.concat(merged, [new Route(r.method, prefix + r.pattern, wrapped)]);
    }
    return new Router(merged, this.mws);
  }
  // Fold a middleware list around a handler: first-registered runs OUTERMOST. Each step builds a
  // `function(req) => mw(req, prev)` closure capturing the middleware and the previously-wrapped handler.
  static function compose(List<(Request, (Request) -> Response) -> Response> mws, (Request) -> Response handler): (Request) -> Response {
    mutable var h = handler;
    mutable int i = List.length(mws) - 1;
    while (i >= 0) {
      var mw = mws[i];
      var prev = h;
      h = function(Request req) -> Response { return mw(req, prev); };
      i -= 1;
    }
    return h;
  }
  static function idStrs(List<string> xs): List<string> { return xs; }
  // A pattern segment is a parameter iff it is `{...}`. The inner text is `name` (bare) or
  // `name:regex` (constrained); the regex must match the WHOLE path segment.
  static function isParam(string seg): bool {
    return String.startsWith(seg, "\{") && String.endsWith(seg, "\}");
  }
  static function paramInner(string seg): string {
    // Drop only the OUTER braces (substring 1..len-1) — a constraint regex may itself contain braces
    // (`\d{4}`), so stripping every `{`/`}` would corrupt it. `substring(s, 1, -1)` drops the first and last
    // codepoint on every leg (DEC-677).
    return String.substring(seg, 1, -1);
  }
  static function paramName(string seg): string {
    string inner = Router.paramInner(seg);
    if (String.contains(inner, ":")) { List<string> kv = String.splitOnce(inner, ":"); return kv[0]; }
    return inner;
  }
  // A constrained segment matches its path component iff the (whole-segment-anchored) regex matches.
  static function constraintOk(string seg, string component): bool {
    string inner = Router.paramInner(seg);
    if (String.contains(inner, ":")) {
      List<string> kv = String.splitOnce(inner, ":");
      var re = Regex.compile("^(?:" + kv[1] + ")$");
      return Regex.matches(re, component);
    }
    return true; // a bare `{name}` matches any component
  }
  // Specificity score (higher = more specific), or -1 for no match. A literal segment scores 2, a
  // matching CONSTRAINED param scores 1, a bare param scores 0 — so literal > constrained > param.
  // A constrained param whose component fails its regex makes the whole route not match.
  static function segScore(string pattern, string path): int {
    List<string> ps = String.split(pattern, "/");
    List<string> xs = String.split(path, "/");
    if (List.length(ps) != List.length(xs)) { return -1; }
    mutable int score = 0;
    mutable int i = 0;
    int n = List.length(ps);
    while (i < n) {
      string p = ps[i];
      if (Router.isParam(p)) {
        if (!Router.constraintOk(p, xs[i])) { return -1; }
        if (String.contains(Router.paramInner(p), ":")) { score += 1; }
      } else {
        if (p != xs[i]) { return -1; }
        score += 2;
      }
      i += 1;
    }
    return score;
  }
  static function extractParams(string pattern, string path): List<string> {
    List<string> ps = String.split(pattern, "/");
    List<string> xs = String.split(path, "/");
    mutable List<string> out = Router.idStrs(new List<string>());
    mutable int i = 0;
    int n = List.length(ps);
    while (i < n) {
      string p = ps[i];
      if (Router.isParam(p)) {
        out = List.concat(out, [Router.paramName(p), xs[i]]);
      }
      i += 1;
    }
    return out;
  }
  function handle(Request req): Response {
    mutable int best = -1;
    mutable int bestScore = -1;
    mutable int idx = 0;
    for (Route r in this.table) {
      if (r.method == req.method) {
        int sc = Router.segScore(r.pattern, req.path);
        if (sc > bestScore) { best = idx; bestScore = sc; }
      }
      idx += 1;
    }
    if (best < 0) { return Response.text(404, "Not Found: {req.method} {req.path}"); }
    Route chosen = this.table[best];
    List<string> params = Router.extractParams(chosen.pattern, req.path);
    // DEC-331 slice 2: route params land in the MUTABLE attributes bag (PSR-7 convention; the
    // one documented mutable bag) — `req.param(name)` reads them back. NB this mutates the
    // caller's request (Rc-shared handle) — recorded deviation from the old `withParams` copy.
    mutable int pi = 0;
    int pn = List.length(params);
    while (pi + 1 < pn) {
      req.attributes.set(params[pi], params[pi + 1]);
      pi += 2;
    }
    var composed = Router.compose(this.mws, chosen.handler);
    return composed(req);
  }
}
"#;
