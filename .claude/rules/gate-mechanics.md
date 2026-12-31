---
paths:
  - "scripts/git-hooks/**"
  - "Cargo.toml"
  - ".config/nextest.toml"
---

# Gate mechanics — what each git hook runs, and why the test tier is fast

Moved unchanged out of `CLAUDE.md` § "Toolchain & quality gate" on 2026-11-14 (`/rules-split`, plan
`docs/archive/plans/2026-11-14-ground-prep.plan.md`). `CLAUDE.md` keeps the green definition, the full correctness gate
command and a one-line index entry. A new lesson about the hooks, their timings or the build profile belongs HERE,
not in `CLAUDE.md`.

- **Tiered git hooks** (speed, 2026-07-08 — `scripts/git-hooks/{pre-commit,pre-push}`): **pre-commit**
  runs the fast Rust-only tier (`fmt` + `nextest --all-features`, EXCLUDING the two heavy sweeps
  `every_repo_phg_formats_idempotently_and_safely` + `shipped_manual_example_runs_on_both_backends`) —
  ~12s vs ~126s (pre-commit also runs `phg format --check examples selftest` + doc-tests;
  pre-push also runs `fmt --check`, the size-gate, `validate-infra.sh` (DEC-388.4), doc-tests and
  `cargo build --release` — the hooks are the SSOT of their own steps). **pre-push** runs the FULL
  suite (those two included) + `clippy` (`--no-default-features`
  AND `--all-features`) + the PHP-oracle spine check + the speed ratchet. Test-speed rests on
  `Cargo.toml [profile.dev]` (deps opt-2, workspace opt-1, **deps `debug = false`** — that last one cut
  `target/debug` from 24 GB to 7.4 GB, which is what keeps `target/` warm instead of being cleared for
  disk; phorj's own debuginfo is untouched on the dev profile); `cargo-nextest` is the parallel runner (fallback:
  `cargo test`) and IS installed — a warm full-suite cycle is ~43 s.

- **The release build is optimized as one program** (`[profile.release]` `lto = "fat"`, `codegen-units = 1`, 2026-12-31,
  `docs/specs/build/vm-steps.md` section 7): `cargo build --release` takes 5 to 7 minutes instead of 2, on every rebuild, however
  small the change. For a trial build set `CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`; a number
  measured on one says nothing about the shipped binary. The CPU is still hot right after such a build: wait a minute
  before you measure.

- **Disk: one feature set, line tables, a cap** (2026-12-10, `docs/archive/plans/2026-12-10-disk-and-docs-cleanup.plan.md`).
  `target/` had reached 34 GB: the hooks built the ~60 test binaries (100-190 MB each, 86 % debug info) under
  several feature sets. Three changes hold it down. `[profile.test] debug = "line-tables-only"` keeps `file:line` in
  every panic and backtrace and drops variable info from test builds only (`cargo build`/`run` keep `debug = 2`).
  pre-commit tests under `--all-features`, the set pre-push uses, and its format check runs
  `cargo run --profile test --all-features`, so one build serves the whole cycle. And pre-push's last leg,
  `scripts/target-cap.sh`, runs `cargo clean -p phorj -p phorj-playground` when `target/` passes
  `PHORJ_TARGET_CAP_GB` (default 20; dependencies are kept, so the next build recompiles phorj only, ~2 min);
  its behaviour suite is `scripts/test-target-cap.sh`.

- **Claude-config guard and PHP forward probe** (ground-prep row 7, 2026-11-15). `scripts/claude-config-guard.py`
  runs in pre-commit (every commit, under 1 s) and in pre-push, and BLOCKS: C1 the rules files (a scoped file keeps
  valid frontmatter, live globs and its line in `CLAUDE.md`; the always-loaded ones are listed by name in the
  script), C2 every quoted anchor resolves on exactly one line of a tracked file, C3 the line-cite ratchet
  (`scripts/claude-config-baseline.txt`: a count may shrink, never grow — write a new citation as a quoted anchor,
  and lower a row with `--emit-baseline`, which refuses to raise one), C4 the crate and skill counts stated in
  `CLAUDE.md`, `VISION.md`, `README.md` and `SECURITY.md` equal what `Cargo.toml` and `.claude/skills/` give. It
  reads the git index for WHICH files exist and the working tree for their content, so a NEW file must be
  `git add`-ed before the guard sees it, and an unrelated config file left dirty and broken blocks any commit until
  it is fixed or stashed. pre-push also runs the two
  suites (`scripts/test-claude-config-guard.sh`, `scripts/test-php-forward-probe.sh`).
  `scripts/php-forward-probe.sh FILE.phg...` is NOT a gate step: it transpiles each file and lints the PHP on
  every installed build newer than the oracle (found by glob beside it, never named), printing what only the newer
  build reports; lint only, so compile-time deprecations and nothing at run time. A sweep of all examples took
  about 6 minutes under load on 2026-11-15: 0 findings in the 329 that transpile; the other 22 are refused by
  `phg transpile` and were not probed. Section 5 of the probe's suite asserts that `function let` IS reported on a
  machine with a newer PHP, so it turns red in the commit that fixes PHP86-DEPRECATED-NAMES and changes there.
  At write time `.claude/hooks/lint-on-write.sh` relays both, warn-only, for the file just written.

