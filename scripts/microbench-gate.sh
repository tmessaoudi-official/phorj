#!/usr/bin/env bash
# microbench-gate.sh — the G-8 mandate RATCHET gate (pre-push lane, docker).
#
# Consumes `microbench.sh --json` (per-feature phorj-VM vs release-PHP+JIT) and gates against
# bench/micro-baseline.json. It BLOCKS a push on these ROBUST, load-insensitive signals (and on an OWED
# loss DEEPENING, and — exit 2, a setup error — on a malformed baseline ratio):
#   - OUTPUT-IDENTITY break (identical == false — VM and release-php disagree; a correctness bug, and
#     bench micros are NOT in the differential, so this is their only parity check).
#   - WIN->LOSS FLIP: a feature whose baseline ratio (php_ns/vm_ns) was a WIN (>= 1 — the VM beat php)
#     now LOSES (< 1). This IS the G-8 ratchet: once the VM beats release-php+JIT on a feature, it must
#     keep beating it. (The ratchet is ARMED: bench/micro-baseline.json records real WINs — e.g. floatarith ~4.2, closurecall ~2.1 — that a flip would block.)
#   - A GUARD that lost its speed: a `<bench>_repeat` twin below half of its own baseline, or one that beat php and now
#     loses (twin_lost). It is never scored.
#
# Per-feature ratio deltas are REPORTED, NOT blocked on: absolute microbench ns/ratio is too noisy to
# gate on a shared dev machine — empirically 3-4x swings at load average ~7, with NO code change. The
# robust VM-perf-regression gate is scripts/perf-gate.sh (same-process tree÷VM ratio: both backends
# share the CPU so load cancels — load-immune, unlike native-VM-vs-docker-php here). The two gates are
# complementary: perf-gate = "the VM didn't slow down"; this = "we didn't lose a feature we'd won" + parity.
#
# Usage:  microbench-gate.sh           gate the current tree (exit 1 on a regression, 2 on a malformed baseline)
#         microbench-gate.sh --emit    (re)write bench/micro-baseline.json from a fresh best-of-K run
# Env:    MICROBENCH_GATE_JSON=<file>  use that microbench-JSON instead of running the harness
#                                      (docker-free, deterministic — for tests); microbench.sh's own
#                                      (PHG_BIN, MICROBENCH_RUNS, MICROBENCH_PHP_IMAGE) otherwise.
#         MICROBENCH_LOADAVG, MICROBENCH_HARNESS (test seams); MICROBENCH_MAX_LOAD, MICROBENCH_SETTLE_SECS and
#         MICROBENCH_IDENTITY_ONLY=1 (measure through a php source mismatch) are what scripts/microbench-leg.sh sets, and
#         MICROBENCH_ONLY="<bench> …" (its confirming re-run of a RECOVERED reading; an emit refuses it).
# Requires docker + the release binary (unless the JSON seam is set). Either absent => SKIP with a
# warning (a push is never wedged by missing infra). Exit 0 pass/skip, 1 regression, 2 setup error
# (including a malformed baseline ratio — behaviour suite: scripts/test-microbench-gate.sh).
set -eEuo pipefail
export LC_ALL=C
# A baseline ratio is DATA from a tracked file and only ever reaches awk, where a non-number compares
# AS A STRING: `"abc"` as a WIN baseline read as a near-parity wobble and an owed `"abc"` as "carried,
# not laundered" — both rc 0 (panel 2026-09-28 round 3, safety R3-3). malformed_ratio prints the first
# non-empty argument that is not a plain decimal (explicit digit list; jq may print an exponent) and
# succeeds; with none it fails. An empty argument means "not in the baseline" and is not malformed.
# RATIO_OF: an absent entry prints nothing ("not in the baseline"); a PRESENT entry prints its ratio when
# that is a number, else the ratio as JSON text — so null / false / "" / a missing key are malformed,
# not "absent" (round 4: `.ratio // empty` let them through as a new or carried feature, rc 0).
RATIO_OF='.[$t][$f] // empty | if type == "object" and (.ratio | type) == "number" then .ratio elif type == "object" then (.ratio | tojson) else tojson end'
malformed_ratio() {
  local v
  for v in "$@"; do
    [[ -z "$v" || "$v" =~ ^[0123456789]+(\.[0123456789]+)?([eE][-+]?[0123456789]+)?$ ]] || { printf '%s' "$v"; return 0; }
  done
  return 1
}

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BASELINE="${MICROBENCH_BASELINE:-$ROOT/bench/micro-baseline.json}"
# The php image a run outside the toolchain image measures against: the oracle's minor, never a literal that goes stale.
PHP_IMAGE="${MICROBENCH_PHP_IMAGE:-php:$(sed -n 's/^ARG PHP_MINOR=//p' "$ROOT/docker/Dockerfile")-cli}"
EMIT=0
[[ "${1:-}" == "--emit" ]] && EMIT=1

# A WIN->LOSS "flip" blocks only when the new ratio drops below this band. A parity baseline (~1.0 —
# floatmul/floatloop) wobbling within [FLIP_EPSILON, 1.0) is box noise on this shared machine (±3-5%
# php-side swings with no code change), not a regression — MASTER-PLAN §0 gate-infra ruling, option (a),
# 2026-07-13. A genuine loss (new ratio < FLIP_EPSILON) still fails. Override via MICROBENCH_FLIP_EPSILON.
FLIP_EPSILON="${MICROBENCH_FLIP_EPSILON:-0.95}"

