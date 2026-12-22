# Plan unification and full review Plan

> **START HERE (resume point, 2026-12-14).** The full review is done, the plan below is approved by the developer
> (DEC-753 to DEC-756), and nothing else has been changed yet. **The next step is Status row 3: the cleanup, docs
> commit.** Do the rows in order. Rows 8 and 9 start only on the developer's word. This file is the order of work
> until `docs/plans/MASTER-PLAN.md` is rewritten short (row 3); after that MASTER-PLAN is the single entry and this
> file is archived when its last row closes.
>
> **What the approval covers:** the order of work, the shape of the single entry, and the archive list. It ratifies
> no language or design decision. Every row tagged *needs ruling* is a proposal until the developer rules it in
> Invariant-15 form.
>
> **Raw evidence:** 16 audit reports, the working notes, the fate table and the omissions list are in the developer's
> private per-project store on the PC, folder `audit-2026-12-14` beside the auto-memory folder (56 files, 1.4 MB).
> They are not in this repository: one report describes the private first application, and several describe how
> security defects are triggered (DEC-645). Rows 3 and 4 need this file only. Rows 5 to 7 also need lists that are
> only in that folder, so they run on the PC: the stale queue rows (reports `PB-slice-state`, `SB-known-issues`);
> the ruled-and-unbuilt ledger lines and the unratified Claude decisions (the five `R*-register-*` reports); the
> unratified autonomous picks and the questions that live only in plan files (`PE-plans-recent`, `PCD-plans-older`);
> the timings behind the speed programme (`VA-dev-speed`). Row 8's scope is section 9 of this file.

## Goal

Judge every decision, ruling, invariant and plan against the goal of the language (a language inspired by PHP with
better syntax; the best ideas of other languages in harmony; a bridge to PHP both ways; by default much faster, more
secure, more robust and more memory efficient than PHP; problems caught before running). Then unify all plans into
one entry with a corrected scope, an order and a timeline, archive what diverges, and reorder the work so the first
real application (DEC-650) can be ported and the concepts tested in a real app. Development speed is in scope.

