> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# Deep review — the six gaps no earlier review closed (2026-12-09)

Ordered by the developer on 2026-12-09, after the HTTP bench's cloud work ("Option 4 and then option 1 ! and i need
to be sure that we already covered the rest with what was added !"): first the HTTP bench, then a review of
everything the earlier reviews never did, with severities, percentages and a recommendation for each finding; plus a
proof that what the July–November reviews covered still covers every feature added since. The request in the
developer's words: review all of Phorj's syntax, its parity with PHP and with newer features of other modern
languages, "challenge everything that defies best practices or software engineering craftsmanship and all domain
expertise and even my old decisions", in every domain (syntax, speed, security, and more), as percentages.

This file tracks the work and holds no rulings. A finding that needs a language or design decision becomes a PENDING
row in the decision register (Invariant 15) and a question at the check-in; a defect enters the defect queue of
`docs/plans/SLICE-STATE.md` with its proposed grade (north-star rule 1). Raw reports stay out of this public
repository, in `var/claude/deep-review/` (git-ignored) and the project memory, because the security leg may name an
open exposure: only findings that drive work are restated in the repository.

## What earlier reviews did, and what they never did

Done before (their reports are the baseline, not repeated): the 2026-07-16 full reopen audit, the 2026-07-25 global
review and completeness register, the 2026-07-28 consistency audit, the `docs/research/full-audit/raw/` set (A–Q:
craftsmanship, modularity, decisions, PHP surface, Phorj surface, cross-language, gap matrix, ...), the 2026-11-17
Phorj-vs-PHP verdict, the 2026-12-08 launch review (language surface, engineering structure, external research).

Never done (the six gaps, as told to the developer on 2026-12-09):

