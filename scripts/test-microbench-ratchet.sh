#!/usr/bin/env bash
# Behaviour tests for scripts/microbench-ratchet.sh, the judge of the speed gate (DEC-910). Run by scripts/git-hooks/pre-push.
# Section 1 the rules, section 2 what a measurement writes, section 3 the fingerprint, section 4 the push. No build, no timing, no
# network: the ratios are written by hand and the repositories are throwaway ones.
set -uo pipefail
export LC_ALL=C
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RATCHET="$ROOT/scripts/microbench-ratchet.sh"
PASS=0; FAIL=0
ok()  { printf '  ok   - %s\n' "$1"; PASS=$((PASS + 1)); }
bad() { printf '  FAIL - %s\n' "$1"; FAIL=$((FAIL + 1)); }
check() { if eval "$2"; then ok "$1"; else bad "$1 [$2] ${out:0:400}"; fi; }
TMP="$(mktemp -d /tmp/test-microbench-ratchet-XXXXXX)"; trap 'rm -rf -- "$TMP"' EXIT
unset CLAUDE_CODE_REMOTE GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_CONFIG_COUNT GIT_CONFIG_PARAMETERS
for v in "${!GIT_CONFIG_KEY_@}" "${!GIT_CONFIG_VALUE_@}"; do unset "$v"; done
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$TMP/gitconfig"
printf '[user]\n\tname = t\n\temail = t@example.invalid\n[commit]\n\tgpgsign = false\n[init]\n\tdefaultBranch = master\n' >"$GIT_CONFIG_GLOBAL"
echo "microbench-ratchet - $RATCHET"

# -- 1. the rules -------------------------------------------------------------------------------------------------
# win surely wins, near is level and on no list, lossy and close are known losses, lossy_repeat is a bench like the others.
P="$TMP/pairs.json"; REG="$TMP/register.md"; OLD="$TMP/old.json"; NEW="$TMP/new.json"
printf '{"win":"w1","near":"n1","lossy":"l1","close":"c1","lossy_repeat":"r1"}\n' >"$P"
row() { printf '| DEC-%s | the question names `SPEED-EXCUSED: win 0.8` too | %s |\n' "$1" "$2"; }
{ echo '| ID | question | ruling |'; row 1 '**ASSUMED (review)** 2026-12-30: `SPEED-EXCUSED: near 0.5`'; } >"$REG"
seal() { jq --arg d "$(jq -cS 'del(._digest)' "$1" | sha256sum | cut -d' ' -f1)" '. + {_digest: $d}' "$1" >"$1.s" && mv "$1.s" "$1"; }
printf '%s\n' '{"_php":{},"_sources":"s0","_excused":[],"_owed":{"lossy":{"floor":0.4},"close":{"floor":0.98}},"features":{
  "win":{"worst":2,"best":2.2,"pair":"w1"},"near":{"worst":1.01,"best":1.08,"pair":"n1"},"lossy":{"worst":0.4,"best":0.42,"pair":"l1"},
  "close":{"worst":0.98,"best":1.02,"pair":"c1"},"lossy_repeat":{"worst":3,"best":3,"pair":"r1"}}}' >"$OLD"
