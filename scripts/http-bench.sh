#!/usr/bin/env bash
# HTTP throughput bench (north-star axis 14; bench/http/README.md; plan docs/plans/2026-12-09-http-throughput-bench.plan.md).
# Starts the bench servers on SERVER_CPUS, checks every route byte for byte (bench/http/check.sh), then drives each
# server with oha from LOAD_CPUS: closed loop at each of CONNS, open loop at each of RATES, ROUNDS interleaved rounds.
# Writes var/http-bench/<UTC stamp>/ (raw oha JSON, the memory samples, meta.json, summary.json) and prints a table.
# A verdict only counts from a PC run on quiet pinned cores; on a cloud host (phorj.runner=host) it prints OWED.
#
# Knobs (environment): SERVERS ROUTES WORKERS SERVER_CPUS LOAD_CPUS CONNS RATES OPEN_CONNS DURATION WARMUP ROUNDS OHA
# --smoke: build and start the servers, run the byte check, stop: no load, no timing (what CI runs, plan step 5).
# Exit: 0 = ran (verdicts are in the report, never an exit code), 1 = a server failed the check, 2 = setup error.
set -euo pipefail

smoke=0
case "${1:-}" in
  --smoke) smoke=1 ;;
  "") ;;
  *) echo "http-bench: unknown argument '$1' (usage: scripts/http-bench.sh [--smoke])" >&2; exit 2 ;;
esac

root="$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"
cd "$root"

ncpu="$(nproc)"
half=$((ncpu / 2))
if [[ $half -lt 1 ]]; then echo "http-bench: needs at least 2 CPUs (server and load apart)" >&2; exit 2; fi
SERVERS="${SERVERS:-phorj go frankenphp fpm swoole roadrunner rust phorj-transpiled}"
ROUTES="${ROUTES:-/plaintext /json /cpu?n=100 /db?id=4242}"
WORKERS="${WORKERS:-$half}"
SERVER_CPUS="${SERVER_CPUS:-0-$((half - 1))}"
LOAD_CPUS="${LOAD_CPUS:-$half-$((ncpu - 1))}"
CONNS="${CONNS:-16 64 256}"
RATES="${RATES:-1000 2000 5000 10000 20000 50000 100000}"
OPEN_CONNS="${OPEN_CONNS:-64}"
DURATION="${DURATION:-10}"
WARMUP="${WARMUP:-3}"
ROUNDS="${ROUNDS:-3}"
OHA="${OHA:-oha}"

port_of() {
  case "$1" in
    phorj) echo 18080 ;;
    go) echo 18082 ;;
    frankenphp) echo 18083 ;;
    fpm) echo 18084 ;;
    swoole) echo 18085 ;;
    rust) echo 18086 ;;
    roadrunner) echo 18087 ;;
    phorj-transpiled) echo 18088 ;;
    *) echo "http-bench: unknown server '$1' (known: phorj go frankenphp fpm swoole roadrunner rust phorj-transpiled)" >&2; exit 2 ;;
  esac
}
for s in $SERVERS; do port_of "$s" >/dev/null; done
# serves SERVER ROUTE: false for the one refused pair, the transpiled bridge's /db (Core.Database is native-only;
# check.sh checks the refusal instead).
serves() { [[ "$1" != phorj-transpiled || "$2" != /db* ]]; }

where=pc
[[ "$(git config --get phorj.runner 2>/dev/null || true)" == host ]] && where=cloud

stamp="$(date -u +%Y%m%dT%H%M%SZ)"
out="var/http-bench/$stamp"
mkdir -p "$out/raw"
echo "http-bench: $where run, servers [$SERVERS] on cpus $SERVER_CPUS ($WORKERS workers), load on cpus $LOAD_CPUS -> $out"

# ── inputs: the SQLite file and a fresh release binary ──
[[ -f bench/http/data/world.db ]] || scripts/dk php bench/http/make-world.php
scripts/dk cargo build --release --quiet
# The transpiled-bridge server's PHP, from the same release binary.
scripts/dk target/release/phg transpile bench/http/phorj/bridge.phg >var/http-bench/bridge.php

# ── servers ──
export SERVER_CPUS WORKERS
compose=(docker compose -f bench/http/compose.yml)
# The cloud proxy's CA reaches the image builds only where it exists (bench/http/compose.ca.yml).
if [[ -n "${CCS_EXTRA_CA_FILE:-}" ]]; then compose+=(-f bench/http/compose.ca.yml); fi
down() { "${compose[@]}" down --remove-orphans >/dev/null 2>&1 || true; }
trap down EXIT
# shellcheck disable=SC2086 # SERVERS is a word list on purpose
"${compose[@]}" up -d --build $SERVERS
for s in $SERVERS; do
  port="$(port_of "$s")"
  for _ in $(seq 1 300); do
    curl -s -o /dev/null "http://127.0.0.1:$port/plaintext" && break
    sleep 0.1
  done
