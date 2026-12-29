#!/usr/bin/env bash
# test-microbench-gate.sh — behaviour tests for the G-8 ratchet (scripts/microbench-gate.sh).
#
# **Why this exists.** The gate is the only thing standing between a perf regression and master, and it
# had NO tests — the `MICROBENCH_GATE_JSON` seam was built "for tests" and nothing used it. That is how
# it managed to be DARK for weeks without anyone noticing (DEC-423: docker is absent in the dev
# container, so the gate skipped on every push and printed OWED). A gate nobody tests is a gate nobody
# can trust is running.
#
# Every case below drives the real script through the JSON seam — no docker, no php, no timing, fully
# deterministic — and asserts the EXIT CODE plus the specific message. The five behaviours pinned are
# exactly the five the gate promises:
#
#   1. a clean run PASSES, and reports every OWED loss it is carrying;
#   2. an OWED loss that DEEPENS blocks (a carried loss may not quietly get worse);
#   3. a genuine WIN->LOSS flip blocks (the G-8 ratchet itself);
#   4. an OWED loss that RECOVERS passes, and says to re-emit so the ratchet starts protecting it;
#   5. an output-identity break blocks (a correctness bug, not a timing).
#
# Plus the one that is easy to get wrong: a NEAR-PARITY wobble must NOT block. `mapinsert` has a
# baseline of 1.012, and an absolute-only band flagged it at 0.940 — a 7% swing on a shared box. That
# would have wedged every push, which is why the flip band is relative to the baseline as well.
set -uo pipefail
export LC_ALL=C

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GATE="$ROOT/scripts/microbench-gate.sh"
BASELINE="$ROOT/bench/micro-baseline.json"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
# This suite runs in a cloud pre-push too: every case must see the PC's behaviour, so the cloud and the leg's knobs are
# dropped here and set only where a case asks for them (cases 20, 21).
unset CLAUDE_CODE_REMOTE MICROBENCH_MAX_LOAD MICROBENCH_SETTLE_SECS MICROBENCH_IDENTITY_ONLY MICROBENCH_LOADAVG MICROBENCH_HARNESS

command -v jq >/dev/null 2>&1 || { echo "test-microbench-gate: jq required — SKIP" >&2; exit 0; }
[[ -f "$BASELINE" ]] || { echo "test-microbench-gate: no baseline — SKIP" >&2; exit 0; }

# Synthesize a run that MATCHES the baseline exactly: every feature at its recorded ratio, identical.
# Derived from the baseline itself, so the fixture can never drift out of sync with it.
jq -r '[.features | to_entries[] | {feature: .key, vm_ns: 1000, php_ns: 1000, ratio: .value.ratio, identical: true}]' \
  "$BASELINE" >"$TMP/clean.json"

fails=0
# `want_exit want_pattern label json` — run the gate on `json`, assert exit code and a message match.
check() {
  local want_exit="$1" want_pat="$2" label="$3" json="$4"
  local out rc
  out="$(MICROBENCH_GATE_JSON="$json" bash "$GATE" 2>&1)"
  rc=$?
  if [[ "$rc" != "$want_exit" ]]; then
    echo "  FAIL $label: exit $rc, want $want_exit"
    echo "$out" | sed 's/^/        /' | tail -5
    fails=$((fails + 1))
    return
  fi
  if ! grep -qE "$want_pat" <<<"$out"; then
    echo "  FAIL $label: no match for /$want_pat/"
    echo "$out" | sed 's/^/        /' | tail -5
    fails=$((fails + 1))
    return
  fi
  echo "  ok   $label"
}

# The first OWED feature in the baseline, whatever it happens to be — the tests must not hardcode a
# feature name that a future fix removes from the list.
owed_feat="$(jq -r '._owed | keys[0] // empty' "$BASELINE")"
owed_ratio="$(jq -r --arg f "$owed_feat" '._owed[$f].ratio' "$BASELINE")"
# The biggest WIN, for the flip test — likewise derived.
win_feat="$(jq -r '[.features | to_entries[] | select(.value.ratio >= 2 and (.key | endswith("_repeat") | not))] | sort_by(.value.ratio) | last | .key // empty' "$BASELINE")"

echo "test-microbench-gate: owed=$owed_feat ($owed_ratio) win=$win_feat"

check 0 'PASS \(ratchet' "1 clean run passes" "$TMP/clean.json"

if [[ -n "$owed_feat" ]]; then
  check 0 "owed $owed_feat" "1b clean run REPORTS the owed loss" "$TMP/clean.json"

  # 2. Deepen it well past the 0.75 band.
  jq --arg f "$owed_feat" --argjson r "$(awk -v o="$owed_ratio" 'BEGIN{print o*0.4}')" \
    '(.[] | select(.feature==$f) | .ratio) = $r' "$TMP/clean.json" >"$TMP/deepen.json"
  check 1 "OWED loss DEEPENED" "2 a deepened owed loss blocks" "$TMP/deepen.json"

  # 4. Recover it to a clear WIN.
  jq --arg f "$owed_feat" '(.[] | select(.feature==$f) | .ratio) = 1.5' \
    "$TMP/clean.json" >"$TMP/recover.json"
  check 0 "RECOVERED $owed_feat" "4 a recovered owed loss passes with a re-emit note" "$TMP/recover.json"
fi

if [[ -n "$win_feat" ]]; then
  jq --arg f "$win_feat" '(.[] | select(.feature==$f) | .ratio) = 0.5' \
    "$TMP/clean.json" >"$TMP/flip.json"
  check 1 "WIN->LOSS flip" "3 a real win->loss flip blocks" "$TMP/flip.json"
fi

# 5. Identity break on any feature.
any_feat="$(jq -r '.[0].feature' "$TMP/clean.json")"
jq --arg f "$any_feat" '(.[] | select(.feature==$f) | .identical) = false' \
  "$TMP/clean.json" >"$TMP/ident.json"
