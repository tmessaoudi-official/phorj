# Empty the defect queue Plan

The order of work stays the NOW section of `docs/plans/MASTER-PLAN.md`; this file tracks one long run through the
DEFECT QUEUE of `docs/plans/SLICE-STATE.md`.

## Decisions Log
- [2026-12-23 15:46] AGREED: The three saved batches, then every known issue, certification rounds and performance, before any new feature (developer, 2026-12-23)
- [2026-12-23 15:46] ASSUMED (review): One round of the three reviewers per batch and no builder agents — because the developer said so on 2026-12-22 and asked for the certification rounds to go on on 2026-12-23. Alternatives: advisor only (2026-11-15), two clean rounds (DEC-268)
- [2026-12-23 22:59] AGREED: DEC-857, 864, 865, 868, 869, 874, 877, 878, 887 as recommended (developer, 2026-12-23: accept all nine if they are all recommended)
- [2026-12-24 17:22] ASSUMED (review): The release workflow builds both macOS archives in one job, and publish-dev checks the four archives before it deletes the old dev release — because GitHub gave no macOS runner to one of the two jobs in 4 of the 6 failed runs since 2026-12-14; advisor() agreed. Alternatives: an automatic re-run of jobs that got no runner, an Intel runner label for x86_64, publishing without macOS (changes DEC-323)
- [2026-12-24 18:24] AGREED: A release run that failed only because GitHub gave a job no runner is re-run automatically, at most twice, on the newest master commit only (scripts/release-retry.sh, release-retry.yml); dev is never replaced by an older commit (developer, 2026-12-24: Automatic re-run)
- [2026-12-24 19:47] AGREED: Test release on GitHub's Intel macOS runner (macos-26-intel) by a manual start, and switch the macOS job to it if it gets a runner and both archives check out (developer, 2026-12-24: Test the Intel runner)
- [2026-12-26 12:50] AGREED: Go to the goal: Phorj ready for real projects (scout, expertise-lab, twes-in and more), everything certified, faster than PHP and more correct (developer, 2026-12-26). Order: review findings, import group, the other P1 rows, P2 and P3 rows, hunt rounds, the real applications
- [2026-12-26 12:50] ASSUMED (review): DEC-900 (names PHP reserves in a library package), DEC-901 (links out of a project refused before any write) and DEC-902 (a handler status below 200 is a 500) — because DEC-831 lets a session refuse a small corner no ruling decides; basis and alternatives in the register rows
- [2026-12-27 18:40] AGREED: PC session of 2026-12-27: the PC-only work first (PHP 8.6 baseline, bench legs, built rows, web report, security confirmations, S11-N9 and S12-F9), then the JIT design with a measurement for each fix; the review round and the other P1 rows go to the cloud (developer, 2026-12-27: PC-only, then JIT design)
- [2026-12-27 20:25] AGREED: Microbenches that reuse a few fixed operands (trimascii, stringcontains, isemail, isurl, mapkeys, mapvalues, mapmerge, mapunion, setunion, setdifference) build a new operand every round, and each gets a repeated-operand twin that is a guard, not counted as a win (developer, AskUserQuestion). Measured first: about 39 wins, 4 ties, 20 losses on PHP 8.6 instead of 47, 3, 13.
- [2026-12-27 20:53] AGREED: The JIT's fixed slot space comes first (developer, 2026-12-27: okay to the recommended option): sets give their slots back, small sets and maps are built without the slow steps, every redo on the VM is reported under PHORJ_JIT_EXPLAIN; the PHP 8.6 baseline is measured after it. Then the two largest fallback causes on the examples (Unit constants, native calls).
- [2026-12-27 22:49] AGREED: A line counter like twes-in's make count-lines is ported to phorj right after the JIT try/catch fix lands: a report (source, tests, assertions, configs, docs, examples, scripts, history), never a gate.
- [2026-12-28 08:36] ASSUMED (review): Of the ten benches with a new operand every round, `trimascii`, `stringcontains`, `isemail` and `isurl` rotate 1,000 texts made before the clock starts — because building a text inside the timed loop would measure string building, not the function. Alternatives: build the text in the loop and subtract a twin that only builds.
- [2026-12-28 09:14] AGREED: The try/catch fix of the JIT gets one more fresh reviewer on its last change, then it is committed (developer, 2026-12-28, at the 5-round cap).
- [2026-12-28 09:14] AGREED: The converter fixes (S11-N9, S12-F9, LIFT-PATH-TAKES-USED-NAME) land now; LIFT-NAME-LANDS-ELSEWHERE goes to a cloud session (developer, 2026-12-28, at the 5-round cap).
- [2026-12-28 09:14] AGREED: The reuse of the JIT's slot space for sets and maps is built test-first from design version 6, without another design review (developer, 2026-12-28, at the 5-round cap).
- [2026-12-28 10:20] AGREED: The PHP 8.6 speed baseline lands after its fifth review round, with that round's five script findings fixed test-first and not re-read (developer, 2026-12-28, at the 5-round cap).
- [2026-12-28 12:57] AGREED: Review cap of the collection-parameter change (5 rounds): land it as reviewed; the older leak of a string in a union parameter is the next task (developer, 2026-12-28)
- [2026-12-28 16:24] AGREED: Losses first, then the benches: land the set work, then maps, null, texts read from a list, constant maps and bit operations in native code; then the new baseline, the dependency-update bench and the web report. The downloads of both benches are approved (developer, 2026-12-28)
- [2026-12-29 14:01] AGREED: Order of work on the PC (the developer, 2026-12-29): everything here, nothing to the cloud: the native loop fix and the bit operations, the 8 security defects, the 9 speed losses (ties close by proof, DEC-832), the other speed rows, then the small defects; the official speed run on a quiet PC
- [2026-12-30 17:39] AGREED: The speed losses come before the open security rows; their plan is `docs/plans/2026-12-30-no-loss.plan.md` (developer, AskUserQuestion)