## Decisions Log
- [2026-12-14 16:12] AGREED: DEC-753: the single entry (MASTER-PLAN rewritten short, SLICE-STATE cut to cursor and queue) and the archive list of 50 plan files are approved as proposed - the developer, plan gate 2026-12-14. Covers order and shape only; ratifies no language decision.
- [2026-12-14 16:12] AGREED: DEC-754: port slices S0 to S3 need not wait for the application's Python version to be finished (amends the same-day narrowing of DEC-707); they start after M0 on the commit the developer names; the developer added 'but not now': nothing starts in this session.
- [2026-12-14 16:12] AGREED: DEC-755: speed step 1 adopted in full - defect fast lane, no commit hashes in prose, microbench off the push path, short required reading - the developer, plan gate 2026-12-14. Ruled, not in force until Status row 6 has changed the hooks and the rules files.
- [2026-12-14 16:12] AGREED: DEC-756: a code-side second pass (six read-only agents: src by subsystem, and the built surface against the register) is wanted, 'but not now' - the developer, plan gate 2026-12-14. It starts on the developer's word.
- [2026-12-14 16:12] AGREED: Save everything, make the start point and the order clear, commit and push, then stop - the developer, plan gate 2026-12-14. No file is moved or rewritten in this session: the cleanup is Status row 3.
- [2026-12-14 17:48] AGREED: Session 2026-12-14 (second): the developer wants every plan and spec prepared and proven, nothing implemented; implementation follows on another model. Scope gate answers: (1) Status rows 3 and 5 (plan and docs work) are done in this session; (2) build-ready specs are written for all work that is ruled or needs no ruling (rows 4, 6, 10; the ruled-unbuilt items; open P0/P1 defects by family); (3) items that wait on a ruling are prepared in Invariant-15 form and asked in rounds of four at the end of the session.
- [2026-12-14 17:56] ASSUMED (review): Build specs live in docs/specs/build/ (an index plus one file per defect family, feature or speed step) and state no order; the order stays in MASTER-PLAN's NOW section — because a spec is not a plan and the regrowth rule forbids a plan file per fix; advisor() agreed 2026-12-14. Alternatives: one file per defect (about 110 files), or specs inside the plan file.
- [2026-12-14 17:56] ASSUMED (review): Rows that archived plans leave unscheduled (bridge backlog, owed measurements, developer actions, research items) go to one file docs/plans/BACKLOG.md, which states no order, so MASTER-PLAN stays near 300 lines — because the fate table names destinations MASTER-PLAN cannot hold; advisor() agreed 2026-12-14. Alternatives: keep them in MASTER-PLAN (breaks the size target), or leave them in the archived files (they would stop being live).
- [2026-12-14 17:56] ASSUMED (review): Spec agents run on the session's model (no override in the model table), about 21 general-purpose agents in waves of five, writing only under the gitignored var/claude/specs-2026-12-14/ — because the developer chose the widest spec scope at the gate. Alternatives: a cheaper model for the proof sweep.
- [2026-12-14 18:42] ASSUMED (review): Landed build specs are one self-contained file per queue id under docs/specs/build/defects/ (program and the day's output inlined), written by land.py only after the main session's re-run matched the agent's saved output — because the working folder is gitignored and a spec must stand without it (advisor check 2026-12-14). Alternatives: one file per defect family; committing the repro programs as files.
- [2026-12-14 18:42] AGREED: The developer stopped the spec session for the weekly usage limit: save everything, commit, push, and leave an exact resume point (the Resume section). The 6C advisor check of this session was not run for the same reason.
- [2026-12-14 19:09] AGREED: Rulings session 1 (sixteen questions, four rounds, every answer the recommended option): DEC-758 typed process errors; DEC-759 child stdin as bytes; DEC-760 generated JSON decode and encode for any class; DEC-761 a run-once start function for serve; DEC-762 the VM runs finally and using on a fault; DEC-763 file modes at creation plus setMode; DEC-764 the dom extension as a named exception with a guard; DEC-765 the selectors crate admitted; DEC-766 a literal selector checked, a built one faults; DEC-702 ToString may not throw; DEC-589 a repeated regex group name refused everywhere; DEC-634 a second constructor refused; DEC-697 parent.constructor on every path; DEC-667 erased generic member refused now, Any later; DEC-701 an override may not widen throws; DEC-691 an explicit key bound.
- [2026-12-14 19:23] AGREED: Follow-up round of rulings session 1 (all recommended): DEC-767 plain Process.run keeps the fault on its default cap; DEC-768 a second, fallible iterator interface (Closable takes the same shape); DEC-769 generated JSON is lenient on shape and strict on type; DEC-770 the proposed names are accepted.
- [2026-12-19 11:29] ASSUMED (review): Build order: landed defect specs first, smallest ruled one first (NEG-POW-PRECEDENCE, P1), because no P0 has a landed build spec yet; the user's 'fix first' answer said P0s in order. Alternatives: write P0 specs first.
- [2026-12-19 19:28] ASSUMED (review): HTML-OVERLOAD-NEVER-SELECTED closed by dispatching Html/Attr as strings (ParamKind::Str) instead of the build spec's static binding (DEC-219) — because E-OVERLOAD-ERASE already refuses every set where a raw string could reach an Html/Attr member (pinned by a_raw_string_never_reaches_an_html_or_attr_overload), and the point fix covers virtual calls and keeps frame names, which static binding would have changed. Advisor agreed. Alternatives: static binding per DEC-219 (Large, leaks mangled frame names); a runtime Html tag (DEC-704 (c)).
- [2026-12-21 06:23] ASSUMED (review) — superseded: the decision is PENDING as DEC-804 in the register, the one record. NEWCOLL-ARGS-SKIP-INJECTED-IMPORT and the call-type-argument twin: a bare injected type in new List<T>() or id<T>(x) type arguments is now refused (E-INJECTED-TYPE-BARE), breaking programs that relied on the hole (3 examples + 4 conformance goldens gained import Core.Http.Route) — because the nothing-in-the-wind ruling makes every symbol import-gated and the old code comment said these were meant to be enforced. Alternatives: keep accepting and file a PENDING question.
- [2026-12-21 07:48] ASSUMED (review): Round 4 of the three-lens panel on the frozen commit "fix: panel round 3 on the injected-type batch" closed without a round 5: parity and completeness clean, safety found only two missing commas (fixed docs-only in "docs: two missing commas (panel round 4)"), plus a class-extends test added after. Basis: the upload to the remote is held, docs-only batches need no panel, and round 5 is the cap. The next panel before the branch goes out starts its frozen range at that round-3 commit or earlier. Alternatives: run round 5 now.

## Formal Plan

### 1. Verdict against the goal

Basis column: *verified* = the parent session read the code line or ran the grep on 2026-12-14; *reported* = an
audit agent's finding, not re-checked.

| Goal clause | Where Phorj stands | Basis |
|---|---|---|
| Inspired by PHP, better syntax | Mostly principled (no sigil, `.` access, exhaustive `match`, no magic names). Debt: pairs of spellings for one job: arrow and colon return types both parse, `for in` and `foreach`, `is` and `instanceof`, `Core.File` and `Core.Fs`, dot and double-colon static access. | verified: `src/parser/exprs/primary.rs`, register rows |
| Best ideas of other languages, in harmony | The ideas are in; harmony is not. Multiple inheritance with traits, hooks and constructor forwarding has no closed semantics (about 20 open composition rows, DEC-624). Four error mechanisms with contradictory guidance. Overloads chosen at run time. | verified: register, SLICE-STATE |
| Bridge to PHP | Transpile: 261 of 264 corpus programs agree; it refuses Database, serve, HttpClient, Mail and Session, so a web app cannot cross. Lift: about half of real files give a draft; 10 of 114 packages of the Symfony application check; no real PHP application lifts, checks and runs. Methods are emitted without their visibility, so a private method is public in the generated PHP. | verified: `src/transpile/functions.rs`, the refusal codes; reported: census numbers |
| Much faster than PHP by default | True only where the JIT engages. The interpreter needs about 15 times PHP's instructions per operation (the register's own measurement). Maps and sets are linear scans outside the JIT. Some wins are memo tables over four fixed inputs. Application-shaped losses stay in the baseline (JSON round trip, query parsing, file lines). | verified: `src/value/collections.rs`, `src/jit/handles/sets_ext.rs`; reported: ratios |
| More secure | Two security defects are in no tracking file (class transport security in the Postgres driver; class request integrity in the HTTP client; DEC-645 form in the Known issues below); the HTTP client's loopback default contradicts DEC-678; no fuzzing. | verified: `src/ext/database/natives/postgres.rs`, `src/ext/http_client/engine.rs`, `src/ext/http_client/prelude.rs` |
| More robust | The no-crash contract is breached by deep input; there is no cycle collector (DEC-205, ruled in July); a write to a captured local inside a lambda is silently lost (DEC-357, ruled in July, unbuilt). | verified |
| More memory efficient | About twice PHP per element; a value is 32 bytes; the axis has no checker. | verified: size; reported: ratio |
| Problems caught before running | Not yet: overload ambiguity, "no field" and "read before set" are run-time faults; natives fault uncatchably on bad input (DEC-180); `Json.parse` returns null (DEC-503 unbuilt); `override` is unchecked (DEC-192 unbuilt); `throws` is not part of override conformance (DEC-701). | verified: the codes are absent from `src/` |