check 1 "output-identity break" "5 an output-identity break blocks" "$TMP/ident.json"

# 6. A near-parity WIN wobbling below 1.0 must WARN, never block — the mapinsert case.
near="$(jq -r '[.features | to_entries[] | select(.value.ratio >= 1.0 and .value.ratio < 1.05)] | first | .key // empty' "$BASELINE")"
if [[ -n "$near" ]]; then
  jq --arg f "$near" '(.[] | select(.feature==$f) | .ratio) = 0.94' \
    "$TMP/clean.json" >"$TMP/wobble.json"
  check 0 "near-parity wobble" "6 a near-parity wobble warns, does not block" "$TMP/wobble.json"
else
  echo "  skip 6 near-parity wobble: no baseline feature in [1.0, 1.05)"
fi

# 7. SPREAD REPORTING (DEC-430). The harness samples K times and keeps the BEST; with K=3 against the
# 25-40% per-iteration variance phorj shows on short high-IPC loops, that best-of lands well above the
# true minimum, so the recorded ratio is systematically PESSIMISTIC. Nothing can be done about that for
# free — but it can be made VISIBLE, which is the point: a reader must be able to tell a solid verdict
# from one measured through a 40% swing.
jq --arg f "$any_feat" '(.[] | select(.feature==$f) | .vm_worst_ns) = 1400 | (.[] | select(.feature==$f) | .php_worst_ns) = 1010' \
  "$TMP/clean.json" >"$TMP/noisy.json"
check 0 "noisy: VM spread \+40%" "7 a high-spread measurement is flagged noisy" "$TMP/noisy.json"
check 0 "1 feature\(s\) measured with >15% VM spread" "7b the run summarises how many were noisy" "$TMP/noisy.json"

# 8. The SAME fixture without the spread fields must behave exactly as before — no annotation, no
# arithmetic on a missing value. Cases 1-6 above already run on such a fixture, but assert the absence
# explicitly: a `null` reaching the spread math would either divide by zero or mark EVERY feature
# noisy, and both failure modes are silent-looking in a 51-line report.
# 9. And the other side of the threshold: a SMALL spread must stay unannotated. Without this, deleting
# the threshold test entirely still passes every other case (verified by doing exactly that) — case 7
# only proves a noisy row IS flagged, case 8 only covers a fixture with no spread fields at all. A
# marker on all 51 rows would drown the signal it exists to carry, silently.
jq --arg f "$any_feat" '(.[] | select(.feature==$f) | .vm_worst_ns) = 1050 | (.[] | select(.feature==$f) | .php_worst_ns) = 1010' \
  "$TMP/clean.json" >"$TMP/quiet.json"
out_quiet="$(MICROBENCH_GATE_JSON="$TMP/quiet.json" bash "$GATE" 2>&1)"
if grep -q 'noisy' <<<"$out_quiet"; then
  echo "  FAIL 9 a 5% spread must be below the threshold, but it was flagged noisy"
  fails=$((fails + 1))
else
  echo "  ok   9 a low-spread measurement is NOT annotated"
fi

out_plain="$(MICROBENCH_GATE_JSON="$TMP/clean.json" bash "$GATE" 2>&1)"
if grep -q 'noisy' <<<"$out_plain"; then
  echo "  FAIL 8 spread-less JSON must not be annotated: found a 'noisy' marker"
  fails=$((fails + 1))
elif grep -qE 'null|division by zero' <<<"$out_plain"; then
  echo "  FAIL 8 spread-less JSON leaked a null/division error into the report"
  fails=$((fails + 1))
else
  echo "  ok   8 a JSON without spread fields is unannotated and clean"
fi

# ── php-SOURCE cases (10-15): the one path the JSON seam CANNOT reach ────────────────────────────
# Every case above drives the gate through `MICROBENCH_GATE_JSON`, which the gate's own comment says
# "bypasses docker/binary/harness entirely" — so none of them executes a single line of php
# resolution. A refusal written there would be untested by all nine, and would look tested.
#
# These run an ISOLATED COPY of the gate from a tmpdir (the CLAUDE.md SCRIPT_DIR pattern). That is not
# tidiness: the real gate `source`s `scripts/toolchain.env`, which capability-checks an inherited
# `PHORJ_PHP` and REPLACES a stale one with the box's own php — which today IS a `ZTS DEBUG GCOV`
# build. A stub would be silently swapped for it, the case would pass for the wrong reason, and it
# would go red the day the box's php is rebuilt NTS. The copy's ROOT is the tmpdir, where no
# `toolchain.env` exists, so a stub is taken as given.
ISO="$TMP/iso"
mkdir -p "$ISO/scripts" "$ISO/bench" "$ISO/bin" "$ISO/docker"
printf 'ARG PHP_MINOR=9.9\n' >"$ISO/docker/Dockerfile" # a minor nothing else names: case 23 sees it in the default image
cp "$GATE" "$ISO/scripts/microbench-gate.sh"
ISO_GATE="$ISO/scripts/microbench-gate.sh"

# A stub php that answers the gate's three probes by inspecting its own arguments. Probing the
# CONSTANTS (`PHP_DEBUG`, `PHP_ZTS`) rather than string-matching `php -v` is what makes a stub this
# small possible — and is why the gate must probe them too.
mkphp() { # mkphp <path> <debug-exit> <zts-exit>
  {
    echo '#!/usr/bin/env bash'
    echo 'case "$*" in'
    echo "  *PHP_DEBUG*) exit $2 ;;"
    echo "  *PHP_ZTS*)   exit $3 ;;"
    echo '  *opcache_get_status*) exit 0 ;;'
    echo 'esac'
    echo 'exit 0'
  } >"$1"
  chmod +x "$1"
}
mkphp "$ISO/php-debug" 1 0   # Debug Build => yes, NTS
mkphp "$ISO/php-release" 0 0 # Debug Build => no,  NTS  — a valid baseline
mkphp "$ISO/php-zts" 0 1     # Debug Build => no,  ZTS  — warn, do not refuse
printf '#!/usr/bin/env bash\nexit 1\n' >"$ISO/bin/docker" # a docker whose daemon never answers
chmod +x "$ISO/bin/docker"

