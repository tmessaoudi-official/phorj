#!/usr/bin/env bash
# microbench-leg.sh - when the micro benches are measured, and what becomes of the result (DEC-597, DEC-910).
#
#   scripts/microbench-leg.sh --verify       on the quiet PC: builds and measures these very sources, judges them against the file of origin/master
#                                            (scripts/microbench-ratchet.sh) and writes bench/micro-baseline.json when nothing lost ground.
#                                            Nothing else writes that file. A push of master that changes what decides the speed needs it.
#   scripts/microbench-leg.sh --judge-again  judges the last measurement once more, after a row of the register changed; measures nothing
#   scripts/microbench-leg.sh --identity     what a cloud pre-push runs: only that phorj and PHP print the same. Its times are those of a shared
#                                            machine, so the speed is printed as OWED and the PC measures it before master is pushed.
# Exit: 0 fine, 1 not allowed (the reasons are FAIL lines), 2 a setup error, 3 it could not measure; nothing is written but on 0.
# Tests: scripts/test-microbench-leg.sh
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FILE="$root/bench/micro-baseline.json"
REGISTER="$root/docs/research/full-audit/raw/C-decisions.md"
KEPT="$root/target/microbench"
ratchet() { bash "$root/scripts/microbench-ratchet.sh" "$@"; }
say() { echo "microbench-leg: $*"; }
mode="${1:-}"; cloud=0; [[ "${CLAUDE_CODE_REMOTE:-}" != true ]] || cloud=1
runner="$(git -C "$root" config --get phorj.runner || true)"

case "$mode" in
  --identity) ;;
  --verify | --judge-again)
    [[ "$cloud" == 0 ]] || { say "$mode runs on the PC only: a shared machine has no steady speed" >&2; exit 2; }
    # Whatever is left in the shell must not reach the measurement: every name scripts/dk obeys or would pass on goes, but what the image
    # sets itself and the harmless ones. (A host runner is a test of this script, or a cloud session, which is refused above.)
    if [[ "$runner" != host || "${PHORJ_IN_DOCKER:-}" == 1 ]]; then
      while IFS='=' read -r n _; do
        case "$n" in
          MICROBENCH_SETTLE_SECS | MICROBENCH_CPU | TERM) ;;
          PHORJ_IN_DOCKER | PHORJ_PHP | PHORJ_PHP_SOURCE | PHORJ_FORWARD_PHPS | CARGO_HOME) [[ "${PHORJ_IN_DOCKER:-}" == 1 ]] || unset "$n" ;;
          PHORJ_* | GIT_* | CARGO_* | RUST_* | RUSTFLAGS | RUSTC_* | NEXTEST_* | MICROBENCH_* | PERF_* | PHG_BIN | CI | GITHUB_* | DK_*) unset "$n" ;;
        esac
      done < <(env)
    fi ;;
  *) echo "usage: microbench-leg.sh --verify | --judge-again | --identity" >&2; exit 2 ;;
esac
# As the hooks do: on a PC in the toolchain image, never a host cargo or php.
if [[ "${PHORJ_IN_DOCKER:-}" != 1 && "$runner" != host ]]; then exec "$root/scripts/dk" bash "$root/scripts/microbench-leg.sh" "$@"; fi
GATE="${MICROBENCH_GATE_SCRIPT:-$root/scripts/microbench-gate.sh}"
tmp="$(mktemp -d)"; trap 'rm -rf -- "$tmp"' EXIT

if [[ "$mode" == --identity ]]; then
  export MICROBENCH_MAX_LOAD=1000 MICROBENCH_IDENTITY_ONLY=1
  bash "$GATE" "$tmp/run"; rc=$?
  case "$rc" in
    0) say "OWED (DEC-597): the speed; a cloud session compares outputs only. The PC measures before master is pushed." ;;
    3) say "OWED (DEC-597): outputs and speed; nothing could be compared here. The PC measures before master is pushed." ;;
    *) exit "$rc" ;;
  esac
  exit 0
fi

