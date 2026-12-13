#!/usr/bin/env bash
# Behaviour tests for .claude/cloud-setup.sh — the toolchain hook the developer's global kit runs as root when a
# claude.ai cloud environment is set up (DEC-577). Run by scripts/git-hooks/pre-push via test-cloud-ready.sh's
# wiring check. The hook trusts a third-party apt key and installs packages, so its guards are tested by EXECUTION:
#   - off the cloud (no CLAUDE_CODE_REMOTE, a stray export with HOME not /root, or HOME=/root without the export) it
#     does nothing at all;
#   - the sury key is trusted only when gpg parses the file cleanly and it is exactly ONE key, public or secret, with
#     the pinned fingerprint (a wrong key, an extra public or SECRET key riding along, a foreign key plus trailing
#     junk, a failed download, awk missing: ERROR, no keyring, no apt source, apt never runs); the keyring installed
#     is `gpg --export` of the pinned fingerprint;
#   - prerequisites: gpg and PyYAML are installed only when absent, judged afterwards by what is there; gpg missing is
#     reported as gpg missing, never as a bad key;
#   - every other failure branch (apt fails, no VERSION_CODENAME, keyring unwritable, the oracle php without bcmath, not
#     phorj's root) is logged and leaves nothing half-installed;
#   - cargo-nextest is installed only when the download matches the pinned sha256;
#   - every step logs its seconds; the hook always exits 0 (it must never fail the environment); no run leaves a
#     temp dir.
# Isolation: a closed PATH (fake curl/apt-get + symlinks to the real tools the hook needs; this PC's own php builds,
# llvm-objcopy and cargo-nextest must be invisible), root-only paths under PHORJ_CLOUD_SETUP_PREFIX, a private
# TMPDIR, a throwaway git repo. Real gpg (on a temp --homedir) parses the real sury public key in
# scripts/testdata/sury-php-apt.gpg. No network, nothing written outside $TMP.
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(git -C "$HERE" rev-parse --show-toplevel)"
HOOK="$ROOT/.claude/cloud-setup.sh"
# The three PHP minors come from docker/Dockerfile, as the hook reads them: the oracle, the compatibility floor
# (DEC-592) and the forward build. The fakes below follow them, so a floor or oracle move needs no edit here.
dfarg() { sed -n "s/^ARG $1=//p" "$ROOT/docker/Dockerfile" | head -n1; }
OR="$(dfarg PHP_MINOR)"; FL="$(dfarg FLOOR_PHP_MINOR)"; FWD="$(dfarg FORWARD_PHP_MINOR)"
ORE="${OR//./\\.}"
KEY="$HERE/testdata/sury-php-apt.gpg"
PASS=0
FAIL=0
ok()  { printf '  ok   — %s\n' "$1"; PASS=$((PASS + 1)); }
bad() { printf '  FAIL — %s\n' "$1"; FAIL=$((FAIL + 1)); }
check() { if eval "$2"; then ok "$1"; else bad "$1 [$2]"; fi; }

TMP=$(mktemp -d /tmp/test-cloud-setup-XXXXXX)
trap 'rm -rf "$TMP"' EXIT

# Git isolation (B0a, cloud audit 2026-11-23). A cloud session sets a GLOBAL core.hooksPath (the kit's) and injects
# entries through GIT_CONFIG_COUNT; a bare `git config --get` reads both, so the "left unset" checks failed there
# while passing on the PC. The suite now runs against a global file of its own that carries a FOREIGN
# core.hooksPath, so a read of a throwaway repo that is not `--local` fails on the PC too. Set after ROOT is resolved:
# the real checkout may need the machine's own safe.directory.
unset GIT_CONFIG_COUNT GIT_CONFIG_PARAMETERS
for v in "${!GIT_CONFIG_KEY_@}" "${!GIT_CONFIG_VALUE_@}"; do unset "$v"; done
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$TMP/gitconfig-global"
printf '[core]\n\thooksPath = /foreign/global/hooks\n' >"$GIT_CONFIG_GLOBAL"

# A guard `rm` first on the suite's own PATH (B0b, same audit): a hosted Claude session puts one there, a /bin/sh
# stand-in that runs the NEXT rm on PATH. Linked into the closed PATH below it finds no next rm, so the hook's
# `rm -rf -- "$t"` failed and left its temp dir. The closed PATH must never take a tool from the caller's PATH.
GUARD="$TMP/guard"; mkdir -p "$GUARD"
cat >"$GUARD/rm" <<'EOF'
#!/bin/sh
self=$(cd "$(dirname "$0")" && pwd); found=0; IFS=:
for d in $PATH; do
  if [ "$found" = 1 ] && [ -x "$d/rm" ]; then exec "$d/rm" "$@"; fi
  [ "$d" = "$self" ] && found=1
