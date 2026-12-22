# CLAUDE.md — phorj

> This file holds the RULES for how Claude delivers code here — quality, carefulness, gates.
> The language itself (surface, roadmap, milestones, decisions, history) lives in the docs
> files under "Where things live". Boundary test before adding anything: *does Claude need
> this to deliver correct code?* If not, it belongs in docs, not here.

Phorj is a statically-typed, PHP-inspired language implemented in Rust (edition 2021; the core
pipeline stays std-only, and **16 vetted, feature-gated crates** are admitted across the policy's
approved domains — crypto `argon2`, `regex` + `fancy-regex` (DEC-461), signals `ctrlc`, stackful coroutines `corosensei`,
graphemes `unicode-segmentation`, TLS `rustls`+`webpki-roots`, SQL `rusqlite`/`postgres`/`mysql`,
mail `lettre`, native codegen `cranelift`+`cranelift-jit`+`cranelift-module`, HTML5 parsing `html5ever`. **`Cargo.toml` and
`docs/specs/UNIFIED-SPEC.md` §"External dependency policy" are the SSOT — never restate a count here
without re-deriving it from `Cargo.toml`;** the previous "four exceptions" wording had drifted to a
~3× understatement, and the policy section itself warns that understated dependency claims "must not
be repeated"): lexer → parser → type-checker → tree-walking
interpreter (the reference oracle) + bytecode compiler/stack VM + Phorj→PHP transpiler, plus a
PHP→Phorj lifter, LSP, formatter, test runner, and debugger. Single developer, commits direct to
`master` on the developer's machine (cloud sessions use their own branch: § Git autonomy), remote is
GitHub (`tmessaoudi-official/phorj`). The binary is `phg`; sources are `.phg`.

## Questions — `AskUserQuestion`, sparingly

Questions to the developer use the **`AskUserQuestion` tool**, per the global framework: options with
the recommended one FIRST (labelled, with its reason) and a visible *"none of these / challenge the
premise"* escape. Invariant 15's ADJUDICATION RULE governs a question's *shape* — its five parts,
after-states-inside-options, and the DEC-row discipline are unchanged. Protocol: the global
`/ask-human` skill, § "Question quality"; this repo's additions: `.claude/skills/phg-ask-human/SKILL.md`.

## Routing

This sub-project is handled with the global reasoning framework (`~/.claude/CLAUDE.md`) — the
developer's own persistent install; this repo never writes it on the PC (the container-era
`scripts/claude-bootstrap/` reinstaller was removed 2026-08-18). In claude.ai cloud sessions the
developer's separate global kit `claude-code-setup` installs it, and runs this repo's
`.claude/cloud-setup.sh` for phorj's toolchain (DEC-577, § Git autonomy); the in-repo encrypted copy
`tools/cloud-kit/` (DEC-570) is RETIRED and removed — never restore it. This repo is
NOT `/stack` infrastructure, and there is **no orchestrator agent to route to** — the
`global-stack-lead-dev` agent was deleted 2026-08-19 at the developer's request; never recreate it,
and never route work here (or in `/stack`) to it. Work is done directly in this conversation; the
read-only reviewer agents in `.claude/agents/` are unaffected. No `/stack`-level
CLAUDE.md loads here: this repo's `.claude/settings.local.json` excludes them (`claudeMdExcludes`,
written by `~/.claude/bin/stack-claude-md-scope.sh`). `/stack`'s own path-scoped rules
(`/stack/.claude/rules/`) can still load on a matching read — some of their globs match `CLAUDE.md`,
`.claude/**` and a few root filenames under this folder (observed 2026-11-14); they describe `/stack`
and do not govern phorj.

Besides the `domain-*` expertise packs (see `expertise-core`), the repo carries exactly FOUR skills, all repo-specific by name and content (global-is-reference
ruling, 2026-08-18 — a repo may not duplicate anything that exists in `~/.claude/`):
`/phg-ask-human` (this repo's additions to the global question protocol), `/phg-lenses` (the mandatory
review dimensions + sleuth lens K), `/phg-qa-sweep` (end-to-end QA on the shipped `phg`
binary), and `/phg-ship-slice` (the per-slice definition-of-done checklist run before a row is marked
done — it cites the delivery invariants below and never restates them). Every other skill — `/sweep`, `/sleuth`, `/inspect`, `/gaps`, `/forge`, `/cross-check`,
`/converge`, `/pre-commit`, `/aggregate-findings`, `/handoff`, `/retrospective`,
`/expanding-context` — comes from the developer's global install. **Before running ANY of those
global review skills here, load `/phg-lenses` first**: it carries the phorj invariants-as-dimensions,
lens K and the repo conventions that the deleted repo-local copies used to enforce. Reviewer agents
stay in `.claude/agents/`.