| # | Gap | Leg |
|---|-----|-----|
| G1 | The ruled decisions re-challenged as a body (each was ruled alone; none was re-judged against the others or against current best practice) | rulings |
| G2 | A fresh comparison with modern languages (the cross-language file F dates from July; 2026 releases of PHP, Kotlin, Swift, TypeScript, Rust, Go, C# moved) | languages |
| G3 | Measured performance, memory and startup on every axis, not the microbench alone (axes 6 and 7 have no checker) | measure |
| G4 | Security: a threat model of every surface, and fuzzing (axis 3 owes it) | security |
| G5 | A full read of `src/` (208k lines, 926 files on 2026-12-09); every earlier review sampled | source |
| G6 | The parity percentage re-tallied from the gap matrix by script, not by hand (axis 9) | parity |

Plus C0, the coverage proof: every feature landed since each earlier review, mapped to the review that covered it or
marked uncovered (and then reviewed here).

## Legs and waves

At most five agents at a time. Every agent is read-only on the repository (no cargo, docker or git writes; it writes
only `var/claude/deep-review/raw/<leg>.md`), reads `.claude/skills/phg-lenses/SKILL.md` and its one domain pack
first, is handed the known lists (the SLICE-STATE defect queue, `KNOWN_ISSUES.md`, the PENDING register rows) so it
does not re-find them, and returns a summary of about 2 KB.

| Wave | Legs |
|---|---|
| 0 | C0 coverage proof, alone (a pilot: proves an agent can write its report; its uncovered-feature list goes into every later brief) |
| 1 | G1a the register index (id, status, area, supersession) · G2 languages (2026 release facts fetched, not recalled) · G4 security threat model · G6 parity re-tally (its script under `var/`) |
| 1b | G1b the ruled decisions challenged by area, in shards from the G1a index; a re-opened ruling cites its row and says what changed |
| 2+ | G5 source read in shards of about 10k lines, built by script from the tracked `src/*.rs` files (tests counted apart); each agent returns a per-file ledger of the lines it read; the ledgers are diffed against the file list, and any file missing from them is reported unread |
| any | G3 measurement, run in this session when no gate is running (startup, memory, the microbench); cloud numbers graded indicative, the verdict OWED to a PC run (DEC-597) |
| last | Synthesis: one scorecard per domain, each percentage with its numerator and denominator (or labelled Speculative), severities P0-P3, the recommendation and whether it is already done or how to do it |

**Verification.** An agent's finding is a lead. Each carries `file:line` and a repro; every proposed P0 or P1 is
reproduced in this session on all three legs before it enters the defect queue, and is otherwise filed as an
unreproduced suspect. The scorecard states the coverage achieved (files and lines read, rulings challenged), never
"100 % confidence".

## Output

- `var/claude/deep-review/SCORECARD.md` (private) and a short public summary in this file when the review closes.
- Findings filed: defects in the SLICE-STATE defect queue (proposed grade), questions as PENDING register rows, known
  limitations in `KNOWN_ISSUES.md`.
- The check-in asks the developer the questions, recommended option first.

## Status

| Leg | Status |
|---|---|
| C0 | done: 77 CHANGELOG items landed after the last code-level review (2026-11-16); 68 to about 80 uncovered under the strict rule, 13 under the lenient one; no `src/` subsystem was ever read in full; JIT codegen semantics, `src/ext` bodies, `src/lift` as a whole, the network verbs, crate advisories and the playground in a browser were never reviewed |
| G1 | done: 606 ids in seven shards; 486 rulings in force judged, 436 kept as they are (90 %: 76/84, 127/129, 77/84, 41/50, 47/55, 46/55, 22/29 by range); about 50 to re-open or amend; a large ruled-but-never-built backlog in every range; findings that change output reproduced in this session |
| G2 | done: 41-row matrix, Phorj 30.5/41 (74 %) vs PHP 8.6 12/41 (29 %); Kotlin 30, C# 29.5, Rust 32, Swift 33; ahead of PHP on seven verified guarantees, not ahead of the modern set on any row; the PHP bridge is unique |
| G3 | measured, indicative (cloud): 42/60 micro pairs win, median 1.95; 13 carried `_owed` losses reproduce; setintersection is a new loss vs the 8.6 oracle (comparator change); peak RSS ~0.83 of php's; cold start ~1.4x php; every verdict OWED to the PC. Raw report git-ignored (`var/claude/deep-review/raw/G3-findings.md`) |
| G4 | done: 23 surfaces modelled, 6 with a tested mitigation and no open gap; 11,151 fuzz runs (10 stack-overflow aborts, 0 panics, 0 hangs); 46 serve probes; 9 advisories (5 new, non-default features); 15 findings (5 P1 proposed, reproduced in this session) |
| G5 | done: 731/731 production `src/*.rs` files read in 19 shards, every file named in a ledger (the other 195 files are test modules, counted apart); 1 P0 and 97 P1 as the shards proposed them before de-duplication (at least one reported twice); regraded row by row under the ratified rubric and filed as SLICE-STATE DEFECT QUEUE § E: 38 P0, 69 P1, 119 P2/P3, each backed by a probe run or a measurement by its shard (a few graded Inferred, and some reachable only in a non-default build); the most serious ones re-run in this session, which corrected three shard reports; raw reports and probes in the git-ignored `var/claude/deep-review/` |
| G6 | done: every published line re-computes, but a once-per-row ledger gives parity 69.5 (published 71.4) and floor 55.9 (58.9); 8 rows now work that are marked missing (71.0 / 57.9 with them); 55/63 sampled verdicts hold; recommendation: a per-row TSV checked by script |
| Synthesis | queued |

## Decisions Log
- [2026-12-09 09:31] ASSUMED (review): Review agents run on the session's model (no override table here: bin/model-override.sh edits PC-only files), general-purpose type so each can write its raw report to disk, at most five at a time — because the developer asked for expert depth and 100 % confidence, and Explore agents cannot write (a large returned report would saturate this session). Alternatives: Explore agents returning text; a cheaper model for the source-read waves.
- [2026-12-09 11:25] AGREED: DEC-643 RULED: evaluate places and arguments once, in written order (transpiler/lifter temps)
- [2026-12-09 11:25] AGREED: DEC-644 RULED: launch post delayed until the P0, P1 and JIT defects are fixed; AOT/single binary named a flagship direction (design not ruled)
- [2026-12-09 11:25] AGREED: DEC-645 RULED: security findings public as id/class/grade/file; triggers published with each fix; fix every security issue
- [2026-12-09 11:25] AGREED: DEC-646 RULED: JIT stays default (DEC-273); JIT defects fixed right after the UFCS P0, plus a JIT vs no-jit generated-program differential
