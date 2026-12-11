#!/usr/bin/env bash
# Behaviour tests for scripts/parity-percent.py: it must reproduce the last hand recompute (M-gap-matrix §4.22,
# 2026-09-25) from the recorded inputs, and its cross-check must name a drift between the FN chains.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
P="$ROOT/scripts/parity-percent.py"
IN="$ROOT/docs/research/full-audit/raw/parity-inputs.tsv"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
pass=0
fail=0
ok() { echo "ok   $1"; pass=$((pass + 1)); }
no() { echo "FAIL $1"; fail=$((fail + 1)); }

# 1. §4.22's own inputs give §4.22's own numbers: parity 71.4, floor 58.9, Vision 72.6.
rc=0
python3 -I "$P" "$IN" --json >"$T/out.json" 2>/dev/null || rc=$?
got="$(python3 -I -c 'import json,sys; r=json.load(open(sys.argv[1])); print(r["parity_pct"], r["floor_pct"], r["vision_pct"])' "$T/out.json")"
[[ "$got" == "71.4 58.9 72.6" ]] && ok "reproduces §4.22 (71.4 / 58.9 / 72.6)" || no "reproduces §4.22: got '$got'"

# 2. Those inputs carry the known drift (tiers 272, floor 267.5): the check fires and the exit is 1.
[[ "$rc" == 1 ]] && grep -qF -e 'add to 272 but the raw floor carries 267.5' "$T/out.json" \
  && ok "names the FN chain drift" || no "names the FN chain drift (rc=$rc)"

# 3. Consistent inputs pass: the floor's FN score set to the tiers' sum.
sed 's/^FN_RAW_SCORE\t267.5/FN_RAW_SCORE\t272/' "$IN" >"$T/consistent.tsv"
rc=0
python3 -I "$P" "$T/consistent.tsv" >/dev/null 2>&1 || rc=$?
[[ "$rc" == 0 ]] && ok "consistent inputs exit 0" || no "consistent inputs exit 0 (rc=$rc)"

# 4. A tier denominator that no longer partitions the 518 FN rows is named.
sed -e 's/^FN_RAW_SCORE\t267.5/FN_RAW_SCORE\t272/' -e 's/^FN_T3_DEN\t75/FN_T3_DEN\t76/' "$IN" >"$T/den.tsv"
rc=0
python3 -I "$P" "$T/den.tsv" 2>"$T/den.err" >/dev/null || rc=$?
[[ "$rc" == 1 ]] && grep -qF -e 'FN tiers cover 519 rows' "$T/den.err" \
  && ok "a tier denominator off the FN row count fails" || no "a tier denominator off the FN row count fails (rc=$rc)"

# 5. The weights are read, not hard-coded: moving 10 points from FN to SYN moves the headline.
sed -e 's/^W_SYN\t35/W_SYN\t45/' -e 's/^W_FN\t40/W_FN\t30/' "$IN" >"$T/w.tsv"
got="$(python3 -I "$P" "$T/w.tsv" --json 2>/dev/null | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["parity_pct"])' || true)"
[[ "$got" == "74.3" ]] && ok "weights come from the inputs" || no "weights come from the inputs: got '$got'"

echo "test-parity-percent: $pass passed, $fail failed"
((fail == 0))