# `iso_check <want_exit> <want_pattern> <label> [ENV=val | -u VAR ...]` — the env under test is
# passed to `env`, not exported into a subshell: a subshell would have to smuggle its own `fails`
# count back out through an exit code, which is both fragile and what shellcheck SC2030/SC2031 warn
# about. This way every case runs in the parent and increments `fails` directly.
iso_check() {
  local want_exit="$1" want_pat="$2" label="$3" out rc
  shift 3
  out="$(env "$@" bash "$ISO_GATE" 2>&1)"
  rc=$?
  if [[ "$rc" != "$want_exit" ]]; then
    echo "  FAIL $label: exit $rc, want $want_exit"
    echo "$out" | sed 's/^/        /' | tail -5
    fails=$((fails + 1))
    return
  fi
  if ! grep -qE "$want_pat" <<<"$out"; then
    echo "  FAIL $label: no match for /$want_pat/"
    echo "$out" | sed 's/^/        /' | tail -5
    fails=$((fails + 1))
    return
  fi
  echo "  ok   $label"
}

# 10. An EXPLICIT MICROBENCH_PHP_BIN at a DEBUG build is REFUSED (exit 2), not quietly measured on.
# DEC-507 disqualifies a debug build for any perf claim, and the refusal guards the emit SOURCE
# however that source was chosen — an operator naming one deliberately is exactly when a silent
# accept does the most damage. Contrast case 12: a DEBUG php discovered by the FALLBACK skips.
iso_check 2 'DEBUG build' '10 an explicit MICROBENCH_PHP_BIN at a DEBUG build is refused' \
  MICROBENCH_PHP_BIN="$ISO/php-debug"

# 11. …and a release build at the same seam is NOT refused: it proceeds, and stops at the next real
# obstacle. Asserting on THAT message is what makes case 10 meaningful — without this twin, a gate
# that refused every php would pass case 10 for the wrong reason.
iso_check 0 'release binary .* absent' '11 a non-DEBUG php at the same seam is accepted' \
  MICROBENCH_PHP_BIN="$ISO/php-release"

# 12. The FALLBACK discovering a DEBUG php SKIPs with an OWED verdict (exit 0) — it never wedges a
# push. The gate's stated contract is that missing infra skips, and docker being down is infra; the
# operator did not choose this php, the fallback did. The verdict is still recorded, never silent.
iso_check 0 'DEBUG build or has no JIT — SKIP' '12 a DEBUG php found by the fallback SKIPs, OWED' \
  -u MICROBENCH_PHP_BIN PATH="$ISO/bin:$PATH" PHORJ_PHP="$ISO/php-debug"

# 13. ZTS is a WARNING, not a refusal — a stated choice, not an oversight. DEC-507's comparator is
# NTS, but thread-safety changes php's performance profile without invalidating the build the way a
# debug build does; refusing it would be a wider rule than DEC-516 ruled. Recorded in the DEC row.
iso_check 0 'ZTS' '13 a ZTS non-debug php warns and is still accepted' \
  MICROBENCH_PHP_BIN="$ISO/php-zts"

# 14. SOURCE CONSISTENCY — the defect that was actually live. The baseline records the php it was
# measured on; comparing a docker-measured run against a phpbrew-recorded baseline is the exact
# cross-source mix DEC-423.1 declared non-interchangeable, and it went unnoticed because nothing
# checked. A mismatch is UNMEASURABLE, not a regression: SKIP with an OWED verdict (DEC-365).
printf '{"_baseline_php":"docker php:8.5-cli","_owed":{},"features":{}}\n' >"$ISO/bench/micro-baseline.json"
iso_check 0 'baseline was recorded on' '14 a local run against a docker baseline SKIPs, OWED' \
  MICROBENCH_PHP_BIN="$ISO/php-release" MICROBENCH_BASELINE="$ISO/bench/micro-baseline.json"

# 15. …and the matching pair proceeds. Same twin discipline as case 11: a check that fired on every
# run would satisfy case 14 while breaking every push.
jq --arg p "$ISO/php-release" '._baseline_php = $p' "$ISO/bench/micro-baseline.json" >"$ISO/bench/matched.json"
iso_check 0 'release binary .* absent' '15 a run whose source matches the baseline proceeds' \
  MICROBENCH_PHP_BIN="$ISO/php-release" MICROBENCH_BASELINE="$ISO/bench/matched.json"

# 15b. In the toolchain image (docker/Dockerfile) the php IS the official image's binary, and the image says which
# (PHORJ_PHP_SOURCE). Measured on it, a run is the `docker php:8.5-cli` comparator: it proceeds against a
# docker-recorded baseline instead of SKIPping as a source mismatch (which silently turned the G-8 ratchet off in
# every containerised pre-push, parity run 2026-11-19).
iso_check 0 'release binary .* absent' '15b the image php named by PHORJ_PHP_SOURCE matches a docker baseline' \
  MICROBENCH_PHP_BIN="$ISO/php-release" PHORJ_PHP="$ISO/php-release" PHORJ_PHP_SOURCE="docker php:8.5-cli" \
  MICROBENCH_BASELINE="$ISO/bench/micro-baseline.json"

# 15c. …and the label covers only that php: another binary under the same variable is still a mismatch.
iso_check 0 'baseline was recorded on' '15c PHORJ_PHP_SOURCE does not relabel a different php' \
  MICROBENCH_PHP_BIN="$ISO/php-release" PHORJ_PHP="$ISO/php-zts" PHORJ_PHP_SOURCE="docker php:8.5-cli" \
  MICROBENCH_BASELINE="$ISO/bench/micro-baseline.json"

