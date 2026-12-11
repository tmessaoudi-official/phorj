# HTTP bench routes — the one spec every server follows

Every server in `bench/http/` answers these four routes with the SAME status, the same `Content-Type` and the SAME
body bytes (one exception: `phorj-transpiled` refuses `/db`, see that route). `check.sh` compares each body byte for byte; a server that differs is not measured. Headers other than
`Content-Type` and `Content-Length` (`Date`, `Server`, `Connection`) are whatever the server sends by default and are
not compared.

Transport for every server: HTTP/1.1, keep-alive, no TLS, no compression, no access log.

## `GET /plaintext`

- `200`, `Content-Type: text/plain`
- body: `Hello, World!` (13 bytes, no newline)

## `GET /json`

- `200`, `Content-Type: application/json`
- body: `{"message":"Hello, World!"}` (no spaces, no newline), serialized by the server's JSON encoder per request, never a
  constant string (TechEmpower's rule)

## `GET /cpu?n=K`

- `K` is an integer; absent or not an integer means 100; it is clamped to `1..1000`
- `200`, `Content-Type: text/html; charset=utf-8`
- body: `<table>`, then for each `i` from 1 to `K` the row `<tr><td>{i}</td><td>{(i * i) % 997}</td></tr>`, then
  `</table>`; no newlines. Built per request by string concatenation and integer formatting (the work a template
  engine does), never cached.
- `n=3` gives `<table><tr><td>1</td><td>1</td></tr><tr><td>2</td><td>4</td></tr><tr><td>3</td><td>9</td></tr></table>`

## `GET /db?id=N`

- `N` is an integer; absent, not an integer, or outside `1..10000` means 1
- one SQLite query per request: `SELECT id, randomNumber FROM world WHERE id = ?`, the parameter bound
- `200`, `Content-Type: application/json`
- body: `{"id":N,"randomNumber":R}`, serialized by the server's JSON encoder
- the database is `bench/http/data/world.db`, made once by `bench/http/make-world.php`: table
  `world(id INTEGER PRIMARY KEY, randomNumber INTEGER NOT NULL)`, ids 1..10000, `randomNumber = (id * 7919) % 10000 + 1`
  (deterministic, so every server returns the same body). `id=1` gives `{"id":1,"randomNumber":7920}`.
- not served by `phorj-transpiled`: `Core.Database` is native-only (E-TRANSPILE-DB), so that server answers `501`
  with `E-TRANSPILE-DB: Core.Database is native-only (THE LADDER RULE)` (`text/plain`), which `check.sh` checks
- every server uses SQLite's C library (Phorj: rusqlite bundled; PHP: pdo_sqlite; Go: `mattn/go-sqlite3` through cgo;
  Rust: rusqlite bundled), so the route compares servers, not database engines
- connection policy: one connection per worker (thread, process or coroutine scheduler), opened once and kept for the
  worker's life where the server allows it; php-fpm uses a persistent PDO connection, which is the same thing per fpm
  child. The file is only read during a run.
- statement policy: a server may keep the prepared statement for the life of its connection. Phorj's driver does so
  transparently (rusqlite `prepare_cached`); Go's `database/sql` and Rust's `prepare_cached` do the same; a PHP worker
  server (FrankenPHP worker, Swoole, RoadRunner) keeps one `PDOStatement` per worker; php-fpm prepares per request,
  because nothing outlives its request. Each server's row in `README.md` says which it does.

## Any other path

- `404`; the body is not compared