North star: none of the fifteen axes is met (9 partly, 3 not, 3 unmeasured). (reported)

### 2. Five root causes

1. **The checker does not hand its types to the backends.** The VM compiler, the transpiler and the JIT re-derive
   them: about 14 defects in one month, three "must check" invariants (6, 7, 8), a narrowing engine written twice,
   and a checker that narrows less than it could so that it matches the VM (DEC-184).
2. **The object model is wider than its semantics.** About 18 fixes and 11 open rulings in one month. PHP has no
   multiple inheritance, so the lifter never produces it.
3. **Decisions a static language can make at check time are made at run time**: overload selection, definite
   initialisation, the fault model, native input errors.
4. **Rulings outrun building, and the record does not say which is which.** 717 decision ids; 167 register lines
   with PENDING; 94 ledger lines ruled and not built (counted by script over the five register reports); 95
   autonomous picks and 14 user-visible Claude decisions never ratified; status words that are wrong; nothing expires.
5. **The per-change ceremony, not the machine, is the constraint.** The machine gate is 6 to 13 % of a change. A fix
   touches 7 to 10 documents; a feature touches 13 to 15 places; the full gate runs 3 or 4 times per landed change;
   the four files a session must read total 2.1 MB.

### 3. What to defend (do not reopen)

The differential spine with a real PHP oracle; no catch-all arms; single value kernels; one expansion chokepoint;
the ladder rule (no silent downgrade); immutable by default; checked integer overflow; exhaustive `match`; explicit
imports for libraries; test-first with a mutation check; the toolchain in Docker.

### 4. Challenges to the goal itself (questions for the developer; none is decided)

1. "Catches all problems before running" cannot be literal (overflow, division by zero, index range and stack depth
   stay). Proposed wording: no silent wrong answer; everything the checker can decide is decided at check time; the
   remaining run-time failures are a closed, published list.
2. "Much faster than PHP by default" is false today for what a web application does. A JIT does not win web
   requests; the competitor is PHP in worker mode. Route: hashed ordered maps, single-pass JSON, the serving model,
   and macro benchmarks as the headline.
3. "100 % of the vision, no park" (DEC-493) is the pattern that cost Perl 6 a decade. Proposed: 1.0 is a frozen
   stable subset with its checkers green, one real application and Conduit measured, and a published "not in v1" list.
4. "The best ideas of all languages" pulls against "in harmony". The plan carries a cut list, not only an add list.
5. Every user-visible detail being the developer's ruling is the source of latency (the TOML module needed ten
   rulings). Proposed: three tiers (language semantics: developer; library shape inside the charter: Claude, logged,
   reviewed weekly; implementation: Claude).

### 5. The order of work: six milestones

Spans: inside Phorj a focused day closes about 15 defects or about 6 feature rows (counted from the closed-defect
and readiness rows of 2026-12-09 to 12-13). Port work has no measured rate and M0 depends on the developer's time
for rulings, so every span is a guess. Five focused days a week are assumed.

