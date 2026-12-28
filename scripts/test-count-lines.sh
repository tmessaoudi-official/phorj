#!/usr/bin/env bash
# Behaviour tests for scripts/count-lines.py: a small throwaway git repository, never this one.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE
pass=0
fail=0

check() { # $1 name, $2 a line the report must hold, runs of spaces read as one
  if tr -s ' ' <"$T/out" | grep -qxF -e "$2"; then
    echo "ok   $1"; pass=$((pass + 1))
  else
    echo "FAIL $1: no line « $2 »"; sed 's/^/    /' "$T/out"; fail=$((fail + 1))
  fi
}
count() { # $1 expected exit, the rest goes to the script
  local want="$1" rc=0
  shift
  python3 -I "$ROOT/scripts/count-lines.py" --repo "$T/r" --out "$T/report.txt" "$@" >"$T/out" 2>"$T/err" || rc=$?
  if [[ "$rc" == "$want" ]]; then pass=$((pass + 1)); else echo "FAIL exit $rc, expected $want"; cat "$T/err"; fail=$((fail + 1)); fi
}

git init -q -b master "$T/r"
cd "$T/r"
mkdir -p src/jit src/tests examples tests/fixtures/toml-test scripts
cat >src/jit/mod.rs <<'EOF'
// a comment

fn one() -> i32 {
    1
}

#[cfg(test)]
mod tests {
    fn agree(a: i32) {
        assert_eq!(a, 1);
    }
    #[test]
    fn it_is_one() {
        agree(super::one());
        assert!(true);
    }
}
fn after() {}
EOF
printf '#[test]\nfn t() {\n    // assert!(false)\n    assert_ne!(1, 2);\n}\n' >src/tests/a.rs
printf 'package Main;\n// c\n' >examples/a.phg
printf 'x\ny\n' >Cargo.lock
printf 'x\ny\n' >tests/fixtures/toml-test/a.toml
printf '#!/bin/sh\necho\n' >scripts/dk
printf '#!/bin/sh\n' >scripts/test-a.sh
printf 'last line without a newline' >README.md
printf 'a\0b\nc\n' >data.md
git add -A && git commit -qm one

count 0
check "engine lines leave out the block of tests" "Rust: engine 1 7 4"
check "a block of tests in an engine file counts as tests" "Rust: tests 1 16 15"
check "an example" "Phorj: examples 1 2 1"
check "a script without an extension" "scripts and git hooks 1 2 1"
check "a script's test" "script tests 1 1 0"
check "a last line without a newline; a file with a NUL is left out" "docs 1 1 1"
check "locks and the vendored suite are left out" "TOTAL 6 29 22"
check "asserts and calls of an asserting helper, comments aside" "TOTAL 7 16 2 3 1"
check "what stands is what the history left" "check: what stands 29 = net 29"

printf 'now text\n' >data.md
git mv examples/a.phg examples/b.phg
git add -A && git commit -qm two
count 0
check "a file that was binary once has its history" "check: what stands 30 = net 30"
echo 'not committed' >>README.md
count 0
check "the working tree is not read" "check: what stands 30 = net 30"
count 0 --rev HEAD~1
check "another revision" "check: what stands 29 = net 29"
count 2 --rev nowhere

echo "test-count-lines: $pass passed, $fail failed"
[[ "$fail" == 0 ]]