seal "$OLD"
# j <jq edit of the old file> [pairs]: the edited, sealed file against the old one.
j() { jq "$1" "$OLD" >"$NEW"; seal "$NEW"; out="$(bash "$RATCHET" judge "$OLD" "$NEW" "$REG" "${2:-$P}" 2>&1)"; rc=$?; }
fails() { [[ $rc == 1 && "$out" == *"FAIL $1"* ]]; }
j '.'; check "the same measurement again is allowed" '[[ $rc == 0 && -z "$out" ]]'
j '.features.near = {worst: 0.7, best: 1.0, pair: "n1"}'; check "one good run of an unlisted bench is enough: no loss (1.0 itself does not lose)" '[[ $rc == 0 ]]'
j '.features.near = {worst: 0.7, best: 0.999, pair: "n1"}'; check "1: an unlisted bench whose best run loses fails" 'fails "near: loses to PHP"'
j '.features.lossy_repeat = {worst: 0.8, best: 0.9, pair: "r1"}'; check "1: a repeated-input bench counts like any other" 'fails "lossy_repeat: loses to PHP"'
j '.features.win.worst = 0.5 | .features.win.best = 0.6 | ._owed.win = {floor: 0.5}'; check "2: a new loss cannot be put on the list" 'fails "win: new in _owed"'
j '._owed.lossy.floor = 0.39'; check "2: a floor cannot go down" 'fails "lossy: its floor went down"'
j '.features.lossy = {worst: 0.3, best: 0.341, pair: "l1"}'; check "3: 15 % below the floor is still noise" '[[ $rc == 0 ]]'
j '.features.lossy = {worst: 0.3, best: 0.339, pair: "l1"}'; check "3: a known loss that got worse fails" 'fails "lossy: a known loss got worse"'
j 'del(._owed.close) | .features.close = {worst: 1.049, best: 1.2, pair: "c1"}'; check "4: a bench leaves the list only when it surely wins" 'fails "close: left _owed"'
j 'del(._owed.close) | .features.close = {worst: 1.05, best: 1.2, pair: "c1"}'; check "4: ...and does when its worst run is 1.05" '[[ $rc == 0 ]]'
j '.features.close = {worst: 1.05, best: 1.2, pair: "c1"}'; check "4: a bench that surely wins cannot stay on the list" 'fails "close: surely wins"'
j 'del(.features.win)' ; check "5: a bench that is in bench/micro was not measured" 'fails "win: in bench/micro, but not measured"'
jq 'del(.win)' "$P" >"$TMP/p2"; j 'del(.features.win)' "$TMP/p2"; check "5: a bench that is taken away fails" 'fails "win: was measured before and is gone"'
j '.' "$TMP/p2"; check "5: a measured bench whose programs are gone fails" 'fails "win: measured, but bench/micro has no such pair"'
jq '.lossy = "l2"' "$P" >"$TMP/p3"; j '.' "$TMP/p3"; check "5: programs changed after the measurement fail" 'fails "lossy: its programs are not the ones that were measured"'
j '.features.win.pair = null'; check "5: ...or a hash that is missing" 'fails "win: its programs are not the ones that were measured"'
j '.features.lossy.pair = "l2"' "$TMP/p3"; check "5: the programs of a known loss cannot be changed" 'fails "lossy: the programs of a known loss changed"'
jq '.win = "w2"' "$P" >"$TMP/p4"; j '.features.win.pair = "w2"' "$TMP/p4"; check "5: ...those of another bench can, and it is said" '[[ $rc == 0 && "$out" == *"note win: its programs changed"* ]]'
jq '. + {fresh: "f1"}' "$P" >"$TMP/p5"; j '.features.fresh = {worst: 0.9, best: 1.1, pair: "f1"}' "$TMP/p5"; check "a new bench that does not lose is allowed" '[[ $rc == 0 ]]'
j '.features.fresh = {worst: 0.8, best: 0.9, pair: "f1"}' "$TMP/p5"; check "...one that loses is not" 'fails "fresh: loses to PHP"'
jq '.features.win.worst = 1.9' "$OLD" >"$NEW"; out="$(bash "$RATCHET" judge "$OLD" "$NEW" "$REG" "$P" 2>&1)"; rc=$?
check "6: an edit by hand is noticed" 'fails "the file was changed after the measurement"'
for e in '.features.win.worst = "abc"' '.features.win.worst = null' '.features.win.worst = -5' '.features.win.worst = 0' '.features.win.worst = 9' '.features.win = "abc"' \
  '.features = {}' 'del(._owed)' 'del(._excused)' '._owed.lossy.floor = "x"' '._owed.ghost = {floor: 0.5}' '._excused = [1]'; do
  j "$e"; check "6: malformed: $e" '[[ $rc == 1 && "$out" == *FAIL* ]]'
