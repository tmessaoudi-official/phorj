#!/usr/bin/env bash
# microbench-gate.sh - one measurement of the micro benches: phorj's VM and JIT against release PHP with its JIT.
#
# It chooses the PHP, waits for a quiet box, runs scripts/microbench.sh and checks that both sides print the same (the benches are
# not in the differential, so this is their only parity check). It judges no ratio: scripts/microbench-ratchet.sh does (DEC-910).
#
#   microbench-gate.sh OUT [bench ...]   writes {"php": {...}, "run": [...]} to OUT; no bench named = all of them
# Exit: 0 measured; 1 the outputs differ (a correctness bug, never timing); 2 a setup error or a phg that fails; 3 it could not
#       measure here (no PHP that counts, no binary, a busy box).
# Env:  MICROBENCH_MAX_LOAD (0.7), MICROBENCH_SETTLE_SECS (90), MICROBENCH_CPU; MICROBENCH_IDENTITY_ONLY=1 takes a PHP without JIT (a
#       cloud run compares outputs only, DEC-597). Tests: PHG_BIN, MICROBENCH_PHP_BIN, MICROBENCH_PHP_IMAGE, MICROBENCH_HARNESS,
#       MICROBENCH_LOADAVG. Behaviour suite: scripts/test-microbench-gate.sh.
set -eEuo pipefail
export LC_ALL=C
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:-}"; [[ -n "$OUT" ]] || { echo "usage: microbench-gate.sh OUT [bench ...]" >&2; exit 2; }
shift
say() { echo "microbench-gate: $*" >&2; }
cannot() { say "COULD NOT MEASURE - $*"; exit 3; }
command -v jq >/dev/null 2>&1 || { say "jq is required"; exit 2; }

# -- the PHP ------------------------------------------------------------------------------------------------------
# In order: MICROBENCH_PHP_BIN, docker's official image of the oracle's minor, the oracle itself (in the toolchain image that IS the official
# image's binary, and PHORJ_PHP_SOURCE says which). A debug build is several times slower, so every ratio against it would
# flatter phorj: never one (DEC-507). A thread-safe build only warns (DEC-516). Both are read from PHP's constants, never from
# the text of php -v, and a php that does not answer counts as unfit.
PHP_IMAGE="${MICROBENCH_PHP_IMAGE:-php:$(sed -n 's/^ARG PHP_MINOR=//p' "$ROOT/docker/Dockerfile")-cli}"
JIT_PROBE="-dopcache.enable_cli=1 -dopcache.jit_buffer_size=8M -dopcache.jit=tracing"
not_debug() { "$1" -r 'exit(PHP_DEBUG ? 1 : 0);' >/dev/null 2>&1; }
thread_safe() { ! "$1" -r 'exit(PHP_ZTS ? 1 : 0);' >/dev/null 2>&1; }
# shellcheck disable=SC2086 # JIT_PROBE is a list of flags
jits() { "$1" $JIT_PROBE -r 'exit((opcache_get_status(false)["jit"]["on"] ?? false) ? 0 : 1);' >/dev/null 2>&1; }
if [[ -n "${MICROBENCH_PHP_BIN:-}" ]]; then
  not_debug "$MICROBENCH_PHP_BIN" || { say "REFUSING - MICROBENCH_PHP_BIN=$MICROBENCH_PHP_BIN is a DEBUG build, or did not answer (DEC-507)"; exit 2; }
elif [[ "${MICROBENCH_IDENTITY_ONLY:-}" == 1 ]] || ! docker version >/dev/null 2>&1; then   # the daemon must answer, not only the client be there
  # shellcheck source=/dev/null
  [[ -f "$ROOT/scripts/toolchain.env" ]] && source "$ROOT/scripts/toolchain.env"
  [[ -n "${PHORJ_PHP:-}" && -x "${PHORJ_PHP:-}" ]] && not_debug "$PHORJ_PHP" && { jits "$PHORJ_PHP" || [[ "${MICROBENCH_IDENTITY_ONLY:-}" == 1 ]]; } \
    || cannot "no docker to use, and the local php is absent, a DEBUG build or has no JIT"
  export MICROBENCH_PHP_BIN="$PHORJ_PHP"
