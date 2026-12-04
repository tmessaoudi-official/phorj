#!/usr/bin/env bash
# Test suite for validate-infra.sh (DEC-388) — the Rule-7 infra Coverage gate.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TOOL="$HERE/validate-infra.sh"
PASS=0; FAIL=0
ok()  { printf '  ok   — %s\n' "$1"; PASS=$((PASS + 1)); }
bad() { printf '  FAIL — %s\n' "$1"; FAIL=$((FAIL + 1)); }

TMP=$(mktemp -d /tmp/test-validate-infra-XXXXXX)
trap 'rm -rf "$TMP"' EXIT

mkrepo() { # $1 = dir ; creates a minimal repo with tracked infra files
  local r="$1"
  mkdir -p "$r"/{scripts,.github/workflows,.claude}
  printf '[package]\nname = "phorj"\n' > "$r/Cargo.toml"
  mkdir -p "$r/docs/plans" && printf '# cursor\n' > "$r/docs/plans/SLICE-STATE.md"
  printf '#!/usr/bin/env bash\nset -euo pipefail\necho fine\n' > "$r/scripts/good.sh"
  printf 'name: ci\non: [push]\njobs:\n  a:\n    runs-on: ubuntu-latest\n' > "$r/.github/workflows/ci.yml"
  printf '{"permissions":{"allow":[]}}\n' > "$r/.claude/settings.json"
  ( cd "$r" && git init -q . && git add -A && git -c user.email=t@t -c user.name=t commit -qm init ) 2>/dev/null
}

echo "== validate-infra.sh =="
if [[ ! -f "$TOOL" ]]; then bad "tool exists at $TOOL"; printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"; exit 1; fi
ok "tool exists"
bash -n "$TOOL" && ok "bash -n parses" || bad "bash -n parses"

# ── 1. A clean tree passes, exit 0, and emits the Rule-7 evidence table ──────────────────
R="$TMP/clean"; mkrepo "$R"
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -eq 0 ]] && ok "exit 0 on a clean tree" || bad "exit 0 on a clean tree (got $rc: $out)"
grep -qiE 'coverage' <<<"$out" && ok "emits a Coverage evidence section (Rule 7)" || bad "emits a Coverage evidence section"
grep -qF 'scripts/good.sh' <<<"$out" && ok "checks tracked shell scripts" || bad "checks tracked shell scripts"
grep -qF '.github/workflows/ci.yml' <<<"$out" && ok "checks workflow YAML" || bad "checks workflow YAML"
grep -qF '.claude/settings.json' <<<"$out" && ok "checks tracked JSON" || bad "checks tracked JSON"

# ── 2. A shell syntax error FAILS the gate (this is the whole point) ─────────────────────
R="$TMP/badsh"; mkrepo "$R"
printf '#!/usr/bin/env bash\nif [ 1 -eq 1 ]; then\n  echo unterminated\n' > "$R/scripts/broken.sh"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -ne 0 ]] && ok "non-zero exit on a shell syntax error" || bad "non-zero exit on a shell syntax error"
grep -qiE 'fail' <<<"$out" && ok "names the failing shell file" || bad "names the failing shell file"

# ── 2a. A script run by its name must be executable IN THE INDEX ─────────────────────────
# This repo sets core.fileMode=false, so `git add` records a new file 100644 whatever the disk says:
# scripts/dk landed that way (efa88579) and every hook and CI step calling `scripts/dk …` would have
# died with "Permission denied" on a fresh clone. An extensionless file with a shebang is run by name.
R="$TMP/exec"; mkrepo "$R"
printf '#!/usr/bin/env bash\necho run-me\n' > "$R/scripts/runner"
printf '#!/usr/bin/env bash\necho sourced\n' > "$R/scripts/lib.sh"
( cd "$R" && git add -A && git update-index --chmod=-x scripts/runner scripts/lib.sh \
  && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -ne 0 ]] && ok "an extensionless shebang file tracked 100644 FAILS" || bad "100644 runner passed: $out"
grep -qF 'scripts/runner' <<<"$out" && ok "…and the failure names it" || bad "exec failure does not name the file: $out"
grep -qF 'FAIL scripts/lib.sh' <<<"$out" && bad "a .sh file (run as bash x.sh) was flagged" || ok "a .sh file tracked 100644 is not flagged"
( cd "$R" && git update-index --chmod=+x scripts/runner && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -eq 0 ]] && ok "the same file tracked 100755 passes" || bad "100755 runner failed: $out"
grep -qE 'executable in the index \| 1/1' <<<"$out" && ok "the scan counted the one runner (not dark)" || bad "exec scan count missing: $out"