done
# the exception
{ cat "$REG"; row 2 '**RULED 2026-12-30** (developer): the revert is allowed, `SPEED-EXCUSED: win 0.5` and `SPEED-EXCUSED: lossy 0.2`'; } >"$TMP/reg2"
x() { local r="$REG"; REG="$TMP/reg2"; j "$@"; REG="$r"; }
IN='._excused = ["DEC-2 lossy 0.2","DEC-2 win 0.5"] | ._owed.lossy.floor = 0.2 | .features.lossy = {worst: 0.2, best: 0.25, pair: "l1"}'
x "$IN | ._owed.win = {floor: 0.5} | .features.win = {worst: 0.5, best: 0.6, pair: \"w1\"}"; check "a ruled row lets a loss in and a floor down" '[[ $rc == 0 ]]'
x "$IN | ._owed.win = {floor: 0.5} | .features.win = {worst: 0.4, best: 0.425, pair: \"w1\"}"; check "...down to the ratio it names, less the noise" '[[ $rc == 0 ]]'
x "$IN | ._owed.win = {floor: 0.2} | .features.win = {worst: 0.2, best: 0.5, pair: \"w1\"}"; check "...and one bad run leaves no floor below that" 'fails "win: excused, so its floor must be 0.5, not 0.2"'
x "$IN | ._owed.win = {floor: 0.5} | .features.win = {worst: 0.4, best: 0.424, pair: \"w1\"}"; check "...and no lower" 'fails "win: 0.424 in its best run, the ruling allows 0.5"'
x "$IN | .features.win = {worst: 0.5, best: 0.6, pair: \"w1\"}"; check "...but not without a floor" 'fails "win: loses to PHP"'
x "$IN | ._owed.win = {floor: 0.45} | .features.win = {worst: 0.5, best: 0.6, pair: \"w1\"}"; check "...and the floor is the worst run, no lower" 'fails "win: excused, so its floor must be 0.5, not 0.45"'
x "$IN | .features.win = {worst: 1.01, best: 1.2, pair: \"w1\"}"; check "...one that is only level needs no floor" '[[ $rc == 0 ]]'
x "$IN | ._owed.win = {floor: 1} | .features.win = {worst: 1.02, best: 1.2, pair: \"w1\"}"; check "...and gets none: it could lose later with it" 'fails "win: new in _owed"'
x "$IN | ._owed.lossy.floor = 1.02 | .features.lossy = {worst: 1.02, best: 1.2, pair: \"l1\"}"; check "a known loss that is level now has the floor 1.0, no higher" 'fails "lossy: excused, so its floor must be 1"'
x "$IN | ._owed.lossy.floor = 1 | .features.lossy = {worst: 1.02, best: 1.2, pair: \"l1\"}"; check "...which is accepted" '[[ $rc == 0 ]]'
x "$IN | del(._owed.lossy) | .features.lossy = {worst: 1.02, best: 1.2, pair: \"l1\"}"; check "...and may not leave the list" 'fails "lossy: left _owed"'
x "$IN | ._owed.near = {floor: 0.5} | .features.near = {worst: 0.5, best: 0.6, pair: \"n1\"}"; check "...and only the bench it names" 'fails "near: new in _owed"'
x "$IN | del(.features.win)" "$TMP/p2"; check "a ruled row lets a bench be taken away" '[[ $rc == 0 ]]'
x "$IN | .features.lossy.pair = \"l2\"" "$TMP/p3"; check "a ruled row lets the programs of a known loss change" '[[ $rc == 0 ]]'
j '._excused = ["DEC-1 near 0.5"] | ._owed.near = {floor: 0.5} | .features.near = {worst: 0.5, best: 0.6, pair: "n1"}'; check "a row that is not ruled by the developer excuses nothing" 'fails "DEC-1 near 0.5: excused, but the register has no such row"'
# used once: the old file knows the pair, so the same loss a second time fails
cp "$OLD" "$TMP/keep"; jq '._excused = ["DEC-2 win 0.5"]' "$TMP/keep" >"$OLD"; seal "$OLD"
x '._owed.win = {floor: 0.5} | .features.win = {worst: 0.5, best: 0.6, pair: "w1"}'; check "an excuse is good for one measurement" 'fails "win: new in _owed"'
x '._excused = []'; check "a used excuse stays in the file" 'fails "DEC-2 win 0.5: an excuse that was used is gone"'
jq '._excused = ["DEC-2 win 0.7"]' "$TMP/keep" >"$OLD"; seal "$OLD"
x '._excused = ["DEC-2 win 0.7","DEC-2 win 0.5"] | ._owed.win = {floor: 0.5} | .features.win = {worst: 0.5, best: 0.6, pair: "w1"}'; check "...and writing another ratio into its row does not renew it" 'fails "DEC-2 win 0.5: excused, but"'
# the noise counts once: the measurement after the excuse is judged against the ruled ratio itself
jq '._excused = ["DEC-2 win 0.5"] | ._owed.win = {floor: 0.5} | .features.win = {worst: 0.4, best: 0.43, pair: "w1"}' "$TMP/keep" >"$OLD"; seal "$OLD"
j '.features.win = {worst: 0.4, best: 0.425, pair: "w1"}'; check "a later measurement may be 15 % below the ruled ratio" '[[ $rc == 0 ]]'
j '.features.win = {worst: 0.36, best: 0.424, pair: "w1"}'; check "...and no lower: the noise is not taken off twice" 'fails "win: a known loss got worse"'
cp "$TMP/keep" "$OLD"
m() { { row 7 "$1"; } >"$TMP/reg3"; out="$(bash "$RATCHET" marked "$TMP/reg3" | jq -c .)"; }
M='`SPEED-EXCUSED: win 0.8`'
for c in "$M" " $M." "yes, \| $M (was 0.966, win 0.785 now), php 8.6" "win and lossy are speed-excused: $M; lossy 0.2 is not"; do
  m "**RULED** $c"; check "marked: the one way it is written, whatever else the row says ($c)" '[[ "$out" == "[\"DEC-7 win 0.8\"]" ]]'; done