| # | Milestone | Content (tag) | Exit test | Span |
|---|---|---|---|---|
| M0 | Clean ground | Status rows 3 to 7: single entry and archive (section 7); queue truth; speed step 1 (ruled: DEC-755); rulings session 1 (section 8). | doc guards green; a fresh session needs under 20 KB to know what is next; every open P0 has an answer | 3 focused days plus the developer's ruling time |
| M1 | Port foundation | Port slices S0 to S3 in the application's private repository; their definitions stay there (ruled: DEC-754, starts on the developer's word). In Phorj: the capture-write check (ruled: DEC-357); `Json.parse` as a Result (ruled: DEC-503); the G8 HTML-document rows (ruled: DEC-469, DEC-747, DEC-749; DEC-752 needs ruling); the P0 and P1 defects on the port's path (several need ruling); a fault runs `finally` on the VM (needs ruling). Speed step 2. | the application's acceptance tests for S1 to S3 pass against the Phorj binary; a small fix lands in 20 minutes | 8 to 10 focused days |
| M2 | Port complete; check time, part 1 | Port slices S4 to S9. In Phorj: a side table of types for every backend (needs ruling: DEC-630); overloads resolved at check time (needs ruling); definite initialisation (needs ruling: DEC-693); typed errors for native input (ruled: DEC-180); `override` (ruled: DEC-192); a hashed, insertion-ordered map kernel in `src/value/` with no new crate (internal; needs ruling only if a crate is wanted); a run-once server value (needs ruling). | the application's page tests pass against the Phorj binary; axis 15 gets its first checker | about 15 focused days |
| M2b | Defects by family | The P0 and P1 defects off the port's path (about 100) through five structural fixes: static overload resolution, definite initialisation, one fault model, per-package name resolution, a PHP identifier sanitizer. Runs beside M2 to M4 as rulings arrive. To rule: DEC-707's suspension of defects-first ends when M2's exit test passes; DEC-644 then governs the stable tag only. | no open P0; no open P1 inside the stable subset | spread over M2 to M4 |
| M3 | Conduit, measured | Serving model (needs ruling: DEC-638); typed JSON decode and encode (needs ruling); validation through member attributes (ruled: DEC-552); JWT (needs ruling); migrations (needs ruling); Postgres TLS posture (needs ruling); column mapping (ruled: DEC-398, DEC-399, DEC-403); compression (ruled: DEC-407); trusted proxies (ruled: DEC-406). Comparators brought up to the current conformance suite and published: Laravel in worker mode, Symfony 7, Rust with axum and SQLx. Open-loop load, p99, peak memory. | the conformance suite passes; one published report with method and raw data; axes 14 and 6 get checkers | about 20 focused days |
| M4 | Bridge proof | Lift census as a ratchet (ruled: DEC-593); vendor stubs (ruled: DEC-551); `Any` (ruled: DEC-335; its narrowing rule needs ruling); method visibility in generated PHP (needs ruling for overload sets); namespaced emission (needs ruling: DEC-213 declined it); one real PHP application lifts, checks and runs; `phg transpile` emits a Composer package (needs ruling). | the census number is in CI; the application's own tests pass on the lifted code | about 20 focused days |
| M5 | Stable subset | The stable subset frozen and the cut list applied (needs ruling, item by item); a 40 to 60 KB language reference whose examples run as tests (needs ruling); version numbers (needs ruling); fuzzing (needs ruling: a dependency) and a serve soak test. | the fifteen checkers green on the subset; the first stable tag is the developer's instruction | about 20 focused days |

Parked with a reason, not deleted: the XML domain, Intl, IMAP and MIME, ahead-of-time compilation, a tracing
collector, `Core.Sandbox`, Edition 2024, the scout depth oracle, the JSON kinds in the JIT (dead code to remove).
The port will not exercise SQL, sessions, mail, the bridge, lift, `spawn` or generics-heavy code: M3 and M4 must.

### 6. Development speed programme

Target: a small fix lands in 20 minutes or less, of which 5 minutes or less is machine time.

| Step | Change | Removes | Status |
|---|---|---|---|
| 1 | Defect fast lane: failing test, fix, green, commit; one record (the queue row closes in place); no plan file for a fix with no design question. | most of the per-fix bookkeeping | ruled: DEC-755 (1), to build |
| 1 | Evidence is the commit, found by defect id; documents stop citing commit hashes. | hash-remap commits and guard G3 work | ruled: DEC-755 (2), to build |
| 1 | The microbench leg leaves the push path and runs nightly on a quiet box; later an instruction-count gate per bench. | settle time and false blocks on every push | ruled: DEC-755 (3), to build |
| 1 | A session must read MASTER-PLAN and the SLICE-STATE cursor; the register is looked up by id. | 2.1 MB per session | ruled: DEC-755 (4), takes effect with row 3 |
| 1 | CI catches up with the stated gate: all features, nextest, the PHP 8.5 job runs only the PHP-leg binaries, the redundant JIT job is dropped. | CI time; the gap between the stated gate and CI | no ruling needed |
| 2 | Gate once per tree: a tree CI already passed is not re-run in full at landing. | 2 or 3 of the 3 or 4 full gate runs | needs ruling |
| 2 | The 82 integration-test binaries merged into 1 to 3; corpus tests sharded; no double interpretation. | link time and serial corpus time | no ruling needed |
| 2 | The defect queue as data, its views generated. | five hand-kept copies of one fact | code change with tests: three scripts parse SLICE-STATE |
| 2 | One generated LSP conformance test over the module catalogue and the native registry replaces the manual LSP row. | a manual check that failed three times in one week | no ruling needed |
| 3 | Decision tiers, a weekly rulings batch, expiry of unbuilt rulings; a register row is one line with a status and a superseded-by cell. | ruling latency and stale statuses | needs ruling |
| 3 | The nineteen delivery invariants restated as ten, every mechanical check kept. | prose duties with no enforcer | needs ruling |

Never cut: the PHP-oracle differential; clippy and tests under all features; the wasm check; the corpus run-count
floors; test-first red; the release build before `master`; the Windows file-system CI job; CI as the authority.

Until Status row 6 has changed the hooks, CLAUDE.md and the north-star page, the existing rules bind: DEC-755 is
ruled, not yet in force.

### 7. Cleanup: the single entry and the archive list (approved: DEC-753)

**Single entry.** `docs/plans/MASTER-PLAN.md` keeps its path (47 files cite it) and is rewritten to about 300
lines: goal and scorecard, the NOW pointer, the milestones of section 5, the rulings index, the parked list, the
maintenance rules. Live content that stays in it: the stdlib charter (section 10, 16 lines) and the rejected-items
appendix (Appendix A, 19 lines). Everything else moves to `docs/archive/plans/MASTER-PLAN-history-2026.md`. Headings
that always-loaded files cite in prose ("finishing wave", "locked ruling C", "W6-1", "THE QUEUE", "G-4") are kept as
one-line stubs, or the citing line is edited in the same commit.
`docs/plans/SLICE-STATE.md` keeps its path (81 files cite it; `scripts/queue-counts.py`, `scripts/owed-legs.sh` and
`scripts/disk-reclaim.sh` read it) and keeps the DEFECT QUEUE heading, its table shape and the OWED markers. Its
history (about 54 % of the file) moves to `docs/archive/plans/SLICE-STATE-ARCHIVE.md`.

