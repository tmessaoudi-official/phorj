# PHORJ MASTER PLAN — the one entry

> **Read this file and the cursor of `docs/plans/SLICE-STATE.md`; that is the whole required reading.** Everything
> else is looked up when needed: a decision by its id in the register
> (`docs/research/full-audit/raw/C-decisions.md`), a defect by its id in the DEFECT QUEUE of SLICE-STATE, a build
> by its spec under `docs/specs/build/`, a row with no date yet in `docs/plans/BACKLOG.md`.
>
> Rewritten short on 2026-12-14 (DEC-753) after the full review of every decision, plan and invariant. The file it
> replaces is kept whole at `docs/archive/plans/MASTER-PLAN-history-2026.md`; fifty plan files were archived with it
> (`docs/archive/plans/`). Where an archived file and this one disagree, this one wins.
>
> The approval of 2026-12-14 covers the order of work and the shape of the plans. It ratifies no language decision:
> a row tagged *needs ruling* is a proposal until the developer rules it (Invariant 15).

## 1. Goal

A language inspired by PHP with better syntax; the best ideas of other languages, in harmony; a bridge to PHP both
ways; by default much faster, more secure, more robust and more memory efficient than PHP; problems caught before
the program runs. The bars and their checkers are in `.claude/rules/north-star.md`; the philosophy is `VISION.md`.

### Where Phorj stands against it (review of 2026-12-14)

| Goal clause | Standing |
|---|---|
| Better syntax | Mostly principled. Debt: pairs of spellings for one job (arrow and colon return types, `for in` and `foreach`, `is` and `instanceof`, `Core.File` and `Core.Fs`, dot and double-colon statics). |
| Best ideas, in harmony | The ideas are in; harmony is not. Multiple inheritance with traits, hooks and constructor forwarding has no closed semantics (DEC-624). Four error mechanisms. Overloads chosen at run time. |
| Bridge to PHP | Transpile agrees on 261 of 264 corpus programs and refuses Database, serve, HttpClient, Mail and Session, so a web application cannot cross. Lift gives a draft for about half of real files; no real PHP application lifts, checks and runs. |
| Much faster by default | True only where the JIT engages. Maps and sets are linear scans outside it. Application-shaped benchmarks lose (JSON round trip, query parsing, file lines). |
| More secure | Open security rows in the queue; the HTTP client's loopback default contradicts DEC-678; no fuzzing. |
| More robust | Deep input breaks the no-crash contract; no cycle collector (DEC-205); an element-set on a captured local is lost (DEC-809, ruled 2026-12-21: refuse it; the plain write is refused since then, DEC-357). |
| More memory efficient | About twice PHP per element; a value is 32 bytes; the axis has no checker. |
| Problems caught before running | Not yet: overload ambiguity, "no field" and "read before set" are run-time faults; natives fault uncatchably on bad input (DEC-180); `override` is unchecked (DEC-192). |

None of the fifteen north-star axes is met yet (9 partly, 3 not, 3 unmeasured). Parity numbers as
`scripts/parity-percent.py` printed them on 2026-12-14: parity 71.4 %, raw floor 58.9 %, vision 72.6 %; the script
exits 1 because its inputs disagree (BACKLOG, section 2), so these are carried numbers, not a count.

### Five root causes the plan answers

1. **The checker does not hand its types to the backends.** The VM compiler, the transpiler and the JIT re-derive
   them: about 14 defects in one month and three "must check" invariants (DEC-630, needs ruling).
2. **The object model is wider than its semantics** (DEC-624, needs ruling).
3. **Decisions a static language can make at check time are made at run time**: overload selection, definite
   initialisation, the fault model, native input errors.
4. **Rulings outrun building, and the record does not say which is which.**
5. **The per-change ceremony, not the machine, is the constraint** (the speed programme, section 4).

### What to defend (do not reopen)

The differential spine with a real PHP oracle; no catch-all arms; single value kernels; one expansion chokepoint;
the ladder rule (no silent downgrade); immutable by default; checked integer overflow; exhaustive `match`; explicit
imports for libraries; test-first with a mutation check; the toolchain in Docker.

