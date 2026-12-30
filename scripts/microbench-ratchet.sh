#!/usr/bin/env bash
# microbench-ratchet.sh - the judge of the speed gate: phorj against PHP, bench by bench (DEC-910).
#
# The list of known losses only gets shorter. A measurement records; one comparison of the old bench/micro-baseline.json
# with the new one judges: when a measurement ends (scripts/microbench-leg.sh --verify), and again at the push of
# master (scripts/git-hooks/pre-push), which measures nothing and so works on a busy PC. Timing is noisy, so only what every
# run says counts: a bench loses when its best run is below 1.0 and surely wins when its worst is 1.05 or more; in
# between nothing changes. With an empty _owed, any loss fails.
#
# The one way to let a loss in, take a bench out or change the programs of a known loss is a row of the decision register that
# the DEVELOPER ruled: its third cell starts with **RULED** or **RULED <date>** and holds `SPEED-EXCUSED: <bench> <ratio>`, written exactly so and in backticks,
# once for each bench. It lets the bench in once, down to that ratio (less the noise). A session asks for such a row and never writes one by itself;
# a row that refuses an exception must not hold that text.
#
#   microbench-ratchet.sh files [REV]      hash and path of every file that decides the speed (of the disk, or of a commit)
#   microbench-ratchet.sh sources [REV]    one hash of that list
#   microbench-ratchet.sh untracked        the files of the disk among them that git does not know
#   microbench-ratchet.sh pairs [REV]      {bench: hash of its .phg and .php}
#   microbench-ratchet.sh old REV          the file of that commit; a bench it has no hash for gets that of the programs of the commit
#   microbench-ratchet.sh marked REGISTER  the excused benches, ["DEC-1 name 0.8", ...]
#   microbench-ratchet.sh excuses OLD REGISTER PAIRS                  those of them that OLD has not used yet, a line each
#   microbench-ratchet.sh suspects OLD RUN REGISTER PAIRS             benches one run cannot settle
#   microbench-ratchet.sh record OLD RUNS REGISTER PAIRS PHP SOURCES  the new file
#   microbench-ratchet.sh judge OLD NEW REGISTER PAIRS                0 allowed, 1 not (each reason a line), 2 unusable input
#   microbench-ratchet.sh summary FILE
#   microbench-ratchet.sh push             judges a push; git's ref list on stdin, nothing there = HEAD against origin/master
# Tests: scripts/test-microbench-ratchet.sh
set -euo pipefail
export LC_ALL=C
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RULES="$root/scripts/microbench-ratchet.jq"
FILE=bench/micro-baseline.json
REGISTER=docs/research/full-audit/raw/C-decisions.md
die() { echo "microbench-ratchet: $*" >&2; exit 2; }
git_() { git -C "$root" "$@"; }

# What decides the speed: the engine and all it is built from, the benches, the PHP and the harness. Left out: tests, and the parts of
# src/ that no running program enters (the editor server, the lifter, the package manager, the PHP writer, the web server
# loop, the texts of phg explain). src/php_names.rs includes a list from the lifter, so that list counts.
# scripts/test-microbench-ratchet.sh holds that the engine names none of them.
OUT_DIRS='^src/(lsp|lift|pm|transpile|serve|cli/explain)/'
KEEP='^src/lift/lifter/php_internal_functions\.txt$'
TESTS='(^|/)(tests|testdata)/|(^|/)tests[^/]*\.rs$|_tests[^/]*\.rs$'
TOPS=(src .cargo bench/micro build.rs Cargo.toml Cargo.lock rust-toolchain.toml docker/Dockerfile compose.yaml scripts/microbench.sh)
wanted() { awk -F'\t' -v out="$OUT_DIRS" -v keep="$KEEP" -v tests="$TESTS" \
  '$2 ~ /^src\// && $2 !~ keep && ($2 ~ out || $2 ~ tests) { next } { print }' | sort -t "$(printf '\t')" -k2; }
