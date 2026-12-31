#!/usr/bin/env bash
# Behaviour tests for scripts/microbench-gate.sh, one measurement of the micro benches: which PHP it takes, when it does not measure,
# what it writes, and that an output-identity break fails everywhere. Run by scripts/git-hooks/pre-push. No docker, no php, no
# timing: stand-ins answer. The gate runs from a throwaway root, because the real scripts/toolchain.env would swap a stand-in
# PHP for the box's own. The rules on the ratios have their own suite, test-microbench-ratchet.sh.
set -uo pipefail
export LC_ALL=C
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PASS=0; FAIL=0
ok()  { printf '  ok   - %s\n' "$1"; PASS=$((PASS + 1)); }
bad() { printf '  FAIL - %s\n' "$1"; FAIL=$((FAIL + 1)); }
check() { if eval "$2"; then ok "$1"; else bad "$1 [$2] exit $rc ${out:0:400}"; fi; }
TMP="$(mktemp -d /tmp/test-microbench-gate-XXXXXX)"; trap 'rm -rf -- "$TMP"' EXIT
for v in $(compgen -e); do case "$v" in MICROBENCH_* | GIT_* | PHORJ_PHP* | PHG_BIN | CLAUDE_CODE_REMOTE) unset "$v" ;; esac; done

