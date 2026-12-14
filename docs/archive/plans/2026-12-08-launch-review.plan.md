> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# Launch review and the road from here (2026-12-08)

Asked by the developer on 2026-12-08: keep finishing the queue, and in parallel review what was built (bad engineering,
over-engineering, naming, structure) against PHP and Rust; research the "Laravel for Rust / for Go" frameworks and
PHP/Rust interop; then give the plan for a public Phorj that reads as an upgrade from PHP and a continuation of it.

This file tracks the work of that session and holds the plan. It rules nothing and reorders nothing: the order of work
stays north-star rule 1 (defects first) until the developer rules the questions below, which are PENDING rows in the
decision register (DEC-615 … DEC-630). The full reports (language critique, engineering critique, external research)
are kept in the project memory (`launch-review-2026-12-08/`), not in this public repository, because they carry
launch-positioning notes; their findings that drive work are restated here or in the register.

## Verdicts on the developer's ideas

| Idea | Verdict | Why, and the assumption most likely to break |
|---|---|---|
| Keep going and finish everything | sound with caveats | The queue holds 25 unblocked P0/P1 defects plus 15 that await a ruling, and this plan adds 14 open questions: that is weeks of work, not one session [Verified: the § DEFECT QUEUE tables counted 2026-12-08]. Breaks if "everything" is read as "before the 2026-12-09 post". |
| Review for bad engineering and over-engineering | sound | Done (reports above). The rules are sound, the machinery is heavy, one foundation is missing: the backends do not share the checker's types (DEC-562 stage 2, already ruled and queued) [Inferred: engineering review, re-read against `src/cli/pipeline.rs`]. |
| Compare to PHP features and code structure | sound | The safety core beats PHP (checked overflow, null safety, exhaustive `match`, checked errors, immutability); the everyday path loses (five-line hello world, `substring` faults on `é`, methods hidden until an import, longer lambdas, no enum methods, no `yield`, invariant `List`) [Verified: probes re-run on the release binary 2026-12-08]. |
| Look at "Laravel for Rust" and "Laravel for Go" | sound | Laravel itself shipped both on 2026-12-01/02 with no path to migrate existing code [Verified: laravel.com pages fetched 2026-12-08]. Phorj's distinct offer is the one Laravel does not make: your PHP code comes with you (`phg lift`) and goes back (`phg transpile`). Copy Laravel's compile-time ideas, not its API (DEC-629). |
| Portability between PHP and Rust | sound | Both directions exist for PHP (lift, transpile). Rust: a native-package boundary (DEC-628). Callable from PHP as native code: an ext-php-rs extension backend spike (DEC-626). |
| Execute PHP and Rust code together inside Phorj | flawed as stated | Running PHP inside a Phorj process contradicts VISION ("nothing is delegated to PHP at run time") and the HARD bridge-not-runtime rule; the better route is lifting Composer packages, with an explicit opt-in `extern php` boundary only if VISION is amended (DEC-627). Rust code inside Phorj is sound through DEC-628. |
| All object-oriented concepts, modern and fast | sound with caveats | Most of PHP 8.4's OO set is covered or better; the gaps are enum methods (DEC-620), generators (`yield`, already ruled and queued at W4-2, DEC-479), reference identity (DEC-625), variance (DEC-619). Breaks if breadth is added before the composition rows of multiple inheritance close (DEC-624). |
| Almost perfect for a public announcement | sound with caveats | The 2026-12-09 post is a LinkedIn preview with a vetted claims list (project memory `launch-claims-2026-12-09`); the docs contradictions a reader would screenshot are fixed (`3efada87`). Breaks if the post claims stability for multiple inheritance or a speed multiple without its method. |

## The plan

### T0 — launch hygiene (no ruling needed, or ruled by DEC-617)
1. Docs truth: README/FEATURES/examples contradictions with the binary — DONE `3efada87` (`docs: the README and FEATURES tour match the binary`).
2. A method missing only for want of a Core import says which import (DEC-617 (1)).
3. No register id in a user-facing message (DEC-617 (2)); `phg explain` codes instead.
4. Messaging for the post (private, project memory): lead with "your PHP code comes with you", acknowledge Laravel
   Rust/Go in one neutral line, no "superset"/"drop-in", benchmarks only with their method (48 of 61, median 1.75x,
   dated November 2026, losses tracked in the open).