files() {
  if [[ -n "${1:-}" ]]; then
    git_ ls-tree -r "$1" -- "${TOPS[@]}" | sed -E 's/^[0-9]+ [a-z]+ ([0-9a-f]+)\t/\1\t/' | wanted
  else
    # A file git ignores is not in the list, so it must not be there: what is measured is what is pushed.
    local ignored; ignored="$(git_ ls-files -o -i --exclude-standard -- "${TOPS[@]}" | head -3)"
    [[ -z "$ignored" ]] || die "ignored files among the sources: $ignored"
    local list; list="$(git_ ls-files -c -o --exclude-standard -- "${TOPS[@]}" | sort -u | while IFS= read -r f; do [[ ! -e "$root/$f" ]] || printf '%s\n' "$f"; done)"
    paste <(cd "$root" && git hash-object --stdin-paths <<<"$list") <(printf '%s\n' "$list") | wanted
  fi
}
# Files that would count and that git does not know: a measurement includes them, the commit would not.
untracked() { git_ ls-files -o --exclude-standard -- "${TOPS[@]}" | sed 's/^/-\t/' | wanted | cut -f2; }
sources() { local l; l="$(files "$@")"; [[ -n "$l" ]] || die "no sources found"; printf '%s\n' "$l" | sha256sum | cut -d' ' -f1; }
pairs() {
  files "$@" | awk -F'\t' '$2 ~ /^bench\/micro\/[^\/]+\.(phg|php)$/ { n=$2; sub(/^.*\//,"",n); e=n; sub(/^.*\./,"",e); sub(/\.[^.]*$/,"",n); h[n,e]=$1; names[n] }
    END { for (n in names) print n "\t" h[n,"phg"] "-" h[n,"php"] }' | jq -Rn '[inputs | split("\t") | {key: .[0], value: .[1]}] | from_entries'
}

# Before 2026-12-30 the file held no hashes. Without them the programs of a known loss could be changed unseen, once.
old() {
  local p; p="$(pairs "$1")"
  git_ show "$1:$FILE" | jq --argjson p "$p" '.features |= with_entries(.key as $b | if .value.pair then . else .value += {pair: $p[$b], filled: true} end)' || die "SETUP ERROR: no usable $FILE in $1 (git fetch)"
}

# "| DEC-n | question | ruling |", exactly three cells. Only `SPEED-EXCUSED: name 0.8`, backticks included, is an excuse: every other wording is
# text, so the loss is refused. Nothing is guessed from it: excuses() says before a measurement what was read, and after a corrected row --judge-again needs none.
marked() {
  [[ -f "$1" ]] || die "no register at $1"
  { grep -F SPEED-EXCUSED "$1" || true; } | sed 's/\\|/ /g' | awk -F'|' '
    { id=$2; s=$4; gsub(/[ *]/,"",id); if (NF != 5 || $1 $5 !~ /^ *$/ || id !~ /^DEC-[0-9]+$/ || s !~ /^ *\*\*RULED( [0-9-]+)?\*\*/) next
      while (match(s, /`SPEED-EXCUSED: [a-z0-9_]+ [0-9]\.[0-9]+`/)) {
        b=substr(s,RSTART+16,RLENGTH-17); s=substr(s,RSTART+RLENGTH); split(b,w," "); if (w[2]+0 > 0) print id " " b } }' \
    | sort -u | jq -Rn '[inputs]'
}

digest() { jq -cS 'del(._digest)' "$1" | sha256sum | cut -d' ' -f1; }
rules() { jq -r -L "$root/scripts" "$@"; }   # the program starts with: include "microbench-ratchet";
usable_old() {
  local f; f="$(rules 'include "microbench-ratchet"; old_faults' "$1")" || die "SETUP ERROR: $1 is no JSON"
  [[ -z "$f" ]] || { printf '%q\n' "$f" >&2; die "SETUP ERROR: the old $FILE cannot be judged against"; }
}
judge() {
  local old="$1" new="$2" m fails
  usable_old "$old"; m="$(marked "$3")" || exit 2   # the caller may switch set -e off
  fails="$(rules 'include "microbench-ratchet"; new_faults' "$new")" || die "SETUP ERROR: $new is no JSON"
  if [[ -z "$fails" && "$(jq -r '._digest // ""' "$new")" != "$(digest "$new")" ]]; then
    fails="the file was changed after the measurement (its _digest does not fit): measure again, never edit or merge it"
  fi
  [[ -n "$fails" ]] || fails="$(rules --slurpfile o "$old" --slurpfile p "$4" --argjson m "$m" 'include "microbench-ratchet"; judge($o[0]; $m; $p[0])' "$new")" || die "the judge itself failed: nothing is allowed"
  if [[ -z "$fails" ]]; then
    rules --slurpfile o "$old" -r 'include "microbench-ratchet"; changed($o[0])' "$new"; return 0
  fi
  while IFS= read -r l; do printf '  FAIL %s\n' "$(tr -d '\000-\037\177-\237' <<<"$l")"; done <<<"$fails"
  return 1
}