m "**RULED** $M and \`SPEED-EXCUSED: lossy 0.25\`"; check "marked: two of them" '[[ "$out" == "[\"DEC-7 lossy 0.25\",\"DEC-7 win 0.8\"]" ]]'
m "**PENDING** then **RULED** $M"; check "marked: the ruling must come first" '[[ "$out" == "[]" ]]'
for c in "> | DEC-7 | q | **RULED** $M |" "Proposed: | DEC-7 | q | **RULED** $M |" "| DEC-7 | q | **RULED OUT** $M |" "| DEC-7 | q | **RULED: refused** $M |"; do
  printf '%s\n' "$c" >"$TMP/reg3"; out="$(bash "$RATCHET" marked "$TMP/reg3" | jq -c .)"; check "marked: a quoted row, or one ruled otherwise, excuses nothing ($c)" '[[ "$out" == "[]" ]]'; done
printf '| DEC-7 | q | **RULED 2026-12-31** (developer, asked): %s |\n' "$M" >"$TMP/reg3"; out="$(bash "$RATCHET" marked "$TMP/reg3" | jq -c .)"; check "marked: a ruling with its date" '[[ "$out" == "[\"DEC-7 win 0.8\"]" ]]'
m '**RULED** nothing here'; check "marked: the question cell does not count" '[[ "$out" == "[]" ]]'
for c in "a | $M" "$M | a"; do m "**RULED** $c"; check "marked: a row with a fourth cell excuses nothing ($c)" '[[ "$out" == "[]" ]]'; done
printf '| DEC-7 | q | **RULED** %s\n' "$M" >"$TMP/reg3"; out="$(bash "$RATCHET" marked "$TMP/reg3" | jq -c .)"; check "marked: nor does a row that is cut off" '[[ "$out" == "[]" ]]'
for c in 'SPEED-EXCUSED: win 0.8' '`SPEED-EXCUSED`: win 0.8' '`SPEED-EXCUSED: <bench> <ratio>`' '`SPEED-EXCUSED: Win 0.8`' '`speed-excused: win 0.8`' '`SPEED-EXCUSED: win`' '`SPEED-EXCUSED: win O.5`' '`SPEED-EXCUSED: win 0`' \
  '`SPEED-EXCUSED: win 0.0`' '`SPEED-EXCUSED: win 0,8`' '`SPEED-EXCUSED: win 0.8%`' '`SPEED-EXCUSED: win 0.8.1`' '`SPEED-EXCUSED: win 80%`' '`SPEED-EXCUSED: win 0.8, lossy 0.2`'; do
  m "**RULED** $c"; check "marked: written another way it is only text ($c)" '[[ "$out" == "[]" ]]'; done
u() { out="$(bash "$RATCHET" excuses "$OLD" "$TMP/reg2" "$P" 2>&1)"; rc=$?; }
u; check "what the rows still excuse is said" '[[ $rc == 0 && "$out" == "  DEC-2 lossy 0.2"$'"'\n'"'"  DEC-2 win 0.5" ]]'
jq '._excused = ["DEC-2 win 0.5"]' "$TMP/keep" >"$OLD"; seal "$OLD"; u; check "...without those that were used" '[[ "$out" == "  DEC-2 lossy 0.2" ]]'; cp "$TMP/keep" "$OLD"
{ cat "$REG"; row 3 '**RULED** `SPEED-EXCUSED: wim 0.5`'; } >"$TMP/reg4"; out="$(bash "$RATCHET" excuses "$OLD" "$TMP/reg4" "$P")"; check "...and that one names no bench" '[[ "$out" == "  DEC-3 wim 0.5 (no such bench)" ]]'
out="$(PATH="$TMP/nojq:$PATH" bash -c 'mkdir -p "$1"; printf "#!/bin/sh\ncase \"\$*\" in *\"; judge(\"*) exit 5;; esac\nexec %s \"\$@\"\n" "$2" >"$1/jq"; chmod +x "$1/jq"; if bash "$3" judge "$4" "$4" "$5" "$6"; then echo ALLOWED; fi' _ "$TMP/nojq" "$(command -v jq)" "$RATCHET" "$OLD" "$REG" "$P" 2>&1)"
check "a judge that dies allows nothing" '[[ "$out" == *"judge itself failed"* && "$out" != *ALLOWED* ]]'
# the file as it was before: one ratio, no hash, no floor
printf '{"_owed":{"lossy":{"ratio":0.4}},"features":{"win":{"ratio":2,"identical":true},"lossy":{"ratio":0.4,"identical":true}}}\n' >"$TMP/before.json"
printf '{"win":"w1","lossy":"l1"}\n' >"$TMP/pb"
b() { jq -n "{_php:{},_sources:\"s\",_excused:[],_owed:{lossy:{floor:0.4}},features:{win:{worst:2,best:2,pair:\"w1\"},lossy:{worst:0.4,best:0.4,pair:\"l1\"}}} | $1" >"$NEW"; seal "$NEW"
  out="$(bash "$RATCHET" judge "$TMP/before.json" "$NEW" "$REG" "$TMP/pb" 2>&1)"; rc=$?; }
