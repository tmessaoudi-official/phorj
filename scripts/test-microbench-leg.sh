#!/usr/bin/env bash
# Behaviour tests for scripts/microbench-leg.sh: when the micro benches are measured and what becomes of it (DEC-597, DEC-910). Run by
# scripts/git-hooks/pre-push. The real gate and the real judge run in a throwaway repository; cargo, the harness, the PHP and the load are
# stand-ins, so there is no build and no timing.
set -uo pipefail
export LC_ALL=C
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PASS=0; FAIL=0
ok()  { printf '  ok   - %s\n' "$1"; PASS=$((PASS + 1)); }
bad() { printf '  FAIL - %s\n' "$1"; FAIL=$((FAIL + 1)); }
check() { if eval "$2"; then ok "$1"; else bad "$1 [$2] exit $rc ${out:0:400}"; fi; }
TMP="$(mktemp -d /tmp/test-microbench-leg-XXXXXX)"; trap 'rm -rf -- "$TMP"' EXIT
for v in $(compgen -e); do case "$v" in MICROBENCH_* | GIT_* | PHORJ_PHP* | PHG_BIN | CLAUDE_CODE_REMOTE) unset "$v" ;; esac; done

export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$TMP/gitconfig"
printf '[user]\n\tname = t\n\temail = t@example.invalid\n[commit]\n\tgpgsign = false\n[init]\n\tdefaultBranch = master\n' >"$GIT_CONFIG_GLOBAL"
R="$TMP/repo"; mkdir -p "$R"/{scripts,docker,src,bench/micro,docs/plans,docs/research/full-audit/raw} "$TMP/bin"
for f in microbench-leg.sh microbench-gate.sh microbench-ratchet.sh microbench-ratchet.jq owed-legs.sh dk; do cp "$ROOT/scripts/$f" "$R/scripts/"; done
cp "$ROOT/compose.yaml" "$R/"; cp "$ROOT/docker/Dockerfile" "$R/docker/"; printf '/target\n/.cargo/config.toml\n' >"$R/.gitignore"
for b in fast slow; do echo "$b" >"$R/bench/micro/$b.phg"; echo "$b" >"$R/bench/micro/$b.php"; done; echo x >"$R/src/lib.rs"; echo x >"$R/src/main.rs"
printf '{"_owed":{"slow":{"ratio":0.5}},"features":{"fast":{"ratio":2,"identical":true},"slow":{"ratio":0.5,"identical":true}}}\n' >"$R/bench/micro-baseline.json"
REG="$R/docs/research/full-audit/raw/C-decisions.md"; echo '| ID | question | ruling |' >"$REG"
S="$R/docs/plans/SLICE-STATE.md"; printf '# Slice state\n\n## DEFECT QUEUE\n' >"$S"
git -C "$R" init -q; (cd "$R" && git add -A && git commit -q -m "chore: the fixture" && for l in microbench microbench-baseline other; do bash scripts/owed-legs.sh record $l pc "an old skip"; done && git add -A && git commit -q -m "docs: three owed legs") >/dev/null
git -C "$R" update-ref refs/remotes/origin/master HEAD; git -C "$R" config phorj.runner host
printf '#!/bin/sh\necho "cargo $*" >>"%s/calls"\n[ -z "$CARGO_FAILS" ] || case "$*" in *"$CARGO_FAILS"*) exit 1;; esac\n[ "$1" != build ] || { [ -z "$BUILD_TOUCH" ] || echo y >>"$BUILD_TOUCH"; mkdir -p target/release; printf "#!/bin/sh\\n" >target/release/phg; chmod +x target/release/phg; }\n' "$TMP" >"$TMP/bin/cargo"
printf '#!/bin/sh\necho "docker $*" >>"%s/calls"\nenv >"%s/docker.env"\nexit 1\n' "$TMP" "$TMP" >"$TMP/bin/docker"
printf '#!/bin/sh\ncase "$*" in *-v*) echo "PHP 9";; esac\nexit 0\n' >"$TMP/php"
# The harness answers from run1, run2, run3 in turn, only the benches it is asked for.
printf '#!/bin/bash\nn=$(cat "$T/n"); n=$((n+1)); echo $n >"$T/n"; shift; echo "run $n: $*" >>"$T/calls"\n[ -z "$TOUCH" ] || echo y >>"$TOUCH"\njq --arg o "$*" "(\\$o | split(\\" \\")) as \\$w | to_entries | map({feature: .key, ratio: .value, identical: (.value != 7)}) | map(select((\\$w | length) == 0 or (.feature as \\$f | \\$w | index(\\$f))))" "$T/run$n"\n' >"$TMP/harness"
chmod +x "$TMP/bin/"* "$TMP/php" "$TMP/harness"; printf '0.10 0 0 1/1 1\n' >"$TMP/low"; printf '9.99 0 0 1/1 1\n' >"$TMP/high"
fresh() { git -C "$R" checkout -q -- .; rm -rf "$R/target" "$R/.cargo"; }
# leg MODE [VAR=value ...]; the three runs are in $r1 $r2 $r3
leg() { local m="$1"; shift; echo 0 >"$TMP/n"; : >"$TMP/calls"; echo "$r1" >"$TMP/run1"; echo "$r2" >"$TMP/run2"; echo "$r3" >"$TMP/run3"
  out="$(cd "$R" && env -u PHORJ_IN_DOCKER PATH="$TMP/bin:$PATH" T="$TMP" PHORJ_PHP="$TMP/php" MICROBENCH_HARNESS="$TMP/harness" MICROBENCH_LOADAVG="$TMP/low" MICROBENCH_SETTLE_SECS=0 "$@" \
    bash scripts/microbench-leg.sh "$m" 2>&1)"; rc=$?; }
