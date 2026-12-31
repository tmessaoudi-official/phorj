# Build specs

Build-ready specs for code work that is ruled or needs no ruling. Written from 2026-12-14 for the builder who takes
the work after the full review (`docs/plans/2026-12-14-plan-unification.plan.md`, Status rows 11 to 13).

**This folder states no order.** The order of work is section 2 of `docs/plans/MASTER-PLAN.md`; the defect queue is
in `docs/plans/SLICE-STATE.md`. A file here says how to build one thing, never when.

**This folder is not complete.** The spec work was stopped on 2026-12-14 with one defect package landed. What exists
is listed below; what is still owed is the "Resume" section of the plan file named above. A defect with no file
here has no spec yet: its queue row is all there is.

## What "proven" means here

- **The defect is proven**: each entry's program was run on the release binary of 2026-12-13 on every leg, twice
  (by the agent that wrote the entry, then again by the main session, and the two outputs compared). The program
  and the output are at the end of the entry.
- **The root cause is read, not run**: it is the code the entry quotes. Where it could not be read to the bottom the
  entry says *Inferred* or *Unverified* and names what settles it; that is build step 0.
- **The fix is a design.** Nothing here has been compiled or tested. The first step of every entry is its failing
  test. Nothing was run on the PHP 8.5 floor: an entry that changes the generated PHP runs there first
  (`scripts/dk --php 8.5 …`).

## How to use an entry

1. Re-run the entry's program (the five-leg run below). If it no longer shows the defect, stop: close the queue
   row as fixed elsewhere.
2. Write the test named under *Test first* and see it fail with the message the entry gives.
3. Build the numbered *Fix* steps. Do not choose between designs: where an entry offers a branch ("if it is not
   ratified…"), build only the part a ruling covers and put the rest to the developer (Invariant 15).
4. Run the *Sabotage check*, then the *Done when* commands, then the surfaces list.

Places are named by file, function and a quoted line, never by line number. A file that does not exist yet is
written as its folder and its name apart.

## The five-leg run

Save the entry's program as a `.phg` file (a project: its files under one folder, run on its `src/main.phg`), then
inside the toolchain (`scripts/dk bash`):

```
P=target/release/phg
$P check f.phg; $P run f.phg; $P run --no-jit f.phg; $P run --tree-walker f.phg
$P transpile f.phg > /tmp/f.php && php -n -d display_errors=1 /tmp/f.php
```

Each prints its output and exit code; an entry's "Output" section shows what the five printed on 2026-12-14.

## Files

| File | What |
|---|---|
| [`cleanup-comments.md`](cleanup-comments.md) | plan row 4: seventeen comment lines that name an archived plan |
| [`json-values.md`](json-values.md) | the no-loss plan, step 2: `Json` values held in place instead of on the heap (PERF-LOSS rows of `jsonround`, `jsonopts`) |
| [`vm-steps.md`](vm-steps.md) | the no-loss plan, steps 2 to 5: fused steps, functions answered in place, faster kernels, request fields made when read, the release build (the other PERF-LOSS rows) |
| [`members-family.md`](members-family.md) | private members, overloads chosen at check time, several parents (DEC-779, 816, 818 to 820, 824, 825, 827, 852 to 854) |
| `docs/specs/2026-07-26-capture-write-rejection.md` (outside this folder) | DEC-357, the capture-write refusal: an older spec, not yet re-validated against today's code |

### Defects (10 entries, package "checker and semantics")

| Entry | Grade and ruling | Note |
|---|---|---|
| [`COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE`](defects/COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE.md) | (P1 proposed; DEC-643 RULED (a) 2026-12-09) | - |
| [`DIAMOND-INIT-LOSES-WRITE`](defects/DIAMOND-INIT-LOSES-WRITE.md) | (P1 proposed; DEC-674 RULED (a) 2026-12-10, supersedes DEC-586) | open edge inside: settle it as step 0, or ask |
| [`HTML-OVERLOAD-NEVER-SELECTED`](defects/HTML-OVERLOAD-NEVER-SELECTED.md) | CLOSED 2026-12-19 (point fix; see its header) | done |
| [`LIBRARY-REACHES-MAIN`](defects/LIBRARY-REACHES-MAIN.md) | CLOSED 2026-12-19 | done |
| [`NAMED-ARG-EVAL-ORDER`](defects/NAMED-ARG-EVAL-ORDER.md) | (P1 proposed; DEC-643 RULED (a) 2026-12-09) | - |
| [`NEG-POW-PRECEDENCE`](defects/NEG-POW-PRECEDENCE.md) | (P1 proposed; DEC-647 RULED (a) 2026-12-10) | open edge inside: settle it as step 0, or ask |
| [`PROJECT-FN-OVERLOAD-DUP-DEF`](defects/PROJECT-FN-OVERLOAD-DUP-DEF.md) | CLOSED 2026-12-19 | done |
| [`TEXT-ONE-INDEX-SPACE`](defects/TEXT-ONE-INDEX-SPACE.md) | CLOSED 2026-12-20 | done |
| [`TRAIT-CTOR-VISIBILITY-DROPPED`](defects/TRAIT-CTOR-VISIBILITY-DROPPED.md) | CLOSED 2026-12-19 | done |
| [`VM-BOUND-CALL-NO-IMPLEMENTOR`](defects/VM-BOUND-CALL-NO-IMPLEMENTOR.md) | CLOSED 2026-12-19 | done |

Not landed from that package: `LIFT-COMPOUND-TARGET-TWICE` (its lift run was not compared a second time; build it
after `COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE`, whose entry describes the same rewrite) and three rows that wait on a
ruling (`AMBIGUOUS-OVERLOAD-NOT-AT-CHECK`: DEC-705; `STRUCT-PATTERN-UNUSED-BINDING-READ`: DEC-660;
`LEVENSHTEIN-NOT-GRAPHEME`: DEC-675 is ruled but cannot be built as worded on the PHP leg).