# An OWED loss may not silently DEEPEN. `--emit` records every feature that loses at emit time into
# `_owed` (derived, never hand-maintained — see the emit block), and this is the band within which an
# owed ratio may drift before the gate blocks. Generous on purpose: these are absolute native-vs-php
# ratios on a shared box, so a tight band would wedge pushes on noise. A 25% deepening is not noise.
OWED_EPSILON="${MICROBENCH_OWED_EPSILON:-0.75}"

# A WIN->LOSS flip must also be a meaningful drop RELATIVE to the feature's own baseline. See the
# comment at the flip check: an absolute band alone cannot tell a near-parity wobble from a regression.
RELATIVE_DROP="${MICROBENCH_RELATIVE_DROP:-0.85}"

# A `<bench>_repeat` twin repeats a few operands. For maps the JIT keeps the result, which multiplies the ratio, so a
# twin is read against its own baseline: below this share of it, the memory is gone. (Sets keep nothing since
# 2026-12-28 and texts since 2026-12-29; their twins are ordinary guards.) One that beat php may not start losing either.
TWIN_KEEP="${MICROBENCH_TWIN_KEEP:-0.5}"

# twin_lost <baseline ratio> <ratio now>
twin_lost() {
  awk -v b="$1" -v r="$2" -v k="$TWIN_KEEP" -v eps="$FLIP_EPSILON" -v rel="$RELATIVE_DROP" \
    'BEGIN{ lim = (b*rel < eps) ? b*rel : eps; exit (r < b*k || (b>=1.0 && r<lim))?0:1 }'
}

# Annotate `[noisy]` when the VM leg's slowest sample exceeds its fastest by this much. Changes NO
# verdict — information only, and free (the harness already takes the K samples). phorj's short
# high-IPC loops carry a 25-40% per-iteration variance here, so best-of-K lands ABOVE the true minimum
# and the ratio reads PESSIMISTIC; 15% sits above php's observed 2-5%. Full rationale: DEC-430/430.1.
#
# ⚠ ONE-WAY EVIDENCE. Over K=3 the spread is a DETECTOR, not a measurement — three draws miss tails
# (`listcontains` read +1% then +59% minutes apart). A marker means "distrust this row"; its ABSENCE
# means only "these three agreed", never "solid". Reading it as a certificate is worse than no marker.
NOISE_PCT="${MICROBENCH_NOISE_PCT:-15}"

# Flags for the one-shot "does this php actually JIT?" probe (the local-baseline gate below).
JIT_PROBE="-dopcache.enable_cli=1 -dopcache.jit_buffer_size=8M -dopcache.jit=tracing"

# BUILD-TYPE PROBES (DEC-516). Both read the CONSTANT, never `php -v` text — this box's oracle
# reports `jit=tracing` quite happily while being `ZTS DEBUG GCOV`, so the JIT probe above cannot
# disqualify it and a `-v` grep would depend on the banner's wording.
#
# Both FAIL CLOSED: a php that cannot answer the probe (broken, wrong arch, not php at all) is
# treated as unusable rather than assumed fine. A baseline source is exactly where an optimistic
# default is expensive — it is compared against for months.
_php_not_debug() { "$1" -r 'exit(PHP_DEBUG ? 1 : 0);' >/dev/null 2>&1; } # 0 = release build
_php_is_zts() { ! "$1" -r 'exit(PHP_ZTS ? 1 : 0);' >/dev/null 2>&1; }    # 0 = thread-safe build

# The php this run WOULD measure against, in the same spelling the baseline records. Single-sourced
# here so the emit's provenance field and the source-consistency check below cannot drift apart —
# they used to be two independent copies of the same default string.
# In the toolchain image (docker/Dockerfile) PHORJ_PHP IS the official php image's binary, and the image says which
# one (PHORJ_PHP_SOURCE, e.g. `docker php:8.5-cli`); measured on it, a run is that comparator, since the benches time
# themselves with hrtime() inside php. The label covers that one binary only, never another php in the same variable.
_run_php_source() {
  if [[ -n "${PHORJ_PHP_SOURCE:-}" && -n "${MICROBENCH_PHP_BIN:-}" && "$MICROBENCH_PHP_BIN" == "${PHORJ_PHP:-}" ]]; then
    printf '%s' "$PHORJ_PHP_SOURCE"
  else
    printf '%s' "${MICROBENCH_PHP_BIN:-docker $PHP_IMAGE}"
  fi
}
RUN_PHP_SOURCE="$(_run_php_source)"

command -v jq >/dev/null 2>&1 || {
  echo "microbench-gate: jq is required" >&2
  exit 2
}

# A claude.ai cloud session never emits: on its shared VM two runs flipped two different benches (floatmul 1.185 ->
# 0.867, then mapinsert 1.139 -> 0.855), so the baseline is measured on the PC alone (D3). Its gating runs measure
# as usual; scripts/microbench-leg.sh reports their ratio verdicts OWED (DEC-597). A partial run never writes it either.
[[ "$EMIT" == 1 && -n "${MICROBENCH_ONLY:-}" ]] && { echo "microbench-gate: REFUSING to emit with MICROBENCH_ONLY set (a partial run)." >&2; exit 2; }
if [[ "${CLAUDE_CODE_REMOTE:-}" == true && "$EMIT" == 1 ]]; then
  echo "microbench-gate: REFUSING to emit in a cloud session (shared VM): the baseline is emitted on the PC only (D3)." >&2
  exit 2
fi

# Acquire the measurement JSON: the testing seam bypasses docker/binary/harness entirely.
if [[ -n "${MICROBENCH_GATE_JSON:-}" ]]; then
  [[ -f "$MICROBENCH_GATE_JSON" ]] || {
    echo "microbench-gate: MICROBENCH_GATE_JSON=$MICROBENCH_GATE_JSON not found" >&2
    exit 2
  }
  json="$(cat "$MICROBENCH_GATE_JSON")"