unwritten() { git -C "$R" diff --quiet -- bench docs/plans; }
calls() { tr '\n' ';' <"$TMP/calls"; }
r1='{"fast":2,"slow":0.5}'; r2='{}'; r3='{}'
echo "microbench-leg - $ROOT/scripts/microbench-leg.sh"

# -- a measurement ------------------------------------------------------------------------------------------------
fresh; leg --verify; check "--verify: nothing lost ground, the file is written" '[[ $rc == 0 && "$(jq -c ._owed "$R/bench/micro-baseline.json")" == "{\"slow\":{\"floor\":0.5}}" ]]'
check "...the formatting, both lints and the build come first, in that order" '[[ "$(calls)" == "cargo fmt --check;cargo clippy --all-targets --no-default-features -- -D warnings;cargo clippy --all-targets --all-features -- -D warnings;cargo build --release;docker"*"run 1: ;" ]]'
check "...the two old OPEN entries are cleared, another one is not" '[[ "$(grep -c "^- CLEARED microbench" "$S")" == 2 && "$(grep -c "^- OPEN other" "$S")" == 1 && "$(grep -c "^- OPEN" "$S")" == 1 ]]'
check "...and the push of it is allowed" '(cd "$R" && git add -A && git commit -q -m "chore: measured" && bash scripts/microbench-ratchet.sh push </dev/null) >/dev/null 2>&1'
git -C "$R" reset -q --hard origin/master
fresh; r1='{"fast":2,"slow":1.3}'; r2='{"slow":1.2}'; r3='{"slow":1.1}'; leg --verify
check "a loss that seems flipped is measured twice more, alone, and leaves the list" '[[ $rc == 0 && "$(calls)" == *"run 2: slow;"*"run 3: slow;" && "$(jq -c "[._owed, .features.slow.worst, .features.slow.best]" "$R/bench/micro-baseline.json")" == "[{},1.1,1.3]" ]]'
fresh; r1='{"fast":0.9,"slow":0.5}'; r2='{"fast":1.1}'; r3='{"fast":0.9}'; leg --verify; check "a loss that one run does not confirm is noise" '[[ $rc == 0 && "$(jq -c .features.fast.worst "$R/bench/micro-baseline.json")" == 0.9 ]]'
fresh; r2='{"fast":0.8}'; leg --verify; check "a confirmed loss: exit 1, named, nothing written" '[[ $rc == 1 && "$out" == *"FAIL fast: loses to PHP"* && "$out" == *"NOT ALLOWED"* ]] && unwritten'
# the ruling
leg --judge-again; check "--judge-again without a ruling: the same answer, nothing measured or built" '[[ $rc == 1 && ! -s "$TMP/calls" ]] && unwritten'
echo '| DEC-5 | may it | **RULED 2026-12-30** (developer) `SPEED-EXCUSED: fast 0.8` |' >>"$REG"
leg --judge-again; check "--judge-again after a ruling: said, written, with its floor" '[[ $rc == 0 && "$out" == *"DEC-5 fast 0.8"* && "$(calls)" != *cargo* && "$(jq -c "[._owed.fast.floor, ._excused]" "$R/bench/micro-baseline.json")" == "[0.8,[\"DEC-5 fast 0.8\"]]" ]]'
echo z >>"$R/src/lib.rs"; leg --judge-again; check "--judge-again on other sources: exit 3" '[[ $rc == 3 && "$out" == *"other sources"* ]]'
fresh; leg --judge-again; check "--judge-again with nothing kept: exit 3" '[[ $rc == 3 ]]'
# what stops a measurement
r1='{"fast":2,"slow":0.5}'
fresh; leg --verify MICROBENCH_LOADAVG="$TMP/high"; check "a busy PC: exit 3, nothing written" '[[ $rc == 3 && "$out" == *"box is busy"* ]] && unwritten'
fresh; leg --verify TOUCH="$R/src/lib.rs"; check "sources that change during the run: exit 3" '[[ $rc == 3 && "$out" == *"sources changed"* ]]'
fresh; r1='{"fast":7,"slow":0.5}' leg --verify; check "outputs that differ: exit 1" '[[ $rc == 1 && "$out" == *"FAIL fast: output-identity break"* ]] && unwritten'
fresh; leg --verify CARGO_FAILS=all-features; check "a lint that fails: exit 2, before anything is measured" '[[ $rc == 2 && "$(calls)" != *run* ]]'
fresh; leg --verify CLAUDE_CODE_REMOTE=true; check "a cloud session: refused, nothing built" '[[ $rc == 2 && ! -s "$TMP/calls" ]]'
fresh; mkdir "$R/.cargo"; echo x >"$R/.cargo/config.toml"; leg --verify; check "a cargo config git does not hold: refused, nothing built" '[[ $rc == 2 && "$out" == *".cargo/config.toml"* && ! -s "$TMP/calls" ]]'
fresh; echo x >"$R/src/lib.rs.orig"; echo x >"$R/src/tests.rs"; leg --verify; check "a source file git does not know: refused and named, nothing built (one that does not count is no matter)" '[[ $rc == 2 && "$out" == *"src/lib.rs.orig"* && "$out" != *"src/tests.rs"* && ! -s "$TMP/calls" ]] && unwritten'
git -C "$R" add -N src/lib.rs.orig; leg --verify; check "...once it is added it is measured" '[[ $rc == 0 ]]'; git -C "$R" reset -q; rm -f "$R/src/lib.rs.orig" "$R/src/tests.rs"
fresh; git -C "$R" update-ref -d refs/remotes/origin/master; leg --verify; check "no origin/master to judge against: exit 2, nothing built" '[[ $rc == 2 && "$out" == *"origin/master"* && ! -s "$TMP/calls" ]] && unwritten'; git -C "$R" update-ref refs/remotes/origin/master HEAD
fresh; echo '| DEC-6 | may it | **RULED** `SPEED-EXCUSED: fats 0.8` |' >>"$REG"; leg --verify CARGO_FAILS=fmt; check "what the register excuses is said before anything is built" '[[ "$out" == *"DEC-6 fats 0.8 (no such bench)"* ]]'; fresh
leg ""; check "no mode: usage, exit 2" '[[ $rc == 2 ]]'
for f in fmt all-features; do fresh; leg --verify CARGO_FAILS=$f; check "what the commit or the push would refuse ($f): exit 2, nothing measured" '[[ $rc == 2 && "$(calls)" != *run* ]]'; done
fresh; leg --verify BUILD_TOUCH="$R/src/lib.rs"; check "sources that the build changes: exit 3, before anything is measured" '[[ $rc == 3 && "$out" == *"sources changed"* && "$(calls)" != *run* ]]'
# what is left in the shell
fresh; leg --verify PHORJ_IN_DOCKER=1; check "in the image a stand-in named by a variable is dropped (no harness, no fake load)" '[[ "$(calls)" != *"run 1"* ]]'
git -C "$R" config --unset phorj.runner; : >"$TMP/docker.env"
leg --verify MICROBENCH_RUNS=1 RUSTFLAGS=-Cx CARGO_PROFILE_RELEASE_LTO=off PHG_BIN=/x GIT_DIR_X=1 DK_NO_BUILD=1 MICROBENCH_CPU=3
check "on the PC it runs in the image (docker is asked, never a host cargo)" '[[ $rc != 0 && "$(calls)" == *docker* && "$(calls)" != *cargo* ]]'
check "...and hands on none of the shell's variables but the harmless ones" '! grep -qE "^(MICROBENCH_RUNS|MICROBENCH_HARNESS|MICROBENCH_LOADAVG|RUSTFLAGS|CARGO_PROFILE_RELEASE_LTO|PHG_BIN|GIT_DIR_X|DK_NO_BUILD|PHORJ_PHP)=" "$TMP/docker.env" && grep -qx "MICROBENCH_CPU=3" "$TMP/docker.env"'
git -C "$R" config phorj.runner host