# against: the two files a judgement needs, and what the register lets in: a typing error there shows before the long part.
against() {
  local x
  ratchet old origin/master >"$tmp/old" || { say "no baseline of origin/master to judge against (git fetch)" >&2; return 2; }
  ratchet pairs >"$tmp/pairs" || return 2
  x="$(ratchet excuses "$tmp/old" "$REGISTER" "$tmp/pairs")" || return 2
  say "the register excuses: ${x:-no bench}"
}

# judged: the kept runs become the new file when the judge allows it.
judged() {
  against || return 2
  ratchet record "$tmp/old" "$KEPT/runs" "$REGISTER" "$tmp/pairs" "$KEPT/php" "$(cat "$KEPT/sources")" >"$tmp/new" || return 2
  ratchet summary "$tmp/new"
  ratchet judge "$tmp/old" "$tmp/new" "$REGISTER" "$tmp/pairs"; local rc=$?
  if [[ "$rc" != 0 ]]; then
    say "NOT ALLOWED - bench/micro-baseline.json stays as it is. After a fix: --verify again. After a ruling of the developer in the register: --judge-again."
    return "$rc"
  fi
  cp -- "$tmp/new" "$FILE.new" && mv -f -- "$FILE.new" "$FILE" || { rm -f -- "$FILE.new"; say "bench/micro-baseline.json could not be written" >&2; return 2; }
  for leg in microbench microbench-baseline; do (cd "$root" && bash scripts/owed-legs.sh clear "$leg" "a full measurement on the PC") || return 2; done
  say "OK - bench/micro-baseline.json is written: commit it with the sources it measured"
}

now="$(ratchet sources)" || exit 2
if [[ "$mode" == --judge-again ]]; then
  [[ -s "$KEPT/runs" && -s "$KEPT/php" && -s "$KEPT/sources" ]] || { say "no measurement is kept: --verify" >&2; exit 3; }
  [[ "$(cat "$KEPT/sources")" == "$now" ]] || { say "the kept measurement is of other sources: --verify" >&2; exit 3; }
  judged; exit $?
fi

stray="$(ratchet untracked)" || exit 2
[[ -z "$stray" ]] || { say "files that decide the speed and that git does not know (git add them, or take them away):" >&2; head -20 <<<"$stray" >&2; exit 2; }
suspects() { ratchet suspects "$tmp/old" "$1" "$REGISTER" "$tmp/pairs" >"$tmp/again" || exit 2; }
against || exit 2
# Formatting and lints first: what the commit or the push would refuse must not cost a second measurement. The touch makes cargo build from these files.
export CARGO_INCREMENTAL=0
(cd "$root" && cargo fmt --check && cargo clippy --all-targets --no-default-features -- -D warnings && cargo clippy --all-targets --all-features -- -D warnings \
  && touch src/lib.rs src/main.rs && cargo build --release) || exit 2
# The build may have written Cargo.lock.
unchanged() { [[ "$(ratchet sources)" == "$now" ]] || { say "the sources changed during the measurement: --verify again" >&2; exit 3; }; }
unchanged
export MICROBENCH_SETTLE_SECS="${MICROBENCH_SETTLE_SECS:-900}"
measure() { bash "$GATE" "$@"; local rc=$?; [[ "$rc" == 0 ]] || { say "no result (exit $rc)" >&2; exit "$rc"; }; }
measure "$tmp/r1"
jq .run "$tmp/r1" >"$tmp/run1" || exit 2; suspects "$tmp/run1"
mapfile -t again <"$tmp/again"; runs=("$tmp/run1")
if [[ ${#again[@]} -gt 0 ]]; then
  say "measuring twice more, one run does not settle them: ${again[*]}"
  for i in 2 3; do MICROBENCH_MAX_LOAD=1.9 measure "$tmp/r$i" "${again[@]}"; jq .run "$tmp/r$i" >"$tmp/run$i" || exit 2; runs+=("$tmp/run$i"); done
fi
unchanged
mkdir -p "$KEPT" && jq -s . "${runs[@]}" >"$KEPT/runs" && jq .php "$tmp/r1" >"$KEPT/php" && printf '%s\n' "$now" >"$KEPT/sources" || exit 2
judged
