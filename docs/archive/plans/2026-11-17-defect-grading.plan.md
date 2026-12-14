> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# defect grading (2026-11-17) Plan

> The defect-queue grading pass owed under DEC-578 (north-star rule 1): every entry of the DEFECT QUEUE in
> `docs/plans/SLICE-STATE.md` gets a PROPOSED grade (P0-P3) with its reason and the line it rests on. Grades are the
> developer's: a proposal blocks or not only once ratified (north-star "Open"); until then the interim of SLICE-STATE
> stands (an ungraded or unratified entry is treated as P1). No `src/` change; nothing is re-run (the developer chose
> a Medium pass: an entry whose current status its text cannot settle is marked "re-probe owed").
> Follows the ground-prep plan (`docs/archive/plans/2026-11-14-ground-prep.plan.md`, complete), whose Needs input names this
> pass and row 9's candidates.

## Decisions Log
- [2026-11-17 11:36] AGREED: Grading pass plan (developer, via AskUserQuestion, 2026-11-17): GO as a Medium pass - every grade a PROPOSAL with its reason and the line it rests on, by north-star rule 1's letter calibrated by the ruled pair; resolved entries proposed for removal with evidence; no re-runs (re-probe owed where the text cannot settle status). Rejected: Large with re-runs; Small from headings.
- [2026-11-17 11:36] AGREED: Row 9 scope (developer, via AskUserQuestion, 2026-11-17): P0/P1 AND the P2 defects of row 9 enter the queue after dedupe (not the docs or design P2s), named by class only. Rejected: P0/P1 only (recommended); none.
- [2026-11-17 11:36] AGREED: Plan home (developer, via AskUserQuestion, 2026-11-17): a NEW plan file, this one; the ledgered ground-prep plan is not reopened. Rejected: row 11 there; SLICE-STATE only.
- [2026-11-17 11:55] AGREED: Publication of row 9's security-shaped findings (developer, via AskUserQuestion, 2026-11-17, the 6C round 1 advisor finding): CLASS ONLY - R9-A-1, R9-A-2, R9-A-3 and R9-D-1 are queue rows that name the surface but no mechanism or reproduction, which stay in the gitignored row 9 report (the DEC-581 precedent). Rejected: a pointer line only; the mechanisms as drafted.
- [2026-11-17 12:09] AGREED: Grades RATIFIED AS PROPOSED (developer, via AskUserQuestion, 2026-11-17): all 77 grades and the P0-P3 rubric, the line-number deviation accepted; the four 'leave the queue' entries and the DEC-205 cycle leak ('not a defect yet') leave the queue; the 'ungraded = P1' interim retires; the ten Conflicts stay open. Rejected: review the list first; not yet.
- [2026-11-17 12:10] AGREED: DEC-581 RULED (developer, via AskUserQuestion, 2026-11-17, Invariant 15): REJECT like setrawcookie - the Http.Cookie constructor faults (DEC-363's class) on ';' ',' space and tab in value and cookiePath, on every leg; QA-N9 becomes a P1 build that blocks. Rejected: encode the value like setcookie; split (reject the path, encode the value); defer.
- [2026-11-17 12:10] AGREED: Next (developer, via AskUserQuestion, 2026-11-17): fix R9-K2 (the VM skips finally after a throwing catch) first; it must not decide K6 (a fault, not a throw), which stays PENDING. Rejected: close row 4c first; the P1 quick-win batch; stop.

## Formal Plan
1. Re-read every queue entry's body (KNOWN_ISSUES section, audit-plan row, scout row, row 8 text). An entry the text
   shows resolved (FIXED, or accepted by the developer) is proposed for removal with that line.
2. Grade by rule 1's letter, calibrated only by the ruled pair (`DECIMAL-ORDER` blocks, `TRACE-FRAME-NAMES` does not).
   An old-scale self-grade that conflicts with the letter is listed as a conflict, not settled. "Awaits a ruling - does
   not block" is a status beside the grade, not a grade.
3. Row 9 findings (`var/claude/aggregate-findings/2026-11-16/`): P0/P1 and the P2 defects enter the queue after dedupe
   against existing entries, named by class only (no reproduction or file:line from the gitignored reports).
4. SLICE-STATE: grades, re-derived section counts, cursor lines; ground-prep Needs input bullets point here.
5. Rulings left to the developer: ratify the grades; DEC-581 (owed at this pass by the 2026-11-16 ruling); the other
   Invariant-15 items are listed for the closing check-in.

## Status
<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|------|------|-------|----------|-------|
| 1 | Propose a grade for every DEFECT QUEUE entry (41 seeded) and add 36 rows: 33 from row 9 by class (after dedupe: AE-5 into VALIDATION, H-1 into DEEP-INPUT-CRASHES; CJ-3 lifted from its P3 tail), row 9b V10, and two numbered serve items (SERVE-REASON-PHRASE, SERVE-SPILL); 77 entries, 4 proposed P0; Conflicts and the rulings not made listed under the tables (work commit, subject `docs(slice-state, plans): defect-queue grading pass`) | M | done | 445e8241 | docs/plans/SLICE-STATE.md docs/plans/MASTER-PLAN.md docs/archive/plans/2026-11-17-defect-grading.plan.md |
| 2 | The developer ratifies the grades and rules DEC-581 (both 2026-11-17: as proposed; reject); SLICE-STATE drops "proposed", five entries leave the queue (72 left), the first interim retires, the register and MASTER-PLAN follow (work commit, subject `docs(slice-state, register, plans): the developer ratified the defect-queue grades`) | S | done | 2c428ea0 | docs/plans/SLICE-STATE.md docs/plans/MASTER-PLAN.md docs/research/full-audit/raw/C-decisions.md docs/archive/plans/2026-11-17-defect-grading.plan.md docs/archive/plans/2026-11-14-ground-prep.plan.md |
<!-- /progress-block -->
### Blocked
### Needs input
- The ten Conflicts listed under the queue's tables.
- K6, AE-14, Q-0908-3 and the other rulings listed under the queue's tables (DEC-581 was ruled 2026-11-17: reject).
### Needs research
- Row 9's P3 tail (about 41 sleuth and 38 inspect items) was not re-read against rule 1's letter; only CJ-3 was lifted.
- `KNOWN_ISSUES.md` headings were not reconciled against the queue: NARROWED-REASSIGN and LIFT-TERNARY-IN-CONCAT are
  unread candidates in neither the queue nor an exclusion; numbered items inside larger sections were not swept (two
  were found and added at 6C round 1); the five seeding exclusions were not re-read.
- Re-probes owed (marked in the queue): TRANSPILE-NS-REFLECT-TABLES, F-029, R9-H-5, R9-CJ-3.
### Fragile
- The reproductions behind every `R9-…` row exist only in the gitignored `var/claude/` reports on the developer's
  machine; the public rows name classes only (developer ruling 2026-11-17). Losing that folder loses the detail.
### Known issues