push() {
  local refs="" local_="" remote="" l_ref l_sha r_ref r_sha tmp
  local zero='^0+$'
  [[ -t 0 ]] || refs="$(cat)"
  if [[ -z "$refs" && "${CLAUDE_CODE_REMOTE:-}" == true ]]; then
    echo "microbench-ratchet: a cloud session pushes no master, nothing to judge"; return 0
  elif [[ -z "$refs" ]]; then
    local_="$(git_ rev-parse HEAD)"
    remote="$(git_ rev-parse -q --verify origin/master)" || die "no origin/master to judge HEAD against (git fetch)"
  else
    while read -r l_ref l_sha r_ref r_sha; do
      [[ "$r_ref" == refs/heads/master && ! "$l_sha" =~ $zero ]] || continue
      local_="$l_sha"; remote="$r_sha"
    done <<<"$refs"
    [[ -n "$local_" ]] || { echo "microbench-ratchet: master is not pushed, nothing to judge"; return 0; }
  fi
  local how="run it on the quiet PC:  bash scripts/microbench-leg.sh --verify   then commit $FILE"
  [[ "$local_" == "$(git_ rev-parse HEAD)" ]] || { echo "microbench-ratchet: REFUSED - the pushed commit is not the one checked out, which is the one this hook tests" >&2; return 1; }
  git_ cat-file -e "$remote^{commit}" 2>/dev/null || { echo "microbench-ratchet: REFUSED - the commit of master on the remote ($remote) is not here: git fetch" >&2; return 1; }
  local a b fa fb; a="$(sources "$remote")"; b="$(sources "$local_")"
  fa="$(git_ rev-parse "$remote:$FILE")"; fb="$(git_ rev-parse "$local_:$FILE")"
  if [[ "$fa" == "$fb" && "$a" == "$b" ]]; then echo "microbench-ratchet: OK - nothing that decides the speed changed since the remote master"; return 0; fi
  tmp="$(mktemp -d)"; trap "rm -rf -- '$tmp'" EXIT
  old "$remote" >"$tmp/old"; git_ show "$local_:$FILE" >"$tmp/new"
  if [[ "$(jq -r '._sources // ""' "$tmp/new")" != "$b" ]]; then
    echo "microbench-ratchet: REFUSED - the speed of these sources was not measured. Changed since the remote master:" >&2
    files "$remote" >"$tmp/a"; files "$local_" >"$tmp/b"
    comm -3 <(sort "$tmp/a") <(sort "$tmp/b") | awk -F'\t' '{ print "  " $NF }' | sort -u >"$tmp/d"
    head -20 "$tmp/d" >&2; [[ $(wc -l <"$tmp/d") -le 20 ]] || echo "  ... $(($(wc -l <"$tmp/d") - 20)) more" >&2
    echo "  $how" >&2; return 1
  fi
  git_ show "$local_:$REGISTER" >"$tmp/register"; pairs "$local_" >"$tmp/pairs"
  if ! judge "$tmp/old" "$tmp/new" "$tmp/register" "$tmp/pairs"; then
    echo "microbench-ratchet: REFUSED - see the FAIL lines. After a fix: $how" >&2; return 1
  fi
  echo "microbench-ratchet: OK - these sources were measured, and no bench lost ground"
}

cmd="${1:-}"; shift || true
case "$cmd" in
  files | untracked | sources | pairs | old) "$cmd" "$@" ;;
  marked) marked "$1" ;;
  judge) judge "$@" ;;
  push) push ;;
  summary) rules 'include "microbench-ratchet"; summary' "$1" ;;
  excuses)
    usable_old "$1"; m="$(marked "$2")"
    rules --slurpfile p "$3" --argjson m "$m" 'include "microbench-ratchet"; excuses($m; $p[0])' "$1" ;;
  suspects)
    usable_old "$1"; m="$(marked "$3")"
    rules --slurpfile o "$1" --slurpfile p "$4" --argjson m "$m" 'include "microbench-ratchet"; suspects($o[0]; $m; $p[0])' "$2" ;;
  record)
    usable_old "$1"; m="$(marked "$3")"
    t="$(mktemp)"; trap 'rm -f -- "$t"' EXIT
    rules --slurpfile o "$1" --slurpfile p "$4" --argjson m "$m" --slurpfile php "$5" --arg s "$6" \
      'include "microbench-ratchet"; record($o[0]; $m; $p[0]; $php[0]; $s)' "$2" >"$t"
    jq --arg d "$(digest "$t")" '. + {_digest: $d}' "$t" ;;
  *) die "files|untracked|sources|pairs|old|marked|excuses|suspects|record|judge|summary|push" ;;
esac
