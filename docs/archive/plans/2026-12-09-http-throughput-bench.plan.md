> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# HTTP throughput bench — measure `phg serve` against PHP, Go and Rust, then win (2026-12-09)

Developer directive, 2026-12-09: *"We need to add a benchmark to mesure how many requests per seconds phorj can serve
and compared to php/rust/go how is it doing"*; on the comparison set: *"what can we do to not loose and start winning ?
are we going the wrong direction ! … if we want to win against frakenphp and swoole and rust and go ! we need to
really win against the best out there !"*. This arms north-star axis 14 (web throughput, OWED) and feeds axis 6
(memory). It adds no language surface; where it sits against the defect queue (north-star rule 1) is an open question
below.

## What is known today

- `phg serve` hands a whole accepted connection to one pool worker: `sync_channel::<TcpStream>(workers)` in
  `src/serve/transport.rs`, keep-alive up to `MAX_REQUESTS_PER_CONN` = 100 requests (`src/serve/framing.rs`) or the read
  timeout [Verified: the code, 2026-12-09]. Each worker compiles its own VM program (the bytecode is not `Send`).
- So with more open connections than workers, the extra connections wait for a worker; how much that costs in
  throughput and tail latency is not measured [Inferred: from the code above].
  Measured since (cloud, 4 cores, release binary, 2026-12-09): after DEC-641, at 1000 req/s open loop over 32
  connections and 4 workers, p50 0.3 ms but p99 810 ms and max 2.81 s. A busy kept connection is never idle for the
  yield's slice and holds its worker until the 100-request cap (SERVE-BUSY-CONNECTION-HOLDS-WORKER: cap 25 gives
  0.1 s steps; a 1 ms accept poll changes nothing there) [Verified: two probe binaries, KNOWN_ISSUES]. With as many
  connections as workers the 100 ms accept poll alone gave p99 37.6-66.1 ms (1.2-1.6 ms with a 1 ms poll): fixed,
  SERVE-ACCEPT-POLL-LATENCY. This is DEC-638's
  first measured input: a thread that owns a connection cannot be fair across more connections than threads.
- The green-thread runtime (`src/green/`) is single-threaded and cooperative and has no IO reactor; no crate in
  `Cargo.toml` provides one [Verified: `src/green/mod.rs` module doc; no epoll/mio/polling outside `src/serve/`].
- No load generator is installed in the cloud box or the toolchain image [Verified: `which` 2026-12-09].
- No published, controlled head-to-head of FrankenPHP, Swoole and RoadRunner was found; the numbers in blog posts
  disagree [Unverified: one standard web search, 2026-12-09]. Our own measurement is the only source this plan trusts.

## Steps

| # | Step | Size | Status |
|---|------|------|--------|
| 1 | The servers: `phg serve` (default and `--workers N`), php-fpm + nginx, FrankenPHP worker mode, Swoole, RoadRunner, Go `net/http`, Rust `hyper`; each gets the same core budget and worker count | M | done: phorj, Go, FrankenPHP worker, php-fpm + nginx, Swoole, RoadRunner, Rust hyper built (`check.sh` 10/10 each; Swoole and RoadRunner on PHP 8.5, see `bench/http/README.md`) |
| 2 | The routes, the same logic in every server: TechEmpower-shaped plaintext and JSON, a CPU route, a SQLite route; the Phorj app also transpiled to PHP and run under FrankenPHP (measures the bridge) | M | done: the four routes in every server (`bench/http/routes.md`, `check.sh` proves the bytes match); the transpiled Phorj app serves three, `/db` refused (E-TRANSPILE-DB, `Core.Database` native-only), the refusal checked |
| 3 | `scripts/http-bench.sh`: server and load generator on separate pinned cores, interleaved runs, warm-up; peak RPS (closed loop) AND open-loop latency at fixed rates and several concurrency levels (16/64/256); RSS memory | M | done: `scripts/http-bench.sh` + `bench/http/report.php` (headline DEC-640), first cloud run 2026-12-09 |
| 4 | The load tool in `docker/Dockerfile` (one place a tool version is written) | S | done: `OHA_VERSION` (oha 1.17.0, from crates.io) |
| 5 | Cloud and CI: a smoke run only (every server answers every route, no errors); the verdict printed OWED, like the microbench leg (DEC-597) | S | done: `scripts/http-bench.sh --smoke` (build, start, byte-check every server, no timing) run by CI job `http-smoke`; a cloud full run prints every verdict OWED |
| 6 | First measured report in `docs/research/`, every number graded; then profile the gap before choosing any architecture change | M | OWED to the PC: a cloud run prints every verdict OWED (DEC-597); run `scripts/http-bench.sh` on quiet pinned cores, then write the report from its `summary.json` |