# ── 2c. A tool version a workflow restates must equal docker/Dockerfile's ARG ────────────
# The Dockerfile is the one place a tool version is written; stub-registry.yml (which publishes, so it
# is never dispatched to try) keeps its own ZIG_VERSION/ZIG_SHA256 env. A bump of one alone is drift.
R="$TMP/drift"; mkrepo "$R"; mkdir -p "$R/docker"
printf 'FROM scratch\nARG ZIG_VERSION=0.17.1\nARG ZIG_SHA256=aaa\n' > "$R/docker/Dockerfile"
printf 'name: s\non: [workflow_dispatch]\nenv:\n  ZIG_VERSION: "0.17.1"\n  ZIG_SHA256: "bbb"\njobs:\n  a:\n    runs-on: ubuntu-latest\n' > "$R/.github/workflows/stub.yml"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -ne 0 ]] && ok "a workflow sha that differs from the Dockerfile ARG FAILS" || bad "drifted ZIG_SHA256 passed: $out"
grep -qE 'stub\.yml.*ZIG_SHA256' <<<"$out" && ok "…naming the file and the variable" || bad "drift failure unnamed: $out"
sed -i 's/"bbb"/"aaa"/' "$R/.github/workflows/stub.yml"
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -eq 0 ]] && ok "equal values pass" || bad "equal versions failed: $out"
grep -qE 'tool versions match docker/Dockerfile \| 2/2' <<<"$out" && ok "both restated values were compared (not dark)" || bad "drift scan count missing: $out"

# ── 2d. Every PHP minor compose, a workflow or the image action names is the Dockerfile's ─
# docker/Dockerfile names the primary oracle (PHP_MINOR) and the second gate (FLOOR_PHP_MINOR, DEC-592); compose,
# ci.yml and the image action repeat them as literals (neither can read an ARG). Step 1c of the php86 plan moved the
# oracle from 8.5 to 8.6: a literal left behind would build the wrong image under a right-looking name.
R="$TMP/minors"; mkrepo "$R"; mkdir -p "$R/docker" "$R/.github/actions/img"
printf 'ARG PHP_MINOR=8.6\nARG FLOOR_PHP_MINOR=8.5\nFROM php:${PHP_MINOR}-cli-trixie\n' > "$R/docker/Dockerfile"
cat > "$R/compose.yaml" <<'EOF'
services:
  dev:
    build:
      args:
        PHP_MINOR: "8.6"
    image: phorj-dev:php8.6
  dev85:
    extends: dev
    build:
      args:
        PHP_MINOR: "8.5"
    image: phorj-dev:php8.5