## 2. NOW — the one order of work

**Before row 1: the spec work is unfinished.** It was stopped on 2026-12-14; the "Resume" section of
`docs/plans/2026-12-14-plan-unification.plan.md` says exactly where. A builder may still take rows 1 and 7 for the
entries that exist.

This list is the only statement of order in the repository. A spec, the backlog and the queue say what and how,
never when. **DEC-830 (2026-12-21) puts one thing before every row:** the P0 rows and the regressions the deep
review of that day found (the top of SLICE-STATE). Then take the first row that is not done; a row marked *on the developer's word* is skipped until given.

| # | Work | Kind | Where it is specified |
|---|---|---|---|
| 1 | Comment lines that still name an archived plan are re-pointed (17 lines, 14 files), under the full gate | code, no ruling | `docs/specs/build/cleanup-comments.md` |
| 2 | Speed step 1 (DEC-755): the defect fast lane, no commit hashes in prose, the microbench leg off the push path, the short reading rule, CI brought up to the stated gate | hooks, CI, rules | spec owed (unification plan, Resume); the ruling is DEC-755 |
| 3 | Rulings the developer gave on 2026-12-14 and on 2026-12-21 (DEC-823 to DEC-852) are built, the port's first (DEC-503, 758 to 763: built 2026-12-22); the questions still open are PENDING rows in the register | per ruling | section 5 below |
| 4 | The defects and unbuilt rulings on the first application's path: a write to a captured local is refused (DEC-357, built 2026-12-21); `Json.parse` returns a Result (DEC-503, built 2026-12-22); the G8 HTML-document rows; the serve, process, lock and closure rows the port leans on | code | `docs/specs/2026-07-26-capture-write-rejection.md` (to re-validate); the two live plans `docs/plans/2026-12-13-html-document.plan.md` and `docs/plans/2026-12-09-first-real-app-readiness.plan.md`; other specs owed |
| 5 | Speed step 2: the integration-test binaries merged, the defect queue as data, one generated LSP conformance test | code | spec owed |
| 6 | Check time, part 1: typed errors for native input (DEC-180); `override` (DEC-192); the hashed, insertion-ordered map kernel | code | specs owed |
| 7 | Defects by family: every open P0 and P1 that needs no ruling, in the family files; the families that wait on a ruling follow their ruling | code | `docs/specs/build/defects/` (ten entries on 2026-12-14; the rest owed); the DEFECT QUEUE |
| 8 | The port slices S0 to S3, in the application's private repository (DEC-754) | *on the developer's word* | the application's own plan |
| 9 | The code-side review: six read-only agents, `src/` by subsystem and the built surface against the register (DEC-756) | *on the developer's word* | section 9 of `docs/plans/2026-12-14-plan-unification.plan.md` |

Standing rules that cut across the list (`.claude/rules/north-star.md`, rule 1): an OPEN entry under OWED GATE LEGS
in SLICE-STATE is the first work of a PC session that can run it (DEC-598); while the first application is being
ported its readiness rows go first and a defect the port meets is fixed at once (DEC-707); a defect whose fix needs
a ruling does not block, its question is recorded and the next row is taken.

## 3. Milestones

Spans are guesses: inside Phorj a focused day closes about 15 defects or about 6 feature rows (counted over
2026-12-09 to 12-13); port work has no measured rate, and M0 depends on the developer's time for rulings.