b '.'; check "the old form of the file is understood" '[[ $rc == 0 ]]'
b '._owed.lossy.floor = 0.3'; check "...with its floors" 'fails "lossy: its floor went down"'
for v in '"abc"' null -5; do
  jq --argjson v "$v" '.features.win.ratio = $v' "$TMP/before.json" >"$TMP/bad.json"; out="$(bash "$RATCHET" judge "$TMP/bad.json" "$OLD" "$REG" "$P" 2>&1)"; rc=$?
  check "a malformed old ratio ($v) is a setup error, never a pass" '[[ $rc == 2 && "$out" == *"SETUP ERROR"* ]]'
done
jq '.features["a\u009b31m"] = {ratio: "x"}' "$TMP/before.json" >"$TMP/bad.json"; out="$(bash "$RATCHET" judge "$TMP/bad.json" "$OLD" "$REG" "$P" 2>&1)"
check "control bytes of the file never reach the terminal" '[[ "$out" != *$'"'"'\302\233'"'"'* && "$out" == *"SETUP ERROR"* ]]'

# -- 2. what a measurement writes -----------------------------------------------------------------------------------
run() { jq -n --argjson r "$1" '$r | to_entries | map({feature: .key, ratio: .value, identical: true})'; }
s() { run "$1" >"$TMP/run"; out="$(bash "$RATCHET" suspects "$OLD" "$TMP/run" "${2:-$REG}" "${3:-$P}" | sort | tr '\n' ' ')"; }
s '{"win":2,"near":1.01,"lossy":0.41,"close":0.99,"lossy_repeat":3}'; check "nothing to settle: no bench is measured again" '[[ -z "$out" ]]'
s '{"win":0.99,"near":0.99,"lossy":0.33,"close":1.06,"lossy_repeat":3}'; check "a new loss, a deeper one and one that leaves are measured again" '[[ "$out" == "close lossy near win " ]]'
s '{"win":2,"near":1.1,"lossy":0.47,"close":0.99,"lossy_repeat":3}'; check "a floor that would rise is measured again" '[[ "$out" == "lossy " ]]'
s '{"fresh":1.29,"win":2}' "$REG" "$TMP/p5"; check "a new bench near PHP is measured again" '[[ "$out" == "fresh " ]]'
s '{"win":1.2}' "$REG" "$TMP/p4"; check "...and one whose programs changed" '[[ "$out" == "win " ]]'
s '{"win":1.2,"near":1.2}' "$TMP/reg2"; check "...and an excused one" '[[ "$out" == "win " ]]'
s '{"win":1.5,"lossy":1.5}' "$TMP/reg2"; check "...and a known loss that would leave the list, excused or not" '[[ "$out" == "lossy " ]]'
rec() { # runs..., then the register in $R3 and the pairs in $P3
  local i=0 f=(); for r in "$@"; do i=$((i + 1)); run "$r" >"$TMP/r$i"; f+=("$TMP/r$i"); done; jq -s . "${f[@]}" >"$TMP/runs"; echo '{"build":"PHP 9"}' >"$TMP/php"
  bash "$RATCHET" record "$OLD" "$TMP/runs" "${R3:-$REG}" "${P3:-$P}" "$TMP/php" sources1 >"$NEW" 2>"$TMP/err"; rc=$?
  out="$(jq -c '[._owed, .features.near, ._excused, ._sources, ._php.build]' "$NEW" 2>&1) $(cat "$TMP/err")"; }
