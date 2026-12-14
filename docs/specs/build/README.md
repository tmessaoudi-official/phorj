# Build specs

Build-ready specs for code work that is ruled or needs no ruling. Written 2026-12-14 for the builder who takes the
work after the review (`docs/plans/2026-12-14-plan-unification.plan.md`).

**This folder states no order.** The order of work is the NOW section of `docs/plans/MASTER-PLAN.md`; the defect
queue is in `docs/plans/SLICE-STATE.md`. A file here says how to build one thing, never when.

## What "proven" means here

- **The defect is proven**: each entry's program was run on the release binary of 2026-12-13 on every leg (check,
  VM with the JIT, VM `--no-jit`, tree-walker, transpiled PHP 8.6) and the output is pasted in the entry.
- **The root cause is read, not run**: it is the code the entry quotes. Where it could not be read to the bottom the
  entry says *Inferred* and names the experiment that settles it; that experiment is the first build step.
- **The fix is a design.** Nothing here has been built or tested. The first step of every entry is its failing test.

## How to use an entry

1. Re-run the entry's program. If it no longer shows the defect, stop: close the queue row as fixed elsewhere.
2. Write the test named under *Test first* and see it fail with the message the entry gives.
3. Build the numbered *Fix* steps. Do not choose between designs: an entry that seems to need a choice is wrong,
   and the question goes to the developer (Invariant 15).
4. Run the *Sabotage check*, then the *Done when* commands, then the surfaces list.

Places are named by file, function and a quoted line, never by line number. A file that does not exist yet is
written as its folder and its name apart.

## Sample of the entry form (the first real entry)

### CAPTURE-WRITE-UNREJECTED  (P1; ruled by DEC-357)
**Claim today.** A write to a captured local inside a lambda is lost on every leg and checks clean.
**Repro.** Program: `mutable int n = 0; var inc = function(): void { n = n + 1; }; inc(); Output.printLine("{n}");`
Legs: check `OK`; VM `0`; `--no-jit` `0`; tree-walker `0`; PHP 8.6 `0`; every rc 0. [Verified: all-legs run, 2026-12-14]
**Expected.** `phg check` refuses the write (DEC-357). Full spec: `docs/specs/2026-07-26-capture-write-rejection.md`.
**Root cause.** No check exists: the checker's lambda walk in `src/checker/expr/lambda.rs` does not look at
assignment targets.
