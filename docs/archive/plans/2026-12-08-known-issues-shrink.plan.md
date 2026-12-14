> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# KNOWN_ISSUES shrink — treat every entry by its root cause (2026-12-08)

Developer directive, 2026-12-08: *"we need to shrink/treat all the known issues asap ! with real engineering
reflection !"*. Ordering stays north-star rule 1 (defects first, P0/P1 before P2/P3); DEC-617's two diagnostics fixes
run first (ruled the same day). Triage: five read-only agents, one per ~1000-line range of `KNOWN_ISSUES.md`, re-ran
each entry's repro on the VM, the tree-walker and `php8.6 -n`; raw records (gitignored) under
`var/claude/known-issues-triage/raw/r1.md` … `r5.md`.

## What the file is

331 records under about 140 headings, 4839 lines [Verified: the five raw files, counted by script]:

| Kind | Records | Where it belongs (Invariant 19: one home, everything else points to it) |
|---|---|---|
| DEFECT | 52 | stays in `KNOWN_ISSUES.md` and in the SLICE-STATE defect queue |
| LIMITATION | 106 | stays: a disclosure a user needs (deliberate, ruled scope) |
| HISTORY | 97 | FIXED / RETRACTED / RESOLVED narrative: the fix is in `CHANGELOG.md`; the entry becomes one line in a closed-entries index (id → changelog heading), so a cited id stays findable |
| DEFERRED-FEATURE | 46 | `docs/plans/MASTER-PLAN.md` (roadmap); a pointer line stays only when a user would hit it |
| PROCESS | 18 | the plan or gate it concerns |
| PERF-FLAG | 12 | `bench/micro-baseline.json` `_owed` (several are already there; the prose is stale) |

**Engineering reading.** Only about one record in six is a live defect. The rest is history and roadmap kept in a
user-facing disclosure file, which is why it grew to 4839 lines: nothing ever left it. Many entries are also stale:
the triage found 60+ marked open that are fixed, built or ruled since (listed per range in the raw files), and several
marked FIXED whose text is wrong today.

## The live defects by root cause (each family gets ONE fix, not one patch per entry)

| # | Family | Entries | Root cause [grade] | Shared fix | Blocked by |
|---|---|---|---|---|---|
| F1 | Overloads across inheritance and on PHP | overloaded parent method (`parent.m(1)`: VM `str`, tree-walker and PHP `int`); overriding one overload (PHP fatal); two constructors (OVL-1, PHP `Cannot redeclare __construct`); an ambiguous call faults at run time (OVL-4) where DEC-058 rules compile time | [Inferred: triage-3/4 probes] overload choice is made per backend, and the PHP emitter writes one method per name | resolve the overload in the checker, carry the choice on the AST, reject what PHP cannot express | none (DEC-058 ruled) |
| F2 | Package-qualified names | STATIC-INIT-PACKAGE-SCOPE, XPKG-TYPE-PATTERN, LOADER-ALIAS-EXPORT, F-029 item 2, qualified injected names skipping the import check | [Inferred] each site resolves a type name its own way; some bypass the package's import map | one resolver for a type name in a package, used by every site | none |
| F3 | Regex on the PHP leg | RX-4 (optional named groups), RX-7 (empty matches), RX-1 (`\u` scan), RX-2 (Unicode classes) | [Inferred] the PHP helper iterates matches unlike the crate | align the helper's iteration; back-port DEC-295 | RX-2 only: Q-1001-1 |
| F4 | Codepoints on the PHP leg | ITER-2 (string iteration is bytes on PHP), DEC-616 (`substring`, ruled 2026-12-08) | [Inferred] no codepoint primitive in the PHP helpers | one PCRE `/u` codepoint helper | none (DEC-256, DEC-616 ruled) |
| F5 | Depth | DEEP-INPUT-CRASHES, STACKDEPTH-deep-member-chain, QA-N5 LIFT-DEEP-CHAIN, DEEP-EQ-PHP-LIMIT | [Inferred] recursive walkers outside the `on_deep_stack`/`limits` guard; a recursive PHP equality helper | route every recursive entry through the guard; an iterative PHP equality helper | none |
| F6 | Hooks across traits and parents, native side | OWN-TRAIT-HOOK-SPLIT (VM half), MI-TRANSPILE-COMPOSITION | [Inferred] hook lookup order differs between VM and oracle | VM follows the oracle (Invariant 2) | none for these two |
| F7 | PHP-reserved class names | `class Null`/`Static`/`True`/`False` pass `E-RESERVED-NAME`, then PHP refuses the file | [Verified: triage-3 probe] the reserved list is incomplete | complete the list | none (DEC-202 ruled) |
| F8 | Initializer reads | INIT-READ-BEFORE-SET (P0) | DEC-587 ruled the check error | built 2026-12-08 (`E-INIT-READ-BEFORE-SET`); 6C recorded CTOR-OVERLOAD-ACCEPTED and INIT-READ-AFTER-ESCAPE | DEC-633, DEC-634 (PENDING) |
| F9 | Captured writes | CAPTURE-WRITE-UNREJECTED | DEC-357/368 ruled | build it | none |
| F10 | Equality and order on the PHP carrier | DECIMAL-ORDER, DECIMAL-EQ-PRECISION, LIST-DECIMAL-ORDER (PHP half), SET-EQ-ORDER, STRING-EQ-INT-STRING-UNION, SET-ELEMENT-KIND, R9-AE-7 / MAP-6 key coercion (typed shape FIXED 2026-12-12; open: MAP-KEY-INT-COERCION-RESIDUAL) | [Inferred] PHP loose comparison and array keys carry Phorj values | one comparison kernel on the PHP leg dispatching on the static kind (`bccomp` for decimal, order-free for `Set`) | none for the decimal entries (DEC-631) and SET-ELEMENT-KIND (DEC-606); SET-EQ-ORDER and the key-coercion entries still need the Set carrier and map-key answers |
| F11 | Hook semantics | DEC-582, 583, 584, 608, 611, 612, 613; STATIC-REDECL-TYPE | design | one umbrella answer (DEC-624) | rulings |
| F12 | Native edge contracts | R9-AE-2 splitOnce, R9-CJ-2 round, R9-AE-11 base64, R9-CJ-3 pow deprecation, `String.format` of ±inf | the edge behaviour was never specified | fault where either side rejects, one Phorj fault text (DEC-632); re-probe each entry first | none (DEC-632 ruled 2026-12-08) |