else
  # PHP SOURCE, resolved in order: an explicit MICROBENCH_PHP_BIN, then docker, then the stack's
  # oracle php. Docker stays the cross-box reference, but its absence used to mean the ratchet simply
  # never ran — and in this container it is always unusable, so the gate was dark on every push for
  # weeks (DEC-423).
  #
  # An EXPLICIT MICROBENCH_PHP_BIN is REFUSED when it names a debug build, and the refusal is HARD
  # (exit 2) precisely because the operator chose it: nobody stumbles into this variable. A debug php
  # runs several times slower than a release one, so every phorj ratio measured against it is
  # INFLATED — the DEC-507 disqualifier, and the one that flatters us. ZTS only warns (DEC-516): the
  # comparator of record is NTS, but thread-safety shifts php's profile without invalidating the
  # build the way `PHP_DEBUG` does, and refusing it would be a wider rule than was ruled.
  if [[ -n "${MICROBENCH_PHP_BIN:-}" ]]; then
    if ! _php_not_debug "$MICROBENCH_PHP_BIN"; then
      echo "microbench-gate: REFUSING — MICROBENCH_PHP_BIN=$MICROBENCH_PHP_BIN is a DEBUG build (or" >&2
      echo "  did not answer the PHP_DEBUG probe). DEC-507 disqualifies a debug php for any perf" >&2
      echo "  claim: it runs several times slower, so every ratio measured against it is INFLATED in" >&2
      echo "  phorj's favour. Point it at a release build, or unset it to use dockerised php." >&2
      exit 2
    fi
    if _php_is_zts "$MICROBENCH_PHP_BIN"; then
      echo "microbench-gate: warning — $MICROBENCH_PHP_BIN is a ZTS build; the DEC-507 comparator is" >&2
      echo "  NTS. Measuring anyway: DEC-516 ruled DEBUG a refusal and ZTS a warning." >&2
    fi
  fi
  # ⚠ "Docker is usable" means the DAEMON answers, not that the client is installed. The dev container
  # ships the binary with no daemon behind it, so a `command -v docker` test passes and the run then
  # dies on connect. The first arming attempt got this wrong in exactly that way — the fallback was
  # gated on the binary being ABSENT, so it never fired here and the very next push still printed
  # "docker daemon unreachable — SKIP". Both conditions are folded into one probe below.
  if [[ -z "${MICROBENCH_PHP_BIN:-}" ]] && ! docker version >/dev/null 2>&1; then
    # shellcheck source=/dev/null
    [[ -f "$ROOT/scripts/toolchain.env" ]] && source "$ROOT/scripts/toolchain.env"
    # PROBE the JIT, never assume it: a php without opcache, or with JIT off, is not a valid G-8
    # baseline and silently using one would understate every loss (the mb_strlen lesson, DEC-423).
    # A local php qualifies only if it JITs AND is not a debug build. The second half is DEC-516:
    # until it existed, this branch accepted the box's `ZTS DEBUG GCOV` oracle — it passes the JIT
    # probe — so a day docker went down would have silently inflated every ratio, with the fallback
    # banner as the only trace. That was latent, never live (the banner appears in no push log).
    # MICROBENCH_IDENTITY_ONLY=1 (a cloud run, DEC-597) waives the JIT: identity needs none, and its ratios are OWED.
    if [[ -n "${PHORJ_PHP:-}" && -x "${PHORJ_PHP:-}" ]] && _php_not_debug "$PHORJ_PHP" && { "$PHORJ_PHP" $JIT_PROBE -r \
      'exit((opcache_get_status(false)["jit"]["on"] ?? false) ? 0 : 1);' >/dev/null 2>&1 || [[ "${MICROBENCH_IDENTITY_ONLY:-}" == 1 ]]; }; then
      export MICROBENCH_PHP_BIN="$PHORJ_PHP"
      echo "microbench-gate: docker unusable — using the local release php ($PHORJ_PHP; JIT-probed unless MICROBENCH_IDENTITY_ONLY)" >&2
      if _php_is_zts "$PHORJ_PHP"; then
        echo "microbench-gate: warning — that php is a ZTS build; the DEC-507 comparator is NTS." >&2
      fi
    else
      # SKIP, do not refuse. Docker being down is infra, and the operator did not choose this php —
      # the fallback did. A push is never wedged by missing infra (contrast the explicit-bin refusal
      # above, which IS a deliberate choice). The verdict is still recorded, never silent.
      echo "microbench-gate: docker unusable and the local php is a DEBUG build or has no JIT — SKIP" >&2
      echo "  the G-8 gate (infra, not a regression). This box's oracle reports jit=tracing while" >&2
      echo "  being ZTS DEBUG GCOV, so JIT alone is not the test (DEC-507/DEC-516). The verdict is" >&2
      echo "  OWED: re-run where docker or a release php+JIT is reachable before making any perf" >&2
      echo "  claim (DEC-365 no-hidden-loss)." >&2
      if [[ "$EMIT" == 1 ]]; then
        echo "microbench-gate: REFUSING to emit with no valid php source — exit 2, not 0, because an" >&2
        echo "  emit that exits 0 having written nothing reads as success and silently leaves the" >&2
        echo "  old baseline standing (the same reasoning as the load-guard emit refusal below)." >&2
        exit 2
      fi
      exit 0
    fi
  fi
  # Re-read: the fallback above may have just set MICROBENCH_PHP_BIN.
  RUN_PHP_SOURCE="$(_run_php_source)"

  # SOURCE CONSISTENCY (DEC-516) — the defect that was actually LIVE, not latent. The baseline
  # records the php it was measured on; comparing a run against a baseline recorded on a DIFFERENT
  # source is the cross-source mix DEC-423.1 itself called non-interchangeable when it chose that
  # baseline. It ran on every push for weeks: `_baseline_php` named a phpbrew `php-8.5.8` that no
  # longer exists on this box, while every run since measured on dockerised php. Nothing compared
  # the two, so nothing said anything — and the recoveries it reported were recoveries ACROSS the
  # mismatch. Rule 14: this check is the fix for the class, the re-emit only fixes the instance.
  #
  # UNMEASURABLE, not a regression: SKIP with an OWED verdict (DEC-365), never block, never a silent
  # pass. `--emit` is exempt — rewriting `_baseline_php` is precisely what resolves a mismatch.
  if [[ "$EMIT" == 0 && -f "$BASELINE" ]]; then
    _base_php="$(jq -r '._baseline_php // empty' "$BASELINE")"
    if [[ -n "$_base_php" && "$_base_php" != "$RUN_PHP_SOURCE" ]]; then
      echo "microbench-gate: SKIP the G-8 ratchet — php SOURCE MISMATCH (DEC-516)." >&2
      echo "  the baseline was recorded on: $_base_php" >&2
      echo "  this run would measure on:    $RUN_PHP_SOURCE" >&2
      echo "  Ratios from two different php builds are not comparable (DEC-423.1), so every verdict" >&2
      echo "  here — flip, recovery, owed-deepening — would be an artefact of the comparator rather" >&2
      echo "  than of phorj. The verdict is OWED. Re-emit on the intended source to resolve it:" >&2
      echo "    bash scripts/microbench-gate.sh --emit" >&2
      # DEC-597: output identity needs no baseline (this run's VM against this run's php), so a cloud run
      # (scripts/microbench-leg.sh sets the knob) measures anyway; the leg reports every ratio verdict OWED.
      [[ "${MICROBENCH_IDENTITY_ONLY:-}" == 1 ]] || exit 0
      echo "microbench-gate: MICROBENCH_IDENTITY_ONLY=1 — measuring for output identity; ratio verdicts are not comparable" >&2
    fi
  fi
  BIN="${PHG_BIN:-$ROOT/target/release/phg}"
  if [[ ! -x "$BIN" ]]; then
    echo "microbench-gate: release binary $BIN absent — SKIP (run: cargo build --release; infra, not a regression)" >&2
    exit 0
  fi
  # Load guard: this gate compares native-VM vs docker-php ABSOLUTE ratios, which swing 3-4x on this
  # shared box under load (the pinned core is not isolated via isolcpus). Blocking a push on a sample
  # taken under load yields FALSE WIN->LOSS flips — verified 2026-07-13: the collection micros read
  # 1.1-1.7 (WIN) at load <2 but 0.2-0.5 (LOSS) at load ~7, with NO code change. The load-IMMUNE
  # VM-regression gate is perf-gate.sh (same-process tree/VM ratio); THIS ratchet needs a quiet box
  # (MASTER-PLAN §0: "MUST re-run microbench-gate on a QUIET box"). So SKIP (never block) when the
  # 1-min load exceeds MICROBENCH_MAX_LOAD — a push is never wedged by an unmeasurable-under-load box.
  # EMIT is held to a STRICTER bar than gating, and DEC-431.1 is why. 2.5 permits a box that is
  # measurably not quiet: at load 2.50 the run flagged 12 features as noisy where a quiet box flags 5,
  # and the baseline emitted under that bar recorded `mapinsert` at 1.012 (a WIN) when its true value
  # re-measures at 0.80-0.85 on a quiet box — five runs, spreads as tight as 1%/4%, with phorj's own leg
  # verified UNCHANGED against a pre-DEC-428 binary. That fiction then BLOCKED a push as a WIN->LOSS
  # flip. A bad gating sample costs one skipped run; a bad EMIT poisons every future comparison until
  # someone re-emits, so it gets the tighter threshold. Override with MICROBENCH_EMIT_MAX_LOAD.
  if [[ "$EMIT" == 1 ]]; then
    _maxload="${MICROBENCH_EMIT_MAX_LOAD:-0.7}"
  else
    _maxload="${MICROBENCH_MAX_LOAD:-2.5}"
  fi
  # SETTLE, then skip. The load guard is right — measuring absolute native-vs-php ratios on a loaded
  # box manufactures false flips — but in the pre-push lane the load is caused by the lane ITSELF: the
  # full test suite, two clippy passes and a release build run immediately before this. So the guard
  # tripped essentially every time (measured 2.78 right after `cargo build --release`), and a gate that
  # always skips is the same disease as a gate that never runs, one layer down.
  #
  # The load is TRANSIENT — those processes have already exited and the 1-minute average is just
  # decaying — so wait for it rather than giving up on it. Bounded (default 90 s, polled every 5 s):
  # if it settles we measure, if it does not we skip exactly as before. This is not a retry loop around
  # a flaky operation; it is waiting for a known, self-inflicted, self-clearing condition.
  _settle="${MICROBENCH_SETTLE_SECS:-90}"
  _waited=0
  _load1="$(cut -d' ' -f1 "${MICROBENCH_LOADAVG:-/proc/loadavg}" 2>/dev/null || echo 0)"
  while awk -v l="$_load1" -v m="$_maxload" 'BEGIN{exit (l>m)?0:1}' && [[ "$_waited" -lt "$_settle" ]]; do
    [[ "$_waited" == 0 ]] && echo "microbench-gate: 1-min load $_load1 > $_maxload (the pre-push lane's own build) — waiting up to ${_settle}s for it to settle" >&2
    sleep 5
    _waited=$((_waited + 5))
    _load1="$(cut -d' ' -f1 "${MICROBENCH_LOADAVG:-/proc/loadavg}" 2>/dev/null || echo 0)"
  done
  if awk -v l="$_load1" -v m="$_maxload" 'BEGIN{exit (l>m)?0:1}'; then
    if [[ "$EMIT" == 1 ]]; then
      # REFUSE, do not skip. Skipping an emit exits 0 having written nothing, which reads as success and
      # leaves the old baseline in place — the silent-no-op class this project keeps getting bitten by.
      echo "microbench-gate: REFUSING to emit — 1-min load $_load1 still > $_maxload after ${_settle}s." >&2
      echo "  A baseline recorded on a loaded box becomes a fiction every later run is compared against" >&2
      echo "  (DEC-431.1: mapinsert was recorded as a 1.012 WIN and is really 0.80-0.85). Wait for the" >&2
      echo "  box to go quiet and re-run, or set MICROBENCH_EMIT_MAX_LOAD deliberately." >&2
      exit 2
    fi
    echo "microbench-gate: 1-min load $_load1 still > $_maxload after ${_settle}s — SKIP the G-8 ratchet (box too loaded to measure absolute VM-vs-php ratios reliably; perf-gate.sh still gates VM regressions). Not a regression; the verdict is OWED." >&2
    exit 0
  fi
  [[ "$_waited" -gt 0 ]] && echo "microbench-gate: load settled to $_load1 after ${_waited}s — measuring" >&2
  read -ra _only <<<"${MICROBENCH_ONLY:-}"   # bench names are [a-z0-9_]: no quoting to lose
  json="$(bash "${MICROBENCH_HARNESS:-$ROOT/scripts/microbench.sh}" --json "${_only[@]}")" || {
    echo "microbench-gate: harness run failed" >&2
    exit 2
  }
