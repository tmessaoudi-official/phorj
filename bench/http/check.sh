#!/usr/bin/env bash
# Smoke check of the HTTP bench servers: every route of routes.md, compared byte for byte (status, Content-Type,
# body). No timing. usage: bench/http/check.sh NAME=BASE_URL...   e.g. phorj=http://127.0.0.1:18080
# Exit 0 when every server passes every case; 1 when any case differs; 2 on a usage error.
set -euo pipefail

if [[ $# -eq 0 ]]; then
  echo "usage: $0 NAME=BASE_URL..." >&2
  exit 2
fi

cpu_body() { # the /cpu body for n rows (routes.md)
  local n=$1 i out='<table>'
  for ((i = 1; i <= n; i++)); do out+="<tr><td>${i}</td><td>$(((i * i) % 997))</td></tr>"; done
  printf '%s</table>' "$out"
}

# path | status | Content-Type ("-" = not compared) | body ("-" = not compared)
CASES=(
  "/plaintext|200|text/plain|Hello, World!"
  '/json|200|application/json|{"message":"Hello, World!"}'
  "/cpu?n=3|200|text/html; charset=utf-8|$(cpu_body 3)"
  "/cpu|200|text/html; charset=utf-8|$(cpu_body 100)"
  "/cpu?n=x|200|text/html; charset=utf-8|$(cpu_body 100)"
  "/cpu?n=5000|200|text/html; charset=utf-8|$(cpu_body 1000)"
  '/db?id=1|200|application/json|{"id":1,"randomNumber":7920}'
  '/db?id=10000|200|application/json|{"id":10000,"randomNumber":1}'
  '/db?id=0|200|application/json|{"id":1,"randomNumber":7920}'
  "/no-such-route|404|-|-"
)
# The transpiled-bridge server (phorj-transpiled) cannot serve /db: Core.Database is native-only, so the route is
# refused, and the refusal is checked instead (bench/http/phorj/bridge.phg).
REFUSED_DB='501|text/plain|E-TRANSPILE-DB: Core.Database is native-only (THE LADDER RULE)'

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fails=0 passes=0
for arg in "$@"; do
  name=${arg%%=*} base=${arg#*=}
  if [[ "$name" == "$arg" || -z "$base" ]]; then
    echo "check: bad argument '$arg' (want NAME=BASE_URL)" >&2
    exit 2
  fi
  for c in "${CASES[@]}"; do
    IFS='|' read -r path want_status want_type want_body <<<"$c"
    if [[ "$name" == phorj-transpiled && "$path" == /db* ]]; then
      IFS='|' read -r want_status want_type want_body <<<"$REFUSED_DB"
    fi
    if ! got_status=$(curl -s --max-time 10 -o "$tmp/body" -D "$tmp/head" -w '%{http_code}' "$base$path"); then
      echo "FAIL $name $path: no answer"; fails=$((fails + 1)); continue
    fi
    got_type=$(tr -d '\r' <"$tmp/head" | sed -n 's/^[Cc]ontent-[Tt]ype:[[:space:]]*//p' | head -n1)
    problem=""
    [[ "$got_status" == "$want_status" ]] || problem+=" status $got_status (want $want_status)"
    [[ "$want_type" == "-" || "$got_type" == "$want_type" ]] || problem+=" type '$got_type' (want '$want_type')"
    if [[ "$want_body" != "-" ]] && ! cmp -s "$tmp/body" <(printf '%s' "$want_body"); then
      problem+=" body $(head -c 60 "$tmp/body" | tr -c '[:print:]' '?')... ($(wc -c <"$tmp/body") bytes, want ${#want_body})"
    fi
    if [[ -n "$problem" ]]; then
      echo "FAIL $name $path:$problem"; fails=$((fails + 1))
    else
      passes=$((passes + 1))
    fi
  done
done
echo "check: $passes passed, $fails failed ($# server(s) x ${#CASES[@]} cases)"
[[ $fails -eq 0 ]]