- **The speed gate** (DEC-910, 2026-12-30, plan `docs/plans/2026-12-30-no-loss.plan.md`). The list of known losses only gets
  shorter. `scripts/microbench-leg.sh --verify`, on the quiet PC (load 0.7 or less) and from the main checkout, lints,
  builds, measures all benches, measures again twice what one run does not settle (it refuses at once while a file that counts is ignored or not added), and writes `bench/micro-baseline.json`
  when the judge allows it; nothing else writes that file, and its `_digest` gives an edit or a merge away. pre-push runs
  `scripts/microbench-ratchet.sh push`: a push of `master` passes when nothing that decides the speed changed
  (`microbench-ratchet.sh files` lists it), or when these very sources were measured and no bench lost ground. It measures nothing, so a busy PC is no
  excuse and leaves no debt. The rules are in `scripts/microbench-ratchet.jq`: a bench loses when its best run is
  below 1.0, surely wins when its worst is 1.05 or more. The one exception is a register row the DEVELOPER ruled, marked
  `SPEED-EXCUSED: <bench> <ratio>`, exactly so, in backticks and once for each bench: it lets the bench in once, down to that ratio less 15 %. Ask for it, never write it, and keep the marker out of a row that refuses. After it, `--judge-again` judges
  the kept runs without measuring. A cloud session only compares outputs (`--identity`) and prints the speed OWED. Cloud commits
  that touch the engine therefore need a measurement on the PC before they are pushed to `master`.

- **Owed legs and the leg table** (DEC-597, DEC-598, DEC-599, 2026-11-23). `scripts/owed-legs.sh` keeps what could not run where
  it was in SLICE-STATE's OWED GATE LEGS section; pre-commit's `owed-legs.sh check-staged`
  refuses a commit that deletes an OPEN entry or leaves a new one uncommitted. A cloud session writes no entry and
  is never refused for one: the leg prints what is owed there. Every pre-push leg has a row in
  `scripts/gate-legs.tsv` (everywhere / cloud-only / pc-only / info),
  checked both ways by `scripts/test-gate-legs.sh`: a new leg fails pre-push until it is classified. `test-docker.sh`
  is the one pc-only leg: it runs before the dk re-exec, stdin closed.

- **The hooks run in the toolchain image** (2026-11-19, `docs/archive/plans/2026-11-19-dockerize.plan.md`). Each hook's first
  step re-executes it through `scripts/dk`, which mounts the repo at its host path and forwards git's hook variables:
  a pathspec commit hands pre-commit a temporary `GIT_INDEX_FILE` inside `.git/`, which resolves in the container
  only because the path is the same. pre-push's ref list arrives on stdin, which `dk` passes through (no TTY: `-T`).
  The DEC-378 commit lock moved from `$TMPDIR` to the git dir, because every container has its own `/tmp`. A checkout
  with `git config phorj.runner host` (set only by `.claude/cloud-setup.sh`) runs the hook bodies on the host.
  `scripts/test-docker.sh` holds the wrapper's contract (tools, uid, stdin, env, exit status, the loud failure, and
  the host set: docker, bash, git and five coreutils, from a closed PATH). Two traps: this repo has
  `core.fileMode=false`, so a NEW executable is staged 100644 whatever the disk says (`scripts/dk` was, and every CI
  job died "Permission denied"); `scripts/validate-infra.sh` fails an extensionless shebang file not tracked 100755.
  And a hook guard that disagrees with dk's runner check makes the two exec each other forever:
  `scripts/test-cloud-setup.sh` §6b pins the host-runner dispatch (pre-commit; pre-push carries the same guard).

## From the dockerize plan (2026-11-19)

Copied on 2026-12-14 when the plan was archived (`docs/archive/plans/2026-11-19-dockerize.plan.md`). Each line was
true when written; re-check a line before relying on it.

### Declared exceptions to "everything runs in Docker"
- macOS and Windows release binaries: a Linux container cannot build them (native runners).
- The image is x86_64 only (zig and wasm-pack are fetched as x86_64-linux builds): proven on this x86_64 Linux box
  and GitHub's ubuntu runners; an arm64 host (Apple silicon, Graviton) and docker on macOS or Windows are
  UNVERIFIED. The true host set is docker with its compose plugin, bash, git and five coreutils (`dirname`,
  `basename`, `env`, `id`, `tr`), pinned by `scripts/test-docker.sh` §8 from a closed PATH.