**Two commits.**
1. Docs commit: `git mv` each file below to `docs/archive/plans/` with a first line "Superseded by
   docs/plans/MASTER-PLAN.md"; the copy-first column is done before the move; the 14 markdown files outside
   `docs/plans/` that cite a moved plan are fixed (CLAUDE.md, three rules files, one skill, UNIFIED-SPEC, the
   register, KNOWN_ISSUES, CHANGELOG, the HTTP bench README, the examples README and three research files);
   `scripts/doc-guards.sh` and `scripts/claude-config-guard.py` stay green. Checked on 2026-12-14: no quoted anchor
   points into a moved file; all 17 non-markdown lines that name a moved plan are comments, so no script, test or
   workflow reads a moved path; the G3 baseline holds keys only for MASTER-PLAN and SLICE-STATE.
2. Comment commit, under the full gate: 17 comment lines in 14 non-markdown files name a moved plan (one file under
   `src/`, two under `tests/`, six under `scripts/`, two under `.github/`, `docker/Dockerfile`, `compose.yaml`,
   `.claude/cloud-setup.sh`). They are re-pointed; behaviour is unchanged.

**Outside `docs/plans/`.** `ROADMAP.md` becomes a 10-line pointer to MASTER-PLAN; `docs/GA-CHECKLIST.md` is
archived; `docs/MILESTONES.md` is kept as history with a header line; `SEMVER.md` and `STABILITY.md` wait for the
versioning ruling.

**Regrowth rule** (the August consolidation, DEC-490, regrew from 9 files to 55): a plan whose rows are all done is
archived in the commit that closes it, checked by a doc guard; a single-defect fix gets no plan file.

**Later, each with its own gate:** the register's row format (1.3 MB today); KNOWN_ISSUES (391 KB, about 70 % not
live); CHANGELOG (829 KB); DEFECTS-CLOSED merged with `docs/KNOWN-ISSUES-FIXED.md`; the defect queue as data.

**Privacy.** The public MASTER-PLAN names port slices by number only. Security rows carry id, class, grade and file
(DEC-645).

**Fate of each of the 55 files in `docs/plans/`.** KEEP-LIVE stays; REWRITE is rewritten in place; KEEP stays
unchanged for now; MERGE has its open rows merged into MASTER-PLAN and is then archived; the two ARCHIVE fates move
to `docs/archive/plans/`.