| # | Milestone | Content | Exit test |
|---|---|---|---|
| M0 | Clean ground | The single entry and the archive (done 2026-12-14); the queue made true; speed step 1 (ruled: DEC-755); rulings session 1 | the doc guards are green; a fresh session needs under 20 KB to know what is next; every open P0 has an answer |
| M1 | Port foundation | Port slices S0 to S3 in the application's repository (ruled: DEC-754, on the developer's word). In Phorj: the capture-write check (ruled: DEC-357, built 2026-12-21); `Json.parse` as a Result (DEC-503, built 2026-12-22); the G8 rows (ruled: DEC-469, DEC-747, DEC-749; DEC-752 needs ruling); the P0 and P1 defects on the port's path; whether a fault runs `finally` on the VM (needs ruling). Speed step 2. | the application's acceptance tests for S1 to S3 pass against the Phorj binary; a small fix lands in 20 minutes |
| M2 | Port complete; check time, part 1 | Port slices S4 to S9. In Phorj: a side table of types for every backend (needs ruling: DEC-630); overloads resolved at check time (needs ruling); definite initialisation (needs ruling: DEC-693); typed errors for native input (ruled: DEC-180); `override` (ruled: DEC-192); a hashed, insertion-ordered map kernel in `src/value/` with no new crate; a run-once server value (ruled: DEC-761, built 2026-12-22). | the application's page tests pass against the Phorj binary; north-star axis 15 gets its first checker |
| M2b | Defects by family | The P0 and P1 defects off the port's path, through five structural fixes: static overload resolution, definite initialisation, one fault model, per-package name resolution, a PHP identifier sanitizer. Runs beside M2 to M4 as rulings arrive. To rule: DEC-707's suspension of defects-first ends when M2's exit test passes. | no open P0; no open P1 inside the stable subset |
| M3 | Conduit, measured | The serving model (needs ruling: DEC-638); typed JSON decode and encode (ruled: DEC-760, built 2026-12-22); validation through member attributes (ruled: DEC-552); JWT (needs ruling); migrations (needs ruling); Postgres TLS (needs ruling); column mapping (ruled: DEC-398, DEC-399, DEC-403); compression (ruled: DEC-407); trusted proxies (ruled: DEC-406). The comparators brought up to the current conformance suite and published. Open-loop load, p99, peak memory. | the conformance suite passes; one published report with method and raw data; axes 14 and 6 get checkers |
| M4 | Bridge proof | The lift census as a ratchet (ruled: DEC-593); vendor stubs (ruled: DEC-551); `Any` (ruled: DEC-335; its narrowing rule needs ruling); method visibility in generated PHP; namespaced emission (needs ruling: DEC-213 declined it); one real PHP application lifts, checks and runs; `phg transpile` emits a Composer package (needs ruling). | the census number is in CI; the application's own tests pass on the lifted code |
| M5 | Stable subset | The stable subset frozen and the cut list applied (needs ruling, item by item); a short language reference whose examples run as tests (needs ruling); version numbers (needs ruling); fuzzing (needs ruling: a dependency) and a serve soak test. | the fifteen checkers green on the subset; the first stable tag is the developer's instruction |

The port will not exercise SQL, sessions, mail, the bridge, lift, `spawn` or generics-heavy code: M3 and M4 must.

## 4. Development speed programme

Target: a small fix lands in 20 minutes or less, of which 5 minutes or less is machine time.

| Step | Change | Status |
|---|---|---|
| 1 | Defect fast lane: failing test, fix, green, commit; one record (the queue row closes in place); no plan file for a fix with no design question | ruled: DEC-755, to build |
| 1 | Evidence is the commit, found by defect id; documents stop citing commit hashes | ruled: DEC-755, to build |
| 1 | The microbench leg leaves the push path and runs nightly on a quiet box | ruled: DEC-755, to build |
| 1 | Required reading is this file and the SLICE-STATE cursor | ruled: DEC-755; the files exist since 2026-12-14, the rule text changes with the build |
| 1 | CI catches up with the stated gate: all features, nextest, the PHP 8.5 job runs only the PHP-leg binaries, the redundant JIT job is dropped | no ruling needed |
| 2 | Gate once per tree: a tree CI already passed is not re-run in full at landing | needs ruling |
| 2 | The integration-test binaries merged into 1 to 3; corpus tests sharded | no ruling needed |
| 2 | The defect queue as data, its views generated | no ruling needed (three scripts parse SLICE-STATE) |
| 2 | One generated LSP conformance test replaces the manual LSP row | no ruling needed |
| 3 | Decision tiers, a weekly rulings batch, expiry of unbuilt rulings; one line per register row | needs ruling |
| 3 | The nineteen delivery invariants restated as ten, every mechanical check kept | needs ruling |

