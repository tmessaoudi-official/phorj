#!/usr/bin/env bash
# Behaviour tests for scripts/queue-counts.py (doc-guards G5): synthetic DEFECT QUEUE fixtures in a throwaway
# directory, never the real SLICE-STATE.md.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
G5="$ROOT/scripts/queue-counts.py"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
pass=0
fail=0

# $1 name, $2 expected exit, $3 fixture file, $4 (optional) text the stderr must contain
expect() {
  local rc=0
  python3 -I "$G5" "$3" 2>"$T/err" >/dev/null || rc=$?
  if [[ "$rc" != "$2" ]]; then
    echo "FAIL $1: exit $rc, expected $2"; sed 's/^/    /' "$T/err"; fail=$((fail + 1)); return
  fi
  if [[ -n "${4:-}" ]] && ! grep -qF -e "$4" "$T/err"; then
    echo "FAIL $1: stderr lacks '$4'"; sed 's/^/    /' "$T/err"; fail=$((fail + 1)); return
  fi
  echo "ok   $1"; pass=$((pass + 1))
}

# A consistent queue: section A with two rows (one carries a pipe inside code in its note), E with a count-less
# header, P0 with one row, P2 and P3 with one row, then a bold paragraph that ends the last section.
good() {
  cat <<'EOF'
# State

## DEFECT QUEUE (test)

**A. Wrong behaviour (2)** — words.

| Entry | Where | Grade | Note |
|---|---|---|---|
| ONE | KNOWN_ISSUES | P1; reason | a note |
| TWO | KNOWN_ISSUES | P2; reason | `a | b` union in a note |

**E. Deep review (DEC-644: words)** — prose (with a parenthesis 38).

P0 (1 open; closed rows elsewhere):

| Entry | Where | Grade | Note |
|---|---|---|---|
| THREE | `src/x.rs` | P0 | D |

P2 and P3 (1 open; words):

| Entry | Where | Grade | Note |
|---|---|---|---|
| FOUR | `src/y.rs` | P3 | E |

**Rulings this pass does not make** — prose.

| Entry | Where | Grade | Note |
|---|---|---|---|
| NOT-COUNTED | elsewhere | P1 | below the last header |

## NEXT SECTION

| X | Y | CLOSED | outside the queue |
EOF
}

good >"$T/good.md"
expect "consistent queue passes" 0 "$T/good.md"

good | sed 's/\*\*A\. Wrong behaviour (2)\*\*/**A. Wrong behaviour (3)**/' >"$T/a-over.md"
expect "a section header above its rows fails" 1 "$T/a-over.md" "header states 3 but 2 row(s)"

good | sed 's/^P0 (1 open/P0 (0 open/' >"$T/p0-under.md"
expect "a grade header below its rows fails" 1 "$T/p0-under.md" "header states 0 but 1 row(s)"

good | sed 's/^P2 and P3 (1 open/P2 and P3 (2 open/' >"$T/p23.md"
expect "the P2 and P3 header is checked" 1 "$T/p23.md" "header states 2 but 1 row(s)"

good | sed 's/| THREE | `src\/x.rs` | P0 | D |/| THREE | `src\/x.rs` | CLOSED 2026-12-10 | D |/' >"$T/closed.md"
expect "a CLOSED row in the live queue fails" 1 "$T/closed.md" "a CLOSED row is still in the live queue"

good | sed 's/^## DEFECT QUEUE (test)/## OTHER/' >"$T/none.md"
expect "a file with no queue section exits 2" 2 "$T/none.md" "no \"## DEFECT QUEUE\" section"

echo "test-queue-counts: $pass passed, $fail failed"
((fail == 0))