# 16. `--emit` with no valid php source REFUSES (exit 2) and writes NOTHING. Cases 10-15 never pass
# `--emit`, and the real DEC-516 emit went through the JSON seam, so without this the branch would
# ship unexecuted. The refusal exists because an emit that exits 0 having written nothing reads as
# success and silently leaves the previous baseline standing — so assert BOTH halves: the exit code
# and that the baseline file is byte-identical afterwards.
before16="$(md5sum <"$ISO/bench/micro-baseline.json")"
out16="$(env -u MICROBENCH_PHP_BIN PATH="$ISO/bin:$PATH" PHORJ_PHP="$ISO/php-debug" \
  MICROBENCH_BASELINE="$ISO/bench/micro-baseline.json" bash "$ISO_GATE" --emit 2>&1)"
rc16=$?
after16="$(md5sum <"$ISO/bench/micro-baseline.json")"
if [[ "$rc16" != 2 ]]; then
  echo "  FAIL 16 --emit with no valid php must exit 2, got $rc16"
  echo "$out16" | sed 's/^/        /' | tail -3
  fails=$((fails + 1))
elif ! grep -q 'REFUSING to emit' <<<"$out16"; then
  echo "  FAIL 16 --emit refusal did not say why"
  fails=$((fails + 1))
elif [[ "$before16" != "$after16" ]]; then
  echo "  FAIL 16 --emit refused but still rewrote the baseline"
  fails=$((fails + 1))
else
  echo "  ok   16 --emit with no valid php refuses and leaves the baseline untouched"
fi

# 17-19. A BASELINE ratio is tracked data: a non-number is a SETUP ERROR (exit 2, like perf-gate), never a
# pass. awk compares a non-number AS A STRING, so `"abc"` as a WIN baseline read as a near-parity wobble
# and an owed `"abc"` as "carried, not laundered" — both rc 0 (panel 2026-09-28 round 3, safety R3-3).
# null / false / "" used to read as "not in the baseline" (jq's `// empty`). Strings reach the regex as
# tojson text (quoted), so they do not pin its anchors — the NEGATIVE numbers do (`-5` passes a regex
# without `^`, and a WIN baseline below 1.0 disables the flip check). The run is the clean one.
if [[ -n "$win_feat" ]]; then
  for v in '"abc"' null false '""' '"2x"' '"v2.071"' -5 -0.5; do
    jq --arg f "$win_feat" --argjson v "$v" '.features[$f].ratio = $v' "$BASELINE" >"$TMP/bad-win.json"
    MICROBENCH_BASELINE="$TMP/bad-win.json" check 2 "FAIL $win_feat: malformed baseline ratio" \
      "17 a WIN baseline ratio of $v is a setup error" "$TMP/clean.json"
  done
fi
if [[ -n "$owed_feat" ]]; then
  for v in '"abc"' null '"0.9x"' -0.5; do
    jq --arg f "$owed_feat" --argjson v "$v" '._owed[$f].ratio = $v' "$BASELINE" >"$TMP/bad-owed.json"
    MICROBENCH_BASELINE="$TMP/bad-owed.json" check 2 "FAIL $owed_feat: malformed baseline ratio" \
      "18 an OWED ratio of $v is a setup error" "$TMP/clean.json"
  done
fi
# 18b. A non-object ENTRY (`"feat": "abc"` instead of `{ratio: …}`) is malformed too, never "not in baseline".
if [[ -n "$win_feat" ]]; then
  jq --arg f "$win_feat" '.features[$f] = "abc"' "$BASELINE" >"$TMP/bad-entry.json"
  MICROBENCH_BASELINE="$TMP/bad-entry.json" check 2 "FAIL $win_feat: malformed baseline ratio" \
    "18b a non-object baseline entry is a setup error" "$TMP/clean.json"
fi
# 19. The malformed ratio is printed %q-quoted: raw control bytes never reach the terminal / model.
if [[ -n "$win_feat" ]]; then
  # U+009B (8-bit CSI): tojson escapes C0 controls but NOT C1, so only %q keeps it off the terminal.
  jq --arg f "$win_feat" '.features[$f].ratio = "\u009b31mX"' "$BASELINE" >"$TMP/esc.json"
  out19="$(MICROBENCH_BASELINE="$TMP/esc.json" MICROBENCH_GATE_JSON="$TMP/clean.json" bash "$GATE" 2>&1)"
  if [[ "$out19" == *$'\302\233'* ]]; then echo "  FAIL 19 a malformed ratio's control bytes were printed raw"; fails=$((fails + 1))
  else echo "  ok   19 a malformed ratio is printed %q-quoted"; fi
fi

# 20. A cloud session (DEC-597): the gate still MEASURES and judges there (the identity half is not noise; the leg,
#     scripts/microbench-leg.sh, turns its ratio verdicts into OWED entries), and it REFUSES to emit (D3: the baseline
#     is the PC's alone).
if [[ -n "$win_feat" ]]; then
  out20="$(CLAUDE_CODE_REMOTE=true MICROBENCH_GATE_JSON="$TMP/clean.json" bash "$GATE" 2>&1)"; rc20=$?
  if [[ $rc20 == 0 && "$out20" == *"PASS (ratchet"* ]]; then echo "  ok   20 a cloud session's gating run measures and judges (no skip)"
  else echo "  FAIL 20 cloud session: exit $rc20 ${out20:0:200}"; fails=$((fails + 1)); fi
  cp "$BASELINE" "$TMP/base20.json"
  out20b="$(CLAUDE_CODE_REMOTE=true MICROBENCH_BASELINE="$TMP/base20.json" MICROBENCH_GATE_JSON="$TMP/clean.json" bash "$GATE" --emit 2>&1)"; rc20b=$?
  if [[ $rc20b == 2 && "$out20b" == *"cloud session"* ]] && cmp -s "$BASELINE" "$TMP/base20.json"; then echo "  ok   20b a cloud session REFUSES to emit, baseline untouched"
  else echo "  FAIL 20b cloud emit: exit $rc20b ${out20b:0:200}"; fails=$((fails + 1)); fi