## Goal

The developer, 2026-12-23: go on with the issue hunt, the certification rounds and the performance work, fix every
known issue and make sure nothing is left to do in the issues; only then new work or features.

Not every row can close in a cloud session. The three end states a row may stop at, beside closed:

- **PC measurement** — a performance row is written and tested here and closes on a PC measurement (DEC-597, DEC-832).
- **To confirm on the PC** — a security row fixed from its class and file, whose withheld input the PC runs (DEC-849).
- **Waiting for a ruling** — the question is a PENDING row of the register (Invariant 15); no session decides it.

## Formal Plan

1. Land the three saved batches in order: paths and own names; importer and limits; speed.
2. Triage every row left in the queue, and every open heading of `KNOWN_ISSUES.md` that has no row: fix now, already
   fixed, waiting for a ruling, PC measurement, external.
3. Fix in groups of about ten, in the order of DEC-830.
4. Hunt again, file and fix, until a round finds nothing new.

Each group: a failing test first; the fix; a mutation check that the tests notice; the full gate, and beside it the
suite with only `PHORJ_SKIP_PHP=1`, the surface ratchet and the suite on CI's thread-safe PHP; one round of the three
reviewers on a frozen commit; fixes; push; CI read to the end.

## Status
<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|------|------|-------|----------|-------|
| 1 | Batch: paths and own names | L | done | 33c29660 `fix: every file verb gives one answer on every leg, and a self-copy keeps its file` | src/native/fs_bodies.rs src/transpile/fs_php.rs |
| 2 | Batch: importer and limits | L | done | 34020fb3 (`fix: what the review of the importer batch found`) | src/pm/save.rs src/lift/project/tree.rs |
| 3 | Batch: speed | L | done | df2225fd (`perf: collections change where they are, hot loops run as native code, deep values are safe`) | src/value/free.rs src/jit/loops.rs |
| 4 | Triage of the queue and of KNOWN_ISSUES | M | todo | - | - |
| 5 | Groups of about ten rows until only the three end states are left | L | doing | f74b8376 (`fix: nine defects: renamed methods load in PHP, a caught error can be thrown on, signals one at a time`) | src/checker/heir_bounds.rs src/transpile/process_php.rs |
| 6 | Hunt rounds until one finds nothing new | L | todo | - | - |
<!-- /progress-block -->
### Blocked
### Needs input
### Needs research
### Fragile
- The branch SLICE-STATE names for the three batches was deleted on 2026-12-22. The commit that held them,
  271b7af9 "chore: memory home-coming, 1 file(s) from a cloud session" in `claude-code-setup`, still answered by its
  id on 2026-12-23.
### Known issues
- The review round of the last group (parent calls and the `throws` analysis of the importer, aliases, the limits, the web
  server's request head, the HTTP client) was not run: the developer stopped the session.

## Next (written 2026-12-27)

The developer stopped the session on 2026-12-27; nothing is half built. The open P1 rows come first:
ALLOC-GROWTH-UNCHECKED (closed 2026-12-30), then the performance rows of
`docs/plans/SLICE-STATE.md`. Constant maps are built (PERF-LOSS-CONSTMAP waits for its PC measurement). Then:

1. The review round above: done 2026-12-26, twice.
2. The group about imports. First half built 2026-12-26: IMPORT-SHADOW-CROSSES-PACKAGES, FN-IMPORT-PROGRAM-WIDE,
   IMPORT-ALIAS-CAPTURES-NAME, INJECTED-IMPORT-PER-FILE, and what its review found (DEFECTS-CLOSED). Second half, after
   the open P1 rows: ATTRIBUTE-IGNORES-IMPORTS, USER-ATTRIBUTE-NO-IMPORT, STATIC-RECEIVER-SKIPS-INJECTED-IMPORT,
   PRELUDE-HELPER-CLASS-REACHABLE, ALIAS-INJECTED-CORE-TYPE, XPKG-VARIANT-AMBIENT, LIBRARY-TYPE-QUALIFIED-ANYWHERE,
   INJECT-IN-LIBRARY-PACKAGE, LSP-MEMBERS-BY-LEAF. On their own: XPKG-STATIC-ORDER-UNREACHABLE (DEC-795),
   ALIAS-NAME-TARGETS-REFUSED, PARENT-CTOR-DEFAULT-ARGS. The design, as built:
   - `src/loader/assemble.rs` already gives each file a window of offsets. Keep the windows in `Program`, so that the
     offset of a call, and of an import, tells its file; offsets past `INJECTED_SPAN_BASE` are the preludes'.
   - The checker looks an import up in the file of the call, and is the only one to decide what a name means. It writes
     the full module path (`Core.List`) into the call, which no alias can take, and `native::index_of_qualified` and the
     transpiler read that path first. It is recorded by offset and applied in the `rewrite_ufcs` walk.
   - The passes that read imports for the whole program judge each file: `enforce_injected`, `intrinsic_imports`,
     `resolve_variant_imports`, `function_imports`, `program/imports.rs`, `plumbing.rs`, the desugarings of DI, the
     router, the database and JSON, `cli/preludes.rs`, the lints and the LSP. Code a desugaring writes with a user's
     offset must not depend on what that file imports.
3. The P2 and P3 rows in groups of about ten.