judged() { bash "$RATCHET" judge "$OLD" "$NEW" "${R3:-$REG}" "${P3:-$P}" >/dev/null 2>&1; }
A='{"win":2,"near":1.01,"lossy":0.41,"close":0.99,"lossy_repeat":3}'
rec "$A" '{"near":1.2}' '{"near":0.9}'; check "worst and best are those of all runs" '[[ $rc == 0 && "$out" == *"{\"worst\":0.9,\"best\":1.2,\"pair\":\"n1\"}"* && "$out" == *"sources1\",\"PHP 9"* ]] && judged'
check "...and the floors stay" '[[ "$(jq -c ._owed "$NEW")" == "{\"lossy\":{\"floor\":0.4},\"close\":{\"floor\":0.98}}" || "$(jq -cS ._owed "$NEW")" == "{\"close\":{\"floor\":0.98},\"lossy\":{\"floor\":0.4}}" ]]'
rec '{"win":2,"near":1.01,"lossy":0.6,"close":1.3,"lossy_repeat":3}' '{"lossy":0.5,"close":1.1}'; check "a floor rises to the worst run, a sure win leaves" '[[ "$(jq -c ._owed "$NEW")" == "{\"lossy\":{\"floor\":0.5}}" ]] && judged'
rec '{"win":2,"near":1.01,"lossy":0.45,"close":0.99,"lossy_repeat":3}'; check "a rise of less than 15 % does not lift the floor" '[[ "$(jq -c ._owed.lossy "$NEW")" == "{\"floor\":0.4}" ]] && judged'
rec '{"win":2,"near":1.01,"lossy":1.04,"close":1.04,"lossy_repeat":3}'; check "a floor never passes 1.0" '[[ "$(jq -c ._owed.lossy "$NEW")" == "{\"floor\":1.0}" || "$(jq -c ._owed.lossy "$NEW")" == "{\"floor\":1}" ]] && judged'
rec '{"win":0.5,"near":1.01,"lossy":0.41,"close":0.99,"lossy_repeat":3}'; check "a measurement never lists a new loss by itself, so it is judged a failure" '[[ "$(jq -c "._owed.win" "$NEW")" == null ]] && ! judged'
R3="$TMP/reg2" rec '{"win":0.5,"near":1.01,"lossy":0.2,"close":0.99,"lossy_repeat":3}' '{"win":0.6}'
check "a ruled row lists it, with its worst run as floor, and is used up" '[[ "$(jq -c "[._owed.win.floor, ._owed.lossy.floor, ._excused]" "$NEW")" == "[0.5,0.2,[\"DEC-2 lossy 0.2\",\"DEC-2 win 0.5\"]]" ]] && R3="$TMP/reg2" judged'
R3="$TMP/reg2" rec '{"win":0.5,"near":1.01,"lossy":0.2,"close":0.99,"lossy_repeat":3}' '{"win":0.1}'; check "...but never a floor below what the row allows" '[[ "$(jq -c "[._owed.win.floor, .features.win.worst]" "$NEW")" == "[0.5,0.1]" ]] && R3="$TMP/reg2" judged'
R3="$TMP/reg2" rec "$A"; check "a row that was not needed is used up all the same, and the winner is not listed" '[[ "$(jq -c "[._owed.win, ._excused]" "$NEW")" == "[null,[\"DEC-2 lossy 0.2\",\"DEC-2 win 0.5\"]]" ]] && R3="$TMP/reg2" judged'
R3="$TMP/reg2" rec '{"win":1.02,"near":1.01,"lossy":0.45,"close":0.99,"lossy_repeat":3}'; check "...nor is one that is level" '[[ "$(jq -c ._owed.win "$NEW")" == null ]] && R3="$TMP/reg2" judged'
{ cat "$TMP/reg2"; row 3 '**RULED** No bench is speed-excused by this row, not lossy 0.1'; } >"$TMP/reg5"
R3="$TMP/reg5" rec "$A"; check "...and what is no excuse is not written down as one" '[[ "$(jq -c ._excused "$NEW")" == "[\"DEC-2 lossy 0.2\",\"DEC-2 win 0.5\"]" ]] && R3="$TMP/reg5" judged'
out="$(bash "$RATCHET" summary "$OLD")"; check "the summary counts wins, level ones and losses" '[[ "$out" == "5 benches: 2 win, 2 level with PHP, 1 lose; 2 in the list of known losses"* && "$out" == *"loss  lossy: 0.4 to 0.42, floor 0.4"* ]]'

# -- 3. the fingerprint -------------------------------------------------------------------------------------------
G="$TMP/repo"; mkdir -p "$G"/{scripts,bench/micro,docker,docs/research/full-audit/raw,src/{vm/tests,lift/lifter,transpile,cli/explain}}
cp "$RATCHET" "$ROOT/scripts/microbench-ratchet.jq" "$G/scripts/"; cp "$REG" "$G/docs/research/full-audit/raw/C-decisions.md"
for f in build.rs Cargo.toml Cargo.lock rust-toolchain.toml docker/Dockerfile compose.yaml scripts/microbench.sh README.md src/vm/mod.rs src/vm/exec_tests.rs src/vm/tests/a.rs src/vm/tests_b.rs \
  src/cli/test_runner.rs src/cli/explain/mod.rs src/transpile/mod.rs src/lift/mod.rs src/lift/lifter/php_internal_functions.txt bench/micro/{win,near,lossy,close,lossy_repeat}.{phg,php}; do echo "$f" >"$G/$f"; done