Build order after DEC-617, by grade: F8 first (a P0 already in the queue, unblocked by DEC-610), then
SET-ELEMENT-KIND (DEC-606; built 2026-12-10, remainder SET-ELEMENT-GENERIC, DEC-691), then F1 (its P0 is proposed by a triage agent and is re-probed by the main session
before it gets a queue row and a grade), then F9, F2, F5, F6, F7, F3, F4, F10's decimal entries (DEC-631) and F12
(DEC-632). F11 still waits on rulings (DEC-624). The triage raw files are also kept in the project memory folder
(`known-issues-triage-2026-12-08/`), since `var/` is not tracked.

## Steps

| # | Step | Size | State | Evidence | Files |
|---|---|---|---|---|---|
| 1 | Triage every section (five agents, three legs re-run) | L | done | raw files r1–r5 | var/claude/known-issues-triage/raw/ |
| 2 | DEC-617 (1) the import hint | S | done | red by sabotage (hint forced to None), green after | src/checker/calls/import_hint.rs |
| 3 | DEC-617 (2) no register id in a user-facing message | M | done | ratchet `tests/no_register_ids_in_messages.rs` red with 165 literals, green after; full suite green | src/ tests/no_register_ids_in_messages.rs |
| 4 | History out: each FIXED entry checked against CHANGELOG, then reduced to one closed-index line | M | todo | | KNOWN_ISSUES.md |
| 5 | Stale text fixed or entries closed (re-probed by the main session first) | M | todo | | KNOWN_ISSUES.md |
| 6 | New defects into the queue (F1, F7, OVL-1, OVL-4, RX-4, RX-7, ITER-2, the stage-prefix split, MAP-6) | S | todo | | docs/plans/SLICE-STATE.md |
| 7 | F1 … F9 by grade | L | todo | | src/ |
| 8 | Class-level questions for F8, F10, F11, F12 | S | done: F8 (DEC-610), F10 decimal (DEC-631), SET-ELEMENT-KIND (DEC-606), F12 (DEC-632) ruled 2026-12-08; F11 open (DEC-624) | developer AskUserQuestion | register |

## Decisions Log
- [2026-12-08 23:23] AGREED: DEC-610 RULED (a): the INIT-READ-BEFORE-SET error code is named after the defect (developer, AskUserQuestion).
- [2026-12-08 23:23] AGREED: DEC-606 RULED (a): the checker rejects a Set<T> whose T is not int, bool or string (developer, AskUserQuestion).
- [2026-12-08 23:23] ASSUMED (review): DEC-606's code name is SET-ELEMENT, by analogy with E-MAP-KEY — because the question ruled the check but not its name, and an open name stalled DEC-587 for weeks. Alternatives: SET-ELEMENT-KIND (the defect id), reuse E-MAP-KEY.
- [2026-12-08 23:23] AGREED: Q-0908-3 RULED as DEC-631 (a): one __phorj_dec_cmp bccomp helper for every decimal comparison and List<decimal> sort/min/max on the PHP leg; DEC-604 ruled (a) with it (developer, AskUserQuestion).
- [2026-12-08 23:23] AGREED: Native edge policy RULED as DEC-632 (a): fault where either side rejects, one Phorj fault text; otherwise the PHP helper reproduces the native result (developer, AskUserQuestion).
- [2026-12-09 00:21] ASSUMED (review): INIT-READ-BEFORE-SET 6C round 1: after this escapes, only the lineage's mutable fields count as set (an immutable one is assigned only in its own class's constructor, DEC-524), and a forward nested in a branch keeps what it sets — because the old rule hid a true fault (e1) and the restore rejected a program that runs (n1, prints 2). Alternatives: stop judging after an escape (hides e1), restore after a nested forward (rejects n1). The remaining hole is PENDING DEC-633.
- [2026-12-09 00:21] ASSUMED (review): INIT-READ-BEFORE-SET carve-outs: the check runs only once the program checked clean; it skips abstract classes (never constructed alone; their children are judged) and classes with two constructors (CTOR-OVERLOAD-ACCEPTED, PENDING DEC-634); a hit in another class's initializer is reported at the constructed class's declaration — because each choice keeps the error once, on the class whose construction fails. Alternatives: report at the initializer's own span (repeats it for every subclass).
- [2026-12-09 00:42] ASSUMED (review): INIT-READ-BEFORE-SET 6C rounds 2-3: a statement's escape counts before the forwards inside it (a forward's arguments run first; h1 printed 6 and was rejected), and a hook counts as an escape (a this.<hook> access, an initializer or promotion written through a set hook, DEC-571; hk1/hk2/hk3 printed 3/8/7 and were rejected). Alternatives: count the escape after the forwards (rejects h1); ignore hooks (rejects hk1-hk3).

## Status