fi

# The first line of the comparator's `php -v`; empty when it does not answer.
php_build() {
  if [[ -n "${MICROBENCH_PHP_BIN:-}" ]]; then
    "$MICROBENCH_PHP_BIN" -v 2>/dev/null | head -1 || true
  else
    docker run --rm "$PHP_IMAGE" php -v 2>/dev/null | head -1 || true
  fi
}

if [[ "$EMIT" == 1 ]]; then
  # What is written here is what every later run is judged by, so only a whole and clean run is.
  refuse() { echo "microbench-gate: REFUSING to emit — $1" >&2; exit 2; }
  [[ "$(jq 'length' <<<"$json")" -gt 0 ]] || refuse "the run measured nothing."
  _differ="$(jq -r '[.[] | select(.identical != true) | .feature] | join(" ")' <<<"$json")"
  [[ -z "$_differ" ]] || refuse "the outputs of VM and PHP differ (a correctness bug, not a timing): $_differ"
  # The box was quiet before the run; it must still be after it. The run itself keeps one core busy.
  if [[ -z "${MICROBENCH_GATE_JSON:-}" ]]; then
    _load1="$(cut -d' ' -f1 "${MICROBENCH_LOADAVG:-/proc/loadavg}" 2>/dev/null || echo 0)"
    if awk -v l="$_load1" -v m="$_maxload" 'BEGIN{exit (l>m+1.2)?0:1}'; then
      refuse "the box got busy during the run: 1-min load $_load1, more than $_maxload and the run's own core."
    fi
  fi
  # PROVENANCE (DEC-516). `_baseline_php` alone could not be re-derived months later: "php:8.5-cli"
  # is a MOVING tag, and a phpbrew path can name a build that has since been deleted — which is
  # exactly what happened (`php-8.5.8` is gone from this box, so the baseline it recorded is now
  # unreproducible). Record the build banner and, for docker, the image digest: those pin it.
  _baseline_build="$(php_build)"
  _baseline_digest=""
  if [[ -z "${MICROBENCH_PHP_BIN:-}" ]]; then
    _img="$PHP_IMAGE"
    # A locally-built image has no RepoDigests at all, so the field is legitimately empty there —
    # this is "not applicable", not a swallowed failure.
    if _d="$(docker image inspect "$_img" --format '{{index .RepoDigests 0}}' 2>/dev/null)"; then
      _baseline_digest="$_d"
    fi
  fi
  # `_owed` is DERIVED, never hand-maintained: every feature losing at emit time is recorded here with
  # the ratio it lost by. That is what stops `--emit` from laundering a loss (DEC-365 no-hidden-loss,
  # and the developer ruling of 2026-08-01 that the 9 known losses be frozen as OWED rather than
  # written in as the new normal). The gate then reports every owed feature on EVERY run and BLOCKS if
  # one deepens — so a loss can be carried, but never quietly, and never further.
  jq --arg php "$RUN_PHP_SOURCE" --arg build "$_baseline_build" --arg digest "$_baseline_digest" '{
    "_comment": "G-8 mandate ratchet baseline (scripts/microbench-gate.sh). Per-feature php/vm ratio + output-identity vs release-php+JIT. The gate BLOCKS on identity breaks, WIN->LOSS flips (ratio crossing 1.0 downward), and any _owed loss DEEPENING past MICROBENCH_OWED_EPSILON, and a _repeat twin below MICROBENCH_TWIN_KEEP of its ratio or losing where it won; a ratio here that is not a plain decimal is a setup error (exit 2). Of a scored bench it does NOT block on ratio magnitude (too noisy on a shared machine; perf-gate.sh is the robust VM-regression gate). RATCHET: re-emit after a fix lands a WIN so the flip check protects it.",
    "_owed_comment": "DERIVED at --emit from every feature with ratio < 1.0 (repeated-operand twins aside, which are never scored): the losses we are CARRYING, each with the ratio it lost by. Reported loudly every run and blocked from deepening. A feature leaves this list by being FIXED and re-emitted, never by being edited out — with ONE further case, added by DEC-516 because it happened: a row can also leave because the COMPARATOR changed (the 2026-09-09 re-emit moved the baseline from a phpbrew php-8.5.8 to dockerised php:8.5-cli, and mapget/mapinsert/floatloop/dbwork left `_owed` without anyone fixing anything). That is neither a fix nor a laundering, and it must be disclosed wherever the counts are quoted.",
    "_baseline_php_comment": "The php these ratios were measured against. The gate REFUSES to compare a run measured on a different source (DEC-516): ratios from two php builds are not interchangeable (DEC-423.1). `_baseline_php_build` and `_baseline_php_digest` are what make it re-derivable — the tag moves and a local path can be deleted.",
    "_baseline_php": $php,
    "_baseline_php_build": $build,
    "_baseline_php_digest": $digest,
    _owed: (map(select(.ratio < 1.0 and (.feature | endswith("_repeat") | not)) | { (.feature): { ratio: .ratio } }) | add // {}),
    features: (map({ (.feature): { ratio: .ratio, identical: .identical } }) | add)
  }' <<<"$json" >"$BASELINE.new" && mv -f -- "$BASELINE.new" "$BASELINE" || {
    # Whole or not at all: a baseline cut short would know no bench, and find nothing wrong with any.
    rm -f -- "$BASELINE.new"
    refuse "the baseline could not be written; the old one is as it was."
  }
  echo "microbench-gate: wrote baseline -> $BASELINE ($(jq '.features | length' "$BASELINE") features, $(jq '._owed | length' "$BASELINE") OWED loss(es))"
  jq -r '._owed | to_entries[] | "  OWED \(.key): ratio \(.value.ratio) — carried, must not deepen"' "$BASELINE"
  exit 0