- `oracle-nightly` (PHP 8.7-dev): no official image; non-gating canary, stays on setup-php.
- claude.ai cloud sessions: the `cloud-setup.sh` fallback (ruled above).
- Editors launch the `phg` the container built; it runs on a Linux host whose glibc is at least the newest symbol
  version the binary links: `GLIBC_2.39` for `target/release/phg` [Verified: `objdump -T`, 2026-11-20; image glibc
  2.41, host 2.43]. A macOS or Windows host runs its editors against a native build instead.

### Known issues of the Docker toolchain
- Parity found five defects, each fixed with a test: dk forwarded the host `CARGO_HOME`; `compose run --build` cost
  ~30 s per call (replaced by an input-hash label, ~2 s); `php -n` could not see the shared bcmath (a `-n`-aware
  wrapper); microbench-gate SKIPped as a "source mismatch" (the image declares `PHORJ_PHP_SOURCE`, cases 15b/15c); the
  forward probe had no newer PHP (the 8.6 binary rides in the 8.5 image) and one of its tests leaned on an unset seam.
- `efa88579` committed `scripts/dk` as 100644: this repo sets `core.fileMode=false`, so staging a new file records it
  non-executable whatever the disk says, and only this machine's disk `+x` hid it. Fixed in the index, and
  `scripts/validate-infra.sh` (both hooks) now fails an extensionless shebang file not tracked 100755.
- Not proven by execution, OWED: the G-8 microbench ratchet has never MEASURED in the container (every pre-push run
  so far skipped it for load, as on the host); the fresh-clone pre-commit passed but its test counts were not kept.
  The 2 skipped tests are the same on both sides by construction: the two `#[ignore]` measurement tests.
- The Actions cache stood at 9.6 GB of GitHub's 10 GB on 2026-11-20 (119 entries: image layers plus one cargo/target
  cache per job). Least-recently-used entries are evicted, so a cold image build (~6 min) can return; fewer
  per-job target caches is the lever if that happens.
- A host `cargo` or rust-analyzer sharing `target/` with the container sees a different registry path, so each side
  rebuilds the other's dependencies. Point rust-analyzer at the container, or give the host its own target dir.
- A comment-only edit of `docker/Dockerfile` on 2026-11-20 cost ~15 min: the Rust layers re-ran although no input
  of theirs changed. Cause [Inferred: the layers' timestamps; BuildKit's cache was not inspected]: the builder cache
  was garbage-collected after the 8.6 image build and the 9.4 GB clone build filled the disk. The 8.6 image's
  input label is stale from that edit too, so the next `scripts/dk --php 8.6` rebuilds it.
- `rustup-init` is fetched over TLS without a checksum (zig and wasm-pack are sha256-checked).
- NEEDS INPUT (global Rule 5: an agent definition is edited only on the developer's explicit go):
  `.claude/agents/completeness-reviewer.md` lines 58 and 127 still say `source scripts/toolchain.env &&
  PHORJ_REQUIRE_PHP=1 cargo nextest run --workspace --all-features` and `cargo build --release`; the proposed text is
  `PHORJ_REQUIRE_PHP=1 scripts/dk cargo nextest run --workspace --all-features` and `scripts/dk cargo build --release`.
- `scripts/test-cloud-setup.sh` §6b holds the host runner's dispatch: with `phorj.runner=host`, dk runs the host tool
  and the pre-commit hook runs its body without docker (shims; a control case proves the docker shim records calls;
  both guards sabotaged red). pre-push carries the same guard, untested by that section. A hook guard and dk that disagree exec each other forever, so the fixture runs are bounded.
- `scripts/test-docker.sh` needs docker on the host, so it is a manual contract test (`bash scripts/test-docker.sh`),
  not a pre-push step: pre-push itself runs inside the container.
- `test-lint-on-write.sh` skips one case in the container: its observability check needs the developer's global
  `~/.claude/hooks/log-helpers.sh`, which the project does not (and should not) carry.
- The Claude hook `.claude/hooks/lint-on-write.sh` still uses the host's `jq` to emit its JSON to Claude Code: harness
  plumbing, like bash and git, not a project tool. Its toolchain calls (rustfmt, the config guard, the forward probe)
  go through dk.
- Linux release binaries stay on the native runner too (`release.yml`): built in the trixie image they would link
  against glibc 2.41 (2.39 symbols today), above the ubuntu runner's, raising the floor for users.
- `stub-registry.yml` keeps its own zig version and sha (it publishes, so it is never dispatched from here);
  `scripts/validate-infra.sh` fails when they differ from the Dockerfile's.
- OBSOLETE, kept until the developer agrees: the phpbrew glob in `scripts/toolchain.env` (cloud uses `php8.5`), the
  `/stack/tools/cargo` toolchain and phpbrew builds on this machine.
- The first container build of the whole tree took ~17 min under load ~30 (deps rebuild once: the registry path
  differs from the host's), the first image build ~23 min; afterwards dk costs ~2 s per call.
