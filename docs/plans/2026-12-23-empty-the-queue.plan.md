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

## Next (written 2026-12-24)

1. The review round above, on the landed commit, with the three reviewers.
2. The group about imports: ATTRIBUTE-IGNORES-IMPORTS, USER-ATTRIBUTE-NO-IMPORT, IMPORT-SHADOW-CROSSES-PACKAGES,
   FN-IMPORT-PROGRAM-WIDE, IMPORT-ALIAS-CAPTURES-NAME, INJECTED-IMPORT-PER-FILE, STATIC-RECEIVER-SKIPS-INJECTED-IMPORT,
   PRELUDE-HELPER-CLASS-REACHABLE, ALIAS-INJECTED-CORE-TYPE, XPKG-STATIC-ORDER-UNREACHABLE (DEC-795),
   ALIAS-NAME-TARGETS-REFUSED and PARENT-CTOR-DEFAULT-ARGS. S13-N1, LOADER-FIELD-INIT-UNRESOLVED,
   STATIC-INIT-PACKAGE-SCOPE and XPKG-TYPE-PATTERN ran right when probed on 2026-12-24: close them with a test each.
   - `src/loader/assemble.rs` already gives each file a window of offsets. Keep the windows in `Program`, so that the
     offset of a call, and of an import, tells its file; offsets past `INJECTED_SPAN_BASE` are the preludes'.
   - The checker looks an import up in the file of the call, and is the only one to decide what a name means. It writes
     the full module path (`Core.List`) into the call, which no alias can take, and `native::index_of_qualified` and the
     transpiler read that path first. It is recorded by offset and applied in the `rewrite_ufcs` walk.
   - The passes that read imports for the whole program judge each file: `enforce_injected`, `intrinsic_imports`,
     `resolve_variant_imports`, `function_imports`, `program/imports.rs`, `plumbing.rs`, the desugarings of DI, the
     router, the database and JSON, `cli/preludes.rs`, the lints and the LSP. Code a desugaring writes with a user's
     offset must not depend on what that file imports.
3. FUNCTION-NAMED-USE-PHP, then the P2 and P3 rows in groups of about ten.