fi

[[ -f "$BASELINE" ]] || {
  echo "microbench-gate: no baseline at $BASELINE — run: bash scripts/microbench-gate.sh --emit" >&2
  exit 2
}

jq -e '.features | type == "object" and length > 0' "$BASELINE" >/dev/null 2>&1 || {
  echo "microbench-gate: SETUP ERROR — malformed baseline: no benches in $BASELINE, so it can judge nothing" >&2
  exit 2
}

# The source is the same path or tag, but a tag moves: say so when the php behind it is another build.
_was="$(jq -r '._baseline_php_build // ""' "$BASELINE")"
if [[ -z "${MICROBENCH_GATE_JSON:-}" && -n "$_was" ]]; then
  _is="$(php_build)"
  [[ -z "$_is" || "$_is" == "$_was" ]] || echo "microbench-gate: note — the baseline was measured on $_was, this run on $_is"
fi

fails=0
malformed_base=0
wins=0
repeats=0 # `<bench>_repeat` twins: the same few operands every round; guarded, never scored (see TWIN_KEEP)
owed=0
# Timing-based blocks are CONFIRMED before they block. An output-identity break is not timing and
# blocks immediately; a flip or an owed deepening is re-measured first — see the confirmation pass.
suspects=()
suspect_kind=()
noisy_n=0
# `noise` is the suffix appended to whatever this feature's line turns out to be. Computed once, here,
# so every branch below (owed / recovered / flip / wobble / ok) carries it without repeating the math.
while IFS=$'\t' read -r feat ratio identical vm_ns vm_worst; do
  [[ -n "$feat" ]] || continue
  # A JSON without the spread fields (older run / test fixture) yields the literal "null" — "not
  # measured", never a zero to divide by nor a 0% that would read as CLEAN. The `!= "null"` halves are
  # DEFENSIVE, not load-bearing (verified by deletion: bash coerces the bare word to 0 and `-gt 0`
  # rejects it); kept because that coercion is obscure and a future field may not coerce.
  noise=""
  if [[ "$vm_ns" != "null" && "$vm_worst" != "null" && "${vm_ns:-0}" -gt 0 && "${vm_worst:-0}" -gt 0 ]]; then
    _sp="$(awk -v b="$vm_ns" -v w="$vm_worst" 'BEGIN{printf "%.0f", (w/b-1)*100}')"
    if [[ "$_sp" -ge "$NOISE_PCT" ]]; then
      # One-sided on purpose (`+N%`, never `±N%`): best-of-K is an upper bound on the real VM time,
      # so the truth is at or BELOW what is printed. Short here; explained once in the summary.
      noise="  [noisy: VM spread +${_sp}%]"
      noisy_n=$((noisy_n + 1))
    fi
  fi
  if [[ "$identical" != "true" ]]; then
    echo "  FAIL $feat: output-identity break (VM vs PHP checksum differ) — a correctness bug, not a timing"
    fails=$((fails + 1))
    continue
  fi
  b_ratio="$(jq -r --arg f "$feat" "$RATIO_OF" --arg t features "$BASELINE")"
  owed_ratio="$(jq -r --arg f "$feat" "$RATIO_OF" --arg t _owed "$BASELINE")"
  if bad_ratio="$(malformed_ratio "$b_ratio" "$owed_ratio")"; then
    printf '  FAIL %s: malformed baseline ratio %q in %s (need a plain decimal number)\n' "$feat" "$bad_ratio" "$BASELINE"
    malformed_base=$((malformed_base + 1))
    continue
  fi
  win_now="$(awk -v r="$ratio" 'BEGIN{print (r>=1.0)?"WIN":"loss"}')"
  if [[ "$feat" == *_repeat ]]; then repeats=$((repeats + 1)); elif [[ "$win_now" == "WIN" ]]; then wins=$((wins + 1)); fi
  if [[ -z "$b_ratio" ]]; then
    echo "  note $feat: not in baseline (new) — ratio=$ratio ($win_now); run --emit to snapshot it"
    continue
  fi
  if [[ "$feat" == *_repeat ]]; then
    if twin_lost "$b_ratio" "$ratio"; then
      echo "  susp $feat: the memory of repeated operands may be lost, whole or in part — was $b_ratio, now $ratio; re-measuring to confirm"
      suspects+=("$feat")
      suspect_kind+=("twin:$b_ratio:$ratio")
    else
      echo "  guard $feat: ratio $b_ratio -> $ratio (repeated operands; not scored)$noise"
    fi
    continue
  fi
  # An OWED loss: carried deliberately, reported every run, blocked from deepening. Checked BEFORE the
  # flip logic because a feature cannot be both (the flip check needs a WIN baseline).
  if [[ -n "$owed_ratio" ]]; then
    owed=$((owed + 1))
    if [[ "$win_now" == "WIN" ]]; then
      echo "  RECOVERED $feat: owed at $owed_ratio, now $ratio (a WIN) — re-emit so the ratchet protects it$noise"
      continue
    fi
    if awk -v o="$owed_ratio" -v r="$ratio" -v eps="$OWED_EPSILON" 'BEGIN{exit (r < o*eps)?0:1}'; then
      echo "  susp $feat: an OWED loss may have DEEPENED — was $owed_ratio, now $ratio; re-measuring to confirm"
      suspects+=("$feat")
      suspect_kind+=("owed:$owed_ratio:$ratio")
      continue
    fi
    echo "  owed $feat: ratio $owed_ratio -> $ratio (still losing; carried, not laundered)$noise"
    continue
  fi
  # BLOCK: a feature we had WON now LOSES by MORE than the noise band (the G-8 ratchet).
  # A parity baseline (~1.0 — floatmul/floatloop) wobbling a fraction below 1.0 is box noise on this
  # shared machine (empirically ±3-5% php-side swings with NO code change; MASTER-PLAN §0 gate-infra
  # ruling), NOT a regression: only a drop below FLIP_EPSILON blocks. A genuine >5% loss still fails.
  # The band is RELATIVE to the baseline as well as absolute, because a feature that only JUST wins
  # cannot be distinguished from noise by an absolute threshold. `mapinsert` (baseline 1.012) tripping
  # at 0.940 is the live case that forced this — a 7% wobble on a shared box, not a regression, and it
  # would have wedged every push. A feature must now be BOTH below the absolute band AND clearly down
  # on its own baseline (`RELATIVE_DROP`). A strong WIN is unaffected: baseline 5.0 still blocks the
  # moment it drops under 0.95, because 5.0 * 0.85 is far above that and the absolute term binds.
  if awk -v br="$b_ratio" -v r="$ratio" -v eps="$FLIP_EPSILON" -v rel="$RELATIVE_DROP" \
     'BEGIN{ lim = (br*rel < eps) ? br*rel : eps; exit (br>=1.0 && r<lim)?0:1 }'; then
    echo "  susp $feat: possible WIN->LOSS flip — baseline $b_ratio (WIN) now $ratio; re-measuring to confirm"
    suspects+=("$feat")
    suspect_kind+=("flip:$b_ratio:$ratio")
    continue
  fi
  # Near-parity wobble: a WIN baseline now fractionally < 1.0 but within the FLIP_EPSILON band — box
  # noise on a parity baseline, reported not blocked (so a shared-machine push is never wedged by it).
  if awk -v br="$b_ratio" -v r="$ratio" 'BEGIN{exit (br>=1.0 && r<1.0)?0:1}'; then
    echo "  warn $feat: near-parity wobble — baseline $b_ratio now $ratio (within $FLIP_EPSILON noise band; not blocking)$noise"
    continue
  fi
  # REPORT (non-blocking): ratio movement vs baseline.
  echo "  ok   $feat: ratio $b_ratio -> $ratio ($win_now)$noise"