fi

# 21. The guards BEFORE measurement, through the real path (no JSON seam): a fake release php, a fake phg and a fake
#     harness (MICROBENCH_HARNESS) stand in for docker and the benches; MICROBENCH_LOADAVG fakes /proc/loadavg. Pins the
#     knobs scripts/microbench-leg.sh sets (DEC-597): MICROBENCH_MAX_LOAD lifts the load guard, MICROBENCH_IDENTITY_ONLY
#     measures through a php SOURCE MISMATCH (identity needs no baseline), and without them both still SKIP.
printf '#!/bin/sh\nexit 0\n' >"$TMP/fakephp"; printf '#!/bin/sh\nexit 0\n' >"$TMP/fakephg"
printf '#!/bin/sh\necho "called $*" >>"%s/harness.calls"\ncat "$HARNESS_JSON"\n' "$TMP" >"$TMP/harness"
chmod +x "$TMP/fakephp" "$TMP/fakephg" "$TMP/harness"
jq --arg p "$TMP/fakephp" '._baseline_php = $p' "$BASELINE" >"$TMP/base21.json"
printf '9.99 9.99 9.99 1/100 1\n' >"$TMP/load-high"; printf '0.10 0.10 0.10 1/100 1\n' >"$TMP/load-low"
jq --arg f "${win_feat:-x}" 'map(if .feature == $f then .identical = false else . end)' "$TMP/clean.json" >"$TMP/ident21.json"
g21() {   # $1 = baseline, $2 = loadavg file, $3 = harness json; extra env before the call
  : >"$TMP/harness.calls"
  out21="$(MICROBENCH_PHP_BIN="$TMP/fakephp" PHG_BIN="$TMP/fakephg" MICROBENCH_HARNESS="$TMP/harness" HARNESS_JSON="$3" \
    MICROBENCH_BASELINE="$1" MICROBENCH_LOADAVG="$2" MICROBENCH_SETTLE_SECS=0 bash "$GATE" 2>&1)"; rc21=$?
}
t21() { if eval "$2"; then echo "  ok   $1"; else echo "  FAIL $1: exit $rc21 ${out21:0:240}"; fails=$((fails + 1)); fi; }
g21 "$TMP/base21.json" "$TMP/load-low" "$TMP/clean.json"
t21 "21a quiet box, matching source: the harness runs and the gate PASSES" '[[ $rc21 == 0 && "$out21" == *"PASS (ratchet"* && -s "$TMP/harness.calls" ]]'
g21 "$TMP/base21.json" "$TMP/load-high" "$TMP/clean.json"
t21 "21b loaded box: SKIP, the harness never runs" '[[ $rc21 == 0 && "$out21" == *"too loaded"* && ! -s "$TMP/harness.calls" ]]'
MICROBENCH_MAX_LOAD=1000 g21 "$TMP/base21.json" "$TMP/load-high" "$TMP/clean.json"
t21 "21c loaded box with MICROBENCH_MAX_LOAD=1000 (the cloud leg): measures" '[[ $rc21 == 0 && "$out21" == *"PASS (ratchet"* && -s "$TMP/harness.calls" ]]'
g21 "$BASELINE" "$TMP/load-low" "$TMP/clean.json"
t21 "21d php source mismatch: SKIP, the harness never runs" '[[ $rc21 == 0 && "$out21" == *"SOURCE MISMATCH"* && ! -s "$TMP/harness.calls" ]]'
MICROBENCH_IDENTITY_ONLY=1 g21 "$BASELINE" "$TMP/load-low" "$TMP/ident21.json"
t21 "21e mismatch with MICROBENCH_IDENTITY_ONLY=1: measures, and an identity break BLOCKS" '[[ $rc21 == 1 && "$out21" == *"output-identity break"* && -s "$TMP/harness.calls" ]]'
# 21f/g. A cloud host without docker falls back to its own php, which may have no JIT. Identity needs none: with
#     MICROBENCH_IDENTITY_ONLY=1 the gate measures on it; without, it SKIPs as before. A failing docker shim, and a
#     release php that answers -m (bcmath, for toolchain.env) but fails the JIT probe.
mkdir -p "$TMP/nodock"; printf '#!/bin/sh\nexit 1\n' >"$TMP/nodock/docker"
printf '#!/bin/sh\ncase "$*" in *-m*) printf "Core\\nbcmath\\n";; *opcache*) exit 1;; esac\nexit 0\n' >"$TMP/nojitphp"
chmod +x "$TMP/nodock/docker" "$TMP/nojitphp"
g21f() { : >"$TMP/harness.calls"; out21="$(env -u PHORJ_PHP_SOURCE PATH="$TMP/nodock:$PATH" PHORJ_PHP="$TMP/nojitphp" PHG_BIN="$TMP/fakephg" \
  MICROBENCH_HARNESS="$TMP/harness" HARNESS_JSON="$TMP/ident21.json" MICROBENCH_LOADAVG="$TMP/load-low" bash "$GATE" 2>&1)"; rc21=$?; }
