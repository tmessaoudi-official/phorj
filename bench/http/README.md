# HTTP throughput bench — `phg serve` against the best PHP servers, Go and Rust

North-star axis 14 (web throughput): `phg serve` must reach the requests per second and tail latency of the best PHP
server on the same routes; Go and Rust are measured and tracked, not gating (DEC-635). The plan, its steps and the
open questions: `docs/archive/plans/2026-12-09-http-throughput-bench.plan.md`. A number from this bench counts only when it
comes from a PC run on pinned, quiet cores (`scripts/http-bench.sh`); a cloud or CI run checks that every server
answers correctly and prints its timing verdict **OWED** (a shared VM cannot judge, DEC-597).

## What is compared

Every server answers the four routes of [`routes.md`](routes.md) with the same bytes (`check.sh` compares them; the one
exception is `phorj-transpiled`'s `/db`, refused, and the refusal is what is compared), on the
same cores and with the same worker count.

| Server | Port | Runs | Worker model | `/db` connection and statement |
|---|---|---|---|---|
| `phorj` | 18080 | `target/release/phg serve phorj/serve.phg` | one OS thread per worker, each with its own VM; a worker holds a whole connection (keep-alive up to 100 requests; an idle one yields to a waiting connection) | one connection per worker, opened by `web()`; statement cached by the driver |
| `go` | 18082 | `go/main.go`, `net/http` | one goroutine per connection, `GOMAXPROCS` = workers | `database/sql` pool of `GOMAXPROCS` connections, one prepared statement |
| `frankenphp` | 18083 | FrankenPHP worker mode, PHP 8.6, OPcache + JIT (`php/bench.ini`) | one PHP thread per worker, the script booted once (`php/worker-frankenphp.php`) | one PDO connection and statement per worker |
| `fpm` | 18084 | nginx (`php/nginx.conf`) in front of php-fpm 8.6 (`php/fpm-pool.conf`), OPcache + JIT (`php/bench.ini`), the classic `php/index.php` | nginx keeps the client connections (one worker process per worker); a static pool of `WORKERS` php-fpm children, one request each at a time, reached over kept FastCGI connections | a persistent PDO connection per child; the statement is prepared per request (the script runs once per request) |
| `swoole` | 18085 | Swoole 6.3.2 on PHP 8.5 (its newest release caps PHP at 8.5.99), OPcache + JIT (`php/bench.ini`), `php/worker-swoole.php` | `WORKERS` processes in `SWOOLE_BASE` mode, each an event loop owning its connections | one PDO connection and statement per worker process |
| `roadrunner` | 18087 | RoadRunner 2025.1.15 (`roadrunner/rr.yaml`) in front of PHP 8.5 workers (the C protobuf extension does not build on 8.6 yet), OPcache + JIT (`php/bench.ini`), the C protobuf extension, `php/worker-roadrunner.php` on the non-PSR-7 `HttpWorker` | the Go `rr` process keeps the client connections and hands each request to one of `WORKERS` PHP processes, each booted once, over a pipe | one PDO connection and statement per worker process |
| `phorj-transpiled` (tracked) | 18088 | the Phorj routes transpiled to PHP (`phorj/bridge.phg` -> `var/http-bench/bridge.php`, written by `scripts/http-bench.sh` from the same release binary) under FrankenPHP worker mode, PHP 8.6, OPcache + JIT; `php/worker-bridge.php` hands each request to the transpiled `Request.parse` as its wire bytes (the parse `phg serve` does natively) and calls the transpiled route logic. Measures what the bridge costs; it is never the bar | as `frankenphp` | **no `/db`**: `Core.Database` is native-only, so a program importing it does not transpile (E-TRANSPILE-DB); the route answers `501` and `check.sh` checks that refusal |
| `rust` (tracked) | 18086 | `rust/src/main.rs`, hyper 1 on tokio, built from `rust/Cargo.lock` | a tokio multi-thread runtime of `WORKERS` threads, one task per connection | one rusqlite connection per runtime thread, statement kept by `prepare_cached` |


## Run it

From the repository root, on the PC (docker is the only host tool):

```bash
scripts/http-bench.sh
```

The knobs are environment variables: `SERVERS` (default `phorj go frankenphp fpm swoole roadrunner rust phorj-transpiled`), `ROUTES`, `WORKERS` (4),
`SERVER_CPUS` (`0-3`) and `LOAD_CPUS` (`4-7`), `CONNS` (closed loop, `16 64 256`), `RATES` (open loop, requests per
second: a ladder, `1000 2000 5000 10000 20000 50000 100000`), `DURATION` and `WARMUP` (seconds), `ROUNDS` (3, interleaved: every server runs each case once per round).
Results land in `var/http-bench/<UTC stamp>/` as one oha JSON per run and `summary.json`, and a table is printed.

Smoke only (what CI's `http-smoke` job runs, and what a cloud session should run): `scripts/http-bench.sh --smoke`
builds and starts the servers, byte-checks every route and stops, with no load and no timing. Against servers that
are already up: `bench/http/check.sh NAME=BASE_URL...`; the `phorj-transpiled` worker then needs the transpiled app
first, `scripts/dk target/release/phg transpile bench/http/phorj/bridge.phg >var/http-bench/bridge.php`.

## Reading a result

- **Closed loop** (`-c N`): N connections, each sends its next request as soon as the last one answers. Gives peak
  requests per second at that concurrency.
- **Open loop** (`-q RATE --latency-correction`): requests are sent at a fixed rate whether or not earlier ones
  answered, and latency is measured from when each request was due (no coordinated omission). Gives the latency a
  user sees at that load.
- **The headline** (DEC-640, the axis-14 bar): per route, the highest rate of the `RATES` ladder a server holds:
  every round valid, p99 under 10 ms, and at least 95 % of the requested rate delivered. Phorj wins a route when it
  holds a rate at or above the best PHP server's (DEC-635); Go, Rust and the transpiled Phorj app are printed as tracked. The resolution is the
  ladder's: add rungs to separate two servers that hold the same one. Closed-loop peak requests per second is printed
  as context.
- **Memory**: the container's memory use when idle and at its highest during the run (cgroup counter, sampled).
- A run with any non-2xx answer or any connection error is **invalid**: its requests per second are not reported.