<!-- fate-table -->
| File | Fate | Copy or merge first |
|---|---|---|
| `2026-12-09-first-real-app-readiness.plan.md` | KEEP-LIVE | becomes the NOW section; fix the seven stale PENDING mentions |
| `2026-12-13-html-document.plan.md` | KEEP-LIVE | sub-plan of G8 until it closes |
| `MASTER-PLAN.md` | REWRITE | about 300 lines; history ranges to docs/archive/plans/MASTER-PLAN-history-2026.md |
| `SLICE-STATE.md` | REWRITE | small cursor + defect queue (path, DEFECT QUEUE heading and OWED markers kept); history to docs/archive/plans/SLICE-STATE-ARCHIVE.md |
| `DEFECTS-CLOSED.md` | KEEP | unchanged for now; merging it with the other closed-defect archive is a later step |
| `2026-10-08-audit-remediation.plan.md` | MERGE | open code rows 4c, 4i, 5, 13 into the defect queue; rows 14-17; the HELD ASSUMED at line 29; rows 7/8 are this unification |
| `2026-11-23-php86-floor-and-bridge.plan.md` | MERGE | steps 1c-PC, 2, 3-census (DEC-593), 4, 5 T-list; the five large _owed losses |
| `2026-12-08-known-issues-shrink.plan.md` | MERGE | the F1-F12 defect-family table (exists only here); steps 4-7 |
| `2026-12-08-launch-review.plan.md` | MERGE | T1 rulings, T3 (DEC-562 stages), T4 hygiene rows |
| `2026-12-09-deep-review.plan.md` | MERGE | one row: synthesis scorecard |
| `2026-12-09-http-throughput-bench.plan.md` | MERGE | row: PC report, then DEC-638 |
| `2026-08-31-post-slice3-consolidation.plan.md` | ARCHIVE-AFTER-COPY | residue rows K16, LSP-PRELUDE-DEFINITION, K12, F2, C4, Phase B options; Part 7 verification doctrine (one paragraph) |
| `2026-09-02-php-parity-readiness.plan.md` | ARCHIVE-AFTER-COPY | census table, A1-A31 capability matrix, 5d list, question queue; fix steps 10/11/13 status first |
| `2026-09-05-big-wave-2.plan.md` | ARCHIVE-AFTER-COPY | Q-W2-1, Q-W2-2 and the four AGREED (autonomous) calls into the rulings list |
| `2026-09-07-scout-forcing-function.plan.md` | ARCHIVE-AFTER-COPY | 21 open rows into a bridge backlog table; Q-0908-4, Q-L1c-1, Q-1001-1; 4l-b8b and 4l-b10 into the defect queue |
| `2026-09-13-dependency-upgrade.plan.md` | ARCHIVE-AFTER-COPY | row 11 Edition 2024 with its measured cost |
| `2026-09-27-twes-in-forcing-function.plan.md` | ARCHIVE-AFTER-COPY | T3-T12 rows and the census numbers into the bridge backlog |
| `2026-11-14-ground-prep.plan.md` | ARCHIVE-AFTER-COPY | V50, K6, AE-14 questions; the 84 spec cross-check findings in gitignored var/; certification-schedule vs advisor-only |
| `2026-11-17-defect-grading.plan.md` | ARCHIVE-AFTER-COPY | three research items |
| `2026-11-19-dependency-refresh.plan.md` | ARCHIVE-AFTER-COPY | cranelift 0.137 perf OWED; php-run.js removal; cargo-audit in CI |
| `2026-11-19-dockerize.plan.md` | ARCHIVE-AFTER-COPY | declared exceptions and still-true known issues into .claude/rules/gate-mechanics.md; re-point citations |
| `2026-11-20-nonutf8-argv.plan.md` | ARCHIVE-AFTER-COPY | developer action: republish cross stubs |
| `2026-11-23-cloud-readiness-fixes.plan.md` | ARCHIVE-AFTER-COPY | CR5, CR4, F4-F7 recovery, cloud-unproven list; D1-D6 into the register |
| `2026-12-06-class-decl-order.plan.md` | ARCHIVE-AFTER-COPY | PHP type-declaration order design into ARCHITECTURE.md |
| `2026-12-06-generic-operand-checked-arith.plan.md` | ARCHIVE-AFTER-COPY | ARM-JOIN-NARROW as a PENDING register row |
| `2026-12-06-list-ordering.plan.md` | ARCHIVE-AFTER-COPY | own merge sort design into ARCHITECTURE.md |
| `2026-12-07-ctor-plan-shared-scope.plan.md` | ARCHIVE-AFTER-COPY | helper shape into ARCHITECTURE.md and the helper list for ruling |
| `2026-12-07-parent-ctor-as-call.plan.md` | ARCHIVE-AFTER-COPY | the parent.constructor lowering design (only spec of it) into ARCHITECTURE.md |
| `2026-12-10-disk-and-docs-cleanup.plan.md` | ARCHIVE-AFTER-COPY | row 10 open half (parity ledger) |
| `2026-12-13-build-packs-project.plan.md` | ARCHIVE-AFTER-COPY | loader vfs design into ARCHITECTURE.md |
| `product-driven-gap-programme.plan.md` | ARCHIVE-AFTER-COPY | two untracked defects (HTTP client request headers, Postgres transport) into the queue; Q6, Q7, Q13 |
| `2026-09-04-big-wave.plan.md` | ARCHIVE | one line: lift_from census numbers |
| `2026-09-29-dependency-refresh.plan.md` | ARCHIVE | one line: cranelift is_pic perf OWED |
| `2026-10-26-cloud-kit.plan.md` | ARCHIVE | nothing |
| `2026-11-17-hook-inheritance.plan.md` | ARCHIVE | check its known-issue ids are in the queue |
| `2026-11-17-r9-k1-match-binding-cty.plan.md` | ARCHIVE | nothing |
| `2026-11-17-r9-k2-finally.plan.md` | ARCHIVE | nothing |
| `2026-11-18-init-chain.plan.md` | ARCHIVE | perf OWED line |
| `2026-11-19-generic-payload-operand.plan.md` | ARCHIVE | nothing |
| `2026-11-19-if-class-arm-type.plan.md` | ARCHIVE | nothing |
| `2026-11-20-nonutf8-env.plan.md` | ARCHIVE | nothing (DEC-590 is in the register) |
| `2026-11-20-parse-trailing-newline.plan.md` | ARCHIVE | nothing |
| `2026-11-20-process-args-php-scope.plan.md` | ARCHIVE | nothing |
| `2026-11-20-serve-static-symlink.plan.md` | ARCHIVE | nothing |
| `2026-11-20-try-unwrap-operand.plan.md` | ARCHIVE | nothing |
| `2026-12-05-untyped-decimal-operand.plan.md` | ARCHIVE | nothing |
| `2026-12-06-csv-line-endings.plan.md` | ARCHIVE | nothing |
| `2026-12-07-bare-name-subclass.plan.md` | ARCHIVE | nothing |
| `2026-12-07-decomposed-parent-traits.plan.md` | ARCHIVE | step 4 lives in DEC-611 |
| `2026-12-07-list-search-equality.plan.md` | ARCHIVE | nothing |
| `2026-12-07-null-safe-unknown-member.plan.md` | ARCHIVE | nothing |
| `2026-12-07-serve-reason-phrase.plan.md` | ARCHIVE | nothing |
| `2026-12-07-set-hook-during-construction.plan.md` | ARCHIVE | nothing |
| `claude-bundle-cross-repo-audit.plan.md` | ARCHIVE | nothing |
| `json-adt-jit.plan.md` | ARCHIVE | a row: delete the dead Kind::Json* / rt_u_json_* code; fix MASTER-PLAN:619 |
<!-- /fate-table -->

### 8. Rulings session 1 (prepared in Invariant-15 form; not decided here; several rounds of at most four questions)

A. Port blockers: a process timeout and an output cap as a result, not a fault; child stdin and file modes; typed
   JSON decode and encode; a run-once server value; lock release when a fault unwinds; DEC-752 (the picks for the
   HTML document) and the `dom` extension as a second named exception.