g21f
t21 "21f no docker, a php without JIT: SKIP, the harness never runs" '[[ $rc21 == 0 && "$out21" == *"no JIT"* && ! -s "$TMP/harness.calls" ]]'
MICROBENCH_IDENTITY_ONLY=1 g21f
t21 "21g ...with MICROBENCH_IDENTITY_ONLY=1: measures on it, and an identity break BLOCKS" '[[ $rc21 == 1 && "$out21" == *"output-identity break"* && -s "$TMP/harness.calls" ]]'
# 21h/i. MICROBENCH_ONLY measures only the named benches (the leg's confirming re-run of a RECOVERED reading), and an
#     emit refuses it: a partial run must never write the baseline.
MICROBENCH_ONLY="alpha beta" g21f; rc21h=$rc21
MICROBENCH_IDENTITY_ONLY=1 MICROBENCH_ONLY="alpha beta" g21f
t21 "21h MICROBENCH_ONLY passes its benches to the harness, and only those" 'grep -q "^called --json alpha beta$" "$TMP/harness.calls"'
: >"$TMP/harness.calls"; cp "$TMP/ident21.json" "$TMP/only-base.json"
out21="$(MICROBENCH_ONLY=alpha MICROBENCH_BASELINE="$TMP/only-base.json" MICROBENCH_PHP_BIN="$TMP/fakephp" PHG_BIN="$TMP/fakephg" \
  MICROBENCH_HARNESS="$TMP/harness" HARNESS_JSON="$TMP/ident21.json" MICROBENCH_LOADAVG="$TMP/load-low" MICROBENCH_SETTLE_SECS=0 \
  timeout 60 bash "$GATE" --emit 2>&1)"; rc21=$?
t21 "21i --emit with MICROBENCH_ONLY: REFUSED (exit 2), the harness never runs" '[[ $rc21 == 2 && "$out21" == *"MICROBENCH_ONLY"* && ! -s "$TMP/harness.calls" ]]'

# 22. A `<bench>_repeat` twin repeats a few operands (for maps the JIT keeps the result): it is a guard on that case
#     (losing half its ratio blocks, above 1.0 or below) and never counts in the score nor as a carried loss.
printf '{"_owed":{"beta":{"ratio":0.5}},"features":{"alpha":{"ratio":1.5},"alpha_repeat":{"ratio":50},"beta":{"ratio":0.5}}}\n' >"$TMP/rep-base.json"
rep() { printf '[{"feature":"alpha","ratio":1.5,"identical":true},{"feature":"alpha_repeat","ratio":%s,"identical":true},{"feature":"beta","ratio":0.5,"identical":true}]\n' "$1"; }
rep 50 >"$TMP/rep-ok.json"; rep 0.5 >"$TMP/rep-flip.json"; rep 24 >"$TMP/rep-half.json"; rep 26 >"$TMP/rep-near.json"
MICROBENCH_BASELINE="$TMP/rep-base.json" check 0 ' 1 WIN / 1 loss .*; 1 repeated-operand guard\(s\) not counted' "22 a _repeat twin is not counted in the score" "$TMP/rep-ok.json"
MICROBENCH_BASELINE="$TMP/rep-base.json" check 1 'FAIL alpha_repeat: the memory of repeated operands' "22b ...and losing its memory still blocks" "$TMP/rep-flip.json"
MICROBENCH_BASELINE="$TMP/rep-base.json" check 1 'FAIL alpha_repeat: the memory of repeated operands' "22d ...also while it still beats php" "$TMP/rep-half.json"
MICROBENCH_BASELINE="$TMP/rep-base.json" check 0 'guard alpha_repeat: ratio 50 -> 26' "22e ...but not within half of its baseline" "$TMP/rep-near.json"
# 22g/h/i. A twin that beat php may not start losing, though it keeps half its ratio; a confirming run judges it alike.
printf '{"_owed":{"beta":{"ratio":0.5}},"features":{"alpha":{"ratio":1.5},"alpha_repeat":{"ratio":1.142},"beta":{"ratio":0.5}}}\n' >"$TMP/rep-low.json"
rep 0.6 >"$TMP/rep-lost.json"; rep 0.97 >"$TMP/rep-wobble.json"
MICROBENCH_BASELINE="$TMP/rep-low.json" check 1 'FAIL alpha_repeat: the memory of repeated operands' "22g ...and a twin that beat php may not start losing" "$TMP/rep-lost.json"
MICROBENCH_BASELINE="$TMP/rep-low.json" check 0 'guard alpha_repeat: ratio 1.142 -> 0.97' "22h ...but for the noise near 1.0" "$TMP/rep-wobble.json"
out21="$(MICROBENCH_BASELINE="$TMP/rep-low.json" MICROBENCH_PHP_BIN="$TMP/fakephp" PHG_BIN="$TMP/fakephg" MICROBENCH_HARNESS="$TMP/harness" \
  HARNESS_JSON="$TMP/rep-lost.json" MICROBENCH_LOADAVG="$TMP/load-low" MICROBENCH_SETTLE_SECS=0 timeout 60 bash "$GATE" 2>&1)"; rc21=$?
t21 "22i ...and the confirming run blocks it too" '[[ $rc21 == 1 && "$out21" == *"re-measuring 1 suspect"* && "$out21" == *"FAIL alpha_repeat"*"confirmed at 0.6"* ]]'
rep 0.9 >"$TMP/rep-emit.json"; : >"$TMP/harness.calls"
MICROBENCH_BASELINE="$TMP/rep-new.json" MICROBENCH_PHP_BIN="$TMP/fakephp" PHG_BIN="$TMP/fakephg" MICROBENCH_HARNESS="$TMP/harness" \
  HARNESS_JSON="$TMP/rep-emit.json" MICROBENCH_LOADAVG="$TMP/load-low" MICROBENCH_SETTLE_SECS=0 timeout 60 bash "$GATE" --emit >"$TMP/rep-emit.out" 2>&1 || true
