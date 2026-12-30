#!/usr/bin/env bash
# Behaviour tests for scripts/owed-legs.sh, the durable OWED list (DEC-597). Run by scripts/git-hooks/pre-push.
#   - record is idempotent per leg (the oldest commit is kept), the line passes doc-guards G3, clear turns OPEN into
#     CLEARED, list prints only OPEN entries;
#   - check-staged, through a REAL pathspec commit with the hook installed, refuses a deleted OPEN entry and a new entry
#     left out of the commit, and accepts both once staged;
#   - a cloud pre-push is never refused for an owed leg.
# Throwaway repos; no network, no timing, nothing written outside $TMP. The speed legs have suites of their own
# (test-microbench-ratchet, -gate, -leg).
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(git -C "$HERE" rev-parse --show-toplevel)"
PASS=0; FAIL=0
ok()  { printf '  ok   — %s\n' "$1"; PASS=$((PASS + 1)); }
bad() { printf '  FAIL — %s\n' "$1"; FAIL=$((FAIL + 1)); }
check() { if eval "$2"; then ok "$1"; else bad "$1 [$2]"; fi; }
TMP=$(mktemp -d /tmp/test-owed-legs-XXXXXX)
trap 'rm -rf "$TMP"' EXIT
# A hook or a cloud session hands git variables down; the throwaway repos below must see only themselves.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_CONFIG_COUNT GIT_CONFIG_PARAMETERS CLAUDE_CODE_REMOTE
for v in "${!GIT_CONFIG_KEY_@}" "${!GIT_CONFIG_VALUE_@}"; do unset "$v"; done
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$TMP/gitconfig"
printf '[user]\n\tname = t\n\temail = t@example.invalid\n[commit]\n\tgpgsign = false\n' >"$GIT_CONFIG_GLOBAL"
echo "owed-legs — $ROOT/scripts/owed-legs.sh"

# A throwaway repo shaped like phorj: the script, a SLICE-STATE with a defect queue, a pre-commit hook.
R="$TMP/repo"; mkdir -p "$R/scripts" "$R/docs/plans" "$R/hooks"
cp "$ROOT/scripts/owed-legs.sh" "$R/scripts/"
printf '# Slice state\n\nintro\n\n## DEFECT QUEUE (DEC-578)\n\n- one\n' >"$R/docs/plans/SLICE-STATE.md"
printf '#!/usr/bin/env bash\nexec bash scripts/owed-legs.sh check-staged\n' >"$R/hooks/pre-commit"; chmod +x "$R/hooks/pre-commit"
git -C "$R" init -q; git -C "$R" add -A; git -C "$R" commit -q -m "chore: the first commit of the fixture"
git -C "$R" config core.hooksPath hooks
O="$R/docs/plans/SLICE-STATE.md"
owed() { (cd "$R" && bash scripts/owed-legs.sh "$@"); }

# ── 1. record / clear / list ─────────────────────────────────────────────────────────────────
out="$(owed record microbench pc 'load 3.27 > 2.5 after 90s')"
check "record adds one OPEN line inside the block, before the defect queue" \
  '[[ $(grep -c "^- OPEN microbench since " "$O") == 1 ]] && awk "/owed-legs -->/{a=NR} /^## DEFECT QUEUE/{b=NR} END{exit !(a && a<b)}" "$O"'
check "the line names the commit, its subject in backticks, the date, the env and the reason" \
  'grep -qE "^- OPEN microbench since [0-9a-f]{8} \`chore: the first commit of the fixture\` \([0-9]{4}-[0-9]{2}-[0-9]{2}, pc\): load 3.27" "$O"'
check "record says to commit it" '[[ "$out" == *"commit it"* ]]'
sha1="$(git -C "$R" rev-parse --short=8 HEAD)"
git -C "$R" commit -q -m "docs: record the owed microbench entry" -- docs/plans/SLICE-STATE.md
owed record microbench cloud 'another reason' >/dev/null
check "record again: the oldest commit is kept, nothing changes" \
  '[[ $(grep -c "^- OPEN microbench " "$O") == 1 ]] && grep -q "since $sha1 " "$O" && git -C "$R" diff --quiet'
check "list prints the OPEN entry" '[[ "$(owed list)" == "OWED (DEC-597): - OPEN microbench since $sha1 "* ]]'
check "has-committed is gone with the cloud refusal (DEC-597 refinement): usage error" '(owed has-committed microbench >/dev/null 2>&1); [[ $? == 2 ]]'
check "a bad leg name is refused (exit 2)" '(owed record "Bad Leg" pc x >/dev/null 2>&1); [[ $? == 2 ]]'
# doc-guards G3: a SHA in docs/plans needs a backtick subject of >= 8 characters
check "the written line passes doc-guards G3 (a backtick subject of 8+ characters)" \
  'grep -E "^- OPEN " "$O" | grep -qE "\`[^\`]{8,}\`"'