EOF
printf 'name: g\non: [push]\njobs:\n  a:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: ./.github/actions/img\n        with:\n          php-minor: '"'"'8.5'"'"'\n' > "$R/.github/workflows/g.yml"
printf 'name: img\ninputs:\n  php-minor:\n    description: d\n    default: "8.6"\n  cache-key:\n    required: true\nruns:\n  using: composite\n  steps: []\n' > "$R/.github/actions/img/action.yml"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -eq 0 ]] && ok "minors that are the Dockerfile's pass" || bad "consistent minors failed: $out"
grep -qE 'PHP minors match docker/Dockerfile \| 6/6' <<<"$out" && ok "all six values were compared (not dark)" || bad "minor scan count missing: $out"
minor_case() { # $1 = label, $2 = file, $3 = sed expression that breaks it, $4 = what the failure must name
  local r="$TMP/minors-$5"; cp -a "$R" "$r"; sed -i "$3" "$r/$2"
  ( cd "$r" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
  out=$(cd "$r" && bash "$TOOL" 2>&1); rc=$?
  if [[ $rc -ne 0 ]] && grep -qE "$4" <<<"$out"; then ok "$1"; else bad "$1 (rc $rc): $out"; fi
}
minor_case "a workflow php-minor the Dockerfile does not name FAILS" .github/workflows/g.yml "s/'8.5'/'8.4'/" 'g\.yml.*php-minor.*8\.4' wf
minor_case "compose's default service on the floor, not the oracle, FAILS" compose.yaml '0,/"8.6"/s//"8.5"/' 'compose\.yaml.*dev.*8\.5.*8\.6' dev
minor_case "a compose image tag that is not its PHP_MINOR FAILS" compose.yaml 's/phorj-dev:php8.5/phorj-dev:php8.6/' 'compose\.yaml.*dev85.*image' tag
minor_case "the image action's default on the floor FAILS" .github/actions/img/action.yml 's/"8.6"/"8.5"/' 'action\.yml.*default.*8\.5' act
printf '#!/usr/bin/env bash\nservice=dev image=phorj-dev:php8.6 php_ver=""\ncase "$1" in\n  8.6) service=dev ;;\n  8.5) service=dev85 image=phorj-dev:php8.5 ;;\nesac\n' > "$R/scripts/dk"; chmod +x "$R/scripts/dk"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -eq 0 ]] && grep -qE 'PHP minors match docker/Dockerfile \| 10/10' <<<"$out" && ok "scripts/dk's default image and its --php arms are compared too" || bad "dk default image or arms not compared: $out"
minor_case "scripts/dk's default image on the floor FAILS" scripts/dk '0,/php8.6/s//php8.5/' 'scripts/dk default image.*php8\.5' dk
minor_case "a scripts/dk --php arm for a minor the Dockerfile does not name FAILS" scripts/dk 's/8.5) service=dev85 image=phorj-dev:php8.5/8.4) service=dev85 image=phorj-dev:php8.4/' 'scripts/dk --php 8\.4 arm' dkarm
minor_case "a scripts/dk --php arm whose image is another minor FAILS" scripts/dk 's/image=phorj-dev:php8.5 ;;/image=phorj-dev:php8.6 ;;/' 'scripts/dk --php 8\.5 arm image' dkimg
minor_case "the scripts/dk arm selecting compose's dev on the floor FAILS" scripts/dk 's/8.6) service=dev ;;/8.5) service=dev ;;/' "scripts/dk --php 8\\.5 arm \\(compose's dev\\)" dkdev
R2="$TMP/minors-dark"; cp -a "$R" "$R2"; rm "$R2/compose.yaml" "$R2/.github/workflows/g.yml" "$R2/.github/actions/img/action.yml" "$R2/scripts/dk"
( cd "$R2" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R2" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -ne 0 ]] && grep -qiE 'minor.*(zero|0 values)' <<<"$out" && ok "a Dockerfile PHP_MINOR with nothing to compare FAILS (dark, not clean)" || bad "dark minor scan passed: $out"

# ── 2b. A pinned php-oracle path FAILS — and a pin in a NON-hook script fails too ────────
# The check shipped 2026-08-20 with no test and, in this harness's fixture, scanned ZERO files while
# printing a pass — the probe-that-cannot-fail shape. These cases are the guard against it going
# dark again: one red per scanned surface, one green proving comments are not flagged, and an
# explicit assertion that the scan inspected a non-zero number of files.
# Assembled, never written literally: this file is itself scanned by the check under test, and a
# literal pin here would (correctly) fail the gate. The FIXTURE gets the full literal; the harness
# source does not.
PINPATH="/stack/tools/phpbrew/php/php-8.5.${PINPATCH:-8}/bin/php"
R="$TMP/pinhook"; mkrepo "$R"
mkdir -p "$R/scripts/git-hooks"
printf '#!/usr/bin/env bash\nexport PHORJ_PHP=%s\n' "$PINPATH" > "$R/scripts/git-hooks/pre-push"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -ne 0 ]] && ok "non-zero exit on a pinned php path in a git hook" || bad "non-zero exit on a pinned php path in a git hook (got $rc)"
grep -qF 'pinned php path' <<<"$out" && ok "names the pin" || bad "names the pin"

R="$TMP/pinscript"; mkrepo "$R"
printf '#!/usr/bin/env bash\nPHP=%s\necho "$PHP"\n' "$PINPATH" > "$R/scripts/perf-thing.sh"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -ne 0 ]] && ok "non-zero exit on a pinned php path in an ordinary script" || bad "non-zero exit on a pinned php path in an ordinary script (got $rc)"

# The real line number, not one from a comment-stripped stream.
R="$TMP/pinline"; mkrepo "$R"
{ printf '#!/usr/bin/env bash\n'; for _ in $(seq 8); do printf '# filler comment\n'; done
  printf 'PHP=%s\n' "$PINPATH"; } > "$R/scripts/deep.sh"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1)
grep -qF 'deep.sh: pinned php path — 10:' <<<"$out" \
  && ok "reports the file's real line number (10), not the filtered-stream one" \
  || bad "reports the file's real line number; got: $(grep -F 'deep.sh' <<<"$out" | head -1)"