B. The seven open P0, each waiting on a ruling: DEC-691, DEC-589, DEC-634, DEC-697, DEC-667, DEC-701, DEC-702.
C. Foundations: the tier of multiple inheritance (DEC-624); where the typed-program stage sits (DEC-630); overloads
   at check time; one primary error channel; the loopback default (DEC-678 against DEC-745 and DEC-750); what 1.0
   means; version numbering; the end condition of DEC-707.
D. Hygiene batch: 95 unratified autonomous picks (the user-visible ones first), 14 Claude decisions (CD rows), five
   helper trades made without a ruling (Invariant 16), 11 rows built while PENDING, the questions that live only in
   plan files.
E. Process: decision tiers, expiry of unbuilt rulings, the ten invariants, the certification schedule file against
   the advisor-only ruling of 2026-11-15, gate once per tree.

Cut list proposed for the stable subset (each item its own question): multiple `extends`, the arrow return type,
one of `for in` and `foreach`, one of `is` and `instanceof`, `Core.File`, `ref` parameters (DEC-254), `Core.Sandbox`.
Add list: the DEC-357 check, casts that return an optional, one overload resolver, a small language prelude.

### 9. Not covered by the review (named, not hidden)

- **The code was not reviewed for architecture or craftsmanship.** Agents read `src/` only where a decision or a
  document pointed at it. No agent judged module boundaries, the code base as a design, or test quality.
- **The denominator was the decision side only.** Nothing inventoried the implemented surface (FEATURES.md, the
  native registry, the diagnostic codes) against the register, so a thing built with no decision row could not be
  found. Status row 8 (DEC-756) covers both gaps.
- Not read: `docs/archive/`, CHANGELOG, most of `tests/differential.rs`, the examples corpus in bulk, parts of the
  workflows and scripts, the git-ignored deep-review reports, and what each report lists as not read.
- The 717 per-row verdicts are agent verdicts; the parent session re-checked about 45 claims, not each row.
- No program was run: every behaviour claim rests on reading code or on recorded results.