printf '*.bak\n' >"$G/.gitignore"
git -C "$G" init -q; git -C "$G" add -A; git -C "$G" commit -q -m "chore: the fixture"
r() { bash "$G/scripts/microbench-ratchet.sh" "$@"; }
s0="$(r sources)"
out="$s0 $(r sources HEAD)"; check "the disk and the commit give one fingerprint" '[[ "$out" == "$s0 $s0" && ${#s0} == 64 ]]'
same() { echo x >>"$G/$1"; out="$1"; check "does not count: $1" '[[ "$(r sources)" == "$s0" ]]'; git -C "$G" checkout -q -- "$1"; }
counts() { echo x >>"$G/$1"; out="$1"; check "counts: $1" '[[ "$(r sources)" != "$s0" ]]'; git -C "$G" checkout -q -- "$1"; }
for f in README.md src/vm/exec_tests.rs src/vm/tests/a.rs src/vm/tests_b.rs src/cli/explain/mod.rs src/transpile/mod.rs src/lift/mod.rs; do same "$f"; done
for f in src/vm/mod.rs src/cli/test_runner.rs src/lift/lifter/php_internal_functions.txt bench/micro/win.php build.rs Cargo.toml Cargo.lock rust-toolchain.toml docker/Dockerfile compose.yaml scripts/microbench.sh; do counts "$f"; done
echo y >"$G/src/vm/new.rs"; check "counts: a file not added yet" '[[ "$(r sources)" != "$s0" ]]'; rm "$G/src/vm/new.rs"
mkdir "$G/.cargo"; echo y >"$G/.cargo/config.toml"; check "counts: a cargo config" '[[ "$(r sources)" != "$s0" ]]'; rm -r "$G/.cargo"
echo y >"$G/src/vm/a.bak"; out="$(r sources 2>&1)"; rc=$?; check "a file git ignores among the sources is refused" '[[ $rc == 2 && "$out" == *"ignored files"* ]]'; rm "$G/src/vm/a.bak"
rm "$G/src/vm/mod.rs"; check "counts: a file that is gone" '[[ "$(r sources)" != "$s0" ]]'; git -C "$G" checkout -q -- src/vm/mod.rs
out="$(r pairs | jq -c 'keys')"; check "the pairs of programs, by bench" '[[ "$out" == "[\"close\",\"lossy\",\"lossy_repeat\",\"near\",\"win\"]" ]]'
a="$(r pairs | jq -r .win)"; echo x >>"$G/bench/micro/win.php"; check "the hash of a pair holds both programs" '[[ "$(r pairs | jq -r .win)" != "$a" ]]'; git -C "$G" checkout -q -- bench
# The engine names none of the directories left out (outside tests and comments), or a change there could change the speed unseen.
names() { (cd "$1" && find "${@:2}" -type f -name '*.rs') | grep -vE '(^|/)(tests|testdata)/|(^|/)tests[^/]*\.rs$|_tests[^/]*\.rs$' \
  | while IFS= read -r f; do sed -e '/#\[cfg(test)\]/,$d' -e 's,//.*,,' "$1/$f" | grep -nE '\b(crate|super)::(lsp|lift|pm|transpile|serve)\b|cli::explain|\b(lsp|lift|pm|transpile|serve)::' | sed "s,^,$f:,"; done; }
out="$(names "$ROOT" src/vm src/jit src/value src/native src/ext src/compiler src/chunk src/interpreter src/green)"
check "the engine uses none of the directories that do not count" '[[ -z "$out" ]]'
printf 'use crate::transpile::x;\n' >"$G/src/vm/mod.rs"; out="$(names "$G" src/vm)"; check "...and this check sees one that does" '[[ "$out" == *"src/vm/mod.rs:1"* ]]'; git -C "$G" checkout -q -- src

# -- 4. the push --------------------------------------------------------------------------------------------------
Z=0000000000000000000000000000000000000000
measured() { # the baseline of the sources now on disk, out of $OLD and an edit
  r pairs >"$TMP/gp"; jq --arg s "$(r sources)" --slurpfile p "$TMP/gp" "._sources = \$s | .features |= with_entries(.value.pair = \$p[0][.key]) | ${1:-.}" "$OLD" >"$G/bench/micro-baseline.json"; seal "$G/bench/micro-baseline.json"; }