done
echo "rm-guard: no next rm on PATH" >&2; exit 1
EOF
chmod +x "$GUARD/rm"; PATH="$GUARD:$PATH"
echo "cloud-setup.sh — $HOOK"
[[ -f "$HOOK" ]] || { bad "the hook exists"; printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"; exit 1; }

# ── fixtures ────────────────────────────────────────────────────────────────────────────────────────────────
G="$TMP/gnupg"; mkdir -m 700 "$G"
gpg --homedir "$G" --batch --passphrase '' --quick-gen-key 'not sury <x@example.invalid>' ed25519 sign never >/dev/null 2>&1
gpg --homedir "$G" --batch --export >"$TMP/other.gpg"
cat "$KEY" "$TMP/other.gpg" >"$TMP/both.gpg"
gpg --homedir "$G" --batch --pinentry-mode loopback --passphrase '' --export-secret-keys >"$TMP/othersec.gpg" 2>/dev/null
cat "$KEY" "$TMP/othersec.gpg" >"$TMP/withsec.gpg"   # a SECRET key prints `sec`, not `pub`: it must count as a second key
{ cat "$KEY" "$TMP/other.gpg"; printf 'xyz'; } >"$TMP/junktail.gpg"   # gpg exits 2 yet lists only the pinned fingerprint
[[ -s "$TMP/other.gpg" && -s "$TMP/othersec.gpg" ]] || bad "fixture: a throwaway key could be generated and exported"
mkdir -p "$TMP/nx"; printf '#!/bin/sh\necho fake\n' >"$TMP/nx/cargo-nextest"; chmod +x "$TMP/nx/cargo-nextest"
tar -czf "$TMP/nextest.tgz" -C "$TMP/nx" cargo-nextest   # NOT the pinned tarball: its sha must be refused

# A closed PATH: fakes first, then only the real tools the hook is allowed to use, taken from the system directories
# alone (never the caller's PATH: see the guard above). A tool that is not there is a FAIL, not a silent gap.
TOOLS="$TMP/tools"; FAKE="$TMP/fake"; mkdir -p "$TOOLS" "$FAKE"
for t in bash sh env awk sed grep cat mkdir mktemp rm chmod install tar gzip sha256sum gpg git realpath dirname \
         basename head tail tr cut cp mv ln date sleep printf wc timeout; do
  p=""; for d in /usr/bin /bin; do [[ -x "$d/$t" ]] && { p="$d/$t"; break; }; done
  if [[ -n "$p" ]]; then ln -sf "$p" "$TOOLS/$t"; else bad "fixture: $t is in /usr/bin or /bin"; fi
done
NOGPG="$TMP/tools-nogpg"; cp -a "$TOOLS" "$NOGPG"; rm -f "$NOGPG/gpg"   # the same closed PATH, minus gpg
NOAWK="$TMP/tools-noawk"; cp -a "$TOOLS" "$NOAWK"; rm -f "$NOAWK/awk"   # ... minus awk (the fingerprint filter)
REAL_GPG="$(readlink "$TOOLS/gpg")"
# fake curl: serves a fixture chosen per run (CS_KEY = file for the sury key URL, CS_FAIL=1 = every download fails)
cat >"$FAKE/curl" <<'EOF'
#!/bin/bash
echo "curl $*" >>"$CS_CALLS"
[[ "${CS_FAIL:-}" == 1 ]] && exit 22
out=""; url=""
while [[ $# -gt 0 ]]; do case "$1" in -o) out="$2"; shift 2 ;; -*) shift ;; *) url="$1"; shift ;; esac; done
case "$url" in
  https://packages.sury.org/php/apt.gpg) cp "$CS_KEY" "$out" ;;
  https://github.com/nextest-rs/*) cp "$CS_NEXTEST" "$out" ;;
  *) exit 22 ;;
esac
EOF
# fake apt-get: records. `install` of php<X.Y>-cli puts a fake php<X.Y> with bcmath where the hook will find it, and
# dom when the same call installs php<X.Y>-xml (the oracle's, CS_ORACLE, without bcmath when CS_NO_BCMATH=1, without
# dom when CS_NO_DOM=1); `install` of gnupg links the real gpg in when CS_GPG names
# it; CS_APT_FAIL=1 makes every install fail, CS_FLOOR_FAIL=1 only the floor's (CS_FLOOR) own apt call.
cat >"$FAKE/apt-get" <<'EOF'
#!/bin/bash
echo "apt-get $*" >>"$CS_CALLS"
[[ " $* " == *" install "* ]] || exit 0
[[ "${CS_APT_FAIL:-}" == 1 ]] && exit 100
[[ " $* " == *" gnupg "* && -n "${CS_GPG:-}" ]] && ln -sf "$CS_GPG" "$CS_FAKE/gpg"
[[ "${CS_FLOOR_FAIL:-}" == 1 && " $* " == *" php$CS_FLOOR-cli "* ]] && exit 100
for a in "$@"; do
  [[ "$a" =~ ^php([0-9]+\.[0-9]+)-cli$ ]] || continue
  v="${BASH_REMATCH[1]}"
  mods="Core\\n"
  [[ "$v" == "$CS_ORACLE" && "${CS_NO_BCMATH:-}" == 1 ]] || mods="${mods}bcmath\\n"
  [[ " $* " == *" php$v-xml "* && ! ( "$v" == "$CS_ORACLE" && "${CS_NO_DOM:-}" == 1 ) ]] && mods="${mods}dom\\n"
  printf '#!/bin/sh\n[ "$1" = -m ] && printf "%s"\n' "$mods" >"$CS_FAKE/php$v"
  chmod +x "$CS_FAKE/php$v"
done
EOF
# fake python3: only `python3 -c 'import yaml'` is asked; CS_NO_YAML=1 = PyYAML absent
cat >"$FAKE/python3" <<'EOF'
#!/bin/bash
echo "python3 $*" >>"$CS_CALLS"
[[ "${CS_NO_YAML:-}" != 1 ]]
EOF
chmod +x "$FAKE/curl" "$FAKE/apt-get" "$FAKE/python3"

# One run: a fresh prefix + repo per case unless KEEP=1; prints the hook's output into $OUT, rc into $RC.
fresh() {
  rm -rf "$TMP/p" "$TMP/repo" "$TMP/tmp" "$TMP/calls" "$FAKE"/php[0-9]* "$FAKE/gpg"
  mkdir -p "$TMP/p/etc" "$TMP/tmp" "$TMP/repo/scripts/git-hooks"
  printf 'NAME="Ubuntu"\nVERSION_CODENAME=noble\n' >"$TMP/p/etc/os-release"
  git -C "$TMP/repo" init -q; : >"$TMP/repo/scripts/git-hooks/pre-push"; : >"$TMP/calls"
}
run() {   # $1 = HOME, $2 = CLAUDE_CODE_REMOTE ("" = unset)
  OUT="$(cd "$TMP/repo" && env -i PATH="$FAKE:${CS_TOOLS:-$TOOLS}" HOME="$1" ${2:+CLAUDE_CODE_REMOTE="$2"} TMPDIR="$TMP/tmp" \
         PHORJ_CLOUD_SETUP_PREFIX="$TMP/p" CS_CALLS="$TMP/calls" CS_FAKE="$FAKE" CS_KEY="${CS_KEY:-$KEY}" \
         CS_NEXTEST="$TMP/nextest.tgz" ${CS_FAIL:+CS_FAIL=1} ${CS_APT_FAIL:+CS_APT_FAIL=1} ${CS_FLOOR_FAIL:+CS_FLOOR_FAIL=1} CS_ORACLE="$OR" CS_FLOOR="$FL" \
         ${CS_NO_BCMATH:+CS_NO_BCMATH=1} ${CS_NO_DOM:+CS_NO_DOM=1} ${CS_NO_YAML:+CS_NO_YAML=1} ${CS_GPG:+CS_GPG="$CS_GPG"} bash "$HOOK" 2>&1)"; RC=$?
  [[ -d "$TMP/tmp" && -z "$(ls -A "$TMP/tmp")" ]] || LEAKED+=" [${CASE:-?}]"   # fresh() empties it, so check every run
}
LEAKED=""
php_installed() { grep -qE "^apt-get .*install .*php$ORE-cli" "$TMP/calls"; }
KR="$TMP/p/usr/share/keyrings/debsuryorg-archive-keyring.gpg"
SRC="$TMP/p/etc/apt/sources.list.d/php.list"
# --local: the repo's own setting only (a cloud session has a global core.hooksPath; this suite plants a foreign one)
hooks_path() { git -C "$TMP/repo" config --local --get core.hooksPath; }

# ── 1. Off the cloud: nothing happens ───────────────────────────────────────────────────────────────────────
fresh; run "$TMP/home" ""
check "fixture: a non-local read of a throwaway repo sees the foreign global core.hooksPath" \
  '[[ "$(git -C "$TMP/repo" config --get core.hooksPath)" == /foreign/global/hooks ]]'
check "fixture: the closed PATH's rm is not the guard first on the caller's PATH" '[[ "$(readlink "$TOOLS/rm")" != "$GUARD/rm" ]]'
check "PC (no CLAUDE_CODE_REMOTE): exit 0" '[[ $RC -eq 0 ]]'
check "PC: no output, no download, no apt, no hooksPath" '[[ -z "$OUT" && ! -s $TMP/calls && -z "$(hooks_path)" && ! -e $KR ]]'
check "PC: phorj.runner left unset (the hooks run through docker)" '[[ -z "$(git -C "$TMP/repo" config --local --get phorj.runner)" ]]'
fresh; run "$TMP/home" true
check "stray CLAUDE_CODE_REMOTE=true with HOME not /root: no-op" '[[ $RC -eq 0 && -z "$OUT" && ! -s $TMP/calls && -z "$(hooks_path)" ]]'
fresh; run /root ""
check "HOME=/root without CLAUDE_CODE_REMOTE (a root shell on any box): no-op" '[[ $RC -eq 0 && -z "$OUT" && ! -s $TMP/calls && -z "$(hooks_path)" ]]'

# ── 2. Cloud, the real sury key ─────────────────────────────────────────────────────────────────────────────
fresh; run /root true
check "cloud: exit 0" '[[ $RC -eq 0 ]]'
check "the keyring is installed, mode 0644" '[[ -f $KR && "$(stat -c %a "$KR")" == 644 ]]'
check "the keyring holds exactly the pinned key" \
  '[[ "$(gpg --homedir "$G" --batch --show-keys --with-colons "$KR" 2>/dev/null | awk -F: '"'"'$1=="pub"{n++} $1=="fpr"&&!f{f=$10} END{print n" "f}'"'"')" == "1 15058500A0235D97F5D10063B188E2B695BD4743" ]]'
G2="$TMP/gnupg2"; mkdir -m 700 "$G2"; gpg --homedir "$G2" --batch --import "$KEY" 2>/dev/null   # import noise only; the cmp decides
gpg --homedir "$G2" --batch --export 15058500A0235D97F5D10063B188E2B695BD4743 >"$TMP/pinned-expected.gpg"
check "the keyring is gpg --export of the pinned fingerprint (never the downloaded file itself)" 'cmp -s "$KR" "$TMP/pinned-expected.gpg"'
check "the apt source names the real keyring path and the os-release codename" \
  '[[ "$(cat "$SRC" 2>/dev/null)" == "deb [signed-by=/usr/share/keyrings/debsuryorg-archive-keyring.gpg] https://packages.sury.org/php/ noble main" ]]'
check "fixture: docker/Dockerfile names an oracle and a different compatibility floor (here $OR and $FL)" \
  '[[ "$OR" =~ ^[0-9]+\.[0-9]+$ && "$FL" =~ ^[0-9]+\.[0-9]+$ && "$OR" != "$FL" ]]'
check "apt-get update runs, then the oracle's five packages (php$OR, dom in -xml) are installed" \
  'grep -q "^apt-get update" $TMP/calls && grep -qE "^apt-get .*install .*php$ORE-cli php$ORE-bcmath php$ORE-mbstring php$ORE-sqlite3 php$ORE-xml" $TMP/calls'
check "the oracle php$OR with bcmath and dom is reported present after the install" 'grep -qE "INFO \| php: .*php$ORE.*bcmath and dom" <<<"$OUT"'
check "core.hooksPath = scripts/git-hooks" '[[ "$(hooks_path)" == scripts/git-hooks ]]'
check "phorj.runner = host (scripts/dk runs on this machine: the host runner, D2)" \
  '[[ "$(git -C "$TMP/repo" config --local --get phorj.runner)" == host ]]'
check "the php packages are the minor docker/Dockerfile names" \
  'grep -qE "^apt-get .*install .*php$(sed -n "s/^ARG PHP_MINOR=//p" "$ROOT/docker/Dockerfile")-cli" "$TMP/calls"'
check "a nextest download that is not the pinned tarball is refused" \
  '[[ ! -e $TMP/p/usr/local/bin/cargo-nextest ]] && grep -qE "ERROR \| nextest: .*sha256" <<<"$OUT"'
check "a missing llvm-objcopy is a WARN with the remedy" 'grep -qE "WARN \| llvm-objcopy: .*llvm-tools" <<<"$OUT"'
check "every step logs its seconds" '[[ $(grep -cE "INFO \| (hooksPath|prereqs|php|nextest|llvm-objcopy) took [0-9]+s" <<<"$OUT") -eq 5 ]]'
check "gpg and PyYAML present: no prerequisite install" '! grep -qE "^apt-get .*install .*(gnupg|python3-yaml)" $TMP/calls'

# ── 3. Idempotent: a second run reinstalls nothing ──────────────────────────────────────────────────────────
: >"$TMP/calls"; run /root true
check "second run: exit 0, no apt-get, no key download" '[[ $RC -eq 0 ]] && ! grep -qE "^apt-get|apt\.gpg" $TMP/calls'

# ── 4. The key is refused unless it is exactly the pinned one ───────────────────────────────────────────────
for c in "other.gpg|a key with another fingerprint" "both.gpg|the pinned key with an extra key riding along" \
         "withsec.gpg|the pinned key with a SECRET key riding along" \
         "junktail.gpg|the pinned key, a foreign key and trailing junk (gpg fails, lists only the pin)"; do
  f="${c%%|*}"; what="${c#*|}"
  fresh; CS_KEY="$TMP/$f" run /root true
  check "$what: ERROR, no keyring, no apt source, apt never runs, exit 0" \
    '[[ $RC -eq 0 && ! -e $KR && ! -e $SRC ]] && ! grep -q "^apt-get" $TMP/calls && grep -qE "ERROR \| php: .*key" <<<"$OUT"'
done
fresh; CS_FAIL=1 run /root true
check "a failed key download: ERROR, apt never runs, exit 0" \
  '[[ $RC -eq 0 && ! -e $KR ]] && ! grep -q "^apt-get" $TMP/calls && grep -qE "ERROR \| php: .*download" <<<"$OUT"'
check "a failed download still sets hooksPath (the steps are independent)" '[[ "$(hooks_path)" == scripts/git-hooks ]]'

# ── 5. Prerequisites: gpg (the trust check) and PyYAML (test-cloud-ready.sh, run by pre-push) ───────────────
fresh; CS_TOOLS="$NOGPG" CS_GPG="$REAL_GPG" run /root true
check "gpg absent: gnupg is installed from the image archive first, then PHP proceeds" \
  'grep -qE "^apt-get .*install .*gnupg" $TMP/calls && php_installed && [[ -f $KR ]]'
fresh; CASE=gpg-not-installable CS_TOOLS="$NOGPG" run /root true
check "gpg absent and not installable: ERROR names gpg (not a bad key), no keyring, no PHP install, exit 0" \
  '[[ $RC -eq 0 && ! -e $KR ]] && ! php_installed && grep -qE "ERROR \| php: .*gpg" <<<"$OUT" && ! grep -q "not an OpenPGP key" <<<"$OUT"'
check "an install that leaves gpg missing is an ERROR naming it, not an INFO 'installed'" \
  'grep -qE "ERROR \| prereqs: .*gnupg" <<<"$OUT" && ! grep -qE "INFO \| prereqs: installed" <<<"$OUT"'
fresh; CASE=prereqs-apt-fails CS_TOOLS="$NOGPG" CS_APT_FAIL=1 run /root true
check "prereqs apt-get fails: ERROR, exit 0, no keyring" '[[ $RC -eq 0 && ! -e $KR ]] && grep -qE "ERROR \| prereqs: apt-get failed" <<<"$OUT"'
check "prereqs apt-get fails: the re-check still runs and every later step still runs" \
  'grep -qE "ERROR \| prereqs: still missing: gnupg" <<<"$OUT" && [[ $(grep -cE "INFO \| (hooksPath|prereqs|php|nextest|llvm-objcopy) took [0-9]+s" <<<"$OUT") -eq 5 ]]'
fresh; CASE=no-yaml CS_NO_YAML=1 run /root true
check "PyYAML absent: python3-yaml is installed (test-cloud-ready.sh needs it, pre-push runs it)" \
  'grep -qE "^apt-get .*install .*python3-yaml" $TMP/calls'
check "PyYAML still absent after the install: ERROR says pre-push will refuse every push" \
  'grep -qE "ERROR \| prereqs: .*python3-yaml.*pre-push will refuse every push" <<<"$OUT"'
fresh; CASE=no-awk CS_TOOLS="$NOAWK" CS_KEY="$TMP/other.gpg" run /root true
check "awk absent: a key with another fingerprint is still refused (the pin fails closed), no keyring, no PHP install" \
  '[[ $RC -eq 0 && ! -e $KR && ! -e $SRC ]] && ! php_installed && grep -qE "ERROR \| php: " <<<"$OUT"'
check "awk absent: the ERROR names awk, not gpg" 'grep -qE "ERROR \| php: awk" <<<"$OUT"'

# ── 6. Every other failure branch: logged, nothing half-installed, exit 0 ───────────────────────────────────
fresh; CS_APT_FAIL=1 run /root true
check "apt-get install fails: ERROR, exit 0" '[[ $RC -eq 0 ]] && grep -qE "ERROR \| php: apt-get failed" <<<"$OUT"'
fresh; printf 'NAME="Ubuntu"\n' >"$TMP/p/etc/os-release"; run /root true
check "no VERSION_CODENAME: ERROR, no keyring, no apt source, no PHP install" \
  '[[ $RC -eq 0 && ! -e $KR && ! -e $SRC ]] && ! php_installed && grep -qE "ERROR \| php: no VERSION_CODENAME" <<<"$OUT"'
fresh; mkdir -p "$TMP/p/usr/share"; : >"$TMP/p/usr/share/keyrings"; run /root true
check "the keyring cannot be written: ERROR, no apt source, no PHP install" \
  '[[ $RC -eq 0 && ! -e $SRC ]] && ! php_installed && grep -qE "ERROR \| php: .*keyring" <<<"$OUT"'
fresh; CS_NO_BCMATH=1 run /root true
check "the oracle installed without bcmath: ERROR" 'grep -qE "ERROR \| php: .*lacks bcmath or dom" <<<"$OUT"'
fresh; CS_NO_DOM=1 run /root true
check "the oracle installed without dom: ERROR" 'grep -qE "ERROR \| php: .*lacks bcmath or dom" <<<"$OUT"'
# An environment cached before dom joined the set (php<oracle> with bcmath only) installs again instead of "present".
fresh; printf '#!/bin/sh\n[ "$1" = -m ] && printf "Core\\nbcmath\\n"\n' >"$FAKE/php$OR"; chmod +x "$FAKE/php$OR"; run /root true
check "a cached oracle with bcmath but no dom is installed again (php$OR-xml asked), then reported present" \
  'grep -qE "^apt-get .*install .*php$ORE-xml" $TMP/calls && ! grep -q "already present" <<<"$OUT" && grep -qE "INFO \| php: .*bcmath and dom installed" <<<"$OUT"'

# ── 6c. The compatibility floor (DEC-592: FLOOR_PHP_MINOR, `scripts/dk --php <floor>`) and the forward PHP (B2) ──
FLE="${FL//./\\.}"
fresh; run /root true
check "the floor gets the oracle's package set (cli, bcmath, mbstring, sqlite3, xml), in an apt call of its own" \
  'l="$(grep -E "^apt-get .*install .*php$FLE-cli" $TMP/calls)"; n=0; for x in bcmath mbstring sqlite3 xml; do grep -q "php$FL-$x" <<<"$l" && n=$((n + 1)); done; [[ $n == 4 ]] && ! grep -q "php$ORE-cli" <<<"$l"'
check "the floor PHP is reported present (INFO php-floor)" 'grep -qE "INFO \| php-floor: .*php$FLE.*bcmath" <<<"$OUT"'
if [[ "$FWD" == "$OR" ]]; then
  check "the forward minor is the oracle's own ($FWD): INFO, and no apt call of its own" \
    'grep -qE "INFO \| php-forward: FORWARD_PHP_MINOR is the oracle" <<<"$OUT" && [[ $(grep -cE "^apt-get .*install .*php$ORE-cli" $TMP/calls) -eq 1 ]]'
else
  check "the forward PHP (php$FWD) is installed in an apt call of its own" 'grep -qE "^apt-get .*install .*php${FWD//./\\.}-cli" $TMP/calls'
fi
fresh; CS_FLOOR_FAIL=1 run /root true
check "the floor install fails: a WARN, never an ERROR, and the oracle is still installed" \
  '[[ $RC -eq 0 ]] && grep -qE "WARN \| php-floor: " <<<"$OUT" && ! grep -qE "ERROR \| php" <<<"$OUT" && php_installed'
fresh; printf 'NAME="Ubuntu"\n' >"$TMP/p/etc/os-release"; run /root true
check "no sury source (the oracle step failed): the floor PHP is not attempted, a WARN says why" \
  '! grep -qE "^apt-get .*install .*php$FLE-cli" $TMP/calls && grep -qE "WARN \| php-floor: " <<<"$OUT"'

# ── 6d. D1: every tool docker/Dockerfile pins is installed here or declared CI-only ────────────────────────
for arg in $(sed -n 's/^ARG \([A-Z_0-9]*\)=.*/\1/p' "$ROOT/docker/Dockerfile" | grep -vE '_SHA256$|^PHORJ_INPUTS$' | sort -u); do
  check "Dockerfile ARG $arg: read by dockerfile_arg here, or on the hook's CI-only line" \
    'grep -qE "dockerfile_arg $arg\b" "$HOOK" || grep -E "^# CI-only in a cloud session \(D1\):" "$HOOK" | grep -qw "$arg"'
done
check "CLAUDE.md names the cloud session's CI-only tools (D1)" 'grep -q "CI-only in a cloud session (D1)" "$ROOT/CLAUDE.md"'
fresh; rm -f "$TMP/repo/scripts/git-hooks/pre-push"; run /root true
check "not phorj's root (no scripts/git-hooks/pre-push): WARN, hooksPath left unset" \
  '[[ -z "$(hooks_path)" ]] && grep -qE "WARN \| hooksPath: " <<<"$OUT"'

# ── 6b. The host runner: with phorj.runner=host, scripts/dk and the hooks never reach for docker ──────────────
# A cloud session uses the host runner (D2) and has no terminal, and pre-push is fail-closed there: a dk or hook that calls
# docker would refuse every push. Shims record calls: `docker` (must stay silent) and `cargo` (must run). The control
# case, with the switch unset, proves the docker shim does record a call. PHORJ_IN_DOCKER is unset because pre-push
# runs this suite inside the toolchain image.
D="$TMP/dkrepo"; mkdir -p "$D/scripts/git-hooks" "$TMP/dkshim"
cp "$ROOT/scripts/dk" "$D/scripts/dk"; cp "$ROOT/scripts/git-hooks/pre-commit" "$D/scripts/git-hooks/pre-commit"
cp "$ROOT/compose.yaml" "$D/compose.yaml"
git -C "$D" init -q
printf '#!/bin/sh\necho "docker $*" >> "%s/dkshim.calls"\nexit 1\n' "$TMP" > "$TMP/dkshim/docker"
printf '#!/bin/sh\necho "cargo $*" >> "%s/dkshim.calls"\necho shim-cargo-ran\n' "$TMP" > "$TMP/dkshim/cargo"
chmod +x "$TMP/dkshim/docker" "$TMP/dkshim/cargo"
# timeout: a hook guard and dk that disagree exec each other forever (seen under sabotage); fail, never wedge a push.
dkrun() { : > "$TMP/dkshim.calls"; OUT="$(cd "$D" && timeout 60 env -u PHORJ_IN_DOCKER PATH="$TMP/dkshim:/usr/bin:/bin" "$@" 2>&1)"; RC=$?; }
git -C "$D" config phorj.runner host
dkrun scripts/dk cargo --version
check "runner=host: dk runs the host cargo" '[[ $RC -eq 0 && "$OUT" == *shim-cargo-ran* ]]'
check "runner=host: dk never calls docker" '! grep -q "^docker" "$TMP/dkshim.calls"'
# B1 (cloud audit 2026-11-23): on the host runner, dk resolves PHP as pre-push does (scripts/toolchain.env), so a
# manual `scripts/dk cargo nextest …` never gates against the machine's bare `php` (Ubuntu's 8.3, no bcmath). A fake
# php<oracle> with bcmath on the shim PATH makes the resolution deterministic; PHORJ_PHP is unset so nothing is inherited.
# toolchain.env reads the oracle minor from docker/Dockerfile beside it, so the fixture carries the real one.
cp "$ROOT/scripts/toolchain.env" "$D/scripts/toolchain.env"
mkdir -p "$D/docker"; cp "$ROOT/docker/Dockerfile" "$D/docker/Dockerfile"
printf '#!/bin/sh\n[ "$1" = -m ] && printf "Core\\nbcmath\\n"\n' >"$TMP/dkshim/php$OR"; chmod +x "$TMP/dkshim/php$OR"
printf '#!/bin/sh\necho "PHORJ_PHP=$PHORJ_PHP"\n' >"$TMP/dkshim/showphp"; chmod +x "$TMP/dkshim/showphp"
want="$(cd "$D" && env -u PHORJ_PHP PATH="$TMP/dkshim:/usr/bin:/bin" bash -c 'source scripts/toolchain.env 2>/dev/null; printf %s "$PHORJ_PHP"')"
dkrun env -u PHORJ_PHP scripts/dk showphp
check "runner=host: dk exports the PHORJ_PHP scripts/toolchain.env resolves (as pre-push does)" \
  '[[ $RC -eq 0 && -n "$want" && "$OUT" == *"PHORJ_PHP=$want"* ]]'
# toolchain.env reads the oracle minor from docker/Dockerfile, never a literal (step 1c of the php86 plan): a fixture
# Dockerfile naming 9.9 resolves the php9.9 shim even with a php<oracle> shim first on the PATH, and with no Dockerfile
# PHORJ_PHP is exported empty (a loud warning), even though this machine has real php builds in /usr/bin.
TC="$TMP/tc-minor"; mkdir -p "$TC/scripts" "$TC/docker" "$TMP/tcshim"
cp "$ROOT/scripts/toolchain.env" "$TC/scripts/toolchain.env"
sed 's/^ARG PHP_MINOR=.*/ARG PHP_MINOR=9.9/' "$ROOT/docker/Dockerfile" >"$TC/docker/Dockerfile"
for v in 9.9 "$OR" "$FL"; do cp "$TMP/dkshim/php$OR" "$TMP/tcshim/php$v"; done
tcphp() { (cd "$TC" && env -u PHORJ_PHP PATH="$TMP/tcshim:/usr/bin:/bin" bash -c 'source scripts/toolchain.env; printf "PHP=%s" "${PHORJ_PHP:-unset}"' 2>&1); }
check "fixture: docker/Dockerfile's oracle minor is not 9.9 (else the next case proves nothing)" '[[ "$OR" != 9.9 ]]'
check "toolchain.env resolves the minor docker/Dockerfile names (a fixture naming 9.9 resolves php9.9)" \
  '[[ "$(tcphp)" == *"PHP=$TMP/tcshim/php9.9" ]]'
rm "$TC/docker/Dockerfile"
check "no docker/Dockerfile: toolchain.env resolves no oracle and says why" \
  'o="$(tcphp)"; [[ "$o" == *"PHP=unset" && "$o" == *"no ARG PHP_MINOR"* ]]'
# "No php<floor>" must be true by construction: a cloud VM has /usr/bin/php<floor> (the hook installs it), so this case read the
# machine and was red on every cloud pre-push (cloud proof run 2026-11-23, F1). It runs on the closed PATH instead:
# the shims, then the fixture's system tools plus the three dk and scripts/toolchain.env use (ls, sort, id).
DKTOOLS="$TMP/tools-dk"; cp -a "$TOOLS" "$DKTOOLS"
for t in ls sort id; do
  p=""; for d in /usr/bin /bin; do [[ -x "$d/$t" ]] && { p="$d/$t"; break; }; done
  if [[ -n "$p" ]]; then ln -sf "$p" "$DKTOOLS/$t"; else bad "fixture: $t is in /usr/bin or /bin"; fi
done
check "fixture: no php$FL resolves on the closed dk PATH (whatever this machine has installed)" \
  '! PATH="$TMP/dkshim:$DKTOOLS" command -v php$FL >/dev/null'
: > "$TMP/dkshim.calls"; OUT="$(cd "$D" && timeout 60 env -u PHORJ_IN_DOCKER PATH="$TMP/dkshim:$DKTOOLS" scripts/dk --php "$FL" cargo --version 2>&1)"; RC=$?
check "runner=host, no php$FL: dk --php $FL refuses, naming .claude/cloud-setup.sh, never docker" \
  '[[ $RC -ne 0 && "$OUT" == *cloud-setup.sh* ]] && ! grep -q "^docker" "$TMP/dkshim.calls"'
cp "$TMP/dkshim/php$OR" "$TMP/dkshim/php$FL"
dkrun env -u PHORJ_PHP scripts/dk --php "$FL" showphp
check "runner=host: dk --php $FL runs on the host with PHORJ_PHP = php$FL (the floor)" '[[ $RC -eq 0 && "$OUT" == *"PHORJ_PHP=$TMP/dkshim/php$FL"* ]] && ! grep -q "^docker" "$TMP/dkshim.calls"'
printf '#!/bin/sh\necho "FWD=$PHORJ_FORWARD_PHPS"\n' >"$TMP/dkshim/showfwd"; chmod +x "$TMP/dkshim/showfwd"
dkrun env -u PHORJ_FORWARD_PHPS scripts/dk showfwd
[[ -x "$TMP/dkshim/php$FWD" ]] || cp "$TMP/dkshim/php$OR" "$TMP/dkshim/php$FWD"
check "runner=host: dk exports PHORJ_FORWARD_PHPS = php$FWD, as the image's ENV does (B2)" '[[ $RC -eq 0 && "$OUT" == *"FWD=$TMP/dkshim/php$FWD"* ]]'
# F3 (cloud proof run 2026-11-23): on the host runner pre-push sources scripts/toolchain.env and never goes through dk,
# so the forward PHP must come from toolchain.env itself, or test-php-forward-probe's real probe SKIPs in every cloud push.
tcfwd() { (cd "$D" && env -u PHORJ_PHP "$@" PATH="$TMP/dkshim:$DKTOOLS" bash -c 'source scripts/toolchain.env 2>/dev/null; printf %s "${PHORJ_FORWARD_PHPS-unset}"'); }
check "toolchain.env exports PHORJ_FORWARD_PHPS = php$FWD (what pre-push sources on the host runner: F3)" \
  '[[ "$(tcfwd -u PHORJ_FORWARD_PHPS)" == "$TMP/dkshim/php$FWD" ]]'
check "toolchain.env keeps an inherited PHORJ_FORWARD_PHPS (the image's ENV)" '[[ "$(tcfwd PHORJ_FORWARD_PHPS=/image/php86)" == /image/php86 ]]'
# The PC is unchanged by F3: with phorj.runner unset, a php8.6 on the PATH (the developer's PC has /usr/bin/php8.6) is
# not exported, so php-forward-probe keeps its phpbrew glob (8.6 AND php-master) instead of that one apt build.
git -C "$D" config --unset phorj.runner
check "PC (runner unset): toolchain.env leaves PHORJ_FORWARD_PHPS unset even with a php$FWD on the PATH" \
  '[[ "$(tcfwd -u PHORJ_FORWARD_PHPS)" == unset ]]'
git -C "$D" config phorj.runner host
rm -f "$TMP/dkshim/php$FWD"
check "toolchain.env with no php$FWD leaves PHORJ_FORWARD_PHPS unset" '[[ "$(tcfwd -u PHORJ_FORWARD_PHPS)" == unset ]]'
dkrun bash scripts/git-hooks/pre-commit
# The fixture is not a whole checkout, so the body stops at its first missing script; reaching it is the point.
check "runner=host: the pre-commit hook runs its body here, never through docker" '[[ "$OUT" == *"[pre-commit] "* ]] && ! grep -q "^docker" "$TMP/dkshim.calls"'
git -C "$D" config --unset phorj.runner
dkrun scripts/dk cargo --version
check "control, runner unset: dk goes to docker (the shim records it) and fails loudly" '[[ $RC -ne 0 ]] && grep -q "^docker" "$TMP/dkshim.calls" && ! grep -q "^cargo" "$TMP/dkshim.calls"'

# ── 7. Nothing leaks: the hook's temp dirs are gone ─────────────────────────────────────────────────────────
check "no run left a temp dir in TMPDIR (checked after every run)" '[[ -z "$LEAKED" ]]'

printf '\n%s passed, %s failed\n' "$PASS" "$FAIL"
[[ $FAIL -eq 0 && $PASS -gt 0 ]]