# A pin named only inside a COMMENT is documentation (toolchain.env's own root-cause narrative
# names the stale versions) and must not fail the gate.
R="$TMP/pincomment"; mkrepo "$R"
printf '#!/usr/bin/env bash\n# we used to pin %s here\necho ok\n' "$PINPATH" > "$R/scripts/documented.sh"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -eq 0 ]] && ok "a pin mentioned in a comment does not fail the gate" || bad "a pin in a comment wrongly failed (got $rc)"
grep -qE '\| no pinned php oracle \| [0-9]+/[1-9][0-9]* clean \|' <<<"$out" \
  && ok "the pin scan inspected a non-zero number of files" \
  || bad "the pin scan inspected ZERO files (dark check): $(grep -F 'no pinned php oracle' <<<"$out")"

# ── 3. Malformed YAML FAILS ──────────────────────────────────────────────────────────────
R="$TMP/badyml"; mkrepo "$R"
printf 'name: ci\non: [push\njobs:\n  a: {{{\n' > "$R/.github/workflows/broken.yml"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -ne 0 ]] && ok "non-zero exit on malformed YAML" || bad "non-zero exit on malformed YAML"

# ── 4. Malformed JSON FAILS — settings.json breaking silently is the real-world case ─────
R="$TMP/badjson"; mkrepo "$R"
printf '{"permissions": {"allow": [,]}}\n' > "$R/.claude/settings.json"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
out=$(cd "$R" && bash "$TOOL" 2>&1); rc=$?
[[ $rc -ne 0 ]] && ok "non-zero exit on malformed JSON" || bad "non-zero exit on malformed JSON"

# ── 5. Absent optional tools must SKIP LOUD, never be reported as a pass ─────────────────
R="$TMP/clean2"; mkrepo "$R"
out=$(cd "$R" && bash "$TOOL" 2>&1)
if command -v shellcheck >/dev/null 2>&1; then
  ok "shellcheck present — nothing to skip"
else
  grep -qiE 'skip.*shellcheck|shellcheck.*(absent|skip|not installed)' <<<"$out" \
    && ok "declares shellcheck SKIPPED out loud" || bad "silently omits shellcheck instead of skipping loud"
fi

# ── 6. --quiet suppresses the table but keeps the exit code (for hook use) ───────────────
R="$TMP/clean3"; mkrepo "$R"
out=$(cd "$R" && bash "$TOOL" --quiet 2>&1); rc=$?
[[ $rc -eq 0 ]] && ok "--quiet exits 0 on a clean tree" || bad "--quiet exits 0 on a clean tree"
[[ $(wc -l <<<"$out") -lt 6 ]] && ok "--quiet is actually quiet" || bad "--quiet printed $(wc -l <<<"$out") lines"
R="$TMP/badsh2"; mkrepo "$R"
printf '#!/usr/bin/env bash\nwhile true; do\n' > "$R/scripts/broken.sh"
( cd "$R" && git add -A && git -c user.email=t@t -c user.name=t commit -qm x ) 2>/dev/null
( cd "$R" && bash "$TOOL" --quiet >/dev/null 2>&1 ); rc=$?
[[ $rc -ne 0 ]] && ok "--quiet still fails on a broken file" || bad "--quiet swallowed a failure"

# ── 7. Read-only, checked BEHAVIOURALLY: the tree must be byte-identical afterwards ──────
# (A grep for redirects is the wrong test — `>/dev/null` is read-only. Compare the tree instead.)
R="$TMP/readonly"; mkrepo "$R"
before=$(cd "$R" && find . -path ./.git -prune -o -type f -exec sha256sum {} \; | sort | sha256sum)
before_status=$(cd "$R" && git status --porcelain)
( cd "$R" && bash "$TOOL" >/dev/null 2>&1 )
after=$(cd "$R" && find . -path ./.git -prune -o -type f -exec sha256sum {} \; | sort | sha256sum)
after_status=$(cd "$R" && git status --porcelain)
[[ "$before" == "$after" ]] && ok "tree is byte-identical after running (read-only)" \
                            || bad "tool MODIFIED the tree"
[[ "$before_status" == "$after_status" ]] && ok "nothing staged or newly untracked" \
                            || bad "tool changed git status"
# And explicitly: it must never invoke git write commands.
if grep -qE 'git (add|commit|push|checkout|reset)' "$TOOL"; then
  bad "tool invokes a git write command"
else
  ok "tool invokes no git write commands"
fi

printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 ]]