### T1 — the developer's rulings (register DEC-615 … DEC-630)
Everyday path first: DEC-615 (script files), DEC-616 (`substring` never faults), DEC-617 (hygiene order), DEC-618
(lambda inference), DEC-623 (`var`); captured assignment is already ruled (DEC-357, now the CAPTURE-WRITE-UNREJECTED defect). Then PHP parity: DEC-619 (variance), DEC-620 (enum
methods, native PHP enums), DEC-625 (`===`), DEC-624 (multiple inheritance's stability tier). Then
the ecosystem: DEC-626 (PHP extension backend), DEC-627 (PHP inside Phorj: conflict with VISION), DEC-628 (Rust
crates), DEC-629 (web layer direction), DEC-630 (where DEC-562 stage 2 sits in the order).

### T2 — the defect queue (north-star rule 1, unchanged)
The next unblocked table-A row by grade, one at a time, each with a red test first, a sabotage check and its records
(`/phg-ship-slice`). Recorded this session: XPKG-STATIC-NAME closed (`d711fb61`, `fix: a packaged class's static field and constant transpile to an absolute PHP name`), STATIC-INIT-PACKAGE-SCOPE found (P2
proposed, table D).

### T3 — the foundation (DEC-562, ruled 2026-10-07; order per DEC-630)
Stage 1: registry, use-case gates, a span key; fuzzing of the parser and checker (the no-crash contract has no fuzzer
today); a generated total visitor (CD-31's queued visitor B). Stage 2: NodeId, the checked program to every backend, one
lowering stage the VM, JIT and PHP emitter share, so each backend stops re-deriving operand types (the class behind
most recent parity defects); the tree-walker stays the independent oracle. Stage 3: the workspace crate split. Every
step keeps the byte-identity gate green.

### T4 — public-repository hygiene (proposals, developer's call)
`CHANGELOG.md` (732 KB) and `KNOWN_ISSUES.md` (403 KB) split by release or moved under `docs/`; register ids and
session lore out of user-facing text; `docs/ARCHITECTURE.md` brought up to the code (it still shows single-file
`parser.rs`/`checker.rs` and no JIT) [Inferred: engineering review]; immutable releases on before the first public `v*`.

## Decisions Log
- [2026-12-08 22:34] ASSUMED (review): the three review agents ran on the session model (no model override set; autonomous mode does not ask) — Alternatives: sonnet for the research agent
- [2026-12-08 22:34] ASSUMED (review): certification tier advisor() only, per the developer's 2026-11-15 phorj ruling (memory: economize note) — Alternatives: the three-lens panel at the milestone
- [2026-12-08 22:34] ASSUMED (review): the full review reports stay in the private project memory, not the public repo, because they carry launch-positioning notes (the launch plan is private) — Alternatives: commit them under docs/research/
- [2026-12-08 22:40] ASSUMED (review): R9-B-5 BROKEN-PIPE: a closed stdout ends phg with status 141 (128 + SIGPIPE), silently, on every command that prints; any other stdout error exits 1 with one line; phg serve drops program output and keeps serving - because 141 is the POSIX convention for a SIGPIPE'd process and keeps the PHP leg's failure KIND (silent, nonzero); CORRECTED 2026-12-08 after measuring: the PHP leg exits 255, not 141 (`php -n x.php | head`, 8.6 and 8.5), so no value matches both, as a native fault exits 1 where PHP exits 255; advisor() was rate-limited, so this grey pick is logged for review. Alternatives: exit 0 quietly like ripgrep (pipefail-friendly), or the program's own status.
- [2026-12-08 22:57] AGREED: Launch post 2026-12-09: the developer answered 'Option 1 and 3 ! and keep working !' to ship-12-09-hygiene-only / slip-until-the-P0-P1-queue-is-empty: read as ship the post on 2026-12-09 as a preview with the vetted claims and hygiene fixes, and keep working until the P0/P1 queue is empty (the post does not wait for it).
- [2026-12-08 22:57] AGREED: DEC-615 RULED (a): build DEC-353 + #[Core.Runtime.Script] files.
- [2026-12-08 22:57] AGREED: DEC-616 RULED (a): codepoint substring, byte length.
- [2026-12-08 22:57] AGREED: DEC-617 RULED (a): import hint and no register ids in messages run now, ahead of the P0/P1 queue.

## Status
<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|------|------|-------|----------|-------|
| 1 | Three independent reviews in parallel: external research, language surface, engineering structure | M | done | reports in the project memory `launch-review-2026-12-08/` (research 370 lines, language 630, engineering 306) | - |
| 2 | Re-probe the load-bearing claims on the release binary (hello world, `substring`, Core-import methods, captured assignment, variance, enums, `yield`, `===`, `var`, lambdas) and fetch the Laravel pages | S | done | every claim cited in DEC-615 … DEC-630 reproduced 2026-12-08 | - |
| 3 | XPKG-STATIC-NAME (P1): static field and constant of a packaged class absolute in PHP | S | done | `d711fb61` `fix: a packaged class's static field and constant transpile to an absolute PHP name`, differential 351/351 on 8.6, cross-package 4/4 on 8.5, sabotage red | src/transpile/types.rs tests/differential.rs |
| 4 | STATIC-INIT-PACKAGE-SCOPE recorded (P2 proposed, table D) | S | done | `ebbe0d52` `docs: record STATIC-INIT-PACKAGE-SCOPE (P2 proposed)` | KNOWN_ISSUES.md docs/plans/SLICE-STATE.md |
| 5 | Docs truth fixes (entry point, `mutable`, `new Box`, operator overloading) | S | done | `3efada87` `docs: the README and FEATURES tour match the binary` | README.md FEATURES.md examples/README.md |
| 6 | Register PENDING rows DEC-615 … DEC-630, this plan, SLICE-STATE cursor line | M | done | this commit | docs/research/full-audit/raw/C-decisions.md docs/archive/plans/2026-12-08-launch-review.plan.md docs/plans/SLICE-STATE.md |
| 7 | Continue T2: the next unblocked table-A row by grade | L | todo | - | - |
<!-- /progress-block -->

### Needs input
- The eleven open register questions among DEC-615 (DEC-615, 616 and 617 RULED 2026-12-08) … DEC-630 (DEC-621 and DEC-622 withdrawn as duplicates of DEC-479 and DEC-357; DEC-615, 616, 619, 620 and 623 now cite the rulings they reopen).