done

# ── correctness first: a server that answers wrong is not measured ──
check_args=()
for s in $SERVERS; do check_args+=("$s=http://127.0.0.1:$(port_of "$s")"); done
if ! bash bench/http/check.sh "${check_args[@]}"; then
  echo "http-bench: a server failed the byte check; nothing measured" >&2
  exit 1
fi
if [[ $smoke -eq 1 ]]; then
  echo "http-bench: smoke OK, every server answered every route byte for byte (no timing in smoke mode)"
  exit 0
fi

# ── memory: the container's cgroup counter (v2 systemd or cgroupfs, or v1) ──
mem_file() {
  local id f
  id="$("${compose[@]}" ps -q "$1")"
  for f in "/sys/fs/cgroup/system.slice/docker-$id.scope/memory.current" "/sys/fs/cgroup/docker/$id/memory.current" \
    "/sys/fs/cgroup/memory/docker/$id/memory.usage_in_bytes"; do
    [[ -r "$f" ]] && { echo "$f"; return; }
  done
  echo ""
}
sample_max() { # <counter file> <stop file> <result file>: the highest reading until the stop file appears
  local max=0 v
  while [[ ! -e "$2" ]]; do
    v="$(cat "$1" 2>/dev/null || echo 0)"
    [[ "$v" -gt "$max" ]] && max="$v"
    sleep 0.2
  done
  echo "$max" >"$3"
}

load() { "$root/scripts/dk" taskset -c "$LOAD_CPUS" "$OHA" --no-tui -w "$@"; }

{
  printf '{"stamp":"%s","where":"%s","commit":"%s","phg":"%s","cpus":%s,' \
    "$stamp" "$where" "$(git rev-parse --short HEAD)" "$(target/release/phg --version 2>/dev/null | head -n1)" "$ncpu"
  printf '"server_cpus":"%s","load_cpus":"%s","workers":%s,"duration":%s,"warmup":%s,"rounds":%s,' \
    "$SERVER_CPUS" "$LOAD_CPUS" "$WORKERS" "$DURATION" "$WARMUP" "$ROUNDS"
  printf '"oha":"%s","images":{' "$(load --version 2>/dev/null | head -n1)"
  sep=""
  for s in $SERVERS; do
    printf '%s"%s":"%s"' "$sep" "$s" "$(docker inspect -f '{{.Config.Image}}@{{.Image}}' "$("${compose[@]}" ps -q "$s")")"
    sep=","
  done
  printf '}}\n'
} >"$out/meta.json"

# ── warm-up: every server x route once, discarded ──
for s in $SERVERS; do
  for r in $ROUTES; do
    serves "$s" "$r" || continue
    load -z "${WARMUP}s" -c 16 --output-format quiet "http://127.0.0.1:$(port_of "$s")$r" || true
  done
done

# ── measured runs, interleaved: each round runs every case on every server ──
n=0
cases=()
for c in $CONNS; do cases+=("closed $c"); done
for q in $RATES; do cases+=("open $q"); done
for round in $(seq 1 "$ROUNDS"); do
  for r in $ROUTES; do
    for c in "${cases[@]}"; do
      read -r mode param <<<"$c"
      for s in $SERVERS; do
        serves "$s" "$r" || continue
        n=$((n + 1))
        id="$(printf '%04d' "$n")"
        url="http://127.0.0.1:$(port_of "$s")$r"
        counter="$(mem_file "$s")"
        idle="$( [[ -n "$counter" ]] && cat "$counter" || echo null)"
        stop="$out/raw/$id.stop"
        if [[ -n "$counter" ]]; then sample_max "$counter" "$stop" "$out/raw/$id.memmax" & fi
        if [[ "$mode" == closed ]]; then
          load -z "${DURATION}s" -c "$param" --output-format json "$url" >"$out/raw/$id.oha.json" || true
        else
          load -z "${DURATION}s" -c "$OPEN_CONNS" -q "$param" --latency-correction --output-format json "$url" \
            >"$out/raw/$id.oha.json" || true
        fi
        touch "$stop"
        wait
        printf '{"round":%s,"server":"%s","route":"%s","mode":"%s","param":%s,"mem_idle":%s,"mem_max":%s}\n' \
          "$round" "$s" "$r" "$mode" "$param" "$idle" "$(cat "$out/raw/$id.memmax" 2>/dev/null || echo null)" \
          >"$out/raw/$id.case.json"
        echo "  [$id] round $round $s $r $mode $param"
      done
    done
  done
done

scripts/dk php bench/http/report.php "$out"
