> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# Disk cap and docs cleanup (developer request 2026-12-10)

## Status

- State: DONE except row 10's open half (cloud branch `claude/festive-fermi-9tkgav`; rows 6-10 in `e78af449`, rows
  2-5 in `8e7b7099`, both pushed with the full gate green).
- Rows 1-10 BUILT 2026-12-10, two commits (docs, then disk); evidence per row:
  1. `cargo clean -p phorj`: 34 GB to 2.0 GB (31.8 GiB removed, dependencies kept).
  2-3. Measured with the same script before and after (`cargo clean -p phorj`, then pre-commit cold and after a
     touch of `src/lib.rs`): cold 340 s to 219 s, warm 71 s to 55 s, `target/` 12 GB to 7.1 GB; the fast tier now
     runs 4129 tests (was 4066: the all-features ones). One build serves the cycle: after it, the format check's
     `cargo run --profile test --all-features` and `nextest --all-features --no-run` compile nothing.
     `differential` 170 MB to 79 MB, `.debug_line` present.
  4. `scripts/target-cap.sh` + `scripts/test-target-cap.sh` (15 cases; four mutants red, restored byte-exact).
     Default cap 20 GB, kept: the first full gate under this change ended with `target/` at 10 GB (34 GB before
     row 1), so the cap does not fire in a normal cycle.
  5. `.claude/rules/gate-mechanics.md` ("Disk: one feature set, line tables, a cap"), `CLAUDE.md`'s jit line.
  6. DEC-689; the readiness plan's State line.
  7. 41 CLOSED rows and the "Left the queue, FIXED" list moved verbatim to `docs/plans/DEFECTS-CLOSED.md`
     (row sets asserted equal); headers recounted; the stale 2026-11-17 order paragraph replaced (kept verbatim in
     the archive); the Upkeep rule names the archive.
  8. doc-guards G5 = `scripts/queue-counts.py` + `scripts/test-queue-counts.sh` (6 cases, three mutants red);
     red on HEAD's queue (12 findings), green on the archived one.
  9. 25 FIXED entries (641 lines) moved verbatim to `docs/KNOWN-ISSUES-FIXED.md`, an index of their ids left in
     `KNOWN_ISSUES.md`; six source comments still naming `Process.args()` fixed. How "re-run" was read: Decisions
     Log, 19:35.
  10. `scripts/parity-percent.py` + `parity-inputs.tsv` + `scripts/test-parity-percent.sh` (5 cases, three
      mutants red): reproduces §4.22 (71.4 / 58.9 / 72.6) and finds the FN chains 4.5 apart (gap matrix §4.23).
      OPEN: the per-group ledger and the recompute since 2026-09-25 (a developer question).
- Source: the developer asked for an honest pace verdict, a way to stop the Rust build cache from filling the disk,
  and a docs pass that leaves only open items and accurate percentages. Ruled in one `AskUserQuestion` round,
  2026-12-10 (Decisions Log below).

## Why

Measured 2026-12-10 19:05 on the cloud VM: `target/` held 34 GB, 26 GB of it under `target/debug/build/phorj`, all
written in the previous three hours. Cargo 1.100 keeps one directory per build unit
(`target/debug/build/<crate>/<hash>/out/`), and the hooks build the test binaries under four feature sets: the
pre-commit fast tier (`--features jit`), pre-push (`--all-features`), the full gate (`--workspace --all-features`) and
the doc-tests. Each set is about 60 binaries of 100 to 190 MB, and 86% of a test binary is debug info
(`differential`: 170 MB, 25 MB after `objcopy --strip-debug`).

On the docs side: the defect queue keeps 32 CLOSED P0 rows in its live table, its P0 header says 41 rows where the
table holds 46, and the headline parity percentage was last recomputed on 2026-09-25 (gap matrix §4.22).

## Rows

| # | Row | Files | Done when |
|---|---|---|---|
| 1 | Free the disk now | `target/` | `cargo clean` run once the push finished; size before and after recorded |
| 2 | Test binaries keep line tables only | `Cargo.toml` | `[profile.test] debug = "line-tables-only"`; a test binary measured before and after; `.debug_line` still present; the `phg` dev binary unchanged |
| 3 | One feature set for the hooks | `scripts/git-hooks/pre-commit` | the fast tier builds `--all-features`, as pre-push does; build-unit count and pre-commit time measured after a gate + commit cycle |
| 4 | Automatic size cap after pre-push | `scripts/target-cap.sh`, its test, `scripts/git-hooks/pre-push` | past the cap (default 20 GB, `PHORJ_TARGET_CAP_GB`) it runs `cargo clean -p phorj` (dependencies kept); its test reddens under a mutant |
| 5 | Record the mechanics | `.claude/rules/gate-mechanics.md`, project memory | the profile, the one feature set and the cap are described where the hook lessons live |
| 6 | Expertise-lab row order | register, `docs/plans/2026-12-09-first-real-app-readiness.plan.md` | DEC-689 recorded: R6, R4, R3, R2, R5 |
| 7 | Archive closed defect rows | `docs/plans/SLICE-STATE.md`, a new archive file | the live queue holds only open rows; every CLOSED row moved verbatim, still citable; header counts equal the rows |
| 8 | Header counts cannot drift | `scripts/doc-guards.sh` | a guard compares each grade header's count with its rows |
| 9 | Prune fixed known issues | `KNOWN_ISSUES.md` | an entry leaves only after its repro is re-run on the current binary; a partly fixed entry keeps only its open half |
| 10 | Parity percentage by script | a new script, `docs/research/full-audit/raw/M-gap-matrix.md` | the headline percentages are computed, not hand-tallied, and a §4.23 records the new values |

## Decisions Log

- [2026-12-10 19:17] AGREED: disk fixes A (test debug line tables), B (one feature set), C (cap after pre-push) and
  D (`cargo clean` now), all four, developer's answer.
- [2026-12-10 19:17] AGREED: the full docs cleanup: archive closed rows, prune known issues only with a re-run
  repro, compute the parity percentage by script.
- [2026-12-10 19:17] AGREED: disk and docs now, then the defect queue (allowed by north-star rule 1: neither is a
  feature row).
- [2026-12-10 19:17] AGREED: expertise-lab's first-slice rows run R6, R4, R3, R2, then R5 (DEC-689, amending
  DEC-669's order).
- [2026-12-10 19:35] ASSUMED (review): row 9: an entry's re-run repro is its named regression test in the 4129-test fast tier that passed at 2026-12-10 (pre-commit measured run), not a hand repro; 16 of the 25 moved entries name a test function, the other nine name a test file or were re-checked by hand (IFLET, SERVE-IDLE, Process.args doc drift: six source comments still said args() and were fixed). Alternative: hand repros on the release binary.
- [2026-12-10 19:35] ASSUMED (review): row 9: an entry with an open remainder stays whole in KNOWN_ISSUES (not split into a fixed half and an open half): splitting rewrites the entry's own record. Moved: the 25 entries whose heading says FIXED and whose text names no open remainder. Alternative: split each partly fixed entry.
- [2026-12-10 19:35] ASSUMED (review): row 10: the script reproduces §4.22 and recomputes nothing; it found the two FN chains 4.5 apart (§4.23). The per-group ledger and a recompute since 2026-09-25 are a separate, larger task, raised with the developer at the closing check-in. Alternative: do the re-tally now.