fi
digest=""
if [[ -n "${MICROBENCH_PHP_BIN:-}" ]]; then
  ! thread_safe "$MICROBENCH_PHP_BIN" || say "note - $MICROBENCH_PHP_BIN is a thread-safe (ZTS) build; most servers run the other one"
  source_="$MICROBENCH_PHP_BIN"; [[ -z "${PHORJ_PHP_SOURCE:-}" || "$MICROBENCH_PHP_BIN" != "${PHORJ_PHP:-}" ]] || source_="$PHORJ_PHP_SOURCE"
  build="$("$MICROBENCH_PHP_BIN" -v 2>/dev/null | head -1 || true)"
else
  source_="docker $PHP_IMAGE"; build="$(docker run --rm "$PHP_IMAGE" php -v 2>/dev/null | head -1 || true)"
  digest="$(docker image inspect "$PHP_IMAGE" --format '{{index .RepoDigests 0}}' 2>/dev/null || true)"   # a local image has none
fi

BIN="${PHG_BIN:-$ROOT/target/release/phg}"
[[ -x "$BIN" ]] || cannot "release binary $BIN absent (cargo build --release)"

# -- the quiet box ------------------------------------------------------------------------------------------------
# Absolute times of two programs swing three- to fourfold on a busy box. The load is an average of a minute, so after a build it
# only has to be waited for. The run keeps one core busy itself: more than that on top means that something else ran too.
max="${MICROBENCH_MAX_LOAD:-0.7}"; settle="${MICROBENCH_SETTLE_SECS:-90}"; waited=0
load() { cut -d' ' -f1 "${MICROBENCH_LOADAVG:-/proc/loadavg}"; }
above() { awk -v l="$1" -v m="$2" 'BEGIN{exit (l>m)?0:1}'; }
l="$(load)"
while above "$l" "$max" && [[ "$waited" -lt "$settle" ]]; do
  [[ "$waited" != 0 ]] || say "load $l, waiting up to ${settle}s for $max"
  sleep 5; waited=$((waited + 5)); l="$(load)"
done
! above "$l" "$max" || cannot "the box is busy: load $l, more than $max after ${settle}s"

rc=0; json="$(bash "${MICROBENCH_HARNESS:-$ROOT/scripts/microbench.sh}" --json "$@" 2>"$OUT.err")" || rc=$?
cat "$OUT.err" >&2
if [[ "$rc" != 0 ]]; then
  # With a local PHP, which answered above, only a defect of this repository is left: a program that dies or prints something else
  # than its result. With docker the daemon can fail too, so there the harness has to name the defect.
  if [[ -n "${MICROBENCH_PHP_BIN:-}" ]] || grep -aqE '^microbench: (phg failed on |ph[gp] printed no result on |[a-z0-9_]+\.phg has no |no micro named )' "$OUT.err"; then rm -f -- "$OUT.err"; say "the harness failed (exit $rc)"; exit 2; fi
  rm -f -- "$OUT.err"; cannot "the harness could not run (exit $rc)"
fi
rm -f -- "$OUT.err"
[[ "$(jq 'length' <<<"$json")" -gt 0 ]] || { say "the run measured nothing"; exit 2; }
differ="$(jq -r '.[] | select(.identical != true) | .feature' <<<"$json")"
if [[ -n "$differ" ]]; then
  while IFS= read -r b; do echo "  FAIL $b: output-identity break (phorj and PHP print different results): a correctness bug, not a timing"; done <<<"$differ"
  exit 1
fi
l="$(load)"; ! above "$l" "$(awk -v m="$max" 'BEGIN{print (m>=1.9)?m:1.9}')" || cannot "the box got busy during the run: load $l"
jq --arg s "$source_" --arg b "$build" --arg d "$digest" '{php: {source: $s, build: $b, digest: $d}, run: .}' <<<"$json" >"$OUT"
say "measured $(jq '.run | length' "$OUT") bench(es) at load $l"