Never cut: the PHP-oracle differential; clippy and tests under all features; the wasm check; the corpus run-count
floors; test-first red; the release build before `master`; the Windows file-system CI job; CI as the authority.
Until step 1 is built the existing gate and rules bind.

## 5. What waits on the developer

A question is asked in Invariant-15 form (a failing program, the after-state inside each option). The prepared
questions of rulings session 1 and the answers given are rows of the register; a question not yet answered is a
PENDING row there. Groups, in the order they are asked:

- **A. Port blockers.** A process timeout and an output cap as a result, not a fault; child stdin and file modes;
  typed JSON decode and encode; a run-once server value; lock release when a fault unwinds; DEC-752 and the `dom`
  extension as a second named exception.
- **B. The open P0 rows.** DEC-691 only (it waits on the bound's name, DEC-808); DEC-589, DEC-634, DEC-667, DEC-697, DEC-701 and DEC-702 are fixed (`docs/plans/DEFECTS-CLOSED.md`).
- **C. Foundations.** The tier of multiple inheritance (DEC-624); where the typed-program stage sits (DEC-630);
  overloads at check time; one primary error channel; the loopback default (DEC-678 against DEC-745 and DEC-750);
  what 1.0 means; version numbering; the end condition of DEC-707.
- **D. Hygiene.** About 95 decisions a session took alone and never had ratified; 14 Claude decisions (CD rows);
  five helper trades (Invariant 16); 11 rows built while PENDING; the questions that lived only in plan files
  (BACKLOG, section 5).
- **E. Process.** Decision tiers; expiry of unbuilt rulings; the ten invariants; the certification schedule file
  against the advisor-only ruling of 2026-11-15; gate once per tree.

Challenges to the goal itself, each a question and none decided: "catches all problems before running" cannot be
literal (proposed: no silent wrong answer, everything decidable is decided at check time, the rest is a closed
published list); "much faster by default" is false today for what a web application does (route: hashed ordered
maps, single-pass JSON, the serving model, macro benchmarks as the headline); "100 % of the vision, no park"
(DEC-493) has no end (proposed: 1.0 is a frozen stable subset with its checkers green, one real application and
Conduit measured, and a published "not in v1" list); "the best ideas of all languages" pulls against "in harmony"
(a cut list, not only an add list: multiple `extends`, the arrow return type, one of `for in` and `foreach`, one of
`is` and `instanceof`, `Core.File`, `ref` parameters, `Core.Sandbox`); every user-visible detail being a ruling is
the source of latency (proposed: three tiers).

## 6. Parked, with a reason

Not deleted, not scheduled: the XML domain, Intl, IMAP and MIME, ahead-of-time compilation, a tracing collector,
`Core.Sandbox`, Edition 2024 (after the port), the scout depth oracle, the JSON kinds in the JIT (dead code to
remove). Rows with no milestone yet: `docs/plans/BACKLOG.md`.

## 7. Stdlib charter

Three-bucket model ratified; governance is the enforcement half of the charter in UNIFIED-SPEC (the stdlib-charter
section), which gates every new native. Row counts are those of the 2026-07 gap matrix.

- **Bucket 1 — ADOPT** (about 115 rows): the native modules, plus the triggered module backlog (Core.Serde after
  derive, Core.Event, Core.Cli, Core.Template, Core.Uuid, Caching, Core.Dump).
- **Bucket 2 — EXTENSION story** (about 75 rows: intl/ICU, gd/image, raw sockets, the streams zoo, SPL decorators,
  finfo, readline): an extension policy is still to be designed (vetted-dependency forks, a plugin seam, or a
  PHP-leg-only declaration file); until ruled these rows count against parity honestly.
- **Bucket 3 — REJECT with reason** (about 69 rows): procedural aliases, removed or deprecated functions,
  superglobal-mutation APIs, the array-cursor family, DWIM linguistics, weak refs, the `mail()` shape — carried in
  Appendix A.

## 8. Names other files cite

Kept so that a citation of the old plan still resolves; the full text of each is in the history file.

- **The finishing wave** (2026-07-11), the developer's absolute rules: (1) Phorj does everything PHP does, and some;
  (2) everything Phorj does is better, on every dimension, speed being one; (3) where a better approach cannot be
  picked, or would sacrifice another dimension, the item is parked for the developer and never silently downgraded
  (Invariant 14). **Locked ruling C:** do everything PHP does, better; take none of PHP's weaknesses (a superset of
  PHP's capabilities, not of its syntax or its footguns). **Locked ruling D (DEC-493):** the 100 % bar is literal, a
  park is an in-flight deferral and never a discharge. *Rule 3 of the wave, as cited:* axes in conflict are
  surfaced, never traded silently.
- **W6-1:** a flagship application and a REST micro-service on Phorj. Today: the first real application (section 2,
  row 8) and Conduit (M3).
- **G-4, decisions:** the register is canonical; a question to the developer uses `AskUserQuestion`, the
  recommended option first with its reason, a visible "none of these" escape, and a failing program in every design
  question; default-recommend the more correct option.
- **THE QUEUE, §0.06, "Active programme", "Next":** the old plan's order statements. All are superseded by section 2
  above.

## 9. Maintenance rules

1. **One order.** Only section 2 states an order. A plan, a spec, the backlog and the queue never do.
2. **Size.** This file stays near 300 lines. History goes to `docs/archive/plans/`, never here.
3. **A plan file exists only for work with a design question or more than one step to track.** A fix with no design
   question gets no plan file: its record is its queue row and its commit.
4. **A plan whose rows are all done is archived in the commit that closes it** (`git mv` to `docs/archive/plans/`,
   a first line naming this file, open rows to BACKLOG). The August 2026 consolidation regrew from 9 plan files to
   55 because nothing archived on close.
5. **Where a thing goes:** an order → section 2; an open defect → the DEFECT QUEUE; a decision or an open question →
   a register row; a build design → `docs/specs/build/`; a row with no date → BACKLOG; history → the archive.
6. **No commit hashes in prose** once speed step 1 is built (DEC-755); until then a hash carries its subject.
7. **Privacy.** Port slices are named by number only. A security row carries id, class, grade and file (DEC-645).

## Appendix A — REJECTED items (no silent scope drops)

Carried unchanged from the 2026-07-02 plan (full row ids in the raw reports under `docs/research/full-audit/raw/`):

- **A.1** The gap matrix's 49 by-design rows (eval/include/shell-exec, variable-variables, references, `@`
  suppression, goto, fall-through, runtime magic methods, isset/empty truthiness, a locale-sensitive core, mutable
  DateTime/strtotime, pcntl, ini/error-handler config, the ICU collator tier, func_get_args/class_exists, the
  dynamic .so model).
- **A.2** The 26 cross-language rejects (colored async, open macros, comptime, decorators, operator overloading,
  extension functions, scope functions, cascades, comprehensions (ruled, stands), LINQ, implicit `it`, structural
  records, refinement/linear types, HKT, variance annotations, const generics, GADTs, units, guaranteed TCO,
  method_missing, implicits, do-notation, chained comparisons, hot reload), plus FFI (the declaration file is the
  seam) and a shared run/VM IR (ADR-0001).
- **A.3** Register rejects (single-quote strings, `<=>`, `.` concat, ambient superglobals, loose `==`, the
  PL-theory vanity set).
- **A.4** Stdlib Bucket 3 (about 69 rows, section 7).
- **A.5** (2026-07-03) TypeScript utility types (Partial/Pick/Omit and the rest): structural type-level programming
  alien to the nominal model; escape hatch: a native patch construct only on real evidence of pain.

The review of 2026-12-14 found six lines of the rejection catalogue in UNIFIED-SPEC that later rulings contradict
(structural shapes against named tuples, DEC-504; references against `ref`, DEC-254; operator overloading against
the `#[Invoke]` and `#[ArrayGet]` attributes; and three more). They are questions for rulings group D, not changes
made here.