G="$TMP/g"; mkdir -p "$G/scripts" "$G/docker" "$G/bench/micro" "$TMP/nodock" "$TMP/dock"
cp "$ROOT/scripts/microbench-gate.sh" "$ROOT/scripts/microbench.sh" "$G/scripts/"; printf 'ARG PHP_MINOR=9.9\n' >"$G/docker/Dockerfile"
# A PHP that answers the gate's questions: <path> <exit of the debug one> <of the thread-safe one> <of the JIT one>
mkphp() { printf '#!/bin/sh\ncase "$*" in *PHP_DEBUG*) exit %s;; *PHP_ZTS*) exit %s;; *opcache_get_status*) exit %s;; *-v*) echo "PHP 9.9.1 (cli) $0"; echo more;; esac\nexit 0\n' "$2" "$3" "$4" >"$1"; chmod +x "$1"; }
mkphp "$TMP/php-ok" 0 0 0; mkphp "$TMP/php-debug" 1 0 0; mkphp "$TMP/php-zts" 0 1 0; mkphp "$TMP/php-nojit" 0 0 1
printf '#!/bin/sh\nexit 1\n' >"$TMP/nodock/docker"
printf '#!/bin/sh\necho "$*" >>"%s/docker.calls"\ncase "$*" in *"php -v"*) echo "PHP 9.9.2 (cli) image";; image*) echo "php@sha256:abc";; esac\nexit 0\n' "$TMP" >"$TMP/dock/docker"
printf '#!/bin/sh\nexit 0\n' >"$TMP/phg"
printf '#!/bin/sh\necho "called $*" >>"%s/harness.calls"\n[ -z "$BUSY_AFTER" ] || cp "$BUSY_AFTER" "$MICROBENCH_LOADAVG"\ncat "$HARNESS_JSON"\n' "$TMP" >"$TMP/harness"
chmod +x "$TMP/nodock/docker" "$TMP/dock/docker" "$TMP/phg" "$TMP/harness"
printf '[{"feature":"alpha","ratio":1.5,"identical":true},{"feature":"beta","ratio":0.2,"identical":true}]\n' >"$TMP/fine.json"
jq '.[1].identical = false' "$TMP/fine.json" >"$TMP/differs.json"; echo '[]' >"$TMP/none.json"
printf '0.10 0 0 1/1 1\n' >"$TMP/low"; printf '9.99 0 0 1/1 1\n' >"$TMP/high"; printf '0.71 0 0 1/1 1\n' >"$TMP/over"
# g [VAR=value ...] -- [bench ...]
g() {
  local e=(); while [[ $# -gt 0 && "$1" != -- ]]; do e+=("$1"); shift; done; shift || true
  : >"$TMP/harness.calls"; : >"$TMP/docker.calls"; rm -f "$TMP/out"; cp "$TMP/low" "$TMP/load"
  out="$(env PATH="$TMP/nodock:$PATH" PHORJ_PHP="$TMP/php-ok" PHG_BIN="$TMP/phg" MICROBENCH_HARNESS="$TMP/harness" HARNESS_JSON="$TMP/fine.json" \
    MICROBENCH_LOADAVG="$TMP/load" MICROBENCH_SETTLE_SECS=0 "${e[@]}" bash "$G/scripts/microbench-gate.sh" "$TMP/out" "$@" 2>&1)"; rc=$?
}
ran() { [[ -s "$TMP/harness.calls" ]]; }
nothing() { [[ ! -e "$TMP/out" ]]; }
echo "microbench-gate - $ROOT/scripts/microbench-gate.sh"

g --; check "a quiet box and a fit PHP: measured, no judgement on a losing ratio" '[[ $rc == 0 && "$(jq -c "[.run[].ratio]" "$TMP/out")" == "[1.5,0.2]" ]]'
check "...with the PHP it was measured on" '[[ "$(jq -r .php.source "$TMP/out")" == "$TMP/php-ok" && "$(jq -r .php.build "$TMP/out")" == "PHP 9.9.1 (cli) $TMP/php-ok" ]]'
g -- alpha beta; check "named benches are the only ones measured" 'grep -qx "called --json alpha beta" "$TMP/harness.calls"'
out="$(bash "$G/scripts/microbench-gate.sh" 2>&1)"; rc=$?; check "no file to write to: usage, exit 2" '[[ $rc == 2 ]]'
# which PHP
g PHORJ_PHP_SOURCE="docker php:9.9-cli" --; check "the image says which PHP its own binary is" '[[ "$(jq -r .php.source "$TMP/out")" == "docker php:9.9-cli" ]]'
g PHORJ_PHP_SOURCE="docker php:9.9-cli" MICROBENCH_PHP_BIN="$TMP/php-zts" --; check "...and that name covers no other PHP" '[[ $rc == 0 && "$(jq -r .php.source "$TMP/out")" == "$TMP/php-zts" ]]'
check "a thread-safe PHP is taken, with a note" '[[ "$out" == *"thread-safe (ZTS)"* ]]'
g MICROBENCH_PHP_BIN="$TMP/php-debug" --; check "a DEBUG PHP somebody chose is refused, exit 2" '[[ $rc == 2 && "$out" == *"DEBUG build"* ]] && ! ran && nothing'
g PHORJ_PHP="$TMP/php-debug" --; check "a DEBUG PHP found by itself: could not measure, exit 3" '[[ $rc == 3 && "$out" == *"COULD NOT MEASURE"*DEBUG* ]] && ! ran && nothing'
g PHORJ_PHP="$TMP/absent" --; check "no PHP at all: exit 3" '[[ $rc == 3 ]] && ! ran'
g PHORJ_PHP="$TMP/php-nojit" --; check "a PHP without JIT: exit 3" '[[ $rc == 3 && "$out" == *"no JIT"* ]] && ! ran'
g PHORJ_PHP="$TMP/php-nojit" MICROBENCH_IDENTITY_ONLY=1 --; check "...but outputs can be compared on it (a cloud session)" '[[ $rc == 0 ]] && ran'
g PATH="$TMP/dock:$PATH" MICROBENCH_IDENTITY_ONLY=1 --; check "...where docker, which may have no image, is not asked" '[[ $rc == 0 ]] && ran && [[ ! -s "$TMP/docker.calls" ]]'
g PATH="$TMP/dock:$PATH" --; check "docker that answers: the image of the Dockerfile's minor, its build and digest" \
  '[[ $rc == 0 && "$(jq -c .php "$TMP/out")" == "{\"source\":\"docker php:9.9-cli\",\"build\":\"PHP 9.9.2 (cli) image\",\"digest\":\"php@sha256:abc\"}" ]]'
g PHG_BIN="$TMP/absent" --; check "no release binary: exit 3" '[[ $rc == 3 && "$out" == *"release binary"* ]] && ! ran'
# the quiet box
g MICROBENCH_LOADAVG="$TMP/high" --; check "a busy box: exit 3, the harness never runs" '[[ $rc == 3 && "$out" == *"box is busy"* ]] && ! ran && nothing'
g MICROBENCH_LOADAVG="$TMP/over" --; check "...0.7 is the limit" '[[ $rc == 3 ]] && ! ran'
g MICROBENCH_LOADAVG="$TMP/high" MICROBENCH_MAX_LOAD=1000 --; check "...which the cloud run lifts" '[[ $rc == 0 ]] && ran'
g BUSY_AFTER="$TMP/high" --; check "a box that got busy during the run: exit 3, nothing written" '[[ $rc == 3 && "$out" == *"got busy"* ]] && ran && nothing'
printf '1.80 0 0 1/1 1\n' >"$TMP/own"; g BUSY_AFTER="$TMP/own" --; check "...the run's own core does not count" '[[ $rc == 0 ]]'
# what the run says
g HARNESS_JSON="$TMP/differs.json" --; check "outputs that differ fail, by name, exit 1" '[[ $rc == 1 && "$out" == *"FAIL beta: output-identity break"* && "$out" != *"FAIL alpha"* ]] && nothing'
g HARNESS_JSON="$TMP/differs.json" MICROBENCH_IDENTITY_ONLY=1 --; check "...in a cloud session too" '[[ $rc == 1 ]]'
g HARNESS_JSON="$TMP/none.json" --; check "a run of nothing is a setup error" '[[ $rc == 2 ]] && nothing'
printf '#!/bin/sh\necho "docker died" >&2\nexit 2\n' >"$TMP/dead"; g MICROBENCH_HARNESS="$TMP/dead" PATH="$TMP/dock:$PATH" --; check "a docker that dies under the harness: exit 3" '[[ $rc == 3 && "$out" == *"docker died"* ]] && nothing'
g MICROBENCH_HARNESS="$TMP/dead" --; check "with a local PHP that answered, a harness that fails is a defect: exit 2" '[[ $rc == 2 && "$out" == *"docker died"* ]] && nothing'
# the real harness: what is a defect of the repository is never "could not measure"
printf '#!/bin/sh\necho "thread main panicked" >&2\nexit 101\n' >"$TMP/crash"; chmod +x "$TMP/crash"
real() { g MICROBENCH_HARNESS="$G/scripts/microbench.sh" MICROBENCH_PHP_BIN="$TMP/php-ok" "$@"; }
touch "$G/bench/micro/alone.phg"; real --; check "a .phg without its .php: exit 2" '[[ $rc == 2 && "$out" == *"alone.phg has no alone.php"* ]]'
touch "$G/bench/micro/alone.php"; real PHG_BIN="$TMP/crash" --; check "a phg that fails: exit 2, named" '[[ $rc == 2 && "$out" == *"phg failed on alone"* ]]'
printf '#!/bin/sh\nprintf "alone\\t5\\t1\\n"\n' >"$TMP/answers"; printf '#!/bin/sh\nprintf "oops\\nalone\\t5\\t1\\n"\n' >"$TMP/chatty"; chmod +x "$TMP/answers" "$TMP/chatty"
sed 's/^exit 0$/exit 255/' "$TMP/php-ok" >"$TMP/php-dies"; chmod +x "$TMP/php-dies"
real PHG_BIN="$TMP/answers" MICROBENCH_PHP_BIN="$TMP/php-dies" --; check "a PHP program that dies: exit 2, named" '[[ $rc == 2 && "$out" == *"php failed on alone"* ]] && nothing'
real PHG_BIN="$TMP/answers" --; check "a PHP program that prints nothing: exit 2, named" '[[ $rc == 2 && "$out" == *"php printed no result on alone"* ]] && nothing'
real PHG_BIN="$TMP/chatty" --; check "a phg that prints more than its result: exit 2, named" '[[ $rc == 2 && "$out" == *"phg printed no result on alone"* ]] && nothing'
printf '#!/bin/sh\nprintf "alone\\t5\\t1\\tmore\\n"\n' >"$TMP/wider"; chmod +x "$TMP/wider"
real PHG_BIN="$TMP/wider" --; check "a phg that prints a fourth column: exit 2, named" '[[ $rc == 2 && "$out" == *"phg printed no result on alone"* ]] && nothing'
# the table: a bench with repeated input is scored like every other
printf '#!/bin/sh\nn=$(basename "$2" .phg)\nprintf "%%s\\t9\\t1\\n" "$n"\n' >"$TMP/slow"; chmod +x "$TMP/slow"
printf '#!/bin/sh\nfor a; do case "$a" in *.php) printf "%%s\\t5\\t1\\n" "$(basename "$a" .php)";; esac; done\n' >"$TMP/php-fast"; chmod +x "$TMP/php-fast"
touch "$G/bench/micro/again_repeat.phg" "$G/bench/micro/again_repeat.php"
out="$(PHG_BIN="$TMP/slow" MICROBENCH_PHP_BIN="$TMP/php-fast" bash "$G/scripts/microbench.sh" 2>&1)"; rc=$?
check "a loss is called LOSS, with repeated input too" '[[ $rc == 0 && "$(grep -c "LOSS$" <<<"$out")" == 2 ]]'
real -- typo; check "a bench that does not exist: exit 2" '[[ $rc == 2 && "$out" == *"no micro named"* ]]'

printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 && $PASS -gt 0 ]]
