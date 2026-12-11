#!/usr/bin/env bash
# Behaviour tests for scripts/target-cap.sh — run by scripts/git-hooks/pre-push, next to the other gates' own suites
# (a gate whose suite no gate runs goes dark unnoticed: pre-push records five instances).
#
# Never touches the real target/: each case builds a throwaway target folder and puts a stub `cargo` first on PATH
# that records its arguments instead of cleaning anything.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TOOL="$HERE/target-cap.sh"
PASS=0
FAIL=0
ok()  { printf '  ok   — %s\n' "$1"; PASS=$((PASS + 1)); }
bad() { printf '  FAIL — %s\n' "$1"; FAIL=$((FAIL + 1)); }

TMP=$(mktemp -d /tmp/test-target-cap-XXXXXX)
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/bin" "$TMP/target/debug"
# 2 MB of content, so any cap of 1 GB or more holds it and a cap of 0 does not.
python3 -c "open('$TMP/target/debug/blob','wb').write(b'x' * 2097152)"
printf '#!/bin/sh\necho "$@" > "%s/cargo-args"\n' "$TMP" > "$TMP/bin/cargo"
chmod +x "$TMP/bin/cargo"

run() { # run CAP → sets OUT and RC; the stub's record is removed first
  rm -f "$TMP/cargo-args"
  OUT="$(cd "$TMP" && PATH="$TMP/bin:$PATH" CARGO_TARGET_DIR="$TMP/target" PHORJ_TARGET_CAP_GB="$1" bash "$TOOL" 2>&1)"
  RC=$?
}

echo "test-target-cap — $TOOL"

run 1
[[ $RC == 0 && ! -e "$TMP/cargo-args" ]] && ok "under the cap: exit 0 and no clean" \
  || bad "under the cap: rc=$RC, cargo called: $(cat "$TMP/cargo-args" 2>/dev/null) — $OUT"

run 0
args="$(cat "$TMP/cargo-args" 2>/dev/null)"
[[ $RC == 0 && "$args" == *"clean"* ]] && ok "over the cap: cargo clean runs" || bad "over the cap: rc=$RC, args='$args' — $OUT"
[[ "$args" == *"-p phorj "* && "$args" == *"-p phorj-playground"* ]] \
  && ok "over the cap: only this workspace's packages are cleaned (-p phorj -p phorj-playground)" \
  || bad "over the cap: the clean is not limited to the workspace packages: '$args'"

for v in "" "abc" "1.5" "-1" "1234567" "٥" "²" "PWD[\$(touch $TMP/pwned)]"; do
  run "$v"
  if [[ -z "$v" ]]; then
    # An empty value is "unset" to ${:-}: the default cap (20 GB) applies and holds 2 MB.
    [[ $RC == 0 && ! -e "$TMP/cargo-args" ]] && ok "an empty cap falls back to the default" \
      || bad "an empty cap: rc=$RC — $OUT"
  else
    [[ $RC == 2 && ! -e "$TMP/cargo-args" ]] && ok "a malformed cap '$v' exits 2 and cleans nothing" \
      || bad "a malformed cap '$v': rc=$RC, cargo called: $(cat "$TMP/cargo-args" 2>/dev/null) — $OUT"
  fi
done
[[ ! -e "$TMP/pwned" ]] && ok "a cap value is never evaluated as code" || bad "a cap value ran a command"

run 020
[[ $RC == 0 && ! -e "$TMP/cargo-args" ]] && ok "a leading 0 is decimal (020 = 20 GB), not octal" || bad "cap 020: rc=$RC — $OUT"

rm -rf "$TMP/gone"
OUT="$(cd "$TMP" && PATH="$TMP/bin:$PATH" CARGO_TARGET_DIR="$TMP/gone" PHORJ_TARGET_CAP_GB=0 bash "$TOOL" 2>&1)"; RC=$?
[[ $RC == 0 && "$OUT" == *"nothing to cap"* ]] && ok "a missing target folder is not an error" || bad "missing target: rc=$RC — $OUT"

printf '#!/bin/sh\nexit 101\n' > "$TMP/bin/cargo"
run 0
[[ $RC != 0 ]] && ok "a failing cargo clean fails the leg" || bad "a failing cargo clean was reported as success — $OUT"

echo "test-target-cap: $PASS passed, $FAIL failed"
(( FAIL == 0 ))
