# Web examples — the M6 HTTP story

Phorj's web model is **a `(Request) => Response` handler at the value level** (PSR-7/15 shaped). The
request/response types and the parse/route/serialize logic are **pure Phorj**, byte-identity-gated
on both backends like every other example. Two thin, untranspiled runtimes carry those bytes over
a real socket — one native, one PHP — and both call the *same* handler.

**Since DEC-331 D5, a program registers its handler by calling `Http.serve(cfg, handler)` from a
`(): void` `Web` entry.** The pre-D5 forms — a named `respond(bytes): bytes` entry, and a
`handle(Request): Response` entry that a synthesized bridge wrapped — are both RETIRED: `respond`
went with S3.3c, and S3.3d narrowed the checker so a `(Request): Response` entry no longer
type-checks at all (`E-ENTRY-SIG`, with a migration hint). `phg explain E-SERVE-NO-HANDLER` carries
a before/after.

**Why three of these are directories.** `phg transpile` refuses any file that calls `Http.serve`
(`E-TRANSPILE-SERVE`, Invariant 14 tier 2 — PHP is served BY a web server rather than being one).
A file that registers therefore has no PHP leg. Splitting each servable app into `src/` (the logic,
driven by a CLI entry and gated through real PHP by the project harness) plus a sibling `serve.phg`
(the `Web` entry, gated by `tests/serve.rs`) is what keeps the *logic* byte-identity-gated while the
untranspilable registration sits in its own compilation unit. Neither differential glob collects a
`serve.phg`: `collect_phg` skips any directory containing `src/`, and the project harness only ever
picks a file named `main.phg`.