## Status
<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|------|------|-------|----------|-------|
| 1 | Full review: 16 read-only reports, 717 of 717 decision ids covered by script | L | done | - | - |
| 2 | Plan proposal, advisor check, plan gate answered, plan and rulings DEC-753 to DEC-756 saved | M | done | - | docs/plans/2026-12-14-plan-unification.plan.md docs/research/full-audit/raw/C-decisions.md |
| 3 | Cleanup, docs commit: MASTER-PLAN rewritten short (219 lines), SLICE-STATE cut to cursor and queue (264 KB to 118 KB), 50 plans moved with git mv after the copy-first column, 217 citations in 37 markdown files re-pointed, both guards green (section 7) | L | done | - | docs/plans/** docs/archive/plans/** |
| 4 | Cleanup, comment commit under the full gate: 17 comment lines in 14 files re-pointed. Spec written: `docs/specs/build/cleanup-comments.md` | S | todo | - | - |
| 5 | Queue truth: five untracked defects entered (the Postgres one was already a row); six stale PENDING mentions fixed in the readiness plan; rows a spec agent classifies STALE still to close | S | doing | - | docs/plans/SLICE-STATE.md |
| 6 | Speed step 1 built (DEC-755): fast-lane rule, no hashes in prose, microbench off the push path with a nightly job, the reading rule, CI catch-up | M | todo | - | - |
| 7 | Rulings session 1 in rounds of at most four questions (section 8) | L | todo | - | - |
| 8 | Code-side review: six read-only agents, src by subsystem and the built surface against the register (DEC-756) | L | deferred | - | - |
| 9 | Port slices S0 to S3 in the application's private repository (DEC-754) | L | deferred | - | - |
| 10 | Speed step 2: test binaries merged, defect queue as data, generated LSP conformance test | M | todo | - | - |
| 11 | Build specs, defects: 14 of about 125 open P0 and P1 rows classified and specified (package checker: 10 landed in docs/specs/build/defects/); three packages half-written and unverified; seven not started. See Resume | L | doing | - | docs/specs/build/** |
| 12 | Build specs, features and speed steps: row 4's spec written; DEC-503 drafted, unverified; nothing else started. See Resume | L | doing | - | docs/specs/build/** |
| 13 | Ruling packets: 16 questions written and re-run (port blockers A1 to A6c, seven P0 rows); object-model packet half-written; foundations and hygiene not written; the 16 were answered on 2026-12-14 (DEC-758 to DEC-766, and DEC-589, 634, 667, 691, 697, 701, 702 ruled); four follow-ups ruled too (DEC-767 to DEC-770). See Resume | L | doing | - | docs/research/full-audit/raw/C-decisions.md |
<!-- /progress-block -->
### Resume (written 2026-12-14 when the spec session was stopped for the usage limit)

**State.** Rows 1 to 3 done and pushed. Row 5 half done. Rows 11 to 13 in progress: this is where the next session
continues. Nothing was implemented. The first sixteen ruling questions were put and answered the same evening (every answer was the recommended option): port blockers DEC-758 to DEC-766, and the P0 rows DEC-589, DEC-634, DEC-667, DEC-691, DEC-697, DEC-701, DEC-702. Their build specs are owed: the options ruled are in the register rows, the programs in the `rulings-ab` package. Still naming these rows as pending and to sweep: `KNOWN_ISSUES.md` and the specs that cite them.

**Where the working files are.** The gitignored folder `var/claude/specs-2026-12-14/` (a private copy of it is in
the developer's Claude project store, folder `specs-2026-12-14`; if `var/` was wiped, copy it back first). In it:
`BRIEF.md` (the rules every spec agent works to), `prompts/` (one prompt file per package, `_closing-pass.md` =
what "finished" means), `legs.sh` (one program on every leg), `verify.sh <package>` (the main session's re-run of a
package's programs against the agent's saved outputs), `land.py <package>` (lands proven entries in
`docs/specs/build/defects/`, refusing anything unproven or private), `asks.py` (merges the packages' `ASK*.json`
into `ASK-ALL.json` and `ROUNDS.md`), `VERIFY-LOG.md` (what was re-run and sampled).

**Per package** (a package = one agent, started with: "read `BRIEF.md` and `prompts/<package>.md` and do it"):

| Package | State on stop | Next step |
|---|---|---|
| `checker` | written, re-run (23 programs identical), 10 entries landed; its closing pass was interrupted | restart the closing pass (`prompts/_closing-pass.md`: open edges in four entries, the PHP 8.5 runs, `ASK.json` for its five questions); land `LIFT-COMPOUND-TARGET-TWICE` |
| `rulings-ab` | finished: 16 questions in `ASK.json`, 27 programs re-run identical, both server scenarios reproduced | asked and answered 2026-12-14 (`ANSWERS.tsv`; `rule.py` wrote the register). Next: one build spec per ruling (a `SPEC.md` in the package, then `land.py`) (the four follow-ups DEC-767 to DEC-770 were answered the same evening) |
| `php-names` | half-written (`SPEC.md`, `RULINGS.md`, `STALE.md`; no summary), not re-run | re-run the agent on the same prompt: it must read its own files first and finish; then `verify.sh`, `land.py` |
| `robustness` | half-written (`SPEC.md` with 14 entries, programs, no saved outputs), not re-run | same |
| `errors` | half-written (DEC-503 spec, a rulings file; DEC-180 not written), not re-run | same |
| `rulings-objects` | 33 programs run and saved, no question file yet | same |
| `rulings-foundations` | not started (stopped within minutes) | start |
| `transpile-classes`, `native-twins`, `equality-order`, `edge-contracts`, `cli-tooling`, `security-net`, `security-res` | not started; prompts ready | start (the two `security-*` packages write only to the private working folder: DEC-645) |
| `override-capture`, `map-kernel`, `g8-readiness`, `speed-1`, `speed-2`, `m3-m4-ruled` | not started; prompts ready | start |
| `rulings-hygiene` | not started; prompt ready | start last |

**Rules the next session keeps.** At most five agents at once. After each package: `scripts/dk bash
var/claude/specs-2026-12-14/verify.sh <package>`, read one entry and grep its code anchors, then `land.py`, then
`bash scripts/doc-guards.sh`. A landed file names no private path and no security trigger. Feature specs
(`SPEC-<topic>.md`) are landed by hand as `docs/specs/build/<topic>.md` after the same re-run. When a package's
questions are answered, its entries are rewritten to the ruled branch; an unanswered question becomes a PENDING
register row (the last id used on 2026-12-14 is DEC-770).

**Then.** The rulings rounds (order: port blockers, P0 rows, foundations, questions found while writing specs,
hygiene, process), the answers folded into the specs and the register, section 2 of MASTER-PLAN re-pointed at the
spec files, and only then the build (rows 4, 6, 10 and the defect families) by the implementing session.

**Findings worth knowing before the rounds** (from the finished packages): on the default engine a fault skips
pending `finally` and `using` blocks, so a file lock held at that moment is never released and a server answers
`busy` until restart (question A5; the tree-walker and PHP do run them); DEC-675 (grapheme Levenshtein) cannot be
built as worded on the PHP leg; DEC-677 leaves four residues (`charAt`, pad widths, regex offsets, what PHP's
`strlen` lifts to); `phg format` prints a compound assignment as its desugar, which the DEC-643 fix would turn into
a behaviour change (the entry adds a surface node for it).

### Blocked
### Needs input
- Rows 8 and 9 start on the developer's word ("not now", 2026-12-14).
- Row 7 needs the developer's time; its questions are listed in section 8.
- Row 9: the application commit or tag the port starts from.
### Needs research
- Whether the G3 baseline in `scripts/doc-guards-baseline.txt` accepts keys whose lines have moved to an archive file (run the guard after the move, before the commit).
- The token cost of the first review run was not measured; measure the code-side pass.
### Fragile
- `docs/plans/SLICE-STATE.md`: the DEFECT QUEUE heading, its table shape and the OWED markers are parsed by scripts and enforced by pre-commit.
- Prose citations of MASTER-PLAN headings in `.claude/rules/north-star.md` and two skills are not checked by any guard.
### Known issues
- Four defects are in no tracking file until row 5 enters them: class transport security, `src/ext/database/natives/postgres.rs`, grade to propose; class request integrity, `src/ext/http_client/engine.rs`, grade to propose; method visibility dropped in generated PHP (encapsulation on the PHP leg, `src/transpile/functions.rs`); VS Code string grammar (DEC-341, ruled, unshipped).
- `scripts/parity-percent.py` exits 1 (run 2026-12-14): its FN tier scores add to 272 and its raw floor carries 267.5.
