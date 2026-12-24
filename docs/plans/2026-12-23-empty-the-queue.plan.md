# Empty the defect queue Plan

The order of work stays the NOW section of `docs/plans/MASTER-PLAN.md`; this file tracks one long run through the
DEFECT QUEUE of `docs/plans/SLICE-STATE.md`.

## Decisions Log
- [2026-12-23 15:46] AGREED: The three saved batches, then every known issue, certification rounds and performance, before any new feature (developer, 2026-12-23)
- [2026-12-23 15:46] ASSUMED (review): One round of the three reviewers per batch and no builder agents — because the developer said so on 2026-12-22 and asked for the certification rounds to go on on 2026-12-23. Alternatives: advisor only (2026-11-15), two clean rounds (DEC-268)
- [2026-12-23 22:59] AGREED: DEC-857, 864, 865, 868, 869, 874, 877, 878, 887 as recommended (developer, 2026-12-23: accept all nine if they are all recommended)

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
| 1 | Batch: paths and own names | L | done | 7a2b650e `fix: every file verb gives one answer on every leg, and a self-copy keeps its file` | src/native/fs_bodies.rs src/transpile/fs_php.rs |
| 2 | Batch: importer and limits | L | done | 21031f17 (`fix: what the review of the importer batch found`) | src/pm/save.rs src/lift/project/tree.rs |
| 3 | Batch: speed | L | done | c9ec1f14 (`perf: collections change where they are, hot loops run as native code, deep values are safe`) | src/value/free.rs src/jit/loops.rs |
| 4 | Triage of the queue and of KNOWN_ISSUES | M | todo | - | - |
| 5 | Groups of about ten rows until only the three end states are left | L | doing | f9b6560e (`fix: twelve defects: split builds keep types, limits that multiply, the PHP side of processes and constants`) | src/checker/heir_bounds.rs src/transpile/process_php.rs |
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