# ── 2. check-staged, through real pathspec commits ──────────────────────────────────────────────────────────
printf 'x\n' >"$R/a.txt"; git -C "$R" add a.txt; git -C "$R" commit -q -m "feat: add a file to the fixture" -- a.txt
sed -i '/^- OPEN microbench /d' "$O"
printf 'y\n' >>"$R/a.txt"
git -C "$R" commit -q -m "docs: drop the entry by hand" -- a.txt docs/plans/SLICE-STATE.md 2>"$TMP/err"; rc=$?
check "a commit deleting an OPEN entry by hand is refused" '[[ $rc != 0 ]] && grep -q "only a gate" "$TMP/err"'
git -C "$R" checkout -q -- docs/plans/SLICE-STATE.md
owed record identity-x pc 'a new owed entry' >/dev/null
git -C "$R" commit -q -m "feat: a commit that leaves the new entry out" -- a.txt 2>"$TMP/err"; rc=$?
check "a commit that leaves a new entry in the working tree is refused" '[[ $rc != 0 ]] && grep -q "stage that file" "$TMP/err"'
git -C "$R" commit -q -m "feat: the same commit with the entry staged" -- a.txt docs/plans/SLICE-STATE.md 2>"$TMP/err"; rc=$?
check "...and accepted once the file is staged" '[[ $rc == 0 ]]'
out="$(owed clear identity-x 'a real pass')"
check "clear turns OPEN into CLEARED, keeps the since, drops the reason, names the pass" \
  'grep -qE "^- CLEARED identity-x since [0-9a-f]{8} \`[^\`]+\` \([0-9-]+, pc\) by a PASS at [0-9a-f]{8} \([0-9-]+, a real pass\)$" "$O" && ! grep -q "^- OPEN identity-x" "$O"'
git -C "$R" commit -q -m "docs: commit the clearance of the entry" -- docs/plans/SLICE-STATE.md 2>"$TMP/err"; rc=$?
check "a gate's clearance commits (OPEN -> CLEARED is not a deletion)" '[[ $rc == 0 ]]'
check "clear on a leg that is not open is a no-op" '[[ -z "$(owed clear nothing-open x)" ]] && git -C "$R" diff --quiet'

# ── 3. A cloud pre-push is never refused for an owed leg (DEC-597 refinement, 2026-11-23) ─────────────────
# The PC push after landing records what the cloud could not judge; the cloud writes nothing and goes on to the gate.
H="$TMP/hookrepo"; mkdir -p "$H/scripts/git-hooks" "$H/docs/plans" "$TMP/hbin"
cp "$ROOT/scripts/git-hooks/pre-push" "$H/scripts/git-hooks/pre-push"; cp "$ROOT/scripts/owed-legs.sh" "$H/scripts/"
printf '# Slice state\n\n## DEFECT QUEUE\n' >"$H/docs/plans/SLICE-STATE.md"
git -C "$H" init -q; git -C "$H" add -A; git -C "$H" commit -q -m "chore: the hook fixture's first commit"; git -C "$H" config phorj.runner host
printf '#!/bin/sh\necho "$(basename "$0") $*" >>"%s/hook.calls"\nexit 0\n' "$TMP" >"$TMP/hbin/cargo"; cp "$TMP/hbin/cargo" "$TMP/hbin/docker"; chmod +x "$TMP/hbin/"*
: >"$TMP/hook.calls"; (cd "$H" && CLAUDE_CODE_REMOTE=true PATH="$TMP/hbin:$PATH" bash scripts/git-hooks/pre-push origin url </dev/null >"$TMP/hookout" 2>&1)
# The PHP oracle step comes after the point where the old refusal exited: reaching it proves the push went on. On a
# PC host it stops there (the fixture has no toolchain.env); in the image the oracle resolves and the legs run.
check "cloud pre-push: no refusal, it goes on to the gate (reaches the PHP oracle step)" '! grep -q "REFUSED" "$TMP/hookout" && grep -qE "PHP oracle build|PHP oracle:" "$TMP/hookout"'
check "...and it writes no OWED entry (the tree stays clean)" 'git -C "$H" diff --quiet && ! grep -q "^- OPEN" "$H/docs/plans/SLICE-STATE.md"'

printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 && $PASS -gt 0 ]]
