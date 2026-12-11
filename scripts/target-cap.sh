#!/usr/bin/env bash
# Keeps `target/` under a size cap (plan docs/plans/2026-12-10-disk-and-docs-cleanup.plan.md, row 4).
#
# Why: cargo 1.100 keeps one directory per build unit (`target/debug/build/<crate>/<hash>/out/`), and every gate
# writes a full set of phorj test binaries. On 2026-12-10 the cloud VM's `target/` reached 34 GB in three hours,
# 26 GB of it phorj's own test binaries. Past the cap this runs `cargo clean -p phorj -p phorj-playground`: it
# removes only this workspace's own artifacts (31.8 GiB of the 34 GB that day) and keeps every dependency, so the
# next build recompiles phorj (a few minutes), never the dependency tree.
#
# Run as the last pre-push leg, after the release build and the microbench leg have used `target/`.
#   PHORJ_TARGET_CAP_GB  the cap in whole GB (default 20); 0 always cleans
#   CARGO_TARGET_DIR     honoured, as cargo honours it
# Exit 0 under the cap or after a clean; 2 on a malformed cap; a failing `cargo clean` fails the leg.
set -euo pipefail
export LC_ALL=C

root="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
dir="${CARGO_TARGET_DIR:-$root/target}"
cap="${PHORJ_TARGET_CAP_GB:-20}"

# Spelled-out digits: `[0-9]` is a locale range (it matched ٥ and ² under en_US.UTF-8, panel 2026-09-28). At most
# 6 digits, so `cap * 1048576` never wraps; `10#` keeps a leading 0 from being read as octal.
if [[ ! "$cap" =~ ^[0123456789]{1,6}$ ]]; then
  echo "target-cap: PHORJ_TARGET_CAP_GB must be a whole number of GB (at most 6 digits), got '$cap'" >&2
  exit 2
fi
cap_kb=$(( 10#$cap * 1048576 ))

if [[ ! -d "$dir" ]]; then
  echo "target-cap: $dir does not exist, nothing to cap"
  exit 0
fi

used_kb="$(du -sk "$dir" | cut -f1)"
if [[ ! "$used_kb" =~ ^[0123456789]+$ ]]; then
  echo "target-cap: could not read the size of $dir (du printed '$used_kb')" >&2
  exit 2
fi

used_gb=$(( 10#$used_kb / 1048576 ))
if (( 10#$used_kb <= cap_kb )); then
  echo "target-cap: $dir holds ${used_gb} GB, within the ${cap} GB cap"
  exit 0
fi

echo "target-cap: $dir holds ${used_gb} GB, over the ${cap} GB cap: cleaning this workspace's own artifacts"
echo "target-cap: dependencies are kept; the next build recompiles phorj"
cargo clean --manifest-path "$root/Cargo.toml" -p phorj -p phorj-playground
after_kb="$(du -sk "$dir" | cut -f1)"
echo "target-cap: $dir now holds ${after_kb} KB"