## Toolchain & quality gate

- **Run everything in Docker** (developer directive 2026-11-19, plan `docs/archive/plans/2026-11-19-dockerize.plan.md`): the
  host needs docker (with its compose plugin), bash, git and coreutils, nothing else (`scripts/test-docker.sh` pins the set). `scripts/dk <cmd>` runs any command in the toolchain image
  (`docker/Dockerfile`, the ONE place a tool version is written; Rust's stays in `rust-toolchain.toml`), as the host
  uid, with the repo at its host path, so `target/` and every path are shared. Never call a host `cargo`, `php`,
  `node` or `/stack/tools/*` path; the git hooks re-run themselves through `dk`. Cloud sessions are the one host
  runner (D2, 2026-11-23: docker may run there, but the host runner is the proven path): `.claude/cloud-setup.sh`
  installs the Dockerfile's versions of every pre-push need, the 8.6 oracle and the 8.5 floor included, and sets
  `git config phorj.runner host`. CI-only in a cloud session (D1): zig + cargo-zigbuild, wasm-pack, node, the
  pdo_mysql/pdo_pgsql extensions and oha (`scripts/http-bench.sh`, a PC script, DEC-597); CI's image carries them on every cloud branch (the live DB round-trips still run
  nowhere: LIVE-ROUNDTRIPS-NOWHERE).

  | command | runs | replaces |
  |---|---|---|
  | `scripts/dk cargo …` | the pinned Rust, cargo-nextest, llvm-objcopy, zig + cargo-zigbuild | host `/stack/tools/cargo` |
  | `scripts/dk php -n …` | PHP 8.6 + bcmath + dom, the oracle (`PHORJ_PHP` is set in the image) | phpbrew `php-8.5.*` via `scripts/toolchain.env` |
  | `scripts/dk --php 8.5 …` | the same image on PHP 8.5, the compatibility floor (CI's `gate-php85`) | host php 8.5 |
  | `scripts/dk wasm-pack …` / `node …` / `npm …` | the playground and the VS Code extension | host node, wasm-pack |
  | `scripts/dk` | a shell in the toolchain | — |
- **Green means ALL of:** `cargo test --workspace` + `cargo clippy --all-targets`
  + `cargo fmt --check` + `cargo build --release`, clean. **`jit` is a DEFAULT feature** (developer-ruled
  2026-07-09) — so bare `cargo test`/`build`/`clippy` include the JIT (the `--features jit` still written
  in CI's JIT job is a harmless redundant no-op; the hooks test under `--all-features`). Also verify the jit-off path still
  compiles: `cargo check --no-default-features`. Run without native codegen via `phg run --no-jit`
  (byte-identical VM fallback, no rebuild). Warnings fail the build (`[lints] warnings = "deny"`);
  `#![deny(unsafe_code)]` on both crate roots — the JIT's audited `unsafe` (confined to `src/jit/`) is the
  sole island; toolchain pinned by `rust-toolchain.toml`.
- **Tiered git hooks** — pre-commit runs the fast tier, pre-push the FULL gate; the hooks
  (`scripts/git-hooks/{pre-commit,pre-push}`) are the SSOT of their own steps. What each one runs, the timings and
  the `[profile.dev]` settings behind them → `.claude/rules/gate-mechanics.md` (loads when you read
  `scripts/git-hooks/**`, `Cargo.toml` or `.config/nextest.toml`).
- **Full correctness gate — ALL-FEATURES (developer-ruled 2026-07-16)** (before claiming any feature
  done, and always before a push):
  `PHORJ_REQUIRE_PHP=1 scripts/dk cargo nextest run --workspace --all-features`
  + `scripts/dk cargo clippy --all-targets --all-features` + `scripts/dk cargo clippy --all-targets --no-default-features`
  + `scripts/dk cargo fmt --check` + `scripts/dk cargo build --release`. **`--all-features` is mandatory**: the non-default
  features (`http-client`, `mail`, `database-postgres`, `database-mysql`) are otherwise NEVER compiled/linted/tested
  by the gate — the `--features jit`-only gate hid real clippy lints in those files (DEC-264 build).
  The live DB/mail/http round-trips self-skip when their `PHORJ_*_TEST_DSN`/server env is absent
  (skip-loud). With `PHORJ_REQUIRE_PHP=1` a missing `php` FAILS the oracle (never skips).
  PHP oracle = **PHP 8.6** (DEC-592, since 2026-12-03): the image's `php:8.6-cli-trixie` base (`docker/Dockerfile`
  `PHP_MINOR`), whose tag floats the patch (never pinned — no script may pin a patch version). Transpile floor =
  **PHP 8.5** until the first stable release: the generated PHP must still run there (`FLOOR_PHP_MINOR`, CI's
  `gate-php85`, `scripts/dk --php 8.5`). Any `php` on the host is whatever the machine carries (a dev build,
  8.7.0-dev, on 2026-09-29; 8.5.4 with JIT off on 2026-11-15) and is never the oracle — never gate against it.
- **PHP oracle resolution** — the image's PHP (one path for local and CI, so one PCRE2), the `php -n` wrapper, the
  host-runner fallback (`scripts/toolchain.env`) and the no-pin check → `.claude/rules/php-oracle.md` (loads when
  you read `scripts/toolchain.env`, `scripts/validate-infra.sh`, `scripts/test-validate-infra.sh`, `tests/**`,
  `src/transpile/**`, `src/lift/**`, `src/native/**` or `.github/workflows/**`).
- **Perf:** `phg benchmark <file>` (median-of-N, output-identity gated) for before/after numbers;
  CI regression gate: `scripts/perf-gate.sh`.
- **After each shipped feature:** `cargo build --release` and report the binary path
  (`target/release/phg`) — standing developer rule.

## Certification ladder (DEC-268, 2026-07-16 — governs every 3C/6C gate in this project)

> ⚖️ **RATIFIED 2026-09-09 (DEC-518) — what actually runs, and why it is not what this section says.**
> The MAXIMAL tier below has NOT been the live practice since 2026-08-19. Two things override it, and
> both were previously recorded only outside the repo, which is why a reader of this file could not
> tell: (1) the **economize ruling** — one `advisor()` call per ordinary 3C/6C gate, and the full
> 3-lens panel ONCE at a milestone boundary against a FROZEN commit, with docs-only batches carving
> out entirely (path-based `git diff --name-only`, no executable surface ⇒ no panel); (2) a
> **autonomous mode** — the ask-human gate family bypassed for this tree (global CLAUDE.md § Mode,
> 2026-09-27; an `autonomous-3c-bypass` file alone no longer switches it) — which replaces the
> per-gate tier question with the project's certification schedule
> (the project's `certification-schedule` file in the per-project store under `~/.claude/projects/`, whose slug
> differs per machine; asked once). Between gates the refuting is done by EXECUTABLE evidence —
> failing test first, confirmed red for the stated reason, then a sabotage/mutation check proving the
> suite would notice the guarantee breaking — which is the part that is genuinely non-negotiable here.
> The MAXIMAL text below stands as the tier to RECOMMEND at a milestone boundary and as the ceiling
> the developer can call for at any gate; it is no longer read as the per-task default.

**MAXIMAL tier, all task sizes** (see the ratification note directly above — this is the milestone
ceiling, not the per-task default). Every 3C pre-work and every 6C pre-completion gate = a
**3-lens fresh-context reviewer PANEL** (correctness+regression / security+safety-promises /
completeness+blast-radius), each lens adversarial and **evidence-based** (the reviewer reads the
actual diff/tests/specs itself — never certify from the author's narrative). **TWO consecutive
fully-clean rounds** required; any finding → fix → the clean counter resets; cap 5 rounds →
ask-human, never silently proceed. Availability chain: `advisor()` (**available on this machine**)
→ read-only reviewer subagents → 3 distinct-lens self-passes + mandatory
disclosure. The quality gate above is always the floor, never the certification.

**THE THREE LENSES NOW EXIST AS AGENTS** (2026-08-06 — until then only the first did, so the mandated
panel was structurally impossible and every gate fell through to the self-graded rung):

| lens | agent | spawn it when |
|---|---|---|
| correctness + regression | `.claude/agents/backend-parity-reviewer.md` | any backend, value kernel, `Op` set, checker or transpiler change |
| security + safety-promises | `.claude/agents/safety-promises-reviewer.md` | `src/jit/`, a network verb, an `ext/` module, or any claim a reader relies on |
| completeness + blast-radius | `.claude/agents/completeness-reviewer.md` | **every** gate — it is the lens that catches "declared done, one surface left behind" |

Spawn all three in ONE message so they run concurrently on independent contexts. They are read-only
(`Read, Grep, Glob, Bash`) and each ends with `PANEL VERDICT: CLEAN — …` or `PANEL VERDICT: FINDINGS — n`.
Self-grading is now the LAST rung, not the default — and using it still requires the disclosure.

## Git autonomy (overrides global Rule 10 — authorized by the developer, 2026-06-16)

Autonomous `git add` + `git commit` + `git push` are **authorized** (push added by developer ruling
2026-07-29, DEC-417): stage, commit and push ready work without asking, when the quality gate above
is green. Limits:
- **Authorized:** `git add`, `git commit`, `git push` — descriptive messages, `feat:`/`fix:`/`docs:`/
  `test:` prefixes matching history.
- **CLOUD SESSIONS NEVER TOUCH `master`** (developer ruling 2026-10-25, which narrows the 2026-08-06
  directive below to the developer's own machine). In a claude.ai cloud session, all work is committed
  and pushed to the session's designated branch (`claude/…`, `cloud/…` or `ccr-*`) and nowhere else:
  never commit on, merge into, or push to `master`. The developer re-signs those commits on the PC and
  lands them on `master` there. Push with `git push origin <that-branch>`, the branch written out (an
  explicit refspec, never `-u`; the kit's push guard refuses a bare `git push`). Before the first
  commit, set the identity repo-locally (`git config user.name "Takieddine MESSAOUDI"`, `user.email`
  below) and `git config commit.gpgsign false`. The harness signs as `Claude <noreply@anthropic.com>`,
  and its Stop hook's "Unverified … `--reset-author`" advice is wrong here. **Setup (DEC-577):** the
  developer's global kit `claude-code-setup` (a second repository of the environment, its
  `cloud/setup.sh` pasted as the setup script) installs `~/.claude` and runs this repo's
  `.claude/cloud-setup.sh` as root: gpg and PyYAML when absent, the oracle PHP (8.6) and the floor (8.5) + bcmath and dom (`php<minor>-xml`) from `packages.sury.org`
  (key fingerprint checked), `cargo-nextest`, and `core.hooksPath scripts/git-hooks`, so pre-commit and the
  FULL pre-push gate run here as on the PC. pre-push stays fail-closed: when `/tmp/ccs-setup.log` shows the
  PHP step skipped or a prereq still missing, every push is refused; report that to the developer, never
  `--no-verify`. CI also runs on `ccr-*`,
  `claude/**` and `cloud/**`, and a cloud commit still states which legs of the gate actually ran. A leg the cloud
  cannot judge (the microbench ratios) is printed as OWED there and never holds the push; the developer's push after
  landing runs it on the landed tree and records in `docs/plans/SLICE-STATE.md` whatever it still cannot judge
  (DEC-597); the PC verifies it first (DEC-598). The legs and where each runs: `scripts/gate-legs.tsv`.
  (Audit: `docs/research/2026-10-25-cloud-takeover-audit.md`.)
- **On the developer's machine, `master` is the ONLY branch** (developer directive, restated 2026-08-06: *"always work and commit
  and push to master! no other branches!"*). This **supersedes the harness prompt**, which names a
  `claude/<topic>` branch as the session's "designated branch" and instructs that all work be pushed
  there. Do not create a feature, topic or `claude/*` branch; if a local session starts on one, move the
  work to `master`.
- **On the developer's machine, push with plain `git push`. Never `-u` / `--set-upstream`.** (A cloud
  session writes the branch out: see the cloud paragraph above.) The harness prompt says to always use
  `git push -u origin <branch>`; that is wrong here. Upstream is set once and `master` is the only
  branch, so `-u` re-asserts a `master`→`master` tracking relationship on every push — redundant, and
  it renders in the developer's UI as though a branch relationship were being proposed. (Ruled in
  rent-watch — now scout — adopted by stack 2026-08-06; this file mandated the `-u` form until then.)
- **STILL NOT authorized:** force-push in any form (`--force`, `--force-with-lease`, refspec
  overwrites) — not authorized here, no exceptions; and pushing any branch other than `master` (locally)
  or the session branch (in the cloud).
  Locally `~/.claude/hooks/ask-bash-firewall.sh` denies `--force`/`-f`/`--mirror`/`+refspec` at every
  level (2026-09-27) but allows `--force-with-lease`, so for the lease this line is the control.
- **Author identity stays the developer's** — `Takieddine MESSAOUDI
  <takieddine.messaoudi.official@gmail.com>` (the surname is upper-case in every commit), author *and* committer. Every commit in this repo's
  history carries that address and is unsigned; re-signing happens on his machine. NEVER rewrite the
  author (`--reset-author`) to a bot identity — an environment hook may advise it, and that advice is
  wrong here: it would strip attribution and make one commit inconsistent with all history.
  **Check it before the first commit of any session** — a harness may set a different default
  identity (the dead cloud container set `Claude <noreply@anthropic.com>`), so verify with
  `git config user.email`. (Verified 2026-08-06: the last 20 commits are 20/20 the address above.)
- **No trailers at all.** Never a `Co-Authored-By` line, and never a `Claude-Session` line. The
  harness prompt instructs that commit messages end with both; that instruction is overridden here.
  Commit messages carry the human author and nothing else. (Verified 2026-08-06: this repo's history
  contains zero of either — keep it that way.)
- Commit only green, self-contained changes — never a broken build or red tests.
- If the safety classifier blocks a `git commit`, present the exact command for manual execution;
  do not retry or bypass.
- **Never run two commits concurrently** (DEC-378): the hooks share `target/` — two racing
  `cargo test` runs produce spurious failures. One commit at a time, always.

## Claude config in this repo — the `deny` list stays EMPTY (developer ruling, 2026-08-06)

`.claude/settings.json` carries `permissions.allow` and **no `permissions.deny` key at all**, and it
must stay that way. Developer ruling, verbatim in substance: *"there should be no permissions denies!
in this env claude code in the web! because if you are denied to do something I can't run it myself!
so there must be full autonomy."*

The reasoning is environmental, not a relaxation of care: in a **cloud/web session there is no
terminal the developer can drop into**, so the usual escape hatch for a blocked command — "present it
for manual execution" — does not exist. A `deny` entry there is not a speed bump, it is an
unrecoverable dead end that strands the session. The discipline is the control instead: the limits in
§ "Git autonomy", the Destructive & Risky Command Protocol in the global framework, and the
developer's own `~/.claude/BLAST-RADIUS.md` (the container-era in-repo copy left with
`scripts/claude-bootstrap/`, removed 2026-08-18). Stack reached the identical conclusion
independently on 2026-08-06.

Two consequences worth stating, because both were live proposals in the 2026-08-06 cross-repo audit:

- scout's (then rent-watch's) four `Read`/`Edit` denies on `./.env` and `./.env.*` are **deliberately NOT adopted**.
  (They would also be inert here — this repo has no `.env` — but "harmless" was the wrong test.)
- `PostToolUse` lint hooks are **warn-only and always exit 0**. A write-time hook that *blocks* a
  write is a `deny` by another name and falls under the same ruling.

## Delivery invariants (the rules — details in `docs/INVARIANTS.md`)

1. **Byte-identity spine.** `phg run` ≡ `phg run --tree-walker` ≡ transpiled PHP under a real
   `php` (there is NO `runvm` command — the VM is `run`'s default engine, the tree-walker its
   `--tree-walker` oracle) —
   identical stdout AND identical failure behaviour, for every program and every example.
   Enforced by `tests/differential.rs` (globs `examples/**/*.phg`, project-aware). Nothing is
   "done" until the full correctness gate above has run green. THREE disclosed exceptions, all
   under rule 14 and none a silent degrade: **concurrency** (its PHP leg is excluded outright),
   **resource limits** (memory, stack depth and PHP's own nesting limits differ per leg: DEC-842)
   and **a wait under a signal** (`Time.sleep`: DEC-487/DEC-497; a read of stdin: DEC-798; a child process or a lock: DEC-863 — the
   sleep transpiles and a frozen clock is a no-op on every leg, so everything the oracle can
   express agrees; only the native legs' early wake on a signal has no PHP counterpart, `pcntl`
   being a forbidden ini extension). Keep
   this count correct — README's caveat block and FEATURES carry the same list, and a stale
   "ONE" here teaches the next session that anything else it finds is a bug rather than a
   disclosure.
2. **The ruling or the spec decides; the interpreter breaks ties** (DEC-848, 2026-12-21). When
   backends disagree and neither a ruling nor the spec says who is right, the tree-walker is the
   reference. It was the wrong leg three times, so read the ruling first.
3. **Mechanical exhaustiveness — `Op` AND `Expr`/`Stmt`/`Pattern`** (widened 2026-07-30, DEC-356).
   A **new `Op` variant extends three exhaustive matches in the same commit:** `vm::exec_op`
   (`src/vm/exec.rs:12`), `BytecodeProgram::validate` (`src/chunk/validate.rs:21`),
   `compiler::stack_effect` (`src/compiler/emit.rs:77`). All three are wildcard-free (verified
   2026-07-25) — never reintroduce a `_` arm.
   **The same rule governs `Expr` (38) / `Stmt` (16) / `Pattern` (11) — and `Item` (8) since CD-31,
   2026-09-02:** a rewriter's total walk carries
   NO catch-all, and a *named* one (`other => other`, `leaf => leaf`) is worse than `_` because it reads
   as deliberate and greps as handled. Leaf sets are single-sourced as or-pattern macros in
   `src/ast/leaves.rs` so `rustc` still enforces exhaustiveness; exemptions are recorded as CD rows,
   never silent. This class already panicked the compiler on valid user code (an `html"…"` inside a
   tuple → `unreachable!("html literal not resolved before compilation")`).
4. **Value kernels are single-sourced** in `src/value/` — checked int/float arithmetic + the canonical
   fault consts in `src/value/arith.rs`, `compare_ord` alongside. Never re-inline them in a backend; fault bodies are
   parity-affecting.
5. **Compile-time-only sugar is expanded OUT of the AST before any backend** (type aliases,
   generics erasure, html — all via the single `cli::check_and_expand` chokepoint). New sugar
   follows the same discipline: backends and the PHP output must never see it.
6. **Reified operands thread ALL vm-compile paths.** Anything that compiles for the VM
   (the playground VM pane, `disassemble`, `benchmark`, …) must go through
   `check_and_expand_reified` + `compile_with`, never plain `compile` — a miss hides a VM≠tree-walker
   divergence
   off the differential's CLI path.
7. **CTy-operand trap (MUST-CHECK).** Un-rejecting an expression form, or adding one whose result
   can be an arithmetic operand, requires the compiler's `CTy` resolver to type it — and a
   differential case shaped `expr + 1`. Otherwise the VM rejects what the interpreter accepts.
8. **Mid-expression scratch slots (MUST-CHECK).** Ops that stash a receiver (`??`/`?.`/`!`-unwrap
   family) must use `self.height - 1`, not `locals.len() - 1`; any new such construct needs a
   differential case with TWO of them in one expression.
9. **Examples ship with features** (developer rule, definition-of-done): every shipped feature
   lands, in the same change, a runnable example under `examples/` (auto-gated by the
   differential glob) + an `examples/README.md` entry. CLI/tooling features get a walkthrough
   README + a small companion `.phg`. Faults can't be runnable examples — capture them in a
   README instead.
10. **Determinism.** `run`/`check`/`transpile` never touch the network (the DEC-316 package-manager
    verbs `phg add`/`install`/`update`/`remove`, plus `phg build --target`'s sha256-verified
    cross-compile stub download, are the only network commands; `phg vendor` is
    retired and errors — DEC-282); examples use only deterministic inputs; any user-facing list derived from
    `HashMap`/`HashSet` iteration is sorted before rendering.
11. **No perf change without a measured before/after** from `phg benchmark` (and no perf claim
    above [Inferred] without one).
12. **Naming in code Claude writes:** packages/types/type-params PascalCase (`package Main;`,
    `Core.` reserved); functions/natives camelCase (`Output.printLine`); keyword `function`
    (never `fn`), return types `: T`, mandatory `new` for construction, explicit `this.field`.
    The naming SSOT is `docs/specs/UNIFIED-SPEC.md` §"Naming overhaul".
13. **File-size anti-regrowth** (ratified 2026-07-02; AMENDED 2026-07-16, DEC-262): **soft cap
    300 lines / hard cap 500** per source file — "everything organized/structured/decoupled into
    clear many files". Split-as-you-go is the DEFAULT: a feature that would push a file past the
    soft cap STARTS by splitting it. Split by cohesion into `foo/mod.rs` + sub-files (M-Decomp
    pattern, `pub(super)` for moved methods) — never by line count alone; genuinely-cohesive
    exhaustive-match units comply via index/dispatcher patterns. Applies to new code immediately,
    to existing files as M-Decomp reaches them.
    **What `scripts/size-gate.sh` ACTUALLY enforces is a RATCHET, not a cap** (stated here by
    DEC-518, 2026-09-09, because the wording above had been read as a live 500-line ceiling):
    it fails only on a NEW or GROWING hard-cap breach (or a malformed `size-baseline.txt` row), and on 2026-09-09 reported
    `grandfathered=56 fails=0 warns=168` [Verified 2026-09-09] — i.e. **56 files are permanently
    over the 500 hard cap and 168 over the 300 soft cap**, and the gate is green (re-measured
    2026-11-14: `grandfathered=54 fails=0 warns=176`). So the caps bind
    every file you TOUCH and every file you ADD; they do not describe the tree as it stands. Do not
    cite "hard cap 500" as a property of this repo, and do not add a grandfathered entry — the
    ratchet only ever tightens.
14. **THE LADDER RULE** (ratified 2026-07-02 — governs every feature with no PHP analog).
    When a feature has no faithful idiomatic PHP mapping, SURFACE it to the developer with a
    ladder analysis — never decide alone. Ladder: (1) faithful idiomatic PHP exists → transpile;
    (2) no faithful mapping → native-only: `E-TRANSPILE-<FEATURE>` hard error on transpile,
    differential-harness quarantine, and a disclosure paragraph wherever byte-identity is
    claimed; (3) silent semantic downgrade: FORBIDDEN. Every exclusion is a tracked, tested,
    register-recorded artifact. (First application: concurrency — the `E-CONCURRENCY-NO-PHP`
    hard error + differential quarantine; DEC-369 deleted the never-shipped
    `--sequential-concurrency` opt-in from this rule.)
15. **ADJUDICATION RULE** (ratified 2026-07-02; question FORM amended 2026-07-27). User-visible
    language/design decisions are the developer's, made interactively — an autonomous session
    records them as PENDING questions, never rules on them. Every design question ships with a
    minimal current-syntax failing program embedded IN the question text and the after-state stated
    INSIDE each option (prose written outside the option list is missed while options are being
    compared). Recommended option first, with the why, and a visible *"none of these / challenge the
    premise"* escape. Questions are delivered via **`AskUserQuestion`** (re-inverted 2026-08-18 —
    the container-era plain-text ban existed because the tool silently failed in the dead cloud
    container; on this machine it works and the global Stop hook requires it), then STOP and wait;
    never assume an answer, never proceed on a default. **Small cases (DEC-831, 2026-12-21):** where the legs
    disagree on a corner and no rule decides, a session refuses the program at check time (or faults the same way
    on every leg), logs it `ASSUMED (review)` as a register row, and the developer may reverse it; syntax, the
    meaning of ordinary code, defaults and security stay the developer's, asked in one weekly batch. The protocol is the global `/ask-human` skill
    plus this repo's additions in `.claude/skills/phg-ask-human/SKILL.md` (which carries this rule's autonomous-mode carve-out).

16. **CROSS-LANGUAGE SCAN + BYTE-IDENTITY-IS-A-TOOL** (META-7, ratified 2026-07-16). Before
    designing anything meant to beat PHP, survey how other languages (Rust/Kotlin/Swift/TS/Go/C#…)
    solved it. Byte-identity is NOT the priority ordering: emitting a `__phorj_*` helper to keep
    the PHP leg identical is always an acceptable tool — but the trade is ALWAYS surfaced with an
    explanation and ruled by the developer, never self-decided. Standing rule (DEC-371): PHP's
    lack of a feature is never a reason against building it; the only PHP-shaped question is
    which Invariant-14 ladder case the transpile leg takes.
17. **Always-current surfaces** (ratified 2026-07-16; **LSP/editor bar raised to 100% by developer
    ruling 2026-07-29, DEC-417**): `phg check` ≡ LSP diagnostics (same pipeline, never diverge —
    DEC-252); **transpile AND lift updated in the same change** as every language/stdlib feature (a
    feature that runs but doesn't transpile/lift, or vice versa, is not done); editors
    both-same-change (DEC-181) unchanged.
    **THE 100% RULE: the LSP and both editor integrations must support EVERYTHING we implement —
    no exceptions, no lag.** A language or stdlib feature is NOT done until the LSP surfaces it
    everywhere it could appear (completion, hover, go-to-definition, find-usages, document symbols,
    diagnostics **with the right LSP tags**, signature help) AND both editors (VS Code + the LSP4IJ
    JetBrains path) are updated in the SAME change — including the TextMate/syntax grammars when new
    syntax lands. "The compiler knows it but the editor doesn't" is an incomplete feature, and the
    definition-of-done checklist for every slice carries an explicit LSP+editors row.
18. **Perf-bench doctrine** (DEC-259, ratified 2026-07-16): everything with a PHP equivalent is
    benched against it (I/O modules via fixtures — no blanket carve-out); real-application MACRO
    benches (whole programs/pipelines) join the suite; `var/phorj-app` (gitignored) is the
    developer's live real-world comparison app — never propose deleting it. WIN-OR-FLAG applies
    to all of it. NO-HIDDEN-LOSS (DEC-365): an unmeasurable or failing bench is recorded as an
    OWED verdict, never reported as passed, never re-baselined via `--emit`; a confirmed real
    loss gets fixed — refactor or implement the win — never suppressed.
19. **Plans live in the repo; ZERO divergence from the SSOT** (ratified 2026-07-21; SSOT quartet
    made explicit and MANDATORY by developer ruling 2026-07-29). Every plan
    or spec Claude produces is persisted IN the repo — the out-of-repo plan-mode file
    (`.claude/plans/*`) is an ephemeral scratchpad, NEVER the record of truth (a plan in the repo
    survives any one machine and lands beside the code it governs). **The SSOT quartet — every session MUST read these
    before working and write through them, never around them:**
    - `docs/plans/MASTER-PLAN.md` — the roadmap SSOT (waves, priorities, percentage ledger);
    - `docs/specs/UNIFIED-SPEC.md` — the language/spec SSOT (surface, naming, dependency policy);
    - `docs/plans/SLICE-STATE.md` — the current-slice SSOT (the live cursor: what is being built
      NOW + the queue — a session that starts or finishes a slice updates it in the same change);
    - the decision register `docs/research/full-audit/raw/C-decisions.md` (every DEC row/ruling).
    Any other document that states roadmap, spec, slice, or decision content is a POINTER to
    these, never a second copy. A
    plan approved for build is mirrored into these BEFORE or IN the commit that starts the work; a
    spec ruled-but-not-yet-built is recorded there too (as QUEUED), so a fresh context resumes
    purely from repo state. **No divergent artifact** (extends Invariant 17's unified-docs
    discipline to plans): every roadmap item, decision, and slice-status lives in exactly ONE
    canonical place and everything else points to it — MASTER-PLAN + register + SLICE-STATE are
    kept mutually consistent in the SAME change, never forked into a parallel doc.

## Where things live (pointers — read these instead of duplicating them here)

- **Path-scoped rules** (`.claude/rules/`, each loads only when a file matching its `paths:` is READ):
  `php-oracle.md` and `gate-mechanics.md`, both indexed under "Toolchain & quality gate" above. **Intake rule:** a
  new lesson goes to the matching rules file or `domain-*` pack, not into this file — this file takes only what must
  be known BEFORE any file is opened (a gate, a never-do, an invariant). A rules file is pruned or split again past
  ~300 lines when path-scoped, ~150 when unscoped (an unscoped rule loads every session, like this file).
- **THE ROADMAP (single source of truth):** `docs/plans/MASTER-PLAN.md` — the goal and the standing against it,
  the one order of work (its NOW section), the milestones, the stdlib charter, the rejected-with-reasons appendix
  (rewritten short 2026-12-14, DEC-753; the earlier text is `docs/archive/plans/MASTER-PLAN-history-2026.md`). Rows
  with no date yet: `docs/plans/BACKLOG.md`. Build specs: `docs/specs/build/`. Read it before starting any work.
- **Correctness invariants (detail):** `docs/INVARIANTS.md` — read before touching backends,
  value kernels, or the `Op` set. Its entries are numbered **`T-1`…`T-14`** (DEC-518, 2026-09-09):
  a DIFFERENT scale from the delivery invariants above, which used to collide with it number-for-number.
  "Invariant N" anywhere in this repo means the delivery invariant; `T-N` means the technical one.
- **Architecture / module map:** `docs/ARCHITECTURE.md`.
- **Language surface:** `FEATURES.md` + `examples/README.md` (living showcase);
  frozen designs in `docs/specs/`.
- **Decisions:** the decision register `docs/research/full-audit/raw/C-decisions.md` (canonical —
  all DEC rows + supersession chains, DEC-267/META-7 as of the 2026-07-16 audit) + `## Decisions
  Log` sections in living `docs/plans/*.plan.md`.
- **Completion status:** `CHANGELOG.md` (per change); `docs/MILESTONES.md` is history up to 2026-09; the parity %
  model in `docs/research/full-audit/raw/M-gap-matrix.md` §4 (recompute at every milestone close).
- **History (chronological narrative):** `docs/HISTORY.md`.
- **Known limitations / deferred work:** `KNOWN_ISSUES.md`.
- **Session-level gotchas:** auto-memory index (`MEMORY.md` in the project memory dir).
- **The goal (north star):** `.claude/rules/north-star.md` — loaded every session: the goal, the
  defects-first rule, the release rule and the fifteen axis bars with their checkers (DEC-578,
  DEC-579, DEC-580). The philosophy behind it is `VISION.md`, imported on the next line so that
  every session — cloud sessions included — reads it. Neither is restated here.

@VISION.md