done < <(jq -r '.[] | [.feature, .ratio, .identical, (.vm_ns // null), (.vm_worst_ns // null)] | @tsv' <<<"$json")

# A bench of the baseline that this run did not measure (removed, renamed, or all of them) is not a pass. A run
# of chosen benches (MICROBENCH_ONLY) leaves the others out on purpose.
if [[ -z "${MICROBENCH_ONLY:-}" ]]; then
  while IFS= read -r feat; do
    [[ -n "$feat" ]] || continue
    echo "  FAIL $feat: in the baseline, but this run did not measure it — restore the bench, or re-emit without it"
    fails=$((fails + 1))
  done < <(jq -r --argjson run "$json" '(.features | keys) - [$run[].feature] | .[]' "$BASELINE")
fi

# CONFIRMATION PASS. A timing-based verdict is re-measured before it blocks a push.
#
# Why: this gate compares ABSOLUTE native-vs-php ratios, which move with box load — that is why it has
# a load guard at all. Now that the ratchet actually runs (it was dark for weeks, DEC-423), a false
# block would wedge a push, and the pre-push lane is precisely where the box is busiest. Observed
# live: one run at load ~1.5 reported a blocking flip that did not reproduce at all on the next run.
#
# Re-measuring ONLY the flagged features is cheap (seconds, not the full 51) and it is the honest
# discriminator: a real regression reproduces, load noise does not. This does NOT weaken the ratchet —
# a confirmed flip still blocks — it removes the false ones. An output-identity break never comes here:
# it is a correctness signal, not a timing one, and blocks on sight.
if [[ ${#suspects[@]} -gt 0 && -z "${MICROBENCH_GATE_JSON:-}" ]]; then
  echo "microbench-gate: re-measuring ${#suspects[@]} suspect(s) to confirm: ${suspects[*]}"
  if confirm_json="$(bash "${MICROBENCH_HARNESS:-$ROOT/scripts/microbench.sh}" --json "${suspects[@]}" 2>/dev/null)"; then
    while IFS=$'\t' read -r feat ratio identical; do
      [[ -n "$feat" ]] || continue
      if [[ "$identical" != "true" ]]; then
        echo "  FAIL $feat: output-identity break (VM vs PHP checksum differ, seen on the re-measure) — a correctness bug, not a timing"
        fails=$((fails + 1))
        continue
      fi
      b_ratio="$(jq -r --arg f "$feat" "$RATIO_OF" --arg t features "$BASELINE")"
      owed_ratio="$(jq -r --arg f "$feat" "$RATIO_OF" --arg t _owed "$BASELINE")"
      if bad_ratio="$(malformed_ratio "$b_ratio" "$owed_ratio")"; then
        printf '  FAIL %s: malformed baseline ratio %q in %s (need a plain decimal number)\n' "$feat" "$bad_ratio" "$BASELINE"
        malformed_base=$((malformed_base + 1))
        continue
      fi
      if [[ "$feat" == *_repeat ]]; then
        if twin_lost "$b_ratio" "$ratio"; then
          echo "  FAIL $feat: the memory of repeated operands is lost, whole or in part — was $b_ratio, confirmed at $ratio"
          fails=$((fails + 1))
        else
          echo "  ok   $feat: not confirmed on re-measure ($ratio) — load noise, not a regression"
        fi
        continue
      fi
      if [[ -n "$owed_ratio" ]]; then
        if awk -v o="$owed_ratio" -v r="$ratio" -v eps="$OWED_EPSILON" 'BEGIN{exit (r < o*eps)?0:1}'; then
          echo "  FAIL $feat: an OWED loss DEEPENED — was $owed_ratio, confirmed at $ratio"
          fails=$((fails + 1))
        else
          echo "  ok   $feat: not confirmed on re-measure ($ratio) — load noise, not a regression"
        fi
        continue
      fi
      if awk -v br="$b_ratio" -v r="$ratio" -v eps="$FLIP_EPSILON" -v rel="$RELATIVE_DROP" \
         'BEGIN{ lim = (br*rel < eps) ? br*rel : eps; exit (br>=1.0 && r<lim)?0:1 }'; then
        echo "  FAIL $feat: WIN->LOSS flip — baseline $b_ratio (WIN), confirmed at $ratio"
        fails=$((fails + 1))
      else
        echo "  ok   $feat: not confirmed on re-measure ($ratio) — load noise, not a regression"
      fi
    done < <(jq -r '.[] | [.feature, .ratio, .identical] | @tsv' <<<"$confirm_json")
  else
    # Could not re-measure: report the suspects, do NOT block on an unconfirmed timing (DEC-365 —
    # unmeasurable is OWED, never a block and never a silent pass).
    echo "microbench-gate: re-measure FAILED — suspects unconfirmed and NOT blocked; verdict OWED for: ${suspects[*]}" >&2
  fi
elif [[ ${#suspects[@]} -gt 0 ]]; then
  # The JSON seam (tests) is deterministic by construction — there is no load noise to confirm away,
  # so a suspect IS the verdict. Same wording as the confirmed path, so the tests pin the real message.
  for i in "${!suspects[@]}"; do
    IFS=: read -r kind was now <<<"${suspect_kind[$i]}"
    if [[ "$kind" == "owed" ]]; then
      echo "  FAIL ${suspects[$i]}: an OWED loss DEEPENED — was $was, now $now"
    elif [[ "$kind" == "twin" ]]; then
      echo "  FAIL ${suspects[$i]}: the memory of repeated operands is lost, whole or in part — was $was, now $now"
    else
      echo "  FAIL ${suspects[$i]}: WIN->LOSS flip — baseline $was (WIN) now $now"
    fi
    fails=$((fails + 1))
  done
fi

echo "microbench-gate: $wins WIN / $(($(jq 'length' <<<"$json") - wins - repeats)) loss vs release-php+JIT; $owed OWED (carried); $repeats repeated-operand guard(s) not counted; $fails blocking regression(s)"
# Say once what the per-line `[noisy]` markers mean. Silent when nothing was noisy.
if [[ "$noisy_n" -gt 0 ]]; then
  echo "microbench-gate: $noisy_n feature(s) measured with >${NOISE_PCT}% VM spread — their ratios are PESSIMISTIC"
  echo "  (best-of-K is an upper bound on the real VM time; raising MICROBENCH_RUNS tightens it. DEC-430)"
fi
# A malformed TRACKED baseline is a setup error (exit 2), as in perf-gate.sh — not a regression.
if [[ "$malformed_base" -gt 0 ]]; then
  echo "microbench-gate: SETUP ERROR — $malformed_base malformed baseline ratio(s) in $BASELINE (FAIL lines above)" >&2
  exit 2
fi
if [[ "$fails" -gt 0 ]]; then
  echo "microbench-gate: FAIL — $fails regression(s), named in the FAIL lines above" >&2
  exit 1
fi
echo "microbench-gate: PASS (ratchet: no flips, all output-identical)"