if [[ "$(jq -c '[(._owed | keys), (.features | keys)]' "$TMP/rep-new.json" 2>/dev/null)" == '[["beta"],["alpha","alpha_repeat","beta"]]' ]]; then echo "  ok   22f an emit never lists a twin as a carried loss"
else echo "  FAIL 22f an emit lists a twin as a carried loss: $(tail -2 "$TMP/rep-emit.out")"; fails=$((fails + 1)); fi
# 22c. The suffix may not hide a bench from the score: every twin has its counted bench beside it.
orphans="$(for f in "$ROOT"/bench/micro/*_repeat.phg; do b="${f%_repeat.phg}"; [[ -f "$b.phg" && -f "$b.php" && -f "${f%.phg}.php" ]] || basename "$f"; done)"
if [[ -z "$orphans" ]]; then echo "  ok   22c every _repeat bench has its counted bench"
else echo "  FAIL 22c no counted bench beside: $orphans"; fails=$((fails + 1)); fi

# 24. What the baseline holds must have been measured: a bench nobody ran is not a pass, and an emit records only a
#     whole, clean run. The harness of 24e/f leaves another load behind, as a run disturbed half-way does.
jq '.[1:]' "$TMP/clean.json" >"$TMP/less.json"; printf '[]\n' >"$TMP/none.json"
check 1 "FAIL $any_feat: in the baseline, but this run did not measure it" "24a a baseline bench that was not measured blocks" "$TMP/less.json"
check 1 'did not measure it' "24b ...and so does a run that measured nothing" "$TMP/none.json"
printf '#!/bin/sh\ncp "$LOAD_AFTER" "$MICROBENCH_LOADAVG"\ncat "$HARNESS_JSON"\n' >"$TMP/harness-load"; chmod +x "$TMP/harness-load"
emit24() {   # $1 = harness json, $2 = the load the run ends with
  cp "$TMP/load-low" "$TMP/load-now"; printf 'untouched\n' >"$TMP/emit24.json"
  out21="$(MICROBENCH_BASELINE="$TMP/emit24.json" MICROBENCH_PHP_BIN="$TMP/fakephp" PHG_BIN="$TMP/fakephg" MICROBENCH_HARNESS="$TMP/harness-load" \
    HARNESS_JSON="$1" LOAD_AFTER="$2" MICROBENCH_LOADAVG="$TMP/load-now" MICROBENCH_SETTLE_SECS=0 timeout 60 bash "$GATE" --emit 2>&1)"; rc21=$?
}
kept='"$(cat "$TMP/emit24.json")" == untouched'
printf '1.60 0.40 0.20 1/100 1\n' >"$TMP/load-own"
emit24 "$TMP/ident.json" "$TMP/load-low"
t21 "24c an emit refuses a bench whose outputs differ, and writes nothing" "[[ \$rc21 == 2 && \"\$out21\" == *\"REFUSING to emit\"*\"$any_feat\"* && $kept ]]"
emit24 "$TMP/none.json" "$TMP/load-low"
t21 "24d ...and an empty run" "[[ \$rc21 == 2 && \"\$out21\" == *\"REFUSING to emit\"* && $kept ]]"
emit24 "$TMP/clean.json" "$TMP/load-high"
t21 "24e ...and a run on a box that got busy meanwhile" "[[ \$rc21 == 2 && \"\$out21\" == *\"REFUSING to emit\"*\"9.99\"* && $kept ]]"
emit24 "$TMP/clean.json" "$TMP/load-own"
t21 "24f ...but not for the one core the run itself keeps busy" '[[ $rc21 == 0 && "$(jq ".features | length" "$TMP/emit24.json")" -gt 10 ]]'
# 24h. The tag of the php image moves: another build than the baseline's is said, for the ratios may move with it.
printf '#!/bin/sh\necho "PHP 8.6.9 (cli)"\n' >"$TMP/fakephp9"; chmod +x "$TMP/fakephp9"
jq --arg p "$TMP/fakephp9" '._baseline_php = $p | ._baseline_php_build = "PHP 8.6.1 (cli)"' "$BASELINE" >"$TMP/base24.json"
out21="$(MICROBENCH_BASELINE="$TMP/base24.json" MICROBENCH_PHP_BIN="$TMP/fakephp9" PHG_BIN="$TMP/fakephg" MICROBENCH_HARNESS="$TMP/harness" \
  HARNESS_JSON="$TMP/clean.json" MICROBENCH_LOADAVG="$TMP/load-low" MICROBENCH_SETTLE_SECS=0 timeout 60 bash "$GATE" 2>&1)"; rc21=$?
t21 "24h another php build than the baseline's is reported" '[[ $rc21 == 0 && "$out21" == *"PHP 8.6.1 (cli)"*"PHP 8.6.9 (cli)"* ]]'
# 24g. A bench that lost its other half is an error of the harness, not a bench less.
mkdir -p "$TMP/half/scripts" "$TMP/half/bench/micro" "$TMP/half/docker"
cp "$ROOT/scripts/microbench.sh" "$TMP/half/scripts/"; cp "$ROOT/docker/Dockerfile" "$TMP/half/docker/"
touch "$TMP/half/bench/micro/pair.phg" "$TMP/half/bench/micro/pair.php" "$TMP/half/bench/micro/alone.phg"
out21="$(MICROBENCH_PHP_BIN="$TMP/fakephp" PHG_BIN="$TMP/fakephg" timeout 60 bash "$TMP/half/scripts/microbench.sh" --json 2>&1)"; rc21=$?
t21 "24g a .phg without its .php stops the harness" '[[ $rc21 == 2 && "$out21" == *"alone"* ]]'