| File | What it is |
|---|---|
| `handler.phg` | **W1** — the handler model built BY HAND: `Request`/`Response` classes, `parseRequest(bytes) -> Request?`, `serializeResponse(Response) -> bytes`, and an ordinary `handle(Request) -> Response`. Bodies are `bytes`; headers are raw `List<string>` lines behind `req.header(name)`. No socket, and deliberately NOT servable — this file exists to show the wire format, and `Http.serve` takes `Core.Http`'s types, not these. Same shape as `rich_request.phg`: a CLI entry driving an ordinary handler. |
| `core-http/` | **`Core.Http`** — the same model promoted to the STDLIB: `import Core.Http;` gives `Request`/`Response` with `Request.parse`, `req.headers.get`, `Response.text`, `resp.serialize()`. `src/main.phg` drives it over canned requests (PHP-gated); `serve.phg` serves it. |
| `json-api/` | **`Core.Json` + `Core.Http`** — POST a JSON array, get `{"count": N, "sum": S}` back; a non-array body is a 400 whose body is itself JSON. `src/` holds the endpoint, `serve.phg` serves it. |
| `router.phg` | **W2** — a static exact-match router: a `List<Route>` table + linear `(method, path)` scan → a `Handler` enum tag → exhaustive `match` dispatch. Pure Phorj, no new language feature. |
| `server/` | **W4** — the full served app: `Core.Http` parse/serialize + W2 routing, over three files. `src/Acme/Routing/` is the route table and dispatch (this example's actual contribution); `src/main.phg` drives the whole pipe over canned wire requests and keeps its PHP leg; `serve.phg` is what `phg serve` runs. `server.php` is the `php -S` front-controller that calls the SAME transpiled code. |
| `shared-state/` | **Share-nothing workers** (plan row R4) — a slow route (`/slow?s=N` runs `sleep N` in a child process) beside a store every request sees: one file, read and written under its lock (`FileSystem.withLock`) on every request, in `src/Demo/Tally/`. `src/main.phg` drives the store over canned requests (PHP-gated); `serve.phg` serves it with two workers. See § "Share-nothing workers" below. |
| `response-builders.phg` | **DEC-220 S2** — the `Response` builders (the browser-bound sink of the 3-sink output system): `Response.html/json/text` constructors + immutable chainable `.status(n)`/`.withHeader(k,v)`/`.withCookie(k,v)`, plus the raw `new Response(status, body, lines)` (its lines are checked for CR/LF/NUL in `serialize()` — not for leading whitespace or a duplicate `Content-Length`, see KNOWN_ISSUES § RICHREQ-2026-07-24, item 4, and DEC-568; an empty list ends the head with one blank line). Headers-before-body is structural (Response is a value), so PHP's "headers already sent" is impossible. Pure value construction ⇒ byte-identical on both backends and real PHP. |
| `password-verify.phg` | **`Core.Cryptography`** — verify a password against a committed Argon2id PHC hash. Deterministic ⇒ byte-identity-gated; the non-deterministic `hashPassword` is documented below. |

## `Core.Cryptography` — password hashing (Argon2id)

Secure password hashing follows the one inviolable rule — **never roll your own crypto**. Phorj
implements it natively on the Rust backends via the audited RustCrypto **`argon2`** crate (the sole
external dependency, admitted under `docs/specs/UNIFIED-SPEC.md#external-dependency-policy`); the transpile
bridge emits PHP's `password_hash`/`password_verify` as a *peer* target. Both speak the standard PHC
string (`$argon2id$…`), so **a hash made by either backend verifies in the other**.

```phorj
package Main;
import Core.Output;
import Core.Cryptography;

function main(): void {
    // hashPassword uses a fresh random salt → a different string every call (this is correct).
    string hash = Cryptography.hashPassword("correct horse battery staple");
    Output.printLine(hash); // e.g. $argon2id$v=19$m=...$.../...

    // Verify is deterministic for a fixed (password, hash) pair.
    Output.printLine("{Cryptography.verifyPassword(\"correct horse battery staple\", hash)}"); // true
    Output.printLine("{Cryptography.verifyPassword(\"wrong\", hash)}");                        // false
}
```

- **`Cryptography.hashPassword(password: string) -> string`** — Argon2id over a random salt; returns the PHC
  string. **Non-deterministic** (random salt) ⇒ it is *quarantined* from the byte-identity oracle and
  has no runnable gated example (its output differs every run by design); it is covered by
  `src/ext/cryptography/tests.rs` instead.
- **`Cryptography.verifyPassword(password: string, hash: string) -> bool`** — constant-time verify.
  Text that is no argon2 hash is `false`. Two hashes fault, because `false` would read as a wrong password: a bcrypt
  one, and one that asks for more than 2 GiB of memory or more than 4 GiB times passes (DEC-898). Deterministic ⇒ `password-verify.phg` gates it 3-way.
- **Salt is internal.** You don't manage a salt (unlike a raw KDF) — Argon2id embeds it in the PHC
  string, and `verifyPassword` reads it back. Rotate cost params by re-hashing on next login.

## Run it natively — `phg serve`

```
phg serve examples/web/server/serve.phg
```

`serve.phg` has a `(): void` `Web` entry whose body calls `Http.serve(cfg, handler)` with a
`(Request) => Response` closure. `serve` REGISTERS and returns — the runtime drives the accept loop,
frames each HTTP/1.1 request, calls the registered handler, and writes the bytes back. All HTTP
logic — parsing, routing, dispatch — is pure Phorj; the runtime (`src/serve/`) is the thinnest
possible glue. A malformed request 400s and a handler fault degrades to a 500, both inside the
runtime, which is why neither appears in the example.

If nothing registers, `phg serve` refuses at startup rather than serving an empty app — see
`phg explain E-SERVE-NO-HANDLER`.

**The `ServeConfig` decides what gets bound — and a flag that disagrees says so** (S3.2 Part C,
DEC-455.14). The `cfg` you pass to `Http.serve` is the DEFAULT source for the address, worker count
and timeout, so this needs no flags at all:

```phorj
Http.serve(new ServeConfig(port: 3000, workers: 4), handler);
```

```
$ phg serve serve.phg
phg serve: listening on http://127.0.0.1:3000
phg serve: per-connection timeout 30s; HTTP/1.1 keep-alive; 4 workers
```

A flag you actually pass, whose value DIFFERS, wins — loudly, one line per field:

```
$ phg serve serve.phg --address 127.0.0.1:8080 --workers 2
serve: --address overrides ServeConfig.host/port (127.0.0.1:3000 → 127.0.0.1:8080) [W-SERVE-CONFIG-OVERRIDDEN]
serve: --workers overrides ServeConfig.workers (4 → 2) [W-SERVE-CONFIG-OVERRIDDEN]
phg serve: listening on http://127.0.0.1:8080
```

A flag that merely restates what the config already says prints nothing — a notice that fires when
nothing changed trains you to ignore the one that matters. And a field left at its class default
reads as UNSET, because a constructed object carries no provenance: `new ServeConfig(timeout: 0)`
cannot express "no timeout" (`0` IS the default, so the CLI's 30s guard applies) — `--timeout 0` is
how you say that, since there the flag being present is itself the signal.
`phg explain W-SERVE-CONFIG-OVERRIDDEN`. The field set itself is `web/serve_config.phg`.

Four fields are resolved this way — `host`+`port`, `workers`, `timeout` — because those are the ones
with two possible sources. `cert`/`key`/`tlsMinVersion` are read too (S3.5, see § HTTPS below) but
NOT through this precedence rule: TLS has no CLI flag, so there is nothing to resolve against.
`maxBodySize` has no flag either; it is the request-body cap (a larger body gets `413 Content Too
Large`, default 8 MiB, lowered or raised by the program). `serverName` has no consumer yet.

What a request may be before the program sees it (DEC-897): its head is written as RFC 9112 says, with one `Host` in
HTTP/1.1, or it is `400 Bad Request`; it takes at most 1 MiB and 1,000 lines, or it is `431`; and `Request.parse` gives
`null`, which is a `400` too, for more than 10,000 pairs in the query, the cookies or the form.

What a handler may answer (DEC-902): a status from 200 to 599. One from 100 to 199 only announces another answer, which a
handler cannot give, so the client gets `500` and the log names the status.

**Backend:** the registered handler runs on the **bytecode VM by default** — byte-identical to the interpreter
(`Vm::run_entry` ≡ `call_named`, asserted in `tests/serve.rs`) and materially faster per request
(measured ~2.3× lower end-to-end latency than the tree-walker on a representative handler; the pure
handler-compute gain is larger — the fixed socket round-trip is in both numbers). `--tree-walker`
selects the interpreter oracle instead. Each worker compiles its own copy of the program once at startup (the compiled
program holds `Rc` state and can't cross threads); the compile cost is amortised over every request
that worker serves.

**HTTP/1.1 keep-alive (M6 W4 / S4.1):** with a `--timeout` set, a connection is reused for multiple
requests (every response carries `Content-Length`, so it is self-delimiting) until the client sends
`Connection: close`, the per-connection cap (100) is reached, or the idle read-timeout fires. The
timeout is the idle-socket guard: **without `--timeout`, keep-alive is off** and each connection
serves one request then closes (so an idle client can never pin the single-threaded server or a pool
worker). Both the single-threaded path and the `--workers N` pool keep connections alive.

**Graceful shutdown (M6 W4 / S4.2):** `Ctrl-C` (SIGINT) or SIGTERM stops the server accepting new
connections, lets in-flight requests finish, joins the worker pool, and exits `0` — no request is cut
mid-flight. (A second `Ctrl-C` while draining hard-kills.) This needs the `signals` build feature
(on by default; off only for the WASM playground, which has no sockets).

```console
$ phg serve examples/web/server/serve.phg --address 127.0.0.1:8080
phg serve: listening on http://127.0.0.1:8080

$ curl -i http://127.0.0.1:8080/
HTTP/1.1 200 OK
Content-Length: 18
Content-Type: text/plain

Phorj web — home

$ curl -s http://127.0.0.1:8080/greet -H 'Host: phorj.dev'
Hello phorj.dev
$ curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8080/missing
404
```

**Concurrency (`--workers N`):** the server runs a bounded OS-thread pool by default (one request per
worker, each with its own `Rc` value heap — values never cross threads; the checked program is shared
via `Arc` and each worker compiles its own bytecode from it, as **Backend** above says); `--workers 1`
keeps the single-threaded path. The same *unchanged* `(Request) => Response` contract holds on every
worker.

**Share-nothing workers: slow requests and shared state (`shared-state/`).** A handler that blocks
(a child process, a slow file, a remote call) blocks only the worker running it; the other workers keep
answering. There is no async code to write: the pool is the answer. What workers do NOT give you is
shared memory, and three things follow:

- A static is set again on every request: `mutable static int hits` answers `1` on every request, on
  every worker (the per-request re-seed the serve design pins; once per worker instead is PENDING as
  DEC-695).
- An object the handler captured lives as long as its worker, so it keeps counting, but each worker
  has its own: with two workers, successive requests answered `1 2 2 3`, two separate counts (whether this should stay is PENDING
  as DEC-706).
- State every request must see lives outside the program. `shared-state/` keeps it in one file and
  reads and writes it under that file's lock (`FileSystem.withLock`) on every request, so a
  read-modify-write never interleaves and a worker sees another worker's write on its next request.

```console
$ phg serve examples/web/shared-state/serve.phg --address 127.0.0.1:8080
$ curl -s 'http://127.0.0.1:8080/slow?s=10' &    # one worker runs `sleep 10`
$ curl -s http://127.0.0.1:8080/hit               # answered by the other worker at once
hits=1
hits=1                                            # /slow, 10 s later: it re-reads the store
```

Those counts are for a fresh store. The file (`phorj-shared-state-example.txt` in the system temp
directory; the `EntryKind.WebStart` function prints its path, once) outlives the server, which is the
point: restart it and `/hit` goes on from where it stopped. Delete the file to start again at 1.

Measured 2026-12-11 on the release binary: with `workers: 2`, `/hit` answered in 0.6 ms while a
10 s `/slow` ran, and `/slow` then answered `hits=1`; with `--workers 1` the same `/hit` waited 9.5 s
and `/slow` answered `hits=0`. Sixty concurrent `/hit` on four workers answered exactly `1` to `60`,
each once. A kept-alive idle connection does not hold a worker (a `/hit` beside one idle connection
and one `/slow` answered in 10 ms). The bound: N workers all running a blocking handler make the next
request wait. A request must arrive whole, body included, within `--timeout` seconds (30 unless set); one that does not
gets 408 and its connection is closed, so raise it for large uploads over slow lines. `tests/serve_share_nothing.rs` keeps the order (not the timing) on both engines, and
the one-worker control. `src/main.phg` drives the same store logic over canned requests, so it stays
byte-identical on both backends and through real PHP.

`server/src/main.phg` exercises the same pipe on canned `b"…"` requests, so the LOGIC stays
byte-identical on both backends and through real PHP. The socket path — and `serve.phg` itself —
are covered by `tests/serve.rs`, deliberately **outside** the byte-identity spine (the determinism
quarantine): `every_example_serve_phg_registers_serves_and_is_transpile_quarantined` loads every
shipped `serve.phg`, drives one real request through the serve loop, and asserts `phg transpile`
refuses it with `E-TRANSPILE-SERVE`.

## Wrong verb — `E-NO-ENTRY-FOR-ROLE` (DEC-331 S3.4)

`phg run` runs the `#[Entry(kind: EntryKind.Cli)]` function; `phg serve` runs the
`#[Entry(kind: EntryKind.Web)]` one. Every example in this directory declares only the web entry, so
running one is a mistake the tooling names rather than a puzzle:

```console
$ phg run serve.phg
E-NO-ENTRY-FOR-ROLE: `phg run` needs an `#[Entry(kind: EntryKind.Cli)]` function, but this program
declares an `#[Entry(kind: EntryKind.Web)]` web entry and no command-line one. The verb is the
mismatch, not the program — serve it with `phg serve`, or add a command-line entry.
(`phg explain E-NO-ENTRY-FOR-ROLE`)
Did you mean `phg serve serve.phg`? [y/N]
```

This is a **fault, not a runnable example** — Invariant 9's own carve-out — so it is captured here
rather than as a `.phg` under `examples/`.

Four properties worth knowing, each of them pinned by a test rather than by this paragraph:

- **It is symmetric.** `phg serve` on a program whose only entry is `kind: EntryKind.Cli` reports the
  same code and offers `phg run` instead.
- **The prompt defaults to NO.** A bare Enter declines; only `y`/`yes` accepts. Accepting runs the
  user's program, so an ambiguous answer never does.
- **A pipe is never asked.** When stdin or stderr is not a terminal — CI, a pipe, a test harness —
  the diagnostic is printed, the exit status is 1, and stdin is never read. A script cannot hang on a
  question nobody is there to answer.
- **What is displayed is what runs.** The prompt offers `phg serve <file>` with no flags, so accepting
  binds exactly what a bare `phg serve <file>` binds — including the program's own `ServeConfig`
  (DEC-455.14), so a program that registers `port: 42911` is served on 42911, not on 8080. (Note
  `serve_config.phg` in this directory cannot demonstrate that: it documents the config surface
  without calling `Http.serve`, deliberately, so that it keeps a PHP leg — a file that calls
  `Http.serve` is refused by `phg transpile` with `E-TRANSPILE-SERVE`.)

> **The same code refuses two more spellings** (2026-09-02). `import Core.Native.Http;` — the raw twin,
> and the spelling `E-IMPORT-NATIVE-MEMBER` itself suggests — is refused on the import; and a call to
> `NativeHttp.registerServe(...)` is refused even with no import at all, because an injected prelude
> leaks that alias into scope. Both used to emit PHP calling a helper nothing defines, so the PHP leg
> died at runtime while `phg run` worked. Reach these natives through `Core.Http`, which transpiles.

Three cases that are deliberately NOT this error, because their fix is different:

| case | what you get instead | why |
|---|---|---|
| no `#[Entry]` at all | `no entry point` (run) / `E-SERVE-NO-HANDLER` (serve) | a library, not a wrong verb — there is no other command to suggest |
| a `Web` entry that never calls `Http.serve` | `E-SERVE-NO-HANDLER` | the verb was right; the entry registered nothing |
| `kind: Desktop`/`Mobile`/`Worker`/`Embedded` | `E-ENTRY-KIND-RESERVED` | a reserved kind declares no active role, so neither verb applies |

The prompt is also skipped — diagnostic only — for `-e` and stdin sources, and for `phg serve <dir>`
site mode: `phg run` takes neither a directory nor inline source, so naming one back would offer a
command that cannot run.

## HTTPS (S3.5)

`phg serve` terminates TLS itself. There is **no `--tls` flag and no switch to turn on** — HTTPS is
enabled because the `ServeConfig` sets **both** `cert` and `key`, and for no other reason.

```phg
Http.serve(new ServeConfig(port: 8443, cert: "certs/site.pem", key: "certs/site.key"), handler);
```

TLS is **not in the default build**. `phg serve`'s default posture is a loopback development server,
and linking a TLS stack a server never uses is attack surface for nothing:

```console
$ cargo build --release --features http-server-tls
```

The whole walkthrough, from nothing to a verified request — `examples/web/serve-tls/serve.phg` is the
program:

```console
$ cd examples/web/serve-tls
$ mkdir -p certs
$ openssl req -x509 -newkey rsa:2048 -nodes -days 365 \
    -subj /CN=localhost -keyout certs/site.key -out certs/site.pem
$ phg serve serve.phg
phg serve: listening on https://127.0.0.1:8443
```

```console
$ curl --cacert certs/site.pem https://localhost:8443/hello
served over TLS: /hello
```

`--cacert` is needed because the certificate is self-signed; a real one from a CA needs no flag.
`certs/` is gitignored — **a certificate and its private key are never committed to this repository**,
which is why this section is a set of commands rather than a fixture you can run directly.

### The four ways to get it wrong, and what each prints

Every one of these is a **refusal at startup**, and that is the design. Each condition has an obvious
"helpful" behaviour available — serve plain HTTP, raise the version, carry on without TLS — and every
one of them ends the same way: a server that binds the port, answers requests, and is not encrypted,
with nothing in the response to say so.

| What you wrote | Code | Why not just fall back |
|---|---|---|
| `cert:` without `key:` (or the reverse) | `E-SERVE-TLS-INCOMPLETE` | D7 reads "HTTPS iff BOTH are set"; taken literally that serves clear text on a port you believe is encrypted |
| `tlsMinVersion: "1.1"` | `E-SERVE-TLS-MIN-VERSION` | silently raising a security floor decides policy on your behalf |
| cert+key, but built without the feature | `E-SERVE-TLS-DISABLED` | the binary cannot encrypt; starting anyway would serve the request in the clear |
| a missing / malformed / mismatched pair | `E-SERVE-TLS-CERT` | a server with no usable identity binds fine and then fails every handshake — a failure clients report, not the server |

`phg explain E-SERVE-TLS-INCOMPLETE` (and the other three) carries the long form.

If a config error and a build error are both present, the **config** one is reported: it is wrong
however the binary was compiled, so rebuilding would not fix it.

### What is not here yet

Terminating TLS only. Ruled and deferred to a later slice (`KNOWN_ISSUES.md` §SERVE-TLS): HTTP→HTTPS
redirect, HSTS, certificate hot-reload, and mTLS (client certificates). Certificate paths resolve
against the directory you ran `phg serve` **from**, not the application root in site mode — which is
why the walkthrough above `cd`s first.

## Run it on PHP — `php -S`

The same program transpiles to idiomatic PHP. `server.php` is a hand-written front-controller (the
superglobal↔wire adapter is runtime glue, not transpiled — exactly like `src/serve/` on the native
side) that rebuilds the raw request and calls the transpiled `respond(bytes): bytes`. Generate the
application next to it (dropping the demo `main()` bootstrap), then start PHP's built-in server:

```console
$ cd examples/web/server
$ phg transpile src/main.phg | sed '/^ *\\Main\\main();$/d' > web_app.php
$ php -S 127.0.0.1:8080 server.php

$ curl -s http://127.0.0.1:8080/greet -H 'Host: phorj.dev'
Hello phorj.dev
```

`web_app.php` is a generated artifact — regenerate it from `src/main.phg`; it is gitignored.

Note the `sed` matches the bootstrap LINE, not the last line. In a project the bootstrap
(`\Main\main();`) is emitted inside the trailing global `namespace { }` block AHEAD of the runtime
helpers, so it is not the final line and the older `sed '$d'` recipe deleted a helper's closing brace
instead (DEC-455.12).

## Why this shape

- **One value contract, two engines.** `handle(Request) -> Response` is the portable unit. `phg
  serve` and `php -S` are interchangeable hosts for it; the byte path is identical because the
  Phorj backends are byte-identical and PHP round-trips the same logic.
- **Determinism stays intact.** Everything testable (parse, route, serialize) is pure Phorj, gated
  on both backends. The non-deterministic socket is one quarantined module checked over an in-memory
  transport — it never touches `tests/differential.rs`.

## Deferred

Path parameters (`/users/{id}`) and middleware/closure routes are shown by `route-constraints.phg`,
`router-attrs.phg` and `middleware.phg`; the `server/` example deliberately keeps the exact-match
core so the routing story stays readable.

**Historical note, kept because the shape of the change is instructive.** This section used to
describe a future in which a standard `Core.Http` module would let `phg serve` run a bare
`handle(Request) -> Response` directly, making each app's hand-written `respond(bytes) -> bytes` glue
disappear. That future arrived and then moved on. `Core.Http` shipped the types; a synthesized
`respond` bridge did make a bare `handle` servable; and DEC-331 D5 retired BOTH — the bridge, because
a synthesized item that misreads the program is a whole class of bug, and the magic entry NAME,
because `#[Entry(kind:)]` had already abolished name-means-something resolution everywhere else.
What replaced them is explicit: `Http.serve(cfg, handler)`, called from a `(): void` `Web` entry,
with the handler as an ordinary closure value.