commit() { git -C "$G" add -A; git -C "$G" commit -q -m "$1"; }
pushed() { out="$(printf 'refs/heads/master %s refs/heads/master %s\n' "${2:-$(git -C "$G" rev-parse HEAD)}" "$1" | r push 2>&1)"; rc=$?; }
jq '{_owed: {lossy: {ratio: 0.4}, close: {ratio: 0.98}}, features: (.features | map_values({ratio: .worst}))}' "$OLD" >"$G/bench/micro-baseline.json"; commit "chore: a baseline as they were"; was="$(git -C "$G" rev-parse HEAD)"
echo easier >"$G/bench/micro/lossy.phg"; measured 'del(._owed.lossy) | .features.lossy.worst = 2 | .features.lossy.best = 2'; commit "chore: a known loss made easier"
pushed "$was"; check "push: ...caught too when the remote's file has no hashes yet" 'fails "lossy: the programs of a known loss changed"'; git -C "$G" reset -q --hard "$was"
r old "$was" >"$TMP/first"; r pairs >"$TMP/gp"; run '{"win":1.29,"near":1.31,"lossy":0.4,"close":0.98,"lossy_repeat":3}' >"$TMP/run"; out="$(r suspects "$TMP/first" "$TMP/run" "$REG" "$TMP/gp")"
check "the first measurement: a hash that was only filled in is no measurement, so a bench below 1.3 is run again" '[[ "$out" == win ]]'
measured; commit "chore: a first baseline"; base="$(git -C "$G" rev-parse HEAD)"; git -C "$G" update-ref refs/remotes/origin/master "$base"
echo x >>"$G/README.md"; commit "docs: words only"
pushed "$base"; check "push: nothing that decides the speed changed" '[[ $rc == 0 && "$out" == *"nothing that decides the speed changed"* ]]'
echo x >>"$G/src/vm/mod.rs"; commit "feat: the engine changes"
pushed "$base"; check "push: an engine that was not measured is REFUSED, with the path and the command" '[[ $rc == 1 && "$out" == *REFUSED* && "$out" == *src/vm/mod.rs* && "$out" == *--verify* && "$out" != *README* ]]'
measured '.features.near.best = 0.9 | .features.near.worst = 0.8'; commit "chore: a measurement that shows a loss"
pushed "$base"; check "push: a loss is REFUSED though it was measured" '[[ $rc == 1 && "$out" == *"FAIL near: loses to PHP"* ]]'
measured; commit "chore: a measurement that is fine"; good="$(git -C "$G" rev-parse HEAD)"
pushed "$base"; check "push: measured, and no bench lost ground" '[[ $rc == 0 && "$out" == *"these sources were measured"* ]]'
out="$(r push </dev/null 2>&1)"; rc=$?; check "push: started by hand, the hook judges HEAD against origin/master" '[[ $rc == 0 && "$out" == *"these sources were measured"* ]]'
git -C "$G" checkout -q "$good~2" 2>/dev/null; out="$(r push </dev/null 2>&1)"; rc=$?; check "push: ...and refuses there too" '[[ $rc == 1 ]]'
out="$(sleep 9 | timeout 6 script -qec "bash '$G/scripts/microbench-ratchet.sh' push" /dev/null 2>&1)"; check "push: ...and does not wait for a terminal to send a list" '[[ "$out" == *REFUSED* ]]'
out="$(CLAUDE_CODE_REMOTE=true r push </dev/null 2>&1)"; rc=$?; check "push: ...but not in a cloud session, which pushes no master" '[[ $rc == 0 && "$out" == *"cloud session"* ]]'; git -C "$G" checkout -q master
echo x >>"$G/src/vm/mod.rs"; pushed "$base"; check "push: what is on the disk but not committed does not matter" '[[ $rc == 0 ]]'; commit "feat: the engine changes again"
pushed "$base"; check "push: a commit after the measurement is REFUSED" '[[ $rc == 1 && "$out" == *"was not measured"* ]]'
pushed "$good"; check "push: ...also when the file is the remote's own" '[[ $rc == 1 && "$out" == *"was not measured"* ]]'
pushed "$base" "$good"; check "push: a commit that is not checked out is REFUSED" '[[ $rc == 1 && "$out" == *"not the one checked out"* ]]'
pushed 1111111111111111111111111111111111111111; check "push: an unknown remote commit is REFUSED" '[[ $rc == 1 && "$out" == *"git fetch"* ]]'
pushed "$Z"; check "push: a remote without master is REFUSED too" '[[ $rc == 1 ]]'
out="$(printf 'refs/tags/v1 %s refs/tags/v1 %s\n' "$good" "$Z" | r push 2>&1)"; rc=$?; check "push: another ref is not judged" '[[ $rc == 0 && "$out" == *"master is not pushed"* ]]'
out="$(printf '(delete) %s refs/heads/old %s\nrefs/heads/master %s refs/heads/master %s\n' "$Z" "$good" "$(git -C "$G" rev-parse HEAD)" "$base" | r push 2>&1)"; rc=$?
check "push: master is found among several refs" '[[ $rc == 1 && "$out" == *"was not measured"* ]]'

printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 && $PASS -gt 0 ]]