## Open questions (the developer's; not decided by a session)

- The architecture to win (deferred by DEC-638 to the first PC report and a profile): keep the per-connection pool, or a thread-per-core event loop
  with a VM per core; whether blocking natives (SQLite, files) then yield through the green scheduler.
- Ruled 2026-12-09: the bar is the best PHP server, Go and Rust tracked (DEC-635); the bench runs before the
  defect queue resumes (DEC-636); the architecture is chosen after the first PC report and a profile (DEC-638);
  `mio` is admissible if an event loop is chosen (DEC-639); the headline is the rate held with p99 under 10 ms
  (DEC-640).

## Decisions Log
- [2026-12-09 00:42] AGREED: Comparison set: every server (php-fpm + nginx, FrankenPHP worker mode, Swoole, RoadRunner, Go net/http, Rust hyper) — the developer wants to win against the best, not only meet axis 14's php-fpm bar (developer, AskUserQuestion answer 'all options').
- [2026-12-09 00:42] AGREED: Routes: plaintext, JSON, a CPU route and a SQLite route (developer, AskUserQuestion, all three options).
- [2026-12-09 00:42] AGREED: Where: a PC script with pinned cores and interleaved runs; cloud and CI run a smoke only and print the verdict OWED (developer, AskUserQuestion, recommended option).
- [2026-12-09 00:42] AGREED: Metrics: both — peak RPS (closed loop) and open-loop latency curves at fixed rates and several concurrency levels, plus RSS (developer, AskUserQuestion, option 3).
- [2026-12-09 03:59] AGREED: DEC-636 RULED (a): the bench runs now, before the defect queue resumes (developer, AskUserQuestion).
- [2026-12-09 03:59] AGREED: DEC-635 RULED (a): axis 14's bar is the best PHP server (php-fpm, FrankenPHP worker, Swoole, RoadRunner); Go and Rust measured and tracked, not gating (developer, AskUserQuestion).
- [2026-12-09 04:22] ASSUMED (review): Swoole runs on PHP 8.5, not 8.6 — because Swoole 6.3.1 declares php <= 8.5.99 on pecl; the other PHP servers use the 8.6 oracle. Alternatives: build Swoole master against 8.6 (unreleased), drop Swoole.
- [2026-12-09 04:22] ASSUMED (review): SERVE-CLOSE-UNANNOUNCED, found by the bench's first run, was fixed inside the bench slice before measuring — because north-star rule 1 puts a P1 ahead of feature work, and a benchmark of a server that closes connections without saying so measures reconnects, not serving. Alternatives: queue it and benchmark with Connection: close forced.
- [2026-12-09 04:22] ASSUMED (review): Connection and statement policy (bench/http/routes.md): every server opens its SQLite connection once per worker and keeps one prepared statement where its model allows (php-fpm: persistent PDO, prepare per request) — because that is each server's idiomatic best, and the bar is the best PHP server. Alternatives: a fresh connection per request everywhere (measures sqlite open, not serving).
- [2026-12-09 07:43] AGREED: DEC-638 RULED (a): the serving model is chosen after the first PC report and a profile, not before (developer, AskUserQuestion).
- [2026-12-09 07:43] AGREED: DEC-639 RULED (a): mio is admissible as serve's IO reactor if an event loop is chosen; added to Cargo.toml only then (developer, AskUserQuestion).
- [2026-12-09 07:43] AGREED: DEC-640 RULED (a): axis 14's headline is the highest fixed rate held with p99 under 10 ms, open loop; peak RPS reported as context (developer, AskUserQuestion).
- [2026-12-09 08:06] AGREED: DEC-641 RULED (a): an idle kept-alive connection yields its serve worker when another connection waits (developer, AskUserQuestion); built the same day.
- [2026-12-09 08:06] ASSUMED (review): The idle wait's slice is 10 ms (src/serve/idle.rs IDLE_SLICE) — because it bounds a waiting connection's extra wait to about 10 ms while an idle worker wakes 100 times a second (one peek each); the before/after A/B at connections <= workers is in the fix commit. Alternatives: 1 ms (10x the wakeups), 100 ms (the accept poll interval: 10x the newcomer wait). Correction (6C, same day): the bound holds once the newcomer is counted; on the pool path the accept loop's 100 ms poll comes first (SERVE-ACCEPT-POLL-LATENCY, measured median 100.3 ms per new connection). The c=16 A/A/B on the release binary measured parity: A1 vs A2 0.9 %, B vs A -0.8 % (inside the A/A spread), so the fix commit's OWED throughput check is met.
- [2026-12-09 08:52] ASSUMED (review): SERVE-ACCEPT-POLL-LATENCY fixed inside the bench slice (blocking accept + an AcceptWaker thread that connects to the listener once the shutdown flag flips; src/serve/wake.rs) — because at as many connections as workers the 100 ms accept poll alone broke DEC-640's bar (c=4, 4 workers, 1000 req/s: p99 37.6-66.1 ms with the poll, 1.2-1.6 ms with a 1 ms poll, two runs each) and advisor() agreed to the pick in 6C round 2 conditional on that measurement; std-only, reversible, no user-visible change. Alternatives: leave it queued behind DEC-638 (keeps a sleep constant inside the headline), a shorter poll (wakes the accept thread up to 1000 times a second), a reactor (DEC-638/639's choice, not this one's).
- [2026-12-09 08:58] AGREED: Deep review ordered after this bench (developer, AskUserQuestion): finish the HTTP bench first (DEC-636 unchanged), then a gap-targeted deep review of the six never-done gaps (old rulings re-challenged as a body, a fresh modern-language comparison, measured perf/memory/startup everywhere, security with fuzzing and a threat model, a full read of src/, a re-tallied parity %), AND a coverage check proving that the domains the July-November reviews covered are still covered for every feature added since each of them.
- [2026-12-09 09:22] ASSUMED (review): RoadRunner runs on PHP 8.5 with the C protobuf extension, not on 8.6 with the pure-PHP decoder — because protobuf 5.36.2 (newest stable) fails to build on 8.6 (zval_dtor removed) and the bar is each PHP server's tuned form (same precedent as Swoole's 8.5 cap). Alternatives: 8.6 + pure-PHP protobuf (slower comparator, flatters phorj); protobuf 5.37.0RC3 (a release candidate).
- [2026-12-09 09:29] ASSUMED (review): phorj-transpiled (the Phorj routes transpiled to PHP under FrankenPHP worker mode) is TRACKED, never part of the bar — because DEC-635 names the bar as the best of php-fpm, FrankenPHP worker mode, Swoole and RoadRunner; report.php had listed it among PHP_SERVERS. Alternatives: count it in the bar (unruled; would let phorj's own bridge set phorj's target).
- [2026-12-09 09:29] ASSUMED (review): phorj-transpiled refuses /db with a fixed 501 E-TRANSPILE-DB body, checked by check.sh, instead of serving it through hand-written PDO — because Core.Database is native-only (THE LADDER RULE, Invariant 14) and a hand-written PDO route would measure PHP, not the bridge. To make it possible, Bench.Routes no longer imports Core.Database: /db moved to package Bench.Db and is handed in as a (Request) => Response. Alternatives: hand-written PDO /db in the worker (measures FrankenPHP again); drop the server.

## Status