# 24i-k. An emit replaces the baseline whole or not at all, and a baseline with no benches in it judges nothing.
mkdir -p "$TMP/jqfail"; printf '#!/bin/sh\ncase "$*" in *_owed_comment*) exit 5;; esac\nexec "%s" "$@"\n' "$(command -v jq)" >"$TMP/jqfail/jq"; chmod +x "$TMP/jqfail/jq"
PATH="$TMP/jqfail:$PATH" emit24 "$TMP/clean.json" "$TMP/load-low"
t21 "24i an emit that dies while writing leaves the old baseline, and no half file" "[[ \$rc21 != 0 && $kept && -z \"\$(ls \"$TMP\" | grep '^emit24.json.')\" ]]"
: >"$TMP/empty24.json"; printf '{}\n' >"$TMP/hollow24.json"; printf '{"features":{}}\n' >"$TMP/none24.json"
for b24 in empty hollow none; do
  MICROBENCH_BASELINE="$TMP/$b24"24.json check 2 'malformed baseline' "24j a baseline without benches ($b24) is a setup error" "$TMP/clean.json"
done
# 24k. The confirming re-run compares outputs too: a good ratio over differing outputs is no pass.
printf '#!/bin/sh\n[ -e "%s/ran24" ] && f="$SECOND_JSON" || f="$HARNESS_JSON"\n: >"%s/ran24"\ncat "$f"\n' "$TMP" "$TMP" >"$TMP/harness-two"; chmod +x "$TMP/harness-two"
jq --arg f "$win_feat" 'map(select(.feature == $f) | .identical = false)' "$TMP/clean.json" >"$TMP/second24.json"
out21="$(MICROBENCH_BASELINE="$TMP/base21.json" MICROBENCH_PHP_BIN="$TMP/fakephp" PHG_BIN="$TMP/fakephg" MICROBENCH_HARNESS="$TMP/harness-two" \
  HARNESS_JSON="$TMP/flip.json" SECOND_JSON="$TMP/second24.json" MICROBENCH_LOADAVG="$TMP/load-low" MICROBENCH_SETTLE_SECS=0 timeout 60 bash "$GATE" 2>&1)"; rc21=$?
t21 "24k outputs that differ in the confirming run block" '[[ $rc21 == 1 && "$out21" == *"FAIL $win_feat: output-identity break"* ]]'
# 24l. Every round compares outputs, not the last one alone: phg says b, a, a here and php always a.
mkdir -p "$TMP/turn/scripts" "$TMP/turn/bench/micro" "$TMP/turn/docker"; : >"$TMP/turn/n"
cp "$ROOT/scripts/microbench.sh" "$TMP/turn/scripts/"; cp "$ROOT/docker/Dockerfile" "$TMP/turn/docker/"
touch "$TMP/turn/bench/micro/pair.phg" "$TMP/turn/bench/micro/pair.php"
printf '#!/bin/sh\necho x >>"%s/turn/n"\n[ "$(wc -l <"%s/turn/n")" -eq 1 ] && s=b || s=a\nprintf "pair\\t100\\t$s\\n"\n' "$TMP" "$TMP" >"$TMP/turnphg"
printf '#!/bin/sh\nprintf "pair\\t100\\ta\\n"\n' >"$TMP/turnphp"; chmod +x "$TMP/turnphg" "$TMP/turnphp"
out21="$(MICROBENCH_PHP_BIN="$TMP/turnphp" PHG_BIN="$TMP/turnphg" MICROBENCH_RUNS=3 timeout 60 bash "$TMP/turn/scripts/microbench.sh" --json 2>&1)"; rc21=$?
t21 "24l outputs that differ in one round only are not identical" '[[ $rc21 == 0 && "$out21" == *"\"identical\":false"* ]]'
# 24m. ...and the note on another php build (24h) is printed for a docker comparator too.
mkdir -p "$TMP/verdock"; printf '#!/bin/sh\ncase "$*" in *"php -v"*) echo "PHP 8.6.9 (cli)";; esac\nexit 0\n' >"$TMP/verdock/docker"; chmod +x "$TMP/verdock/docker"
jq '._baseline_php = "docker php:9.9-cli" | ._baseline_php_build = "PHP 8.6.1 (cli)"' "$BASELINE" >"$TMP/dockbase.json"
out21="$(env -u MICROBENCH_PHP_BIN -u PHORJ_PHP_SOURCE PATH="$TMP/verdock:$PATH" MICROBENCH_PHP_IMAGE=php:9.9-cli MICROBENCH_BASELINE="$TMP/dockbase.json" \
  PHG_BIN="$TMP/fakephg" MICROBENCH_HARNESS="$TMP/harness" HARNESS_JSON="$TMP/clean.json" MICROBENCH_LOADAVG="$TMP/load-low" MICROBENCH_SETTLE_SECS=0 timeout 60 bash "$GATE" 2>&1)"; rc21=$?
t21 "24m another php build is reported in docker mode too" '[[ $rc21 == 0 && "$out21" == *"PHP 8.6.1 (cli)"*"PHP 8.6.9 (cli)"* ]]'

# 23. Outside the toolchain image the default comparator is docker/Dockerfile's PHP_MINOR, never a literal: a stale one
#     made the gate skip on a source mismatch and its printed remedy (--emit) would have recorded the old php again.
mkdir -p "$TMP/okdock"; printf '#!/bin/sh\nexit 0\n' >"$TMP/okdock/docker"; chmod +x "$TMP/okdock/docker"
out23="$(env -u MICROBENCH_PHP_BIN -u MICROBENCH_PHP_IMAGE -u PHORJ_PHP_SOURCE PATH="$TMP/okdock:$PATH" \
  MICROBENCH_BASELINE="$ISO/bench/micro-baseline.json" bash "$ISO_GATE" 2>&1)"
if grep -qF 'would measure on:    docker php:9.9-cli' <<<"$out23"; then echo "  ok   23 the default php image follows docker/Dockerfile"
else echo "  FAIL 23 the default php image does not follow docker/Dockerfile"; echo "$out23" | sed 's/^/        /' | tail -5; fails=$((fails + 1)); fi

if [[ "$fails" -gt 0 ]]; then
  echo "test-microbench-gate: FAIL — $fails case(s)" >&2
  exit 1
fi
echo "test-microbench-gate: OK"