# -- a cloud push --------------------------------------------------------------------------------------------------
# The hook builds the release binary before this leg.
fresh; mkdir -p "$R/target/release"; printf '#!/bin/sh\n' >"$R/target/release/phg"; chmod +x "$R/target/release/phg"
leg --identity CLAUDE_CODE_REMOTE=true MICROBENCH_LOADAVG="$TMP/high"; check "--identity: measured on a busy machine, the speed is printed OWED, nothing written" '[[ $rc == 0 && "$(calls)" == *"run 1"* && "$out" == *"OWED (DEC-597): the speed"* ]] && unwritten'
r1='{"fast":0.1,"slow":0.1}'; leg --identity; check "--identity: a loss is no verdict there" '[[ $rc == 0 ]]'
r1='{"fast":7}'; leg --identity; check "--identity: outputs that differ stop the push" '[[ $rc == 1 && "$out" == *"output-identity break"* ]]'
leg --identity PHORJ_PHP=/absent; check "--identity: no PHP to compare with is OWED, not a held push" '[[ $rc == 0 && "$out" == *"outputs and speed"* ]]'
printf '#!/bin/sh\necho "microbench: phg failed on fast (exit 101): a phorj defect, not infra" >&2\nexit 3\n' >"$TMP/crash"; leg --identity MICROBENCH_HARNESS="$TMP/crash"; check "--identity: a phg that fails stops the push" '[[ $rc == 2 ]]'
printf '#!/bin/sh\nexit 2\n' >"$TMP/crash"; leg --identity MICROBENCH_HARNESS="$TMP/crash"; check "--identity: ...so does a harness that ends without a word" '[[ $rc == 2 ]]'

printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 && $PASS -gt 0 ]]
