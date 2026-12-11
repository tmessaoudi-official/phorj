# SLICE-STATE (live cursor — updated as work progresses; read FIRST after any compaction)

## ▶ CURRENT CURSOR (2026-09-07) — **scout is the forcing function. Plan: `docs/plans/2026-09-07-scout-forcing-function.plan.md`** — **⚠ ORDER SUPERSEDED 2026-11-13 by DEC-578: defects first (see the first cursor line and § DEFECT QUEUE below); the scout plan stays queued**

> **▶ 2026-12-09 — DEEP REVIEW FILED (plan `docs/plans/2026-12-09-deep-review.plan.md`; cloud branch `claude/festive-fermi-9tkgav`).** Every production source file read (731/731), plus rulings, modern languages, speed, security and parity legs. Its defects are DEFECT QUEUE § E: 38 P0, 69 P1, 119 P2/P3, all grades proposed under the ratified rubric (the default engine is the VM with the JIT, so its wrong output is P0). Rulings of the day: DEC-643 (evaluate places and arguments once, in written order), DEC-644 (the launch post waits for every P0, P1 and JIT defect), DEC-645 (security rows public as id, class, grade and file; triggers with the fix), DEC-646 (the JIT stays the default; its defects come right after the UFCS P0). New PENDING: DEC-647 (`-x ** 2`), DEC-648 (case-only names), DEC-649 (fifteen challenged rulings). **Next:** (UFCS-REPLACEMENT-IS-A-STALE-CLONE CLOSED 2026-12-09, with the cast and imported-function maps; the seven JIT P0 rows and JIT-STRCONST-SLOT-PANIC CLOSED 2026-12-09) the generated-program JIT vs `--no-jit` differential DEC-646 owed LANDED 2026-12-09 (`src/jit/tests/generated/`; it found JIT-FLOAT-ARITH-UNKNOWN-OPERAND, CLOSED the same day; VM-PROPAGATE-SKIPS-FINALLY-USING, VM-CTOR-RETURN-BARE-JUMP and VM-STRUCT-BIND-LAZY CLOSED 2026-12-09 (the last found INIT-READ-VIA-STRUCT-PATTERN, P1, CLOSED the same day; it left STRUCT-PATTERN-UNUSED-BINDING-READ, which waits on DEC-660); then DISASSEMBLE-OVERLOAD-ORDER (P2, Invariant 10), VM-CTY-FOLLOWS-LHS and the security P0 IFLET-GUARD-EXPONENTIAL CLOSED 2026-12-09 (it found WHILE-LET-FORMAT-EXPANDS, P2 proposed); RANDOM-FULL-RANGE-PANIC CLOSED 2026-12-09 (it found RANDOM-PHP-LEG-UNGATED, P2 proposed); DEBUG-DUMP-DROPS-CLOSING-BRACE CLOSED 2026-12-09; PHG-STRIPS-OWN-FLAGS-FROM-PROGRAM-ARGV CLOSED 2026-12-09; COOP-EXIT-LEAKS-SENTINEL and COOP-ONSHUTDOWN-NEVER-RUNS CLOSED 2026-12-09 (they found PER-TASK-STATICS, CLOSED the same day, and SHUTDOWN-HANDLER-EXIT-LEAKS, P0 proposed, CLOSED the same day; it found TREEWALK-FAULT-LINE-AFTER-HANDLERS, P2, CLOSED); SIGNAL-HANDLER-NEVER-INSTALLED-OUTSIDE-SERVE CLOSED 2026-12-09 (DEC-663 PENDING); nine mutants of the 2026-12-09 JIT fixes each make it fail, two only through its coverage floor; it writes no strings, so JIT-STRCONST-SLOT-PANIC is not reached); next, STRUCT-PATTERN-REFUTABLE-FIELD-DISCHARGES CLOSED 2026-12-10; GENERIC-NARROW-ERASED-ARGS-UNCHECKED: the sound part FIXED 2026-12-10, the residual PENDING DEC-667; GENERIC-NARROW-PHP-CHECKED-ARITH CLOSED 2026-12-10; GENERIC-WILDCARD-ALIAS CLOSED 2026-12-10 (DEC-668 RULED 2026-12-10); RETURN-OVERLOAD-OVERRIDE-BYPASSED CLOSED 2026-12-10 (DEC-676); PROCESS-OUTPUT-UNBOUNDED CLOSED 2026-12-10 (the first zipper step, DEC-669); the rest of § E P0 by root cause (the review's scorecard groups them). **Also 2026-12-09:** the port of the developer's first real application (axis 15, W6-1) was ruled DEC-650..657 (plan `docs/plans/2026-12-09-first-real-app-readiness.plan.md`): PROCESS-OUTPUT-UNBOUNDED and SERVE-MAX-BODY-SIZE-INERT joined § C; its feature rows R2..R8 run zipped with the defect queue (DEC-669, one feature step then one defect); DEC-658 (`Process.which`) RULED 2026-12-10 and BUILT the same day as R8's first half (`tests/process_which.rs`, three legs), its two open details PENDING as DEC-681; then the defect step FINALLY-PROPAGATE-EXIT CLOSED 2026-12-10 (DEC-659). Next feature step: R8's `Json.stringifyWith` (DEC-657). New PENDING for the developer, 2026-12-09: DEC-659 (a Result-mode `?` inside `finally`; RULED (a) 2026-12-10, FINALLY-PROPAGATE-EXIT CLOSED the same day); DEC-660 (does a struct-pattern binding the arm never uses read the field; queue entry STRUCT-PATTERN-UNUSED-BINDING-READ); DEC-661 (a constructor reading an inherited field before its forward; queue entry CTOR-READS-PARENT-FIELD-BEFORE-FORWARD); DEC-662 (do the tasks of a concurrent program share its statics; PER-TASK-STATICS built the shared option); DEC-664 (does a generic call's type parameter widen to a later, wider argument; UNIFY-KEEPS-NARROW-BINDING built first-binding-wins with a final re-check, CLOSED 2026-12-10); DEC-665 (may an override add trailing parameters that have defaults, as PHP allows; OVERRIDE-ARITY-UNCHECKED built the refusal of any arity change, CLOSED 2026-12-10, and queued VM-VIRTUAL-CALL-ARITY-UNGUARDED, P1 proposed, CLOSED 2026-12-10); DEC-666 (may a two-parent class resolve a name with `use`/`exclude`/`rename` when the parents' signatures differ, a call through the other parent keeping its own method; OVERRIDE-ARITY-UNCHECKED built the refusal); DEC-663 (two questions: what a signal does between checkpoints, with the second-signal exit and its status 130; and whether a checkpoint keeps a parent's ignore per signal; SIGNAL-HANDLER-NEVER-INSTALLED-OUTSIDE-SERVE built options (a) and (g); queue entries SLEEP-AFTER-SIGNAL-SPINS and INHERITED-IGNORE-DROPS-GRACEFUL-STOP, both P1 proposed, wait on it).

> **▶ 2026-12-08 — LAUNCH REVIEW (plan `docs/plans/2026-12-08-launch-review.plan.md`).** Three independent reviews (external research, language surface, engineering structure) and the developer's questions about Laravel Rust/Go, PHP/Rust interop and the public launch produced sixteen register rows, DEC-615 … DEC-630, fourteen of them PENDING questions (DEC-621 `yield` and DEC-622 captured assignment were withdrawn the same day as duplicates of DEC-479 and DEC-357, found by the commit's completeness review) (entry ceremony, text safety, a launch-hygiene batch, lambdas, variance, enum methods, `yield`, captured assignment, `var`, the stability tier of multiple inheritance, `===`, a PHP-extension backend, PHP inside Phorj (a conflict with VISION), Rust crates, the web layer, and where DEC-562 stage 2 sits in rule 1's order). Nothing was reordered: rule 1 holds until they are ruled. XPKG-STATIC-NAME closed and STATIC-INIT-PACKAGE-SCOPE recorded the same day (the tail of the 2026-12-07 cursor line below); then R9-B-5 BROKEN-PIPE closed (table B) and CAPTURE-WRITE-UNREJECTED entered table A (DEC-357 ruled, unbuilt). The developer then RULED DEC-615 (build DEC-353 + `#[Core.Runtime.Script]` files), DEC-616 (codepoint `substring`, byte `length`) and DEC-617 (the import hint and no register ids in messages run now, ahead of the P0/P1 queue), and asked that every `KNOWN_ISSUES.md` entry be shrunk or treated (triage under `var/claude/known-issues-triage/`). DEC-617 (1), the import hint, closed (`feat: a method missing for want of a Core import names the import`). The developer then RULED DEC-610 (`INIT-READ-BEFORE-SET`), DEC-606 (the checker rejects a non-key `Set` element), Q-0908-3 as DEC-631 (one `__phorj_dec_cmp` helper; DEC-604 with it) and the native edge policy as DEC-632 (fault where either side rejects). DEC-617 (2) closed the same day (`fix: no user-facing text cites a decision-register id`, a source ratchet keeps it so). Then INIT-READ-BEFORE-SET CLOSED (`fix: an initializer reading a field construction has not set yet is a check error`: `E-INIT-READ-BEFORE-SET`, table A 49); its 6C round 1 kept what a forward nested in a branch sets, counted only the `mutable` fields as set after `this` escapes, and recorded CTOR-OVERLOAD-ACCEPTED (PENDING DEC-634) and INIT-READ-AFTER-ESCAPE (PENDING DEC-633) (table A, 51); rounds 2 and 3 counted an escape before the forwards of its statement and a property hook as an escape. The HTTP throughput bench (axis 14) is NEXT (`docs/plans/2026-12-09-http-throughput-bench.plan.md`; DEC-636 runs it before the defect queue resumes; DEC-635 sets axis 14's bar to the best PHP server, Go and Rust tracked). DEC-637 recorded (PENDING: the init-read check judges a read wherever it may run). The bench's first run found SERVE-CLOSE-UNANNOUNCED (P1 proposed: `phg serve` closed a connection without `Connection: close`, so keep-alive clients' requests failed), CLOSED the same day (`fix: phg serve says Connection: close before it closes`). The developer then RULED DEC-638 (the serving model is chosen after the first PC report and a profile), DEC-639 (`mio` admissible as the reactor) and DEC-640 (axis 14's headline: the highest rate held with p99 under 10 ms). The bench slice landed (phorj, Go, FrankenPHP; `scripts/http-bench.sh`); its first run found SERVE-IDLE-KEEPALIVE-STARVATION (P1 proposed, table C: idle keep-alive connections stall every other client for the whole timeout). The developer RULED DEC-641 (an idle kept-alive connection yields its worker to a waiting one), and SERVE-IDLE-KEEPALIVE-STARVATION CLOSED the same day (`fix: an idle keep-alive connection yields its serve worker to a waiting one`), recording SERVE-SLOW-REQUEST-HOLDS-WORKER (P1 proposed, table C; PENDING DEC-642). Its 6C found SERVE-ACCEPT-POLL-LATENCY (every new connection waited up to 100 ms for the accept poll; with as many connections as workers it broke axis 14's bar on its own), CLOSED the same day (`fix: phg serve accepts a new connection at once`), and recorded SERVE-BUSY-CONNECTION-HOLDS-WORKER (P2 proposed, table D: under load a busy connection holds its worker until the 100-request cap, p99 810 ms at 1000 req/s; the first measured input to DEC-638). **Order now:** the bench's cloud work is DONE (2026-12-09: php-fpm + nginx, Swoole, RoadRunner, Rust hyper and the transpiled Phorj app built, every server byte-checked by `check.sh` and by CI job `http-smoke`; the transpiled app refuses `/db`, E-TRANSPILE-DB); its first measured report and the DEC-638 profile are OWED to a PC run (plan step 6), so next is the gap-targeted deep review the developer ordered on 2026-12-09 (the six never-done gaps, plus a proof that what the July-November reviews covered still covers every feature added since; bench plan, Decisions Log), then SET-ELEMENT-KIND, then the families of `docs/plans/2026-12-08-known-issues-shrink.plan.md` by grade alongside the P0/P1 queue; DEC-615/DEC-616 builds are QUEUED as feature rows behind it (rule 1).

> **▶ 2026-12-06 — RESUME POINT (cloud branch `claude/exciting-keller-qz3uq7`, LANDED on the PC 2026-12-07: 35/35 commits matched by patch-id, citations remapped in `docs: cite the master shas of the landed exciting-keller-qz3uq7 commits`, remote deleted).** UNTYPED-DECIMAL-OPERAND CLOSED: a `match` used directly as an operand keeps its `int`/`decimal` operator on the PHP leg (`src/transpile/kinds_arms.rs`, regression `match_value_with_binding_arms_keeps_its_operator`). OWED on landing: the microbench leg (Invariant 11; the transpiler change touches no native leg; the later R9-CJ-4 commit changes the native `Csv.parse`, measured neutral here with `phg benchmark`, see its plan) and the docker image legs. **On landing (2026-12-07):** the full pre-push gate of the citation commit's push, on the landed code tree, ran `cargo nextest` 3867/3867 on the PHP 8.6 oracle, clippy on both feature sets and the release build, and the docker image leg `test-docker` (the one `pc-only` leg) 40/40, so that leg is judged; the microbench leg stayed OWED (php SOURCE MISMATCH, the 8.6 re-baseline is owed) under the OPEN entry since 52bcedc9 in § OWED GATE LEGS; the 8.5 floor is CI's `gate-php85`. The developer announces a PREVIEW on LinkedIn on Wednesday 2026-12-09: before then, re-verify the launch showcase (`examples/showcase/`, README tour) on the fresh binary. **Done 2026-12-07 at the landed tip:** all 7 showcase programs and the README hero print the same bytes on the VM, the tree-walker, PHP 8.6 and PHP 8.5.13; the README's five quoted compile errors reproduce word for word on mutated copies; the live playground says "both backends agree" for all 7. Its one gap: `phg --help` does not list the package verbs (PKG-VERBS-HELP, queued). **Next, in queue order:** GENERIC-OPERAND-CHECKED-ARITH, R9-AE-8, R9-CJ-4. **Correction (2026-12-06, later):** the
`a5c8257b` commit message says its gate ran on "PHP 8.6 oracle + 8.5 floor"; the suite ran on the 8.6 oracle only (the
8.5 floor is CI's `gate-php85`, never pre-push), so the floor verdict for `a5c8257b` is CI's (run on its cloud commit, same tree). GENERIC-OPERAND-CHECKED-ARITH
then CLOSED the same day (`src/transpile/kinds_generic.rs`); its probes added GENERIC-INFERRED-RECEIVER (P1, proposed),
MATCH-ARM-FAULT-LINE and GENERIC-STRUCT-PATTERN-FIELD (P2, proposed). Pushed on the cloud branch (landed as `0af6c510`); CI for `a5c8257b` (run on its cloud commit, same tree) green on
every job, `gate-php85` included. **Later the same day:** probing R9-AE-8 found SORTWITH-PANIC (P0: `List.sortWith`
with a NaN-holding `a <=> b` aborted both native legs), CLOSED in the next commit (`src/native/list_order.rs`, plan
`docs/plans/2026-12-06-list-ordering.plan.md`), plus SORT-ALGORITHM-PARITY (PENDING DEC-603), LIST-DECIMAL-ORDER
(PENDING DEC-604) and GENERIC-INTERFACE-RECEIVER. Its 6C made the sort adaptive (the first version was 5-10x slower than std on sorted or reversed input) and found
CLASS-DECL-ORDER. Then R9-AE-8 CLOSED (zeros equal inside a sort; the folds on PHP's `<=>`). Then CLASS-DECL-ORDER CLOSED, with
OVERLOAD-DISPATCH-ORDER (found and fixed in the same change); VARIANCE-FORWARD-CLASS recorded, PENDING DEC-605. Then GENERIC-INTERFACE-RECEIVER CLOSED, widened to every
interface and trait receiver (INTERFACE-RECEIVER). Then R9-CJ-4 CLOSED (the whole `str_getcsv` line-ending and
whitespace rule). Then GENERIC-INFERRED-RECEIVER CLOSED (the checker writes an inferred class, enum or interface
instance's type onto its `var`), with ARM-JOIN-NARROW (a `match` or literal took its first arm's type) fixed in the same change. Then
VALIDATION-regex-trailing-newline CLOSED (the five `D` flags). Then LIST-CONTAINS-INSTANCES CLOSED (the list searches compare by the element kind), recording DECIMAL-EQ-PRECISION and SET-ELEMENT-KIND (PENDING DEC-606). Then SERVE-REASON-PHRASE CLOSED (`Response.reason` names the whole IANA registry), recording SERVE-STATUS-RANGE (PENDING DEC-607). Then NULL-SAFE-UNKNOWN-MEMBER CLOSED (`x?.name` on a receiver typed `null` compiles on the VM). Then SET-HOOK-DURING-CONSTRUCTION CLOSED (row 4f, DEC-571: construction and `with` write through the runtime class's set hook), recording HOOK-SELF-ACCESS (PENDING DEC-608) and HOOKED-WITH-STR-JIT (table D, perf OWED). Then BARE-NAME-SUBCLASS CLOSED (row 4g, DEC-573: no leg resolves a bare name to a field), recording DEC-609 (PENDING: does a trait body's bare name matching a using class's field stay `E-BARE-FIELD`). Then DECOMPOSED-PARENT-TRAITS's first half CLOSED (a decomposed or multi-parent class keeps its traits in PHP, with one clause builder over parents and traits; a multi-parent class that is a parent is decomposed), recording DEC-611 (PENDING: the visibility of a protected trait static a decomposed parent owns) and TRAIT-STATIC-BY-TRAIT-NAME (PENDING DEC-612); MI-TRANSPILE-COMPOSITION's trait-field row closed with it. Then CTOR-PLAN-SHARED-SCOPE CLOSED (found and fixed the same day, P0: each parent constructor body of a multi-parent class has its own scope on the VM and in PHP), which fixes MI-TRANSPILE-COMPOSITION's diamond constructor and records PARENT-CTOR-INTO-MULTI-PARENT, PARENT-CTOR-RETURN-ESCAPES and MI-CROSS-PACKAGE-TRANSPILE (all P1 proposed). Then PARENT-CTOR-AS-CALL CLOSED four P1s at once (PARENT-CTOR-INTO-MULTI-PARENT, PARENT-CTOR-RETURN-ESCAPES, PARENT-CTOR-SCOPE-LEAK, PARENT-CTOR-PARENT-CALL: a forwarded parent constructor runs each body of the target's plan as its own call), recording PARENT-CTOR-DEFAULT-ARGS (P2 proposed, table D). Then FORWARDER-NEVER-RUNS, PARENT-IN-LAMBDA and MI-CROSS-PACKAGE-TRANSPILE CLOSED, recording XPKG-STATIC-NAME (P1 proposed, table A) and XPKG-TYPE-PATTERN (P2 proposed, table D). Session stopped here 2026-12-07 at the developer's request. Then (2026-12-08, cloud branch `claude/festive-fermi-9tkgav`) XPKG-STATIC-NAME CLOSED (`static_ref`/`const_ref` through `php_type_ref`). Then R9-B-5 BROKEN-PIPE CLOSED (table B): every `phg` command writes its output through `cli::write_stdout`, so a reader that closes stdout early ends the process with status 141 instead of a panic (exit 101); the status is an ASSUMED (review) pick in the launch-review plan. **Next:** the next unblocked table-A row by grade (INIT-READ-BEFORE-SET waits on its E-code name, now PENDING DEC-610).

> **▶ 2026-12-05 — RESUME POINT (cloud branch `ccr-1df32f32-pntke2`, LANDED on the PC 2026-12-06 as `fix: a var local keeps its int or decimal operator on the PHP leg (UNTYPED-DECIMAL-OPERAND, narrowed)` and the docs commit after it; remote deleted).** UNTYPED-DECIMAL-OPERAND NARROWED (plan `docs/plans/2026-12-05-untyped-decimal-operand.plan.md`): a `var` now carries the checker's inferred `int`/`decimal` to the backends, which fixes its two `var` shapes and the `var x = h.v` / `var x = f()?` part of GENERIC-OPERAND-CHECKED-ARITH. Left on the row: a match whose arms all bind used directly as an operand. OWED on landing: the microbench leg (perf of the change unmeasured here, Invariant 11) and the docker image legs. **Next, in queue order:** UNTYPED-DECIMAL-OPERAND's direct-match remainder, GENERIC-OPERAND-CHECKED-ARITH, R9-AE-8, R9-CJ-4.

> **▶ 2026-12-03 — RESUME POINT (cloud branch `claude/eloquent-ritchie-t022j8`, LANDED on the PC 2026-12-04: 21/21 by patch-id, citations remapped in `docs: cite the master shas of the landed cloud commits; record the owed microbench leg`, remote deleted).** Defect burn of the programme step 3 (plan `docs/plans/2026-11-23-php86-floor-and-bridge.plan.md`): R9-CJ-1, R9-K3, R9-K4, R9-K5, R9-AE-12, R9-AE-1, LIFT-MATCH-DEFAULT-ORDER, FLOAT-POW-ZERO-NEGATIVE and UNTYPED-CHECKED-OPERAND FIXED; every commit ran the full gate on PHP 8.6 and 8.5 (host runner). OWED on landing: the microbench leg (the cloud gate printed `mapinsert` unconfirmed on a shared VM, DEC-597/598) and the docker image legs. **Next, in queue order:** the new P1s UNTYPED-DECIMAL-OPERAND and GENERIC-OPERAND-CHECKED-ARITH (both in the transpiler's operand typing), then R9-AE-8 SORT-FLOAT-ZERO-NAN, R9-CJ-4 CSV-TRAILING-CR, and the P2 harness rows HARNESS-FAULT-KIND-NOT-COMPARED and HARNESS-PHP-NOTICES-HIDDEN. The plan's Decisions Log holds this session's ASSUMED (review) entries; the rulings session still owes DEC-587 (name), 589, 590, 601, 602.

> **▶ 2026-11-30 — RESUME POINT (handoff session: docs only, no code changed; `master` was at the commit `docs: the cloud readiness plan cites F1 and F2 by their landed hashes`, pushed, CI and release green).** Pick up in this order. **(1) DONE: the owed gate leg** (DEC-598, § OWED GATE LEGS), cleared by the gate's PASS (commit `docs: the microbench owed leg is cleared by the gate's PASS at 1ef5261d`). **(2) DONE 2026-12-03: step 1b's certification** (the two missing mutants reddened their tests and the 6C `advisor()` ran; it found the lift-side queue entry LIFT-FINALLY-EXIT, proposed P3, whose ruling DEC-600 is PENDING and joins the rulings session in (4); detail: the Fragile section of `docs/plans/2026-11-23-php86-floor-and-bridge.plan.md`). **(3) Step 1c BUILT 2026-12-03 on the cloud branch** (DEC-592: the image, compose and `scripts/dk` on 8.6 with a `dev85` floor image, CI `gate` 8.6 + `gate-php85`, the host resolver reading the Dockerfile, `validate-infra` guarding every minor, every oracle statement); outstanding: CI green on the branch, then on the PC after landing the microbench `--verify` on 8.5 and the 8.6 re-baseline (that plan's Needs input). The forward probe is inert until an official 8.7 image exists. **(4) The rulings session** (step 2 of that plan, which lists its rows: DEC-587's code name, DEC-589, DEC-590, DEC-582, DEC-584 and the P1 entries graded "needs a ruling"), each asked with its failing program (Invariant 15). **(5) The defect burn** with the bridge's defects first and the census ratchet (DEC-593); then the first stable pre-release; then the bridge features. **Open questions:** the text of the cloud proof run's findings F4-F7 and which Fragile items that run proved (`docs/plans/2026-11-23-cloud-readiness-fixes.plan.md`, Needs input); the five benches that lose 14x to 125x have no known cause (the php86 plan, Known issues). **Environment on 2026-11-30:** no `target/` and no toolchain image, so the first `scripts/dk` call rebuilds the image and a release build follows; the box was under heavy load. **How to work:** read `.claude/rules/north-star.md` first, load one `domain-*` pack per step (tooling-release for 1c, language-design for 1b and the rulings, php-bridge for the burn), certify with `advisor()` only (ruling 2026-11-15), and keep one unconventional option beside the conventional one (leads: the php86 plan's Needs research). This line had one pre-write `advisor()` round and no post-write review.

> **▶ 2026-11-23 — PROGRAMME ORDER (DEC-591, plan `docs/plans/2026-11-23-php86-floor-and-bridge.plan.md`).** Ruled by the developer after the day's status report: (0) R9-AE-4 secured — FIXED `cc443044`; (1) the PHP 8.6 floor (DEC-592: 8.6 primary, 8.5 a second gate and the output's compatibility target until the first stable release) — its open rulings first (DEC-588; the PHP86-DEPRECATED-NAMES fix style), then the build; (2) a rulings session; (3) the defect burn below, with the lift and transpile defects pulled forward, plus the census ratchet (DEC-593); (4) the first stable pre-release; (5) the bridge features. DEC-578 stands: bridge features wait for step 4. Step 1's rulings were given the same day: DEC-588 (`trimAscii` follows 8.6), DEC-594 (deprecated names) and DEC-595 (`return` in `finally` is a check error). **Steps 1a (DEC-588 + DEC-594) and 1b (DEC-595 + DEC-596, `E-FINALLY-EXIT`) BUILT; next: step 1c, the floor infrastructure (image, CI, docs, perf rebaseline).** **Interleaved 2026-11-23: the cloud readiness fixes** (plan `docs/plans/2026-11-23-cloud-readiness-fixes.plan.md`): all nine rows DONE and landed (B0-B6, the decisions D1-D6, DEC-597/598/599, and the cloud proof run's F1-F3, landed 2026-11-24); what is still open is in the 2026-11-30 line above.


> **▶ 2026-11-13 — NORTH STAR (DEC-578, DEC-579, DEC-580): DEFECTS FIRST, severity-gated.** The goal, the fifteen axis bars and the session rules are `.claude/rules/north-star.md` (loaded every session); `VISION.md` is imported by CLAUDE.md. No new feature row starts while a P0/P1 defect is open; the list is § DEFECT QUEUE below (**grades RATIFIED 2026-11-17**: plan `docs/plans/2026-11-17-defect-grading.plan.md`; 78 entries, P0 = INIT-READ-BEFORE-SET (ratified and ruled, DEC-587, 2026-11-19), and TRY-UNWRAP-OPERAND and REGEX-DUP-GROUP-NAME (proposed 2026-11-19); P1 proposed TRIM-DEFAULT-SET-PHP86 (DEC-588 PENDING, red `gate-php86`) (LAMBDA-CAPTURE-MATCH-BINDING FIXED 2026-11-19, regression `a_lambda_captures_a_match_arm_binding`; GENERIC-PAYLOAD-OPERAND FIXED 2026-11-19, plan `docs/plans/2026-11-19-generic-payload-operand.plan.md`; IF-CLASS-ARM-TYPE FIXED 2026-11-19, plan `docs/plans/2026-11-19-if-class-arm-type.plan.md`; INIT-CHAIN FIXED 2026-11-18; R9-K2, R9-K1 and HOOK-INHERITANCE FIXED 2026-11-17, plans `docs/plans/2026-11-17-r9-k2-finally.plan.md`, `docs/plans/2026-11-17-r9-k1-match-binding-cty.plan.md` and `docs/plans/2026-11-17-hook-inheritance.plan.md`); DEC-581 RULED reject; ground preparation is complete — the 2026-11-14 line below). A defect awaiting a ruling does not block. **Paused feature rows** (state `deferred` in their own plans, resume point in the Step cell): readiness row 19 (`docs/plans/2026-09-02-php-parity-readiness.plan.md`), big-wave-2 row 7 (`docs/plans/2026-09-05-big-wave-2.plan.md`), scout row 4l (`docs/plans/2026-09-07-scout-forcing-function.plan.md`). The defect row in progress is unchanged: audit-plan row 4c. Not ruled, to raise with the developer: the two interims below ("ungraded = P1", and perf rows waiting like feature rows); release numbering and the fate of DEC-416 after a first stable release (DEC-579).

> **▶ 2026-11-20 (afternoon) — DEFECT QUEUE, AWAY WINDOW.** With both open P0s awaiting rulings (REGEX-DUP-GROUP-NAME =
> DEC-589, INIT-READ-BEFORE-SET's code name = DEC-587), the P1 quick wins ran in order: R9-A-1 (`64dd5a7f`), R9-G-1
> (`dcafba24`), R9-G-2 (`e641c75f`), and PROCESS-ARGS-PHP-SCOPE (`598bd589`, found closing R9-G-2) are FIXED; details
> in the "left the queue" paragraph of § DEFECT QUEUE. New PENDING: DEC-590 (non-UTF-8 process input; the native/PHP
> split is disclosed as KNOWN_ISSUES NONUTF8-PROCESS-INPUT). OWED: no gate runs a `Process`/`Environment` program under
> PHP except `tests/cli_argv.rs`, which is how PROCESS-ARGS-PHP-SCOPE hid. Next: the remaining P1 quick wins
> (R9-AE-4 FIXED 2026-11-23; R9-CJ-1, R9-K3, R9-K4, R9-K5, R9-AE-12, R9-AE-1, LIFT-MATCH-DEFAULT-ORDER, FLOAT-POW-ZERO-NEGATIVE and UNTYPED-CHECKED-OPERAND FIXED 2026-12-03; new PENDING for the rulings session: DEC-601, DEC-602).
>
> **▶ 2026-11-20 — TOOLCHAIN IN DOCKER (plan `docs/plans/2026-11-19-dockerize.plan.md`, developer directive 2026-11-19).** Every gate, git hook and CI gating job now runs in the `docker/Dockerfile` image through `scripts/dk`; the host needs docker (with its compose plugin), bash, git and coreutils. Infrastructure, not a feature row: ruled to run before TRY-UNWRAP-OPERAND, which followed and was FIXED 2026-11-20 (plan `docs/plans/2026-11-20-try-unwrap-operand.plan.md`). DONE: CI 44649680637 on `148a5717` is green in the image except `gate-php86`, red on `trim_default_set` alone (DEC-588, PENDING). Open: the G-8 microbench ratchet has not yet measured in the container (load); the `completeness-reviewer.md` command lines await the developer (agent definition).
>
> **▶ 2026-11-14 — GROUND PREPARATION (plan `docs/plans/2026-11-14-ground-prep.plan.md`).** Ruled by the developer on 2026-11-13 and 2026-11-14 (the audit-remediation plan's Decisions Log): the four global-tool groups run before development resumes — structure, standing guards, shipped-product checks, the hunters sweep — and the expert opinion (the phorj-versus-PHP verdict with its flaws) is written last from their findings. **No `src/` change, no defect row and no feature row is part of it.** Group 1 (structure): the plan's rows 1-3 are DONE on 2026-11-14 — `CLAUDE.md` split into two path-scoped rules files (`.claude/rules/php-oracle.md`, `.claude/rules/gate-mechanics.md`) with an intake rule, and the Claude-config batch, which CLOSED audit-plan row 6. Row 4 is done as well (pushed, CI green, the expertise store rebuilt). Row 3b is done too (`/agent-def --audit` on the three reviewer agents: seven stale facts fixed; `/memory-promote` at project scope: six lessons promoted into the tooling and engine-parity packs). Rows 5 and 6 are done on 2026-11-15 (`/skill-audit` and `/audit` at project scope: nine skill defects fixed, 51 line cites turned into quoted anchors, and a new row 9b to ratify the fifty unratified ASSUMED entries before the verdict), which closes group 1. Row 7 (standing guards) is done on 2026-11-15: `scripts/claude-config-guard.py` blocks in pre-commit and pre-push (rules files, quoted anchors, a line-cite ratchet, derived crate and skill counts), `scripts/php-forward-probe.sh` lints transpiled output on a PHP newer than the oracle, and its first finding is in § DEFECT QUEUE as PHP86-DEPRECATED-NAMES (recorded, not fixed). Row 8 (shipped-product checks) is done on 2026-11-16: the morning's `/phg-qa-sweep` on the release binary, certified (N-4, N-5, N-6 reproduced; two "new" items found already known), and `/cross-check` on `docs/specs/UNIFIED-SPEC.md` with one-way drift against the code (84 documentation findings, proposed P1 five, among them stale "build-pending" banners that outrank correct prose; reports in the gitignored `var/claude/phg-qa-sweep/2026-11-16-0843/` and `var/claude/cross-check/2026-11-16/`). Its findings are in § DEFECT QUEUE as record-only entries QA-N1 … QA-N9 plus the missed PKG-VERBS-HELP (ruled and ratified 2026-11-16). **DEC-581 (RULED 2026-11-17: reject)** — whether the `Cookie` guard widens to the cookie syntax (QA-N9); the developer chose to decide it at the grading pass. Row 9 (the hunters sweep: `/inspect`, `/sleuth`, `/gaps`, `/forge`, `/aggregate-findings` on frozen `a79623e2`) is done on 2026-11-16: its reports stay in the gitignored `var/claude/*/2026-11-16/` and no defect-queue entry was written (record-only, as row 8; the grading pass decides what enters the queue) - one proposed P0 (the VM skips `finally` after a throwing catch body), 22 proposed P1 (two of them Invariant-15 questions), listed in the plan's Needs input. Row 9b is done 2026-11-16: the developer ratified all 51 open ASSUMED entries as recommended (48 ratified, 2 withdrawn as superseded, 1 held: V18, a transpile catch-all whose three-leg probe is owed); verdicts in the gitignored `var/claude/ratify-assumed/2026-11-16/verdicts.md`, follow-ups in the plan's Needs input. Row 10 is done 2026-11-17: the expert opinion is `docs/research/2026-11-17-phorj-vs-php-verdict.md`, a frozen snapshot taken at row 9b's close and an assessment only (it grades nothing, answers no open question and orders no work). Its count against `.claude/rules/north-star.md`: the goal is met on none of the fifteen axes - ten have a checker armed in whole or in part and a bar not met, three have no checker (memory, parity completeness, real application), two have no checker and no ruled bar (startup, web throughput). **Every row of the plan is now done: ground preparation is complete.** What comes next is NOT ruled by this line: the order of work is north-star rule 1 (defects first), the defect-queue grading pass was then run as its own task on 2026-11-17 and ratified (the 2026-11-13 line above), and the developer's open items are the plan's Needs input (row 9's proposed grades, K6, AE-14, V50, DEC-581). The defect cursor is unchanged and waits: audit-plan row 4c.
>
> **▶ 2026-11-07 — CLOUD-READY (`/cloud-ready --apply`, DEC-577; plan `docs/plans/2026-10-26-cloud-kit.plan.md` rows 7-13).** A claude.ai cloud session now gets phorj's gates: CI runs on `ccr-*`, `claude/**` and `cloud/**`; the two publish jobs run in the GitHub environment `release`; `.claude/cloud-setup.sh` (run as root by the developer's global kit `claude-code-setup`) installs gpg and PyYAML when absent, PHP 8.5 + bcmath from packages.sury.org (fingerprint-pinned key), cargo-nextest (sha256-pinned) and `core.hooksPath scripts/git-hooks`. `tools/cloud-kit/` (DEC-570) is RETIRED and removed. DONE: the `release` environment (branch master, tag v*) and the v* tag ruleset exist (row 11, read back with `gh api`); pushed, CI and release green, the first `publish-dev` deployed from master into `release`. 6C closed (row 12): panel rounds 1-3 found 15, 12 and 4, all fixed, round 4 (advisor) clean; `master-signed` now also restricts updates to a repository admin. NEXT: one cloud proof session by the developer (row 13). Row 4c stays the language cursor.
>
> **▶ 2026-10-27 — ROW 4c: ALL FIVE ITEMS BUILT; CLOSE PANEL ROUNDS 1 AND 2 FIXED (`a8a874f7`, `216af26c`, CI #682 green under PHP 8.5); ROUND 2 ON FROZEN `216af26c` FOUND 2 MORE — KNOWN_ISSUES DECOMPOSED-PARENT-TRAITS (a multi-parent parent's own `use T` is dropped in PHP; its trait statics' visibility) — the row stays `doing` for close round 3 (cloud branch; LANDED on `master` in `b8f383ba` 2026-10-29 — hashes cited here are the cloud branch's, resolve them with `docs/research/2026-10-29-ccr-resign-map.md`).** `d2ed39a3` item 4 (`ast/field_inits.rs`: a class's initializers = its traits' then its own, owned by the class whose constructor plan runs, every parent's for a multi-parent class; PHP: no trait init-only `__construct`, a trait-constructor user with more initializers emits its constructor from the plan, `emit_synth_construct` in native order). Close panel round 1 on frozen `d2ed39a3`: correctness 8 findings (one P0 the row introduced — a diamond's static owner in BFS order vs the checker's depth-first typing), safety 6, completeness 10. The developer ruled DEC-574 (a) (a multi-parent parent's static is its one slot; PHP emits it public) and DEC-575 (a) (every class's field initializers run down the chain — queued as row 4h). The round-1 fix commit lands the P0 (`ast::class_lookup_order`, also used by the LSP), traits-first computed statics, scoped restricted-static inits, DEC-574's public emission, the multi-parent example and the doc surfaces; the pre-existing shapes are KNOWN_ISSUES INIT-CHAIN (row 4h), STATIC-REDECL-TYPE (row 4i), DIAMOND-EXPONENTIAL (row 9). Lift, LSP-beyond-statics and both editors are unchanged by design (no syntax; `phg lift` refuses a trait and lifts `B::$s` to `B::s`), and perf vs PHP is OWED from the PC. NEXT: the round-2 re-check, row 4c → `done`, then rows 4e–4i, then row 5.
>
> **▶ 2026-10-26 (end of day) — ROW 4c IN PROGRESS: items 3, 2, 5, 1 BUILT; item 4 then built in `d2ed39a3` (cloud branch; LANDED on `master` in `b8f383ba` 2026-10-29 — hashes cited here are the cloud branch's, resolve them with `docs/research/2026-10-29-ccr-resign-map.md`).** `602a581c` item 3 (a decomposed parent's static method is `static` in its PHP interface); `3feafab6` item 2 (`ast::static_field_owners`: an inherited static is the owner's one slot on all three legs); `7e0dd068` item 5 (found 2026-10-26: a subclass of a trait-using class inherits the trait's members in the checker, the LSP lists trait statics, named args reach a trait ctor); `5ebfd0ad` item 1 (`ast::static_runtime_inits`: a trait's computed static runs once per user, in one shared order; the checker type-checks it). CI #677 green through item 2. **Item 4 — where to resume, root cause [Verified 2026-10-26 by `phg disassemble`]:** the field SLOT exists (`class_field_layout` gathers trait fields), the INITIALIZER is missing — `ast::field_initializers(U)` returns U's own declared initializers only, never its traits', so `U::new` is a bare `MakeInstance`; the multi-parent half is the same function stopping at the first parent with initializers (`A`), skipping `B`'s. Design to take to 3C: (a) natively, a class's initializers = its own + its traits' (layout order), and for a no-own-ctor multi-parent class every parent's in `extends` order (mirroring `ctor_plan`'s S6c.2b every-parent rule); (b) the PHP leg must follow — today trait initializers live in the trait's synthesized init-only `__construct` (`transpile/classes.rs` ~418), which PHP drops when the user has its own ctor, synthesizes one for its own initializers, or uses two such traits (fatal collision); move them into the user's ctor prelude (`own_field_initializers` callers: `transpile/classes.rs` 333/418, `checker/inline_parent_ctor.rs` 70/208, `ast/class_layout.rs` 370) and drop the init-only trait `__construct`; (c) a trait WITH a real ctor plus a user's own initializers is a pre-existing PHP-only edge to probe. A side-effect-ordering choice between own and trait initializers is ASSUMED (layout order); only a multi-parent side-effect-visible shape could need a PENDING question. Probes: `tests/differential.rs` STATIC-COMPOSITION-PARITY item-4 shapes in KNOWN_ISSUES. Then the row-4c close panel (three lenses, frozen commit), then rows 4e–4g, then row 5.
>
> **▶ 2026-10-26 — ROW 4b DONE (`12fe3107`, cloud branch; LANDED on `master` in `b8f383ba` 2026-10-29 — hashes cited here are the cloud branch's, resolve them with `docs/research/2026-10-29-ccr-resign-map.md`).** The close panel ran five rounds; round 5 (the cap) found the correctness lens CLEAN and two completeness items, which the developer ruled to fix and close without a round 6 (`12fe3107` pins the untyped `?.value` on its other two lowerings and mirrors DEC-571..573 in MASTER-PLAN §0.10). Steps 5 and 5b made the unboxed JIT lower the runtime-class ops per site, closing the ~57×/~80×/~38× default-engine cliffs the first cut introduced (KNOWN_ISSUES VM-WITH-STATIC-CLASS). Commits: `d15a7808` transpile parenthesizes a `with` receiver; `52c62302` + `2c377b52` VM `with` and property hooks follow the runtime class (`CloneInstance`, `GetFieldOrHook`, `SetFieldOrHook`, a per-site hook cache); `04c66747` pins `size_of::<Op>()`; `3b61324c` a trait's bare name is a field read when a using class stores it; `d9cfe8e1` the close panel's round-1 fixes (compile-time hook dispatch only on an EXACT class, the gate narrowed to the receiver's subtree, a backed enum's `.value` P0, a trait body's `this`); `52d78f86` + `0cc92794` docs follow-ups; `f6a749f4` round 2; `dfb5ccc4` step 5 (JIT read/write lowering); `6b8c135d` step 5b (JIT clone lowering); `3759abd9` clone proofs; `2e35ff2c` round 3 (an untyped `.value` with no `value` member anywhere lowers to `EnumValue`, the trait hint no longer advises a field that faults, the take-scan proof, the rulings recorded); `cc82b710` round 4 (the VM's `GetField` reads a backed enum's `value` once some class names a `value` field or method, the member-read lowering moved to `compiler/expr/member.rs`, NULL-SAFE-UNKNOWN-MEMBER recorded for row 9, status docs). Lift, LSP and both editors are unchanged by design: row 4b adds no syntax and no stdlib surface, only backend dispatch and diagnostics text, and `phg check` ≡ LSP holds through the shared checker. DEC-571/572/573 RULED (a) by the developer 2026-10-26, queued as rows 4f/4e/4g. OWED from the PC: the bench/micro entries for the supertype read/write and non-exact `with` shapes. PHP leg = CI only (no PHP 8.5 in the cloud box).
>
> **▶ 2026-10-25 — CLOUD SESSIONS RESUME (DEC-569).** Cloud work commits and pushes only to the session's own branch, never `master`. Commits use the developer's identity, unsigned, with no trailers (CLAUDE.md § Git autonomy). A cloud box has no PHP 8.5 oracle unless the environment's setup script installs one (since DEC-577, 2026-11-07: `.claude/cloud-setup.sh` does), so say which gate legs ran. `ci.yml` now also runs on `ccr-*` pushes (default features only, so not the full pre-push gate). Developer ruling: both the setup script and the CI trigger. What the repo assumes from the PC, and how to restore it: `docs/research/2026-10-25-cloud-takeover-audit.md`. Code cursor: row 4c's close-panel round 2 (entry above) of `docs/plans/2026-10-08-audit-remediation.plan.md`, rows 4e–4i (the DEC-571/572/573/575 rulings and STATIC-REDECL-TYPE), then row 5. **Cloud kit (DEC-570): RETIRED 2026-11-07 by DEC-577** (entry at the top): `tools/cloud-kit/` is removed; the developer's global kit `claude-code-setup` installs the framework and memories; plan `docs/plans/2026-10-26-cloud-kit.plan.md`.

> **▶ 2026-10-08 (later) — P0 FIX SLICE DONE (rows 1–4 of `docs/plans/2026-10-08-audit-remediation.plan.md`).** Row 1 `2a20ee85` Response header guard; row 2 `5794d297` Json depth 511/512 like `json_decode`; row 3 `395b52ef` + `af389c5b` cross-stub trust and `phg install` reproducing `phorj.lock`; row 4 `691f191b` the last six catch-all walks (CD-32: `(new Box(4), 2)` no longer panics, `E-FIELD-INIT-FORWARD-REF` reaches through `new`/named args/tuples). Slice-close panel round 1 on `0ee1cc14` found 12 items (1 correctness, 3 safety, 8 completeness); the fixes land as one commit (`fix: the P0 slice's close panel …`), with the three header shapes outside DEC-363 recorded PENDING as DEC-568. Round 2 on `f7ab18d2` (`fix: the P0 slice's close panel …`) found 12 more: two regressions in those fixes (a class `??` RHS retyped the receiver; `this.n` hidden behind a binder), the LSP/DAP JSON stack overflow, missing examples and doc leftovers. All fixed in the next commit (`fix: panel round 2 …`), except two OLDER parity defects queued as plan row 4b (VM `with`/hooks use the static class; `clone(…)->m()` in PHP). Round 3 on `8b58721a` found no defect in those fixes; its coverage and doc gaps landed in `da473111` (`docs+test: panel round 3 …`): the scalar `??` test, the corrected cause and five shapes of VM-WITH-STATIC-CLASS (row 4b widened), and DEEP-INPUT-CRASHES folded into row 5. Round 4 on `da473111` raised doc and example items plus two code defects in the batch (a function named like a later field read as a forward reference; a failed spill write blocking the worker's later spills), all fixed in the next commit (`fix: panel round 4 …`). Round 5 on `5bc170c4` (the cap) found one P0: removing the bare-name check exposed that the checker typed a bare VALUE name as a function before a field, while the interpreter and the VM read the field, so `apply(k)` beside a field `k` and a function `k` split the legs. Developer ruling at the cap: fix the root cause — the checker now resolves an instance field first (`E-BARE-FIELD`), as the backends do — plus the doc leftovers, the spill-handle leak disclosed and queued with row 5, then one targeted re-check and the push. That re-check found that in a static method or static initializer only the tree-walker ran the function: the VM and PHP read the field. The backends are fixed to match the oracle (ASSUMED in the plan's Decisions Log), and the trait-method case is TRAIT-BARE-NAME, queued with row 4b. The correctness pass on that fix (`8d1eed02`) was clean for the commit. It found four older static/composition parity defects, disclosed as KNOWN_ISSUES STATIC-COMPOSITION-PARITY and queued as plan row 4c. NEXT: the push, row 4b, row 4c, then row 5.
>
> **▶ 2026-10-08 — FULL AUDIT RULED; cursor moves to `docs/plans/2026-10-08-audit-remediation.plan.md`.** The 2026-10-07 read-only audit (6 lenses, 31 items; report `var/claude/review-2026-10-07/`) was ruled in four rounds. NOW: the P0 fix slice, test-first — row 1 `Response.serialize()` header guard (the public `Response` constructor bypasses DEC-363's CRLF guard; an empty header list emits a malformed head) → row 2 native `Json.parse` depth 512 → row 3 `phg build --target` / package-manager trust → row 4 the catch-all walkers (`var (a, b) = (new Box(4), 2);` panics all three legs) + ratchet. Language rulings DEC-563..566 queued; DEC-567 holds six PENDING questions (Invariant 15). The scout queue (row 4l-b8b, then 4l-b3…4l-c) resumes after the slice.
>
> **▶ 2026-10-06 — audit fixes (sonnet-window audit, lens D).** F1: `(a ?? b) == c` with a nullable default gave the opposite answer on the PHP leg (a DEC-557 round-5 regression). Fixed in `523f2ca2`: `a ?? b` stays optional unless its default is provably non-null. F7: `\h`/`\H` are now refused on both regex constructors (`c495ecb6`, row 4l-b8 done; O-B `\u`/`\U` split to row 4l-b8b, todo). F5: dependency-refresh row 6 closed on ed1501a5, with a dated note that 655282f1's "three-leg" certification was two legs. Cursor otherwise unchanged.
>
> **▶ 2026-10-02 — DEC-557 BUILT: string `==`/`!=` no longer transpiles to PHP's loose `==`** (parity review 2026-10-01, finding E-01). `===` for string operands, `__phorj_eq` for unknown kinds/containers, strings win inside an erased generic BODY (decimal there is scale-sensitive on the PHP leg — KNOWN_ISSUES `STRING-EQ-DECIMAL-ERASED`). `__phorj_eq` is UNBENCHMARKED — **perf OWED** (Invariant 18, never reported as passed). PUSHED `92e0d153` after panel round 6 (not clean — residuals disclosed by developer ruling; open rulings (c)/(d) in register DEC-557, structural fix = MASTER-PLAN row `T-EQ-1`). Also from the same review and PUSHED: the PHP 8.6 name reserves + explicit `trim` list (`5605e012`, `tests/php_86_compat.rs`) and the `match` diagnostic naming `default` not `_` (B-F2). DEC-558–561 (leading-zero literal, empty-needle `replace`, fault-parity `%`/`List.product`/`substring`, bcrypt fault) ruled and BUILT. Next from the same review: scout row 4l-b9 (lifter half), the lifter's invalid `implements Countable/…` (C1/C2), the PENDING design questions in `var/claude/review-2026-10-01/MASTER-REVIEW.md`.
>
> **▶ 2026-09-29 — DEPENDENCY REFRESH runs AHEAD of row 4l-b3 (developer directive, resume chooser). Plan: `docs/plans/2026-09-29-dependency-refresh.plan.md`.**
> Rust 1.98.1 was already the latest stable; landed as `26dfd3f5` (lock refresh: 47 version changes and one removal, `mysql` 28.0.3 and
> `webpki-roots` 1.0.9 floors, VS Code client ^10.1.2) and `655282f1` (`cranelift` ×3 0.136.1, no source change).
> Edition 2024 stays its own slice (row 11 of the 2026-09-13 plan). Next after the gated push: row 4l-b3 (BUILT 2026-10-01, `53230c0f`) → rows 4l-b4 (`preg_match` + `PREG_OFFSET_CAPTURE`) and 4l-b5 (`PREG_SET_ORDER`), then 4l-c.
> STATE at 2026-09-29: 8 commits unpushed above `9944993b` (the two above, `49e5f16f`, `4b0333b4`, round-1 fix `2b2cd4ea`, and the playground PHP-pane fix `4bc26130` + `e41d0ea4` — php-wasm's `run()` prefixed `?>`, so every example died on `strict_types`), plus the panel round-2 fix commit — ALL PUSHED by 2026-09-30 (`origin/master` at `a3beb1c8`); row 4l-b3 is the next unpushed work (`53230c0f`, `1234b4f4`).
>
> **▶ 2026-09-13 — DEPENDENCY UPGRADE runs AHEAD of L4b (DEC-521). Plan: `docs/plans/2026-09-13-dependency-upgrade.plan.md`.**
> Rust 1.98.1 + lockfile + `argon2` 0.6 + `fancy-regex` 0.19.2 + CI wasm-pack + VS Code client +
> playground CodeMirror land first; then `cranelift` 0.135 in its own commit; then the L4b commit
> (row 5c of the scout plan, built and uncommitted since 2026-09-10); one full gate, one push. The
> edition-2024 migration is QUEUED behind that as its own slice (row 11 of the upgrade plan).
>
> **CI went red on the push → DEC-522 (ruled 17:50):** PCRE2 10.43 made `{,n}` and spaced `{n,m}` quantifiers,
> CI's ubuntu-24.04 ships 10.42, so the `x{,2}y` pin could not hold on both hosts. Those forms are now refused on
> both constructors on every leg (row 12 of the upgrade plan); `{,}` stays literal.
>
> **L4b lands HALF-BUILT (DEC-515, scout row 5c):** binder reads + return-position keyed literals. The `@var`-local
> half is row 5d. **L3 is now blocked on rows 5e–5j** (re-scoped 2026-09-13 23:15): the "no same-package import"
> cause is REFUTED (same-package types resolve through the entry flat-merge). `usort`/`array_map` (5f) is BUILT
> (statement-only `usort`, one-array `array_map`). Remaining: PHP `/` (5g, DEC-523 RULED: float division), UFCS on a free function outside `package Main`
> (5h, root cause verified by reading: `try_ufcs` looks up the bare name against mangled `funcs` keys), a checked file loading its whole package (5e, DEC-525 RULED), the ctor-once
> rule for immutable fields (5j, DEC-524 RULED, size L), and DEC-509's lowered enum methods vs
> `E-FILE-MIXED-PUBLIC` (5i, DEC-526 RULED 2026-09-14: a sibling `<Enum>Functions.phg`). No ruling is pending.
> **DONE (2026-09-14): row 5h0** (`5388b645`) — the interpolation span collision found at 5h's 3C
> (KNOWN_ISSUES §interpolation-spans), fixed first because DEC-527's file-window check is unsound without it.
> **DONE (2026-09-14): row 5h** (`440c43b1`; full all-features gate green, 3239 passed) — `try_ufcs` looks up the current package's mangled
> key and emits the mangled callee; a `private` function carries its file's span window (`private_window`,
> stamped by the loader) and a method-position call outside it is `E-VIS-PRIVATE`; the cross-package half
> stays loud (L7). Red first also exposed a silent half — a library's `s.shout()` ran `Main`'s `shout`.
> **DONE (2026-09-14): row 5h1** (`b8628e73`; full all-features gate green, 3245 run) — the loader resolves a template
> tag like a bare identifier (`resolve_value_name`), so a library's tag reaches its own package's function or type,
> never `Main`'s same-named one. Found at its 6C, pre-existing and open: a library's bare call or tag still reaches
> `Main`'s function when the library has none (KNOWN_ISSUES §library-reaches-main).
> **DONE (2026-09-23): row 5i** (`f1a47d09`; full all-features gate green, 3251 run) — a directory lift writes an
> enum's lowered methods to a sibling `<Enum>Functions.phg` in the same package (DEC-526), each file with only the
> imports its own items use. `package Main`, the entry file and single-file `phg lift` keep one file. A caller in
> another package still fails loudly (KNOWN_ISSUES §lift-enum-cross-package, with L7).
> **DONE (2026-09-24): row 5g0** (`83a3bbe1`, DEC-528) — an identity cast as an arithmetic operand compiles on the VM.
> **DONE (2026-09-24): row 5g** (DEC-523 built as DEC-529) — PHP `/` and `/=` lift to float division; every operand is
> made float, and a float variable's redundant cast is a `W-REDUNDANT-CAST` warning. Microbench G-8 verdict for
> `83a3bbe1` is still OWED (the pre-push ratchet skipped on box load).
> **DONE (2026-09-24): row 5f0** (DEC-530) — a faulting program keeps its earlier stdout on both backends and on
> `run`, `-e`/stdin and built binaries (not `phg debug`); the fault-parity gate compares it. Also fixed: the VM's shutdown handlers resumed an ended program.
> **DONE (2026-09-24): row 5e** (DEC-525) — `phg check <file>` (and the editor) loads the file's whole package
> under `src/`. On scout it now reaches the real walls: a method named `match` (unparseable draft, NEW) and
> `Scout.Core.Text` missing (Q-0908-1).
> **DONE (2026-09-24): row 5k** (DEC-531) — a reserved word names a MEMBER (method, field, promoted param, after
> `.`/`?.`/`::`, `with` field, named argument); the lifter renames reserved-word locals to `<word>Value` (amended
> from `_`: `E-NAME-CASE`). On scout `Rent/Core` now stops only at `Scout.Core.Text` (Q-0908-1).
> **DONE (2026-09-24): row 5l** (DEC-532, Q-0908-1) — `throw e` is a `never`-typed expression right of `??`, in an
> `if`-expression arm, a `match` arm or a lambda body (`E-THROW-POSITION` elsewhere); all legs, lifter, LSP, editors.
> Measured on scout: 73/151 unchanged, no refusal names `throw`; `Core/Text.php` now stops at PHP 8.3 typed class
> constants (`private const array X = [...]`, unannotated) and `Job/JobStore.php` at `mixed` — L3 still blocked, on
> Text.php's new wall. Found: KNOWN_ISSUES §PERF-COALESCE-OPTIONAL-JIT (`??` on an optional never JITs, ~40× LOSS).
> **DONE (2026-09-25): parity recompute** — M-gap-matrix §4.22: PHP-parity ≈71% · floor ≈59% · Vision ≈73% (SYN-078 P→CE; FN ±0).
> **DONE:** row 5m — DEC-533 collection constants BUILT (`00b6db96`); scout 82/153 lift; `Core/Text.php` now stops at map union `self::A + self::B` (Text.php:137, unruled). Found: KNOWN_ISSUES §PERF-COLLECTION-CONST-JIT, §LSP-CLASS-QUALIFIED-MEMBERS, §LIFT-UNICODE-ESCAPE.
> **DONE (2026-09-25): row 5n** (`bce545ba`) — PHP string escapes decode exactly as PHP decodes them, one decoder for both lexer paths; the audit found the class wider than `\u{…}` (single-quoted `'\n'`, `"\'"`, `\x`/octal, the interpolation path's `\{`). Scout 82/155; `Core/Whitespace.php` now refused by name (a Windows-1252 byte `trim` mask it would have mistranslated); `Core/Text.php` lifts with real `APOSTROPHES` and its draft fails `phg check` at the map `+` (42:53).
> **DONE (2026-09-25): row 5p** (`4c92693b`) — `Map.merge` transpiles to `array_replace` (int keys kept). **Row 5q** (`b8aa33e7`) — DEC-534 `Map.union`; Text.php's draft is past the map `+`, next walls = unmapped builtins.
> **DONE (2026-09-25): row 5o** (`11818dbd`) — LSP hover/definition/completion on `Class.member` (constants, statics, static methods, inherited too); `src/lsp/class_member.rs`. Not covered: `K::` completion, cross-file classes.
> **DONE (2026-09-25): row 5j** (`97b381a3`) — DEC-524 constructor-once fields + E-FIELD-READ-BEFORE-INIT; scout TenureSignal shape checks.
> **DONE (2026-09-25): row 5r** (`1d52af0e`) — DEC-535 narrowing through `&&`/`||`/if-expressions (checker + VM compiler in lockstep); fixed a pre-existing VM-only else-block compile error.
> **DONE (2026-09-25): row 5d** (`1bb0ec8f`, 6C follow-up `0bd7b181`) — DEC-515's `@var`-local half: declared keyed-shape locals keep their type, reads become fields, keyed literals written to them become tuples; fixed `doc_tag`'s prefix name match. Scout: only `Dedup.php` reachable (Q-0925-2 tuple field write).
> **DONE (2026-09-25): row 5t** (`fb6cd7c2`) — DEC-537: a direct assignment in a narrowed block checks against the declared type and the narrowing follows the value (checker + VM `stmt_narrowed`); nested assignments keep the narrowed check (scope ruling 20:01).
> **DONE (2026-09-25): row 5s** (`c0d36852`) — DEC-536: `kept[0].tags = …` / `t.bp += 1` through a `mutable` local place; lowers to the positional index chain every backend has. Class-field/call bases stay refused.
> **DONE (2026-09-26): row 5u** (`d57b413e`) — DEC-538: PHP spread over lists lifts to `List.concat`/`List.flatten` (`array_values` → `Map.values`, `array_unshift` → concat); map spreads and call-site unpacking refused by name. Scout 83/155.
> **DONE (2026-09-26): row 5v** (`1c703dd6`) — `foreach ($xs as [$a, $b])` lifts to `for ((a, b) in xs)`; skipped slot / keyed / nested refused by name. Scout 88/155.
> **DONE (2026-09-26): row 5w** (`982d0c67`) — DEC-539: a PHP static local is refused by name with its two rewrites; static properties and `static fn` untouched.
> **DONE (2026-09-26): L3a** — wall census of the 11-file classifier cluster: 13 bypasses to a full lift (0 refused), then 224 distinct check errors classified; plan rows 4a–4k + Q-0926-1…5.
> **DONE (2026-09-26): row 4b** — a ternary/`match` in a `.` chain lifted into an unescaped interpolation hole; the lift printer now shares `phg format`'s `escape_interp`. Scout lex-failing drafts 6 → 0 of 91.
> **DONE (2026-09-26): row 4c** — a docblock refusal names the declaration it documents (was: the next member's token and line).
> **DONE (2026-09-26): row 4d** — `match (true)` lifts to an if-chain (`default` anywhere is the fallback; none → named refusal).
> **NEXT (impact-first order, ruled 2026-09-27 17:12 — `docs/plans/2026-09-27-twes-in-forcing-function.plan.md`):** scout **4l-b4** (`preg_match` + `PREG_OFFSET_CAPTURE` onto `startOf`), **4l-b5** (`PREG_SET_ORDER`), **4l-c**; row **4l-b3** BUILT 2026-10-01 (`53230c0f`: `preg_match_all` columns onto a hoisted `Regex.all`); row **4l-b2** BUILT 2026-09-27 (3-arg `preg_match` onto a hoisted `Regex.first`), row **4l-b1** BUILT 2026-09-27 (`a0bf07f0`: the typed `Regex.first` / `Regex.all` + `RegexMatch.at` / `start` / `startOf` API, byte offsets) and **4l-c** (replace/split, and the `=== false` idiom per DEC-555: dead branch dropped for a linear pattern, refused for a backtracking one); row **4l-a** BUILT 2026-09-27 (the 2-arg `preg_match` existence test onto `Core.Regex`; twes-in 8/8 sites in lifting files); then twes **T3** (DEC-439 vendor stubs, DEC-551's bridge); then scout 4p2, 4p3 + 4h2, 4r, 4m, 4o2, 4f2 batched; then twes T4–T7 (T6 = DEC-552 member/parameter attributes, T7 = DEC-335 `Any` + `Object` via DEC-553). twes rows T1 + T2 BUILT 2026-09-27 (`1ccb0f1a`: a statement ternary lifts to an `if` statement; a hyphenated docblock pseudo-type is refused by name). twes-in census baseline 2026-09-27: 484/1037 files lift, 10/114 packages check (91 failures loader-masked by vendor imports). Row 5aa BUILT 2026-09-27 (`7463358b`: `tests/pm.rs` git helper scrubs inherited `GIT_*`). Row 4p4 BUILT 2026-09-27 (`412484d2`, DEC-550: a binder over `$this->m()`/`self::m()`/a same-file function reads the declared `@return`; census 151 → 147). Row 4n BUILT 2026-09-27 (`00cb43a9`: `String.trimAscii`; census 156 → 151). Row 4q BUILT 2026-09-27 (`ce46eeb9`: a reassigned parameter becomes a mutable local copy). Row 4p BUILT 2026-09-27 (`253656b1`: property binders + returned builders + a constructor shape-map leak; census 169 → 161). Row 4o BUILT 2026-09-27 (`2b71716f`: `&$param` and `false` unions refused by name). Earlier: rows 4l–4o, then 4p and 4r from the second census (row 4k DONE 2026-09-27: 169 errors, re-classified in the row), 4h2 (a `[]` argument / `$this->prop === []`) and 4f2. Row 4j3 BUILT 2026-09-27 (`$e->getMessage()` → `e.message`; census 170 → 169). Row 4j2 BUILT 2026-09-27 (DEC-547 declared + propagated `throws`; census 181 → 170), with two P0s found on the way and fixed first: row 4j0 (a declaration's `throws` type was never resolved by the loader) and row 4j1 (`phg format` turned `(f()?).m()` into safe navigation; a throws-mode `?` as a UFCS receiver reached the backends unerased). Row 4j BUILT 2026-09-27 (exception base classes; census 186 → 181). Row 4i BUILT 2026-09-27 (reordered builtins + `%s`-only `sprintf`; census 213 → 186 type errors, 11/11 lift). Row 4h BUILT 2026-09-27 (census 15 → 11 empty-literal errors; the rest are unannotated locals, loud by design), with P0 row 4h0 found by its round-trip and fixed first (`!xs.isEmpty()` transpiled to an always-false PHP expression). Earlier cursor text, kept for its notes: 4i–4o and 4f2 (a builtin's `strlen(...)` → typed lambda; consult `lifter/arity_fns.rs::handles()` and reuse `checker::rewrite_pipe::materialize::ty_to_ast_type`). Rows 4e, 4f, 4g BUILT 2026-09-26/27. Earlier text: the mechanical rows 4f–4o (Q-0926-1…5 + Q-0924-1 RULED 17:01 as DEC-540…545); the four-leg harness is row 4's last step. Row 4e (callable signatures) BUILT 2026-09-26, with two P0s found at its 3C and fixed first: row 5x (VM panic — `CallValue` stack height) and row 5y (`phg format` changed an optional function/intersection type). The OWED G-8 verdicts stand — it has skipped for load on four consecutive pushes. The load is EXTERNAL — 16 with no build of ours running, held by other `php`/`node` processes on the box [Verified 2026-09-26 22:35 with `uptime` + `ps`] — so it is owed until the box is idle, and must then be run by hand.
> covers scout's 21 `array_map` sites: a string callable (`array_map('strval', $xs)`) matches the one-array arm
> and lifts to `xs.map("strval")` — expected loud at `phg check`, not yet run [Inferred].


> **▶ 2026-09-09 RULE-COMPLIANCE REVIEW — four rulings, DEC-516…519. Read these before picking up L4c.**
> A full read of every rule surface (global framework, the 19 delivery invariants, `docs/INVARIANTS.md`,
> the memory standing rules) against the live repo produced four developer rulings. None changes the
> lane order; two add work ahead of it.
>
> - **DEC-516 — the G-8 baseline is RE-EMITTED on docker.** `bench/micro-baseline.json._baseline_php`
>   names `/stack/tools/phpbrew/php/php-8.5.8/bin/php`, which **does not exist on this box**
>   [Verified 2026-09-09], and `--emit` rewrites all 53 rows in one run — so the entire scorecard rests
>   on one missing binary. Worse, the gate's fallback chain accepts the surviving oracle
>   `PHP 8.5.9 (cli) (ZTS DEBUG GCOV)` because it JITs, and that is the exact build DEC-507 calls
>   invalid for a perf claim. Re-emit on dockerised `php:8.5-cli`+JIT, core-pinned, on a quiet box, and
>   add a `PHP_DEBUG` REFUSAL to the resolution chain. Supersedes DEC-423.1's local-php baseline.
>   `scripts/microbench.sh:13` also still says docker is absent — docker 29.8.0 is installed.
>   **BUILT 2026-09-09, and the finding SHARPENED in the building.** The debug-fallback half is
>   LATENT — its banner appears 0 times in the push logs, so no recorded run used that oracle. The half
>   that was LIVE on every push: docker-measured runs compared against a phpbrew-recorded baseline,
>   the cross-source mix DEC-423.1 itself called non-interchangeable. The gate now REFUSES that
>   comparison (a disclosed scope extension — the re-emit fixes the instance, the check fixes the
>   class), DEBUG refuses while ZTS warns, and the baseline records the build banner + image digest.
>   **EMIT RESULT** (quiet box, load 0.63, core 7 at 96.99% idle, K=3): 56 features, 10 OWED,
>   `_baseline_php = docker php:8.5-cli` @ `PHP 8.5.10 (NTS)` / `sha256:9ebdf4c2…`. 0 WIN→loss.
>   4 loss→WIN — `mapget` 0.953→1.165, `mapinsert` 0.851→1.139, `floatloop` 0.776→1.013,
>   `dbwork` 0.832→1.004 — **none of which is a phorj fix**: they moved because the comparator was
>   corrected, and must not be cited as wins. 3 rows entered `_owed`: `namedtuplefield` 0.027,
>   `nestedlist` 0.030, `spaceshipsort` 0.487.
>   **6C found the `--emit` refusal had shipped UNEXECUTED** — cases 10-15 never pass `--emit`
>   and the real emit used the `MICROBENCH_GATE_JSON` seam, which bypasses php resolution; case 16
>   now drives it and asserts the baseline is byte-identical afterwards (7 new cases, 18 green,
>   sabotage-verified). The committed `bench/micro-baseline.json` had kept the OLD `_owed_comment` —
>   only the emit TEMPLATE was edited — so it was `jq`-synced in place, one line, nothing else touched.
>
> - **⏸ PENDING (needs a ruling, nobody has made one) — two items out of DEC-516's emit.**
>   1. **`spaceshipsort` 0.487** is a carried loss with **no DEC row of its own**. It is now tracked as
>      OWED so it cannot deepen silently, but it has never been scoped. It is a comparator-heavy SORT,
>      not an element-access loop, so it does NOT obviously belong to L4c's cliff (DEC-519) — folding
>      it in would be a roadmap change made by a session rather than by the developer.
>   2. **The four near-parity recoveries may make the ratchet flaky.** An independent quiet-box run
>      (K=9, load 0.69, core 7 94.24% idle) read `mapget` at **0.938** where the emitted baseline says
>      1.165 — below the 0.95 flip limit, i.e. a blocking flip. The pre-emit check that should have
>      caught this was posed BACKWARDS (`k9>=1.0 and k3<0.95`, when K=3 was the side being emitted
>      AS the baseline); the right predicate `k3>=1.0 and k9<0.95` flags `mapget`. If a push blocks on `mapget`,
>      `floatloop` or `dbwork`, **the answer is NOT to re-emit** (DEC-365, and DEC-431.1 is the
>      cautionary case): it is a near-parity wobble, and the options are to widen the band for those
>      rows or to rule them back into `_owed`. Recorded, not decided.
>   3. **The G-8 ratchet cannot run in pre-push, and the cause is the gate's own test run.**
>      Measured, not inferred: the `694ddbf8` push was started on a deliberately quiet box —
>      `load at push: 0.84 after 1184s`, core 7 at 90.30% idle — and by the time the gate reached
>      the microbench step (last in pre-push, straight after a 96.6s 46-binary nextest run) the
>      1-min load read **11.56**, decaying only to **7.11** after the 90s settle. The `7e835bff`
>      push read 11.59 → 4.23 on the same window. So waiting for quiet BEFORE pushing does not
>      help: the gate creates the load it then refuses to measure through, and 90s is not enough
>      for a 1-min average built by ~95s of parallel testing to fall below 2.5. The new baseline
>      has therefore still never been gated against, and the `mapget` flip risk in item 2 is
>      untested live.
>      **Not decided here** — the fix is a policy change to a guard DEC-431.1 exists to protect,
>      and there are at least three shapes: lengthen the settle window (measure the decay first —
>      Rule 14 forbids a bare timeout bump); gate on **core-7 idle via `mpstat`** instead of the
>      1-min load average, which is this project's own recorded finding (load-avg 3-9 can be 95%+
>      per-core idle, and core 7 is what the harness pins to); or move the microbench step ahead of
>      the heavy nextest run. The measurement-quality question — whether a box whose OTHER cores are
>      busy can produce a citable absolute ratio on a pinned core — is exactly the one DEC-507 rules
>      on, so it is the developer's.
>
> - **DEC-517 — Invariant 17's 100% diagnostics rule REOPENED, and this file said otherwise.**
>   `scripts/surface-ratchet.sh` prints **317/321 asserted (98%) — the 100% RULE is NOT met yet**
>   [Verified 2026-09-09, ran it]. The four unasserted codes are **all four of L2's**:
>   `E-ORDER-DECIMAL`, `E-ORDER-OPERANDS`, `E-ORDER-TUPLE-SHAPE`, `E-SPACESHIP-OPERANDS`. The Lane B-2
>   note below still reads *311/311 … CLOSED* — that was true when written and is not true now, because
>   the rule reopens every time a slice lands a code without a fixture. Fixture the four, re-emit the
>   floor, and correct both this claim and L4's `done` row, which stands while this file's own LSP
>   paragraph says references / document symbols / signature help on `t.bp` were never probed.
> - **DEC-518 — the rule-drift pass** — ✅ **BUILT `36fa37d4`**, all four items, one docs-only commit: purge MASTER-PLAN's retired DEC-387
>   *plain-text questions only* protocol (`:1113`) (an Invariant 19 breach in the file
>   Invariant 19 names first; the review also flagged two `never push` lines, but both were ALREADY
>   annotated as superseded in place — that half of the finding is WITHDRAWN);
>   ratify the certification tier the `autonomous-3c-bypass` sentinel has been deciding for three weeks;
>   **prefix `docs/INVARIANTS.md` as `T-1`…`T-14`** because its numbering COLLIDES with CLAUDE.md's
>   (CLAUDE.md 7 = the CTy-operand trap, INVARIANTS.md 7 = the one-`Diagnostic` rule; 13 collides too;
>   only 1, 2 and 11 align, and every citation in these plans uses CLAUDE.md's scheme); and restate
>   Invariant 13 as the ratchet the size gate really enforces — `grandfathered=56 fails=0 warns=168`.
> - **DEC-519 — L4c's root-cause phase is WIDENED.** Rule 14 is untouched (no fix before the
>   explanation), but the reproduce step now measures the carried OWED losses `fslines` 0.118,
>   `queryparse` 0.225, `fsforeachline` 0.318 and `strappend` 0.436 alongside the `nestedlist` pair,
>   because they are element-access-heavy loops over the same shape — ⚠ **RETRACTED 2026-09-09: that
>   premise is FALSE for all four; the census found four distinct causes and `strappend` COMPILES.**
>   Shared cause ⇒ one fix moves
>   several OWED rows; no shared cause ⇒ a narrower hypothesis. Pairs with DEC-516 — same quiet box.

Developer directive, 2026-09-07: explore `/stack/projects/scout` and *"use it to
test/validate/certify/review/audit/modify/enrich/improve phorj in a way that i will be able to do a
phorj version of it"*, then — *"include everything! the phorj version must beat php in everything
absolutely! every lifted or transpiled thing must!"* Twelve rulings taken interactively, recorded as
**DEC-504…508** and in that plan's Decisions Log. The four that change how work is done here:

- **scout is READ-ONLY** (DEC-508). No source edits, no docblock additions to raise liftability, no
  bug fixes. It is a frozen yardstick — 274 PHP files / 80 035 lines, PHP 8.5, zero composer runtime
  deps, 1 272 tests, live against eight real sources — and a measurement must never have to ask
  whether the thing being measured moved. The 2026-09-02 16:40 **no-scout-port ruling STANDS**; the
  developer builds the phorj scout himself later. What is validated is **four** surfaces: lift,
  transpile, LSP, speed.
- **DEC-507 — the ABSOLUTE perf bar, with escalation.** Every lifted or transpiled artifact is
  benched; any ratio ≤ 1.0× must be FLIPPED before its slice closes; a loss that cannot be flipped
  **stops the lane and is escalated**, never logged as an OWED and passed. This **supersedes the
  2026-07-10 "MATCHES-not-beats php on 20-yr-tuned string/array/collection" refinement** for this
  campaign. **The baseline is dockerised `php:8.5-cli` with JIT ON**, core-pinned and interleaved —
  the on-box gate oracle is `PHP 8.5.11 (cli) (ZTS DEBUG GCOV)` [Verified 2026-09-29], correct for byte-identity and
  **invalid for any perf claim**. Two PHPs, two jobs.
- **Readiness steps 13 and 14 are HOISTED** ahead of 10/11/12: HTML5 parse + selectors, then
  `Core.Net` + `Core.Mime` + read-only `Core.Imap`. They are scout's only two hard blockers.
- **Two language slices ruled:** DEC-505 `<=>` + lexicographic tuple/list ordering (both halves are
  missing today, and one line of scout blocks the depth target on it); DEC-504 structural
  named-field tuples (73 keyed `array{…}` sites — the largest lift wall). Both QUEUED in
  UNIFIED-SPEC § "Ordering, `<=>`, and named-field tuples".

**Measured starting state.** `phg lift <dir> -o <out>` writes `LIFT-REPORT.md` naming every refusal —
**this is the durable, re-runnable census** and it replaces the lost scratchpad `raw/scout-needs.md`
the readiness plan calls its yardstick. Today: **54 of 123 files lift, 69 refuse**. The histogram is
**first-error-per-file**, so fixing one wall exposes the next (`yield`, in 23 files, does not appear
in it at all) — re-census after every lifter change; never treat the 69 as a worklist.

**Lane order:** L0 docs → L1 lifter mechanicals (enum `self`, block closures, positional
shapes → tuples, a NAMED by-ref diagnostic per DEC-506) → **L2 DEC-505 → L4 DEC-504 → L3 the depth
oracle** → L5 HTML5 → L6 Net/Mime/Imap → L7 breadth census loop → L8 perf twins.

> **REORDERED 2026-09-08 (plan §15, Claude-level, overrulable): L3 comes AFTER L4, not before.**
> `Classification::toArray()` IS the four-leg contract the depth oracle diffs against, and it refuses
> on the keyed `array{…}` shape that L4 builds — so L3 could never have run first. L2 is still the
> next build (smaller, ruled, and `Classification.php:48` needs `<=>` too), it just does not on its
> own unblock L3. **L0/L1a/L1b/L1c are DONE** (`e42e9a9a`, `9bd0a43e`, `f9e26192`, `78317867`);
> re-census at `78317867` holds at **57/123** with the depth cluster's walls moved — `Tenure` now
> LIFTS, `TenureClassifier` is a named by-ref refusal (hand-port, 1 site), `Text.php` fell through to
> `?? throw`. Two new banked questions in the plan's *Needs input*: **Q-0908-1 `?? throw`**
> (throw-as-expression; phorj's `throw` is `Stmt`-only) and **Q-0908-2 spread `...`** (phorj has none
> at all). Full detail: `docs/plans/2026-09-07-scout-forcing-function.plan.md` §1 re-census.
>
> **DEC-512 RULED 2026-09-08, before any L2 code was written:** ordering is a TUPLE capability;
> `List<T>` is NOT orderable. DEC-505 ruled lexicographic element-wise ordering AND a transpile leg
> emitting PHP's own `<=>`, and for lists those clauses are mutually exclusive because **PHP's array
> `<=>` is COUNT-FIRST** (`[9] <=> [1,1,1]` is `-1`, not `+1`). Tuples are immune — static arity ⇒
> equal lengths ⇒ the two orderings provably coincide — so tuples order with no divergence on any
> input, `List<T>` ordering is a checker error naming the ruling, and `phg lift` maps a positional
> array literal in an ordering-operand position to a tuple (DEC-166-safe: a literal's arity is
> syntactically present). NaN pinned alongside: PHP yields `1` for every NaN comparison, so
> `compare_ord`'s `Ok(None)` projects to `1` at all three call sites. **This is what L2 builds.**
>
> **L2 IS BUILT — `eba09d4e` + `ab959542`, 2026-09-08.** `<=>` (`Op::Cmp`, equality tier; LEFT-associative where
> PHP is non-associative — parenthesized on the PHP leg, banked as Q-0908-4) and
> tuple `< > <= >=` on all three legs + lift + LSP + editors; `List<T>` refused as `E-ORDER-LIST`.
> **Narrower than the ruling in one named way, amended into DEC-512 and the spec in the same batch:**
> `decimal` is EXCLUDED from both new surfaces (`E-ORDER-DECIMAL`, pending **Q-0908-3**), because
> `9007199254740993.00 <=> 9007199254740992.00` is `0` in PHP and `1` natively — bare `d1 < d2`
> already carries that divergence and keeps it (`KNOWN_ISSUES.md`), and the new surfaces refuse
> rather than inherit it.
>
> **DEC-507 bench: a CONFIRMED LOSS, OWED and ESCALATED.** `bench/micro/spaceshipsort` (scout's
> comparator, 1200 rows, output-identical) measures **0.36–0.37× vs docker php:8.5+JIT** across three
> pinned interleaved runs. Attributed, not guessed: a scalar `<=>` costs what an integer subtraction
> costs (60 vs 56 ms), so `Op::Cmp` is fine — ~65% of the time is MATERIALIZING TWO TUPLES per
> comparison. Recorded OWED per DEC-365 (never re-baselined) **in this prose, NOT in
> `bench/micro-baseline.json._owed`** — a new micro reaches that list only via `--emit`, which
> DEC-365 forbids here, so `microbench-gate` prints a loud non-blocking `not in baseline (new)` note
> every run but does NOT protect the loss from deepening — which is why it is being FIXED rather than
> carried: **RULED as DEC-513, lane L2b** (fuse the comparison in the compiler). Rejected there: JIT
> whitelisting, and carrying it to L8. Re-census after L2 holds at **57/123** —
> `Classification.php`'s wall moved 48 → 68, i.e. off `<=>` and onto the keyed shape L4 builds.
> **L2b is CLOSED** (DEC-513, ruled + built + pushed 2026-09-08 — `d4365564`, docs `14355d83`,
> attribution corrected `1968de08`). Structural goal MET, perf bar MISSED, and the residual loss was
> ESCALATED per DEC-507 and RULED by the developer: **carry the OWED, proceed to L4. L2c — a `CmpSeq`
> specialized for checker-known scalar element types — is NOT authorized**; reopening this bench needs
> a new lane and a new ruling.
>
> **L4 BUILT (2026-09-08)** — DEC-504 named-field tuples, the 73-site lift wall, and the other half of
> what L3 (the depth oracle) is blocked on. Three commits: the core language slice, the lift leg +
> refusals, and format/LSP/editors. **NEXT: L4c, then L4b — and L3 is BLOCKED behind both** (ruled
> 2026-09-09, DEC-514 + DEC-515). **L4c** root-causes phorj's two-level list element read before any
> fix is written (Rule 14): 370 ns/iter against `listindex` 4.3, not a deep copy, and it is the
> exact `list<array{…}>` shape L3's own oracle would bench. **The root-cause phase is DONE (2026-09-09), no
> fix written.** The origin is a hole in the unboxed JIT `Kind` lattice: it carries a `MapList`
> (list-of-maps) and a `SetList` (list-of-sets) but NO list-of-lists, so `admit_make_list`
> (`src/jit/analyze/kinds.rs:353-382`) refuses the row literal at `Op::MakeList` — before any index
> executes — and with `run_unboxed` the only production JIT path there is no boxed fallback, so the
> whole function runs on the VM. `listindex` compiles and emits no decline at all; `namedtuplefield`
> declines with a BYTE-IDENTICAL message, so DEC-504's sugar is confirmed free. Sabotage-proved that
> the fix is NOT one function: admitting the list at `admit_make_list` alone just moves the bail to
> `Op::Index`. Two evidence clauses are RETRACTED — "JIT-resistant"/"the JIT engages without closing
> it (7x)" (it does not engage) and DEC-519's "element-access-heavy loops over the same shape" (none
> of the four has a two-level read; the census found FOUR distinct causes, and `strappend` COMPILES,
> so its loss is NOT JIT coverage — what it IS was not examined here). Pinned by 4 tests in `src/jit/tests/decline_reasons.rs`. **DEC-520 (INT-ONLY inner lists) is BUILT, 2026-09-09** (`8e814277` M-Decomp + `017df010` the kind): `Kind::IntListList(Own)` across 12 non-test code sites in 4 files, the inner read reusing `IntList`'s flat encoding exactly as ruled. Two estimate corrections are recorded in the register: the `compile/mod.rs` ABI gate needed NO edit (it is an allow-list), and the two zero-headroom emit files forced an M-Decomp split as a separate behaviour-neutral first commit. The 4 decline pins FLIPPED to compile + `hits > 0` + oracle identity, and a 5th pins the kept boundary (a third nesting level and `List<List<string>>` still decline at `MakeList`). **L4c CLOSES; L3 is still blocked behind L4b**, which is now the live lane. Perf before/after is OWED under DEC-507/Invariant 11 — the box read load 20.07 during the build, so no number is claimed. **L4b**
> extends the lift tuple-field seed past PARAMS to `@var` locals and `foreach` binders over a keyed
> collection (the 140 reads), and lifts a keyed array literal in a named-tuple return position to a
> tuple literal, so `Classification.phg` — whose `toArray()` IS L3's four-leg contract — checks.
> DEC-514 deliberately DEPARTS from the DEC-513 "carry the OWED and proceed" precedent: that residue
> was understood and attributed; this cliff is not.
>
> **The wall FELL, measured on scout, not inferred** [Verified 2026-09-08: `target/release/phg lift
> /stack/projects/scout/src/php` at scout `f7a4345` + the developer's working-tree edits]. Headline
> **57/123 → 64/125** (the denominator moved because scout's tree gained two files since the L2
> census — re-run, never quote). **Zero `array{…}`-shape refusals remain**, down from 16 files, and
> `Rent/Core/Classification.php` — the file whose `toArray()` IS the four-leg contract L3 diffs
> against, and the reason L3 was blocked on L4 — now lifts, its signature reading
> `toArray(): (tenure: string, confidence_bp: int, outcome: string, reasons: List<string>)`.
> The cluster's two survivors are both named, expected refusals: `TenureClassifier.php` on the
> DEC-506 by-ref capture (hand-port, §3) and `Core/Text.php` on `?? throw` (banked Q-0908-1).
>
> **What the fall does NOT include, stated because the draft says so out loud.** That
> `Classification.phg` draft does not yet CHECK: its body still returns the PHP keyed array literal
> the shape came from, so the checker reports `expected (tenure: string, …), found Map<string,
> <error>>`. The lifter rewrites keyed READS on a keyed-shape PARAMETER only — the census below
> counts 140 rewritable reads it does not reach, and this is the same seed gap on the WRITE side.
> L4 removed the refusal and exposed the next wall; it did not finish the file.
>
> **What L4 shipped.** `(bp: int, source: string)` as a type and `(bp: 3, source: "x")` as a literal,
> with `t.bp` resolving to a POSITION at check time and rewritten to `t[<i>]` before erasure — so no
> backend learns the fields had names. Labels ride in the `Ty::Tuple` payload, which makes all four of
> the developer's Q1–Q4 rulings fall out of `PartialEq` with no new code. Lift: a KEYED `array{…}`
> shape lifts to the named tuple its own keys describe, and `$row['bp']` against such a parameter
> lifts to `row.bp` — without that second half a lifted body would not check against its own lifted
> signature. Refusals by name: assignment, unknown field, field on a positional tuple, duplicate
> label, `t?.bp`, half-keyed shapes, and keys that cannot be phorj field names.
>
> **The Invariant-7 trap was REAL and had THREE consumers, not one** — the register row predicted the
> VM's `CTy::List`; it reaches further. A tuple erases to a list, whose operand type is ONE
> homogeneous element taken from position 0, so every later field inherited position 0's type in:
> the VM compiler (`CTy::Tuple`), the TRANSPILER (`OpKind::Tuple` — where it did not merely
> de-specialize but picked the wrong PHP OPERATOR, emitting `$t[1] . 1` and printing `31` where both
> native legs print `4`), and INFERRED locals (`var t = (…)` has no annotation, so both consumers fell
> back to the already-erased literal). The third needed `ty_to_ast_type`'s tuple arm fixed: it mapped
> EVERY `Ty::Tuple` to `Type::Erased`, one arm feeding pipe params, destructure binders and foreach
> binders alike.
>
> **Two defects found by probing the refusal surface, both regressions against the positional form:**
> `(bp: int, source: string)?` was a PARSE ERROR while `(int, string)?` parsed (the named type
> returned early, skipping the trailing-`?` loop); and `t?.bp` typed as a non-optional `int` where
> `b?.v` on a class correctly yields `int?`, because the rewrite drops the `safe` flag — now refused
> as `E-TUPLE-SAFE-FIELD`.
>
> **`phg format` silently STRIPPED tuple labels** — found by writing the Invariant-9 example, which
> the pre-commit hook formats. It rewrote `(bp: int, source: string)` to `(int, string)`, turning
> every `t.bp` into `E-TUPLE-POSITIONAL-FIELD`, and `(only: 7)` to `(7)`, an int in parens. Fixed in
> both printers and guarded by a test asserting the formatted program still RUNS THE SAME.
>
> ⚠ **PERF: an OWED verdict, and it is NOT the feature's — RE-MEASURED through the harness.**
> The first numbers here were one unpinned `phg run` per side (K=1) on a box whose own harness
> reports a 284% spread on this bench; they are withdrawn. Re-measured with `scripts/microbench.sh`
> at **K=7, interleaved and core-pinned** [Verified 2026-09-08]:
>
> | bench | VM ns | php+JIT ns | ratio |
> |---|---|---|---|
> | `namedtuplefield` (named tuple / PHP assoc array) | 1 840 265 519 | 467 968 425 | **0.25× LOSS** |
> | `nestedlist` (its ERASED form / PHP list array) | 1 832 042 889 | 57 388 686 | **0.03× LOSS** |
> | `listindex` (one level) | 11 307 087 | 16 582 928 | 1.47× WIN |
> | `intadd` (pure arith) | 4 246 042 | 5 682 775 | 1.34× WIN |
>
> **The feature costs ZERO**: the two VM legs are 1840 vs 1832 ms — 0.4% apart, same checksum —
> and `bench/micro/nestedlist` now ships as a PERMANENT paired control so the claim stays checkable
> rather than resting on one recollection. **The loss is phorj's two-level list element read**:
> 370 ns/iter against 4.3 ns/iter one level deep and 1.4 ns/iter for pure arithmetic. It is NOT a
> deep copy — cost is flat across inner widths 2→128 (285/310/306/281 ms) — and the JIT does engage
> yet does not close it (7× from `--no-jit` here against 59× for `listindex`).
>
> ⚠ The 0.25× row FLATTERS phorj: its PHP leg pays a string-key hash (468 ms) that the phorj leg
> does not, while the honest positional comparison is the 0.03× row. Recorded per DEC-365
> (NO-HIDDEN-LOSS): both benches ship, NEITHER is in `micro-baseline.json` (so both are UNPROTECTED
> by the ratchet), `--emit` was NOT run and `_owed` was NOT hand-edited — it is a derived field.
> **This is a DEC-507 escalation and is the developer's call**, not a
> self-decided carry.
>
> ⚠ **LIFT CEILING — counted at last, and it changes the claim** [Verified 2026-09-08, read-only over
> `/stack/projects/scout` @ f7a4345]. The 1,324 on record was every `$x['k']` read in the corpus,
> never the liftable subset. Keyed `array{…}` shapes sit at 111 sites in 43 files; the REWRITABLE
> reads are **140 across 16 files** — 55 direct on a keyed-shape `@var` local, 85 through a `foreach`
> binder over a keyed collection. **The shipped rewrite covers 0 of them**: `set_tuple_fields` is
> seeded only from PARAMS (`src/lift/lifter/decls/declarations.rs:16,206`) and scout has zero
> `$p['k']` reads on a keyed-shape param — its shapes are `list<array{…}>` that get ITERATED, and it
> is the binder that is indexed. L4's delivered value is the WALL (a keyed shape now has a phorj type,
> so the file lifts at all); the read-rewrite reaches nothing in this corpus until the seed is
> extended to `@var` locals and foreach binders. QUEUED, not done, not claimed.
>
> ⚠ **LSP (Invariant 17's 100% rule) — completion was shipped, the rest was never checked.** Probing
> the running server found two defects, both now fixed with tests and three landed mutations:
> hovering a tuple local showed the declaration text cut at its first comma — `(source: string` for a
> named tuple, `(int` for DEC-288's positional one, an unbalanced type presented as the reader's own —
> and hovering `t.bp` answered `null`, or, where a local happened to share the field's name, answered
> with THAT local's type and jumped go-to-definition to it. The cut is now depth-aware and the field
> resolves against its RECEIVER. Go-to-definition on a tuple field now answers nothing rather than
> jumping somewhere wrong; jumping to the label inside the written type needs spans
> `receiver_tuple_fields` does not carry, and is named here as an uncertified follow-up.
> A third defect was caught by the 6C gate reading a COMMENT against its own code: the module claimed
> `t?.bp` hovers because it "still reads as a field access", and the receiver walk stopped ON the `?`,
> returned nothing, and fell straight back into the same-named-local decoy the module exists to close.
> The `?` is now stepped over, with the test and a landed mutation. LSP references / document symbols
> / signature help on `t.bp` were NOT probed and are not claimed.
>
> A first version of that bench read one loop-INVARIANT tuple and reported 0.24× too — but for the
> wrong reason: PHP's tracing JIT constant-folded the body to `acc + 11`. Kept here because the number
> was RIGHT and the attribution WRONG, the same shape of error as the DEC-513 residue mis-attribution
> two lanes ago.
>
> **What L2b was:** FUSE the comparison in the compiler.
> `Op::CmpSeq(n, SeqOrd)` pops the `2n` elements of the two tuples and compares them IN PLACE on the
> operand stack, so a both-sides-literal `(a, b) <=> (c, d)` materializes no tuple at all. The
> in-place part is the optimization, not an implementation detail: popping the operands into a `Vec`
> would trade two `Rc<Vec<Value>>` for one `Vec` and give the win straight back. `value::compare_seq`
> and `value::project_three_way` are extracted so the generic and fused paths share ONE lexicographic
> loop and ONE `None -> 1` projection (Invariant 4); `vm::cmp_seq::project_bool` is likewise the
> single `None -> false` for the four ordering kinds. Interpreter, transpile and lift legs unchanged
> — which is what makes the differential harness the equivalence proof: the interpreter never fuses,
> so `phg run` (VM, fused) versus `--tree-walker` (unfused) IS the two lowerings compared against
> each other, on every globbed example.
>
> **SCOPE RULING (Claude-level, 2026-09-08 — recorded because the alternative was weighed, not
> overlooked): the fusion keys on the LITERAL tuple shape on both sides, never on the checked tuple
> type.** The allocation DEC-513 removes happens where a tuple is BUILT, not where it is compared:
> in `var lo = (a, b); lo < hi` both tuples are already on the heap before the comparison runs, so
> fusing there would remove a dispatch and not the ~65% materialization. Widening to the checked type
> is a DIFFERENT optimization (scalar replacement at the binding), not a wider version of this one,
> and it is out of this lane. The narrow form also needs no AST field and no checker threading.
>
> **The Invariant-11 before-number is `ratio=0.373` (loss)** — `spaceshipsort` measured by
> `microbench-gate`'s own protocol at settled 1-min load 2.33, not the manual 0.36–0.37× runs (the
> two agree). Acceptance for the lane is BOTH: materialization eliminated (a `disassemble` of the
> comparator shows `CmpSeq` and no `MakeList`) AND a re-measured ratio under the same pinned,
> interleaved, dockerised protocol. Note the ~35% that fusion does NOT touch is the re-entrant
> `sortWith` → VM callback per comparison, so a ratio near 1.0× rather than comfortably above it is
> the expected best case; if it lands at or below 1.0× that is a DEC-365 OWED recorded honestly, not
> a licence to widen scope mid-lane.
>
> ⚠ **The `sortWith`-callback sentence in the paragraph above was REFUTED by the measurement** — kept
> as the written acceptance criterion, not as a fact. The scalar comparator pays the same callback
> and is fast, so it cancels out; see the MEASURED OUTCOME below for where the residue actually is.
>
> **MEASURED OUTCOME (2026-09-08, A/B on the same quiet box — core 7 at 98.98% idle for two
> consecutive samples, `MICROBENCH_RUNS=15`, core-pinned both sides, interleaved, vs docker
> `php:8.5-cli`+JIT). Both legs proven by disassembly, not by which build was checked out:**
>
> | leg | comparator bytecode | VM ns | php+JIT ns | ratio | spread v/p |
> |---|---|---|---|---|---|
> | A — fusion OFF | `MakeList(2)` `MakeList(2)` `Cmp` | 124,599,687 | 46,964,085 | **0.38x** | 23%/21% |
> | B — fusion ON | `CmpSeq(2, Spaceship)`, no `MakeList` | 100,307,950 | 46,490,679 | **0.46x** | 8%/18% |
>
> PHP's own time matches within 1% across the two legs, which is what makes them comparable; the
> A-leg's 0.38x also cross-validates the recorded `0.373` gate baseline. **VM time 124.6 -> 100.3 ms:
> a measured 19.5% improvement (1.24x).**
>
> **The structural goal is MET and the bar is STILL MISSED — recorded as a DEC-365 OWED, not a flip.**
> No tuple is materialized any more (the A/B disassembly is the proof, from freshly built binaries).
> But 0.46x means phorj still takes ~2.2x php's time on this shape.
>
> **The DEC-513 ruling's own prediction did NOT hold, and WHERE the residue actually sits matters
> more than the number.** It expected "the ~65% construction cost leaves every literal-tuple
> comparison, landing near the scalar `<=>` number". Fusion removed materialization ENTIRELY and
> bought 24.3 ms (124.6 -> 100.3), against the ~109 ms tuple-vs-scalar gap that same attribution
> reported (169 ms / 60 ms) — so construction was roughly a FIFTH of the gap, not ~65%.
>
> **The residue is NOT the `List.sortWith` -> VM callback.** The scalar comparator is re-entered
> through the same callback on every comparison and is fast, so the callback cancels out of a
> tuple-vs-scalar comparison and cannot explain the difference between them. What is left is what
> `Op::CmpSeq` still does that scalar `Op::Cmp` does not: per-element `compare_ord` dispatch through
> the `match (a, b)` ladder, the `Option<Ordering>` threaded per element, and the `SeqOrd`
> re-projection. That is COMPILER/VM-reachable — a `CmpSeq` specialized for checker-known scalar
> element types, or an unrolled arity-2 exec — and is NOT L8 runtime territory. **Do not re-derive
> the 65% figure from the register, and do not aim the next attempt at the callback.**
>
> **THEN L4** (DEC-504 named-field tuples), which unblocks L3.

**The depth oracle is FOUR legs, not three.** `tests/differential.rs` proves interpreter ≡ VM ≡
transpiled-PHP over `examples/**/*.phg`; it never touches scout's ORIGINAL PHP. scout built the
contract for the fourth leg itself — `Rent/Core/Classification::toArray()` is documented *"stable
structure for the cross-language differential test"* and yields
`{tenure, confidence_bp, outcome, reasons[]}`. The eleven-property spec the port must satisfy is
scout's `docs/PHORJ-REQUIREMENTS.md` § "The classifier's cross-implementation contract".

## OWED GATE LEGS (DEC-597) — legs that could not run where they were; the FIRST work of a PC session that can run them (DEC-598)

<!-- owed-legs -->
- CLEARED microbench since 9bf7fc57 `fix(cloud): dk resolves the PHP oracle on the host runner; the microbe` (2026-11-23, pc) by a PASS at d66c0787 (2026-11-23, microbench-gate PASS)
- CLEARED microbench-baseline since d66c0787 `feat(gates): every pre-push leg is classified, test-docker runs on eve` (2026-11-23, pc) by a PASS at a2d23a40 (2026-11-23, microbench-gate PASS with every bench in the baseline)
- CLEARED microbench since 0ee17780 `fix(gates): the cloud identity check needs no JIT, --verify runs in th` (2026-11-23, pc) by a PASS at 4e6b1651 (2026-11-23, microbench-gate PASS)
- CLEARED microbench-baseline since cef9aca1 `fix(gates): a cloud session prints what is owed and is never refused f` (2026-11-23, pc) by a PASS at fa2a13e0 (2026-11-23, microbench-gate PASS with every bench in the baseline)
- CLEARED microbench since af5b2d06 `fix(gates): a RECOVERED reading is re-measured before it opens microbe` (2026-11-23, pc) by a PASS at 1ef5261d (2026-12-03, microbench-gate PASS)
- OPEN microbench since 52bcedc9 `fix: a match value's kind ignores every arm that binds a name (UNTYPED` (2026-12-04, pc): SKIP the G-8 ratchet — php SOURCE MISMATCH (DEC-516).
<!-- /owed-legs -->

## DEFECT QUEUE (DEC-578) — the ONE list; grades RATIFIED 2026-11-17 (seeded 2026-11-13)

> **What this is.** Rule 1 of `.claude/rules/north-star.md` orders work by this list. It was seeded on 2026-11-13
> from the headings and first lines of `KNOWN_ISSUES.md` and the open rows of
> `docs/plans/2026-10-08-audit-remediation.plan.md`; **the entry bodies were not re-read and nothing was re-run**,
> so membership and class are proposals (the 2026-11-17 grading pass re-read the bodies of the seeded entries). The count quoted to the developer when DEC-578 was ruled ("about 28") was
> approximate; the list below is the record.
> **Grades — RATIFIED by the developer on 2026-11-17, as proposed** (the grading pass, plan
> `docs/plans/2026-11-17-defect-grading.plan.md`, Decisions Log), with the rubric below; the ten Conflicts stay open. Nothing was re-run in this pass: each grade rests on the
> entry's own text. The Where column names the entry and the Note quotes the facts the grade rests on; line numbers are
> left out because they drift (the quoted-anchor convention). An `R9-…` row rests on the gitignored row 9 report instead:
> only the findings row 9 graded P0/P1 were re-run there by the main session on the release binary; the rest rest on an
> agent's report and carry *re-probe owed*. **Rubric, ratified with the grades:** rule 1's letter, calibrated only by the ruled pair.
> **P0** = the default engine (`phg run`) gives wrong output, faults, or rejects an ordinary program that checks clean.
> **P1** = any other blocking defect: a non-default or PHP leg, adversarial input, a crash of a tooling command, a
> security exposure. **P2** = wrong behaviour with no difference in a program's output or exit behaviour and no
> security exposure. **P3** = cosmetic. A **status** sits beside the grade: *awaits a ruling — does not block* (rule 1);
> *re-probe owed* (the text cannot settle whether it is still open). A new entry's grade is proposed in the change that
> records it and ratified by the developer. Where rule 1's letter overrides an older self-grade, the case is listed
> under **Conflicts** below the tables, not settled. Row 9's findings (ground-prep row 9, the hunters sweep of
> 2026-11-16, reports gitignored under `var/claude/`) enter as `R9-…` rows named by class only, by the developer's
> ruling of 2026-11-17: its P0/P1 findings and its P2 defects; its docs, design and gate findings stay in the report.
> **Interim, 2026-11-13 — RETIRED 2026-11-17** by the ratification ("ungraded = P1"); it applies again only to an
> entry recorded without a grade. Two entries are anchored by the ruling itself: `DECIMAL-ORDER` blocks,
> `TRACE-FRAME-NAMES` does not.
> **Second interim, 2026-11-13 — Claude's, NOT ruled:** rule 1's definition of a feature row does not name perf
> work, yet the ruling paused a perf row (readiness row 19); until the developer rules on it, a perf row is not
> started ahead of a P0/P1 defect either.
> **Upkeep.** An entry leaves this list in the change that fixes it or the ruling that excludes it; a new defect is
> added here, with its grade and reason, in the change that records it.

**A. Wrong behaviour (51)** — the legs disagree, or agree on behaviour a ruling or the spec says is wrong.

| Entry (id in `KNOWN_ISSUES.md` or plan row) | Where | Grade | Note |
|---|---|---|---|
| CAPTURE-WRITE-UNREJECTED | DEC-357 (RULED 2026-07-26: reject the write at check time) and DEC-368 (`Mutable<T>`, its replacement), both unbuilt; found re-probing the launch review 2026-12-08 | P1 (proposed): every leg agrees on behaviour a ruling says is wrong, silently; ruled, so it blocks | `mutable int n = 0; var inc = function(): void { n = n + 1; }; inc(); Output.printLine("{n}");` checks clean and prints `0` on every leg [Verified: release binary 2026-12-08]: the write to the captured copy is lost. DEC-357 rules a check error with a hint naming the replacement. |
| HOOK-FIELD-SHADOW | KNOWN_ISSUES HOOK-INHERITANCE (FIXED entry, last paragraph); PENDING DEC-582 | P1 (proposed); awaits a ruling — does not block | a subclass that stores a field named like its parent's hook: the native legs read the field (`7 7`), PHP runs the inherited hook (`4 4`); found building HOOK-INHERITANCE, native legs pinned in `hooks_are_inherited_like_methods`. |
| HOOK-MI-COLLISION | KNOWN_ISSUES HOOK-INHERITANCE (FIXED entry, last paragraph); PENDING DEC-584 | P1 (proposed); awaits a ruling — does not block | a hooked property inherited from two parents checks clean; the hook is not inherited, so the native legs keep their pre-fix behaviour (hook + hook faults `no field`, hook + field reads the field), PHP fatals; pinned natively in `hook_from_two_parents_is_pending_dec_584`. |
| MI-TRANSPILE-COMPOSITION | KNOWN_ISSUES MI-TRANSPILE-COMPOSITION (found 2026-11-17) | P1 (proposed) | a checked multi-parent class transpiles to PHP that fails: a hooked property reached through two parents (a trait's, or a hook on a diamond's shared base) is a PHP composition fatal; the native legs agree (`7 7`, `6 6`). The trait's field row was FIXED 2026-12-07 by DECOMPOSED-PARENT-TRAITS, the diamond's promoted constructor param (`Redefinition of parameter $raw`) the same day by CTOR-PLAN-SHARED-SCOPE. |
| OWN-TRAIT-HOOK-SPLIT | KNOWN_ISSUES OWN-TRAIT-HOOK-SPLIT (found 2026-11-18) | P1 (proposed): the legs disagree on a checked program, but only on a shape PHP rejects at composition | a class declaring a hook its `use`d trait also declares: the oracle runs the class's own (`1`), the VM the trait's (`7`); PHP fatals ("A and T define the same hooked property"). No inheritance involved; pre-existing [Inferred: single class, outside the DEC-572 change]. |
| HOOK-SELF-ACCESS | KNOWN_ISSUES HOOK-SELF-ACCESS (found 2026-12-07 building SET-HOOK-DURING-CONSTRUCTION); PENDING DEC-608 | P1 (proposed); awaits a ruling — does not block | `this.name` inside `name`'s own hook calls the hook again on both native legs (`stack overflow`), PHP reads the stored value (`<x!>`); pre-existing, now also reached at `new` when a subclass re-declares a promoted field with such a hook. |
| STATIC-REDECL-TYPE | audit plan row 4i | P1; awaits a ruling — does not block | the legs split on type-changing redeclarations through a trait or an arm, and item (3) runs a `string` holding an `int` on every leg; the likely fix is a checker rejection, an Invariant-15 question first (row 4i). |
| TRAIT-STATIC-BY-TRAIT-NAME | KNOWN_ISSUES TRAIT-STATIC-BY-TRAIT-NAME (found 2026-12-07 fixing DECOMPOSED-PARENT-TRAITS); PENDING DEC-612 | P1 (proposed); awaits a ruling — does not block | `T.s` on a trait: VM a trait-wide slot (`1 2 0`), tree-walker a fault, PHP an undefined variable; `phg check` accepts it. |
| FORWARD-MULTI-TARGET | KNOWN_ISSUES FORWARD-MULTI-TARGET (found 2026-12-07 at the 6C gates of NAMED-ANCESTOR-SKIPPED-INITS); PENDING DEC-613 | P1 (proposed): silent wrong output on every leg, on a narrow shape; awaits a ruling — does not block | direct forwards whose targets overlap re-run an earlier target's initializers after its body (`a=5` for `1`), as do two forwards inside one branch and a conditional forward before a direct one; a conditional forward after a direct one runs an initializer twice. Direct forwards to disjoint targets, and one forward per branch, are exact. |
| DECOMPOSED-PARENT-TRAITS | KNOWN_ISSUES; PENDING DEC-611 | P1; awaits a ruling — does not block | first half FIXED 2026-12-07 (a decomposed or multi-parent class keeps its traits in PHP, plan `docs/plans/2026-12-07-decomposed-parent-traits.plan.md`); open: a `protected` trait static owned by a decomposed parent, named from a multi-parent child, fails in PHP (`Cannot access protected property A::$s`), the visibility question DEC-611. Carried by row 4c's close round 3. |
| STRING-EQ-DECIMAL-ERASED | KNOWN_ISSUES | P1 | its three residuals are silent PHP-leg differences (Invariant 14 tier 3); the main `same<T>` shape is DEC-557's ruled trade: see Conflicts, item 4. |
| STRING-EQ-INT-STRING-UNION | KNOWN_ISSUES | P1; DEC-672 RULED (a) 2026-12-10 — unblocked | mark map-key values in the transpiler and cast only those; the helper's int-vs-string branch goes strict; no third Invariant-1 exception. |
| SET-EQ-ORDER | KNOWN_ISSUES | P1; awaits a ruling — does not block | native `true`, PHP `false`; the fix needs a `Set` kind or a runtime tag on the PHP carrier, which the entry calls a design question, not ruled. |
| DECIMAL-EQ-PRECISION | KNOWN_ISSUES (found 2026-12-07) | P1 (proposed); unblocked 2026-12-08 (Q-0908-3 ruled as DEC-631: one `__phorj_dec_cmp` bccomp helper) | `1.0000000000000000001d == 1.0000000000000000002d` is `false` natively, `true` on PHP (loose `==` reads two numeric strings as floats); the list searches inherit it. Its fix is DECIMAL-ORDER's `bccomp` trade. |
| SET-ELEMENT-KIND | KNOWN_ISSUES (found 2026-12-07); DEC-606 RULED (a) 2026-12-08 | P0 (proposed: the default engine faults on a program that checks clean); blocks since the ruling: the checker rejects a `Set<T>` whose `T` is not int, bool or string | `Set<decimal>` checks clean, then faults natively (`invalid set element: decimal`) where PHP prints `2`; whether the checker rejects it or the runtime accepts more kinds is DEC-606. |
| DEEP-EQ-PHP-LIMIT | KNOWN_ISSUES | P1 | by rule 1's letter: the PHP leg dies past about 20000 levels where native prints `true`. A resource bound: see Conflicts, item 2. |
| DECIMAL-ORDER | KNOWN_ISSUES | blocks (anchor of DEC-578); P1 | wrong output above 2^53 on the PHP leg. Its fix (a `bccomp` helper) is Invariant 16's trade, banked as Q-0908-3, RULED 2026-12-08 as DEC-631 (one `__phorj_dec_cmp` helper): buildable now. |
| TRANSPILE-NS-REFLECT-TABLES | KNOWN_ISSUES | P1; re-probe owed | the entry's own 2026-09-05 measurement fixed `__phorj_debug_enums` and found `__phorj_reflect_of` safe; what is left is the latent `__phorj_class_name` two-package leaf collision that "no example reaches". Proposed: rename the entry to that residual. |
| F-029 | KNOWN_ISSUES | P1; re-probe owed | item 1 (injected types in a non-`Main` package) is likely closed by the 2026-07-22 `use \Main\<name>` aliases (KNOWN_ISSUES § "Transpile P1s exposed by the FS de-quarantine", item 2) [Inferred]; item 2 (debug render of a `Main` class in namespaced mode) is not settled by the 2026-09-05 FQN keying, which covered enums [Inferred]. |
| row 4l-b10 (four pre-existing Invariant-1 breaks) | scout plan status block | P1 | four PHP-leg output differences (`3` against `3.00`, `1.501.50`, a null cast to `""`), and in (b) a program that type-checks and faults natively. Not in KNOWN_ISSUES. |
| TRACE-FRAME-NAMES | KNOWN_ISSUES | does not block (anchor of DEC-578); P2 | frame names in a trace, no output or exit change. |
| QA-N1 LSP-MEMBER-BY-BARE-NAME | ground-prep row 8 (QA sweep 2026-11-16, N-1); beyond the stated residual of KNOWN_ISSUES § FIXED LSP-CLASS-QUALIFIED-MEMBERS, which says an instance member "still answers nothing" and removed the same-name decoy for statics only | P2 | record only (ruled 2026-11-16). A class `Rect` with a method `area()` beside a free function `area(int, int)`: references, rename and highlight return the same five ranges from either symbol; definition, hover and signature help on `r.area()` / `this.area()` answer with the free function — rename on one symbol edits the other |
| QA-N2 LSP-INTERPOLATION-BLIND | ground-prep row 8 (QA sweep, N-2); not in KNOWN_ISSUES | P2 | record only. Hover, definition and references return null inside `{…}` of a string interpolation, and rename leaves the call inside it unchanged: applying the server's own edits then `phg check` gives `unknown function` |
| QA-N4 ADD-NOT-ATOMIC | ground-prep row 8 (QA sweep, N-4, reproduced 2026-11-16); not in KNOWN_ISSUES | P2 | see also R9-B-1 (the same verb, a different trigger). record only. `PHORJ_REGISTRY=https://127.0.0.1:9/index.json phg add Acme/Json` exits 1 ("registry index fetch failed") yet writes `"require": {"Acme/Json": "*"}` into `phorj.json`; every later `phg install` fails until `phg remove`. Same with a git source that is not a repository |
| LIVE-ROUNDTRIPS-NOWHERE | DEC-599 (cloud audit 2026-11-23); `scripts/gate-legs.tsv` row `cargo nextest run --all-features` | P2 (ratified 2026-11-23) | a gate that runs nowhere, not a wrong output: the live PostgreSQL, MySQL and mail round-trips self-skip on every machine, because no CI workflow sets `PHORJ_PG_TEST_DSN`, `PHORJ_MYSQL_TEST_DSN` or `PHORJ_MAILPIT_SMTP`. The fix: CI service containers for the three. |
| QA-N7 FORMAT-TRAILING-COMMENT | ground-prep row 8 (QA sweep, N-7); not in KNOWN_ISSUES | P3 | record only. `return a; // why` as the last statement of a body is moved after the closing `}`, outside the function; a trailing comment on an earlier statement moves to the next line. The help says "comment-preserving" (DEC-170) |
| R9-K6 FAULT-SKIPS-FINALLY | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth K6 | P1; awaits a ruling — does not block | Invariant 15: does a fault run pending `finally` and `using` cleanup? The VM skips it, the tree-walker and PHP run it. No register row yet. |
| R9-AE-14 CALL-DEPTH-VS-PHP | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth AE-14 | P1; awaits a ruling — does not block | the 4096 call-depth bound faults where PHP runs deeper: raise it, quarantine deep recursion, or disclose it (Conflicts, item 2). No register row yet. |
| R9-AE-2 SPLITONCE-EMPTY-SEPARATOR | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth AE-2 | P1; unblocked by DEC-632 (fault where either side rejects); re-probe first | native succeeds, PHP throws `ValueError`; row 9 flagged the fault kind as a decision (Conflicts, item 9). |
| R9-CJ-2 MATH-ROUND-NONFINITE | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth CJ-2 (= AE-6) | P1; unblocked by DEC-632; re-probe first | NaN, infinities and huge values: natives saturate, PHP warns and wraps; row 9 flagged the contract as a decision (Conflicts, item 9). |
| R9-AE-11 BASE64-DECODE-STRICTNESS | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth AE-11 | P1; unblocked by DEC-632; re-probe first | padding and whitespace are accepted differently from `base64_decode($s, true)`; row 9 flagged the direction as a decision (Conflicts, item 9). |
| MATCH-ARM-FAULT-LINE | found 2026-12-06 probing GENERIC-OPERAND-CHECKED-ARITH | P2 (proposed) | a runtime fault in a `match` arm body reports the ARM's line on the VM and the `match`'s line on the tree-walker (`runtime error at 17` vs `at 16`); stdout, the fault kind and the exit code agree, so the differential stays green (only `interpolation_fault_line_matches_between_backends` compares lines). Which line is right is the interpreter's by Invariant 2 unless a ruling prefers the arm's. |
| GENERIC-STRUCT-PATTERN-FIELD | found 2026-12-06 writing GENERIC-OPERAND-CHECKED-ARITH's regression | P2 (proposed) | `Holder<decimal> h; match (h) { Holder { v } => v + 1, … }` is rejected: the checker types a struct-pattern field of a generic class as the bare parameter (`found T and int`), while a variant payload of a generic enum takes the type argument. All legs agree (it never runs); whether such a pattern must type-check is unruled. The transpiler side already substitutes (`struct_field_kind`). |
| SORT-ALGORITHM-PARITY | found 2026-12-06 probing R9-AE-8; PENDING DEC-603 | P1 (proposed); awaits a ruling — does not block | the native sort and PHP's `usort` are different algorithms, so they agree only for a comparator that is a total order and has no side effects. A printing comparator prints different pairs, and a non-total comparator (`a <=> b` over floats with a NaN) returns a different order (60 floats: native `NaN 5.5 15.5 …`, PHP `3.5 NaN 2.5 …`). Call sequences, measured 2026-12-06 over 39 inputs, n = 2 to 32: the sequence equals `usort`'s for every already-sorted input up to 16 elements (n - 1 calls on both), for n = 2 and for a shuffled n = 3, and differs for reversed input from n = 3 and for most other inputs (32 reversed: 31 calls natively, 104 on PHP; 32 shuffled: 168 and 138). The NaN placement R9-AE-8 cannot fix in the comparator lands here. |
| LIST-DECIMAL-ORDER | found 2026-12-06 probing R9-AE-8; DEC-604 RULED (a) 2026-12-08 with DEC-631 | P1 (proposed); blocks: both halves ruled | `List<decimal>` `sort`/`sortDescending`/`min`/`max` and a `decimal` `minBy`/`maxBy` key are wrong on EVERY leg: the native comparator has no `decimal` arm (`_ => Equal`, so the list stays in input order), and PHP compares the bcmath strings with `strcmp` (`[10.5d, 9.25d, 100d, -2d, 9.3d].sort()`: native unchanged, PHP `-2 10.5 100 9.25 9.3`; `min` is `10.5` natively and `-2` on PHP). Same family as DECIMAL-ORDER (Q-0908-3), which only `<` carried. |
| VARIANCE-FORWARD-CLASS | found 2026-12-06 in the 3C of CLASS-DECL-ORDER (advisor: link-time variance) | P1 (proposed); DEC-605 RULED (a) 2026-12-10: emit the overridden return type — unblocked | an override that narrows its return type to a class declared LATER stops the PHP leg: `open class B extends A` with `open function make(): C` overriding `A.make(): A`, where `class C extends B`, runs on `phg run` and `--tree-walker` (`a`) and fails on PHP 8.6 and 8.5 with `Could not check compatibility between B::make(): C and A::make(): A, because class C is not available` (rc=255), in ANY source order: `C` needs `B` declared first, and declaring `B` needs `C` loaded, a cycle no declaration order breaks in one PHP file. Without the cycle (`make(): E`, `class E extends A`) an order exists (A, E, B) that the declaration order does not compute yet. Emitting the parent's return type for that override (`B::make(): A`) runs on both PHPs (probed). The fix changes the emitted PHP signature, so it is PENDING DEC-605 (Invariant 16). Parameter types of an override, if ever contravariant, would hit the same check. |
| HARNESS-PHP-NOTICES-HIDDEN | found 2026-12-03 while fixing FLOAT-POW-ZERO-NEGATIVE | P2 (proposed) | `php_n_args` in `tests/differential.rs` adds `display_errors=stderr` whenever it loads bcmath with `-d` (the cloud host runner), so a PHP notice or deprecation on stdout never reaches the compared output there; plain `php -n` (the toolchain image) prints it. No program output differs, but it hides defects of that class. |
| HARNESS-FAULT-KIND-NOT-COMPARED | found 2026-12-03 closing UNTYPED-CHECKED-OPERAND (a mutant survived) | P2 (proposed) | `agree_err_php` in `tests/differential.rs` checks only that PHP faults and prints the same stdout before it, so any PHP fault counts as parity: a `TypeError` from storing a float into an `int` property passed as parity with `integer overflow` while the checked helper was missing (three constructor mutants survived until the test printed the product). Older overflow tests that store into a typed property or return through a typed signature may pass the same way; comparing the fault message would close it. |
| R9-AE-7 MAP-KEY-INT-COERCION | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth AE-7; KNOWN_ISSUES (the Maps key-coercion notes) | P1; re-probe owed | an integer-like `string` key comes back as an `int` on the PHP leg, so using it as a `string` is a TypeError there while native runs. Disclosed as a caveat ("use plain string keys when transpiling", KNOWN_ISSUES' Maps notes) but never queued; row 9 graded it P2 (Conflicts, items 1 and 4). |
| R9-AE-10 BYTE-NATIVES-LOSSY | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth AE-10 | P1; re-probe owed | by rule 1's letter (row 9 graded it P2: Conflicts, item 1): U+FFFD natively, the raw byte in PHP. |
| R9-CJ-6 LOADER-ERRORS-NOT-IN-LSP | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth CJ-6 (= forge H6) | P2 | loader-stage errors (`E-UNUSED-IMPORT`) never reach the LSP, so `phg check` and the LSP disagree (DEC-252); no program output (row 9 graded P1: Conflicts, item 1). |
| R9-CJ-7 CHECK-JSON | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth CJ-7 (= gaps N9) | P2; re-probe owed | `phg check --json` prints human text on lex, parse and loader errors. |
| R9-BC-6 PARENT-ANCESTOR-TRANSPILE | ground-prep row 9 (hunters, 2026-11-16; gitignored report), gaps B/C-6 | P2; re-probe owed | `parent(Ancestor).m()` to a non-direct ancestor refuses to transpile with an uncoded error and no Invariant-14 disclosure: loud, not silent. |
| R9-B-1 ADD-OVERWRITES-MANIFEST | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth B-1 | P2; re-probe owed | `phg add` replaces an unreadable `phorj.json` with a fresh manifest and exits 0: data loss with no program output (Conflicts, item 6). See also QA-N4. |
| R9-B-9 VENDOR-NOT-PRUNED | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth B-9 | P2; re-probe owed | `phg install` and `phg update` never remove a dropped dependency from `vendor/`. |
| DISASSEMBLE-OVERLOAD-ORDER | KNOWN_ISSUES (row 9b V10: no queue row until now) | CLOSED 2026-12-09 (was P2) | `phg disassemble` permuted overload-set indices from run to run (Invariant 10); program output was stable. The sets are now numbered in the order their first declaration appears (free functions, then methods); `disasm_numbers_overload_sets_the_same_on_every_compile` compiles the overloading example 17 times in one process and compares the listings; `overload_sets_follow_declaration_order_on_every_compile` pins the method-set ids, which no listing shows; both red first, and a no-op sort of either map reddens one. |
| WHILE-LET-FORMAT-EXPANDS | found 2026-12-09 fixing IFLET-GUARD-EXPONENTIAL | P2 (proposed): the formatted program behaves the same; the user's source changes shape | `phg format` rewrites `while (var x = e [when g]) { … }` into the parser's desugar, `while (true) { if (var x = e [when g]) { … } else { break; } }`, because `Stmt::While` keeps no binding (the corpus-wide format of 2026-07-03, "purge -> from the .phg corpus", already rewrote the while-let examples of `examples/guide/loops.phg`). Fix: keep the binding on the loop node, as the if-let guard now is, then restore the examples |
| RANDOM-PHP-LEG-UNGATED | found 2026-12-09 fixing RANDOM-FULL-RANGE-PANIC | P2 (proposed): a test gap, no wrong output known | the byte-identity differential skips every program that imports `Core.Random`, because `uses_impure_native` (`tests/differential.rs`) flags the whole module for its OS-entropy `secure*` natives, though the seeded natives are `pure: true` and their PHP twin is meant to match; so no example or differential case ever ran the `__phorj_rng_*` helpers (two of RANDOM-FULL-RANGE-PANIC's three faults lived there). `tests/random.rs` now runs them for `intBetween`, `nextInt` and `nextFloat`; the fix is to judge a whole-module import by the members the program calls |
| CTOR-READS-PARENT-FIELD-BEFORE-FORWARD | found 2026-12-09 by the 6C of INIT-READ-VIA-STRUCT-PATTERN | P2 (proposed), needs DEC-661: every leg faults alike | a constructor body that reads an inherited field (`this.a`, or `match (this) { C { a: q } … }`) before `parent.constructor(…)` checks clean and faults on every leg (``no field `a` on `C` ``); `E-FIELD-READ-BEFORE-INIT` judges only the class's own fields. DEC-661 (a), recommended, extends it to inherited fields set by the parent constructor |
| R9-CJ-3 MATH-POW-DEPRECATION | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth CJ-3 (its P3 tail) | P1; re-probe owed; DEC-632 applies if still open | by rule 1's letter: on the PHP leg a PHP 8.5 deprecation line lands in stdout for a zero base and a negative exponent, which native does not print. Row 9 graded it P3. |
| HINT-FOO-ERROR-NAME | found fixing R9-K2 (2026-11-17), `grep 'class Foo implements Error' src/` | P2 (ratified 2026-11-17) | the hints of `E-THROW-TYPE` (two sites) and `E-CATCH-TYPE`, and `phg explain E-THROW-TYPE`, tell the user to write `class Foo implements Error`, a name `E-ERROR-NAME` (DEC-275) rejects; a diagnostic only, no program's output or exit changes. |
| REGEX-DUP-GROUP-NAME | found probing the fancy-regex 0.20 bump (2026-11-19), `src/ext/regex/reject.rs` | P0 (proposed 2026-11-19, ratification owed); awaits a ruling (DEC-589 PENDING, recorded 2026-11-20) — does not block | `Regex.matches(Regex.compileBacktracking(r"(?<a>x)\|(?<a>y)"), "y")` prints `dup true` on `phg run` and `--tree-walker` and faults on PHP (`invalid regex`: PCRE refuses a duplicate group name without `(?J)`). Same on fancy-regex 0.19.2 and 0.20.2: neither has an error path for a duplicate name (0.19.2 `parse.rs` overwrote the map entry). The reject scan's precedent (PCRE-refused syntax refused on every leg) points at a fix; the accepted-program change is the developer's call. |
| CTOR-OVERLOAD-ACCEPTED | found 2026-12-09 by 6C round 1 of INIT-READ-BEFORE-SET; KNOWN_ISSUES CTOR-OVERLOAD-ACCEPTED; PENDING DEC-634 | P0 (proposed): the default engine runs a program that checks clean to a wrong value, and the three legs disagree; awaits a ruling — does not block | `class P { int q = 3; constructor() {} constructor(int y) {} }`, then `new P(4)` checks clean: the VM gives an int, the tree-walker faults on the arity, PHP fatals on the redeclared `__construct`. |
| INIT-READ-AFTER-ESCAPE | KNOWN_ISSUES INIT-READ-BEFORE-SET (FIXED entry, "Not covered"); PENDING DEC-633 | P1 (proposed): every leg faults on a `this.f` read DEC-587 says is rejected; awaits a ruling on its scope — does not block | after `this` escapes the check counts every `mutable` field as set, so a mutable field the called method never sets is read unset (`int c0 = this.helper(); int c = this.m + 10;`). |

**B. Crash or hang (7)** — the no-crash contract of `docs/INVARIANTS.md`.

| Entry | Where | Grade | Note |
|---|---|---|---|
| DEEP-INPUT-CRASHES | audit plan row 5 | P1 | five abort paths (DAP on an ordinary `down(3000)` recursion, `format`, `lsp`, `Drop` of a deep tree, a trusted `Content-Length`); row 9's sleuth H-1 is its `Content-Length` item, still open on row 9's frozen commit (row 9b V08). **2026-12-09 deep review:** more abort paths of the same class in the parser and in the lifter's parser; detail withheld until the fix (DEC-645). |
| STACKDEPTH-deep-member-chain | KNOWN_ISSUES | P1 | by rule 1's letter (a crash); the entry grades itself P2, "pathological adversarial input only": Conflicts, item 1. |
| QA-N5 LIFT-DEEP-CHAIN | ground-prep row 8 (QA sweep, N-5, reproduced 2026-11-16); not in KNOWN_ISSUES | P1 | by rule 1's letter, the class of DEEP-INPUT-CRASHES (Conflicts, item 1). record only; same class as DEEP-INPUT-CRASHES, whose entry lists `format`, `debug --dap`, `lsp` and `Drop` but not `lift`. `<?php function f(): int { return 1 + … + 1; }` with 2,000 terms: `phg lift` aborts with `thread 'main' has overflowed its stack`, exit 134; 1,500 terms lift clean (the formatter's limit is about five times higher) |
| R9-H-4 RUNWITH-TIMEOUT | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth H-4 | P1; re-probe owed | by rule 1's letter (a hang; row 9 graded it P2: Conflicts, item 1): the `Process.runWith` timeout is not enforced while a grandchild holds the pipes. |
| R9-H-5 SERVE-SHUTDOWN | ground-prep row 9 (hunters, 2026-11-16; gitignored report), sleuth H-5 | P2; re-probe owed | one idle keep-alive client holds `phg serve` shutdown and a second Ctrl-C does not hard-kill; whether it ever ends on its own was not recorded. |

**C. Security (8)**

| Entry | Where | Grade | Note |
|---|---|---|---|
| SERVE-SLOW-REQUEST-HOLDS-WORKER | KNOWN_ISSUES (found 2026-12-09 fixing SERVE-IDLE-KEEPALIVE-STARVATION); PENDING DEC-642 | P1 (proposed): a denial of service anyone can trigger; awaits a ruling — does not block | the framing has only a per-read timeout, so a client sending a byte inside each timeout holds its worker without a bound (measured: past 9 s at `--timeout 2`); an interim bound is DEC-642, removing the exposure is DEC-638's serving model. |
| `serve` raw header lines | KNOWN_ISSUES; PENDING DEC-568 | P1; awaits a ruling — does not block | DEC-568. |
| DEP-ADVISORIES | KNOWN_ISSUES | P1 | by rule 1's letter (a security exposure). One advisory matters: `rsa` (a timing side channel), reached only through the non-default `mail` DKIM signer, with no patched release; `async-std` is never compiled. Conflicts, item 5. |
| QA-N9 COOKIE-ATTRIBUTE-INJECTION | ground-prep row 8 (`/cross-check` Q4-16, reproduced 2026-11-16); not in KNOWN_ISSUES; DEC-581 RULED 2026-11-17 | P1 | DEC-581 RULED (reject, like `setrawcookie`): the constructor faults on `;` `,` space and tab in `value` and `cookiePath` on every leg; build queued, it blocks. `Http.Cookie` guards CR/LF/NUL only (DEC-363), so a `;` in `value` or `cookiePath` adds cookie attributes, identically on the VM, the tree-walker, `--no-jit` and the transpiled PHP; PHP's own API refuses (`setrawcookie`) or encodes (`setcookie`) it. The reproduction is kept out of this public file by the developer's ruling of 2026-11-16; browser handling not tested |
| SERVE-SPILL | KNOWN_ISSUES (the `serve` body-spill item, "Spill temp files outlive the process"); audit plan row 5 | P1 (proposed 2026-12-09; was P2) | an earlier request's spilled body stays readable from a later one on the same worker, but only through a handle the app's own code forges (the entry: "not reachable without the app's own code forging a handle"); the spill files are never deleted. No remote exposure (Conflicts, item 10). **2026-12-09 deep review (G4-5):** the spill files ARE a remote exposure: any client can grow the server's disk without authentication, so it is a security exposure, P1 by the rubric (proposed; supersedes "No remote exposure" above); detail withheld until the fix (DEC-645). |
| PROCESS-OUTPUT-UNBOUNDED | `src/native/registry_modules/process_run/` `src/transpile/process_php.rs` `src/cli/preludes.rs` `tests/process_output_cap.rs`; DEC-654 RULED 2026-12-09; found porting the first real app (DEC-650) | CLOSED 2026-12-10 (was P1, ruled 2026-12-09, DEC-650) | class: memory exhaustion: `Process.run`/`runWith` held a child's whole output in memory, with no bound. Fixed by building DEC-654: `ProcessOptions.maxOutput` (64 MiB default, `0` = no bound); each pipe is drained by a reader thread that stops past the cap, the child is killed and the call faults naming the stream; the PHP helper reads at most `cap + 1` bytes per poll and throws the same text. Found on the way and fixed in the same change: the transpiled `runWith` pasted the options expression once per field, so a side effect in it ran three times in PHP and once natively (reproduced: four times with `maxOutput` added); the helper now takes the object once. Evidence: red first for the stated reasons (1001 bytes returned as a result with the cap off; PHP printed `making options` four times); `tests/process_output_cap.rs` (6 three-leg cases on PHP 8.6, `Core.Process` being quarantined from the differential) and 13 native unit tests, two of which prove by pid that the timeout and the overflow leave no child running; a hand probe of 7 programs agreed on VM, tree-walker, PHP 8.6 and 8.5 (exactly 64 MiB fits, 70,000,000 bytes faults on the plain `run`); mutants: 7 of 8 killed (native read off by one, no kill on overflow, no kill on timeout, `maxOutput` ignored, options pasted per field in PHP, PHP cap `>=`, PHP default 0); the survivor drops the PHP per-poll read bound, which the per-poll overflow check still catches: under `memory_limit=16M` a 200 MB writer faults cleanly 5 of 5 runs with and without it, so one poll overshoots by about a pipe buffer at most and no output test can see the difference (kept as the guarantee); a 60 MB capture before/after, 9 interleaved release runs: median 0.145 s vs 0.143 s, peak RSS 145,516 vs 145,632 KB, output identical. |
| SERVE-MAX-BODY-SIZE-INERT | `src/serve/settings.rs` (validated), `src/serve/framing.rs` (`MAX_REQUEST` hard-coded); KNOWN_ISSUES (the serve body-cap item) | CLOSED 2026-12-10 (was P1, proposed 2026-12-09) | class: a configured limit is ignored: `ServeConfig.maxBodySize` is range-checked and never reaches the framing, so a program that lowers the cap (UNIFIED-SPEC: "`ServeConfig.maxBodySize` as the cap") still accepts 8 MiB bodies. The framing already answers 413 above its own 8 MiB cap; the fix passes the configured cap to it. — **CLOSED 2026-12-10**: one cap in force, `native::http::body_cap`, set by `phg serve` from the resolved `max_body` before it binds; the framing's 413 and the body stash both read it, so a raised cap (the spec's "the cap", `>= 1`, no upper bound) is honoured too, which the 8 MiB stash had refused. Reproduced on the release binary first (`maxBodySize: 64`: 65- and 100000-byte bodies answered 200). `tests/serve_body_cap.rs` drives the shipped binary (`--address 127.0.0.1:0`): a lowered cap at a kept-alive and a fresh connection, single worker and pool; a raised 16 MiB cap takes 9000000 bytes and refuses one byte past it; the unset cap is 8 MiB at its edge. 3 of 4 red before the fix (the default case is the guard). Mutants (5 of 5 killed, each compiled): the CLI hand-off, the framing read, `>`→`>=`, the stash read, the settings resolution. Not tested: the `checked_add` on the frame length, reachable only where `usize` is 32 bits. Not measured: the one relaxed atomic load per request. A raised cap costs what it allows: the framing holds a body up to the cap in memory per worker, and a spilled body up to the cap stays on disk (KNOWN_ISSUES spill item). |

**D. Membership unconfirmed (21)** — the grade says whether it is a defect under rule 1, and at what grade.

| Entry | Where | Grade | Open point |
|---|---|---|---|
| SERVE-BUSY-CONNECTION-HOLDS-WORKER | KNOWN_ISSUES (found 2026-12-09 certifying SERVE-IDLE-KEEPALIVE-STARVATION); input to DEC-638 | P2 (proposed): latency only, no output or exit difference; measured p99 810 ms, max 2.81 s at 1000 req/s, 32 connections, 4 workers | a busy kept-alive connection is never idle for the yield's slice, so it holds its worker until the 100-request cap (~0.4 s under load) while queued connections wait one rotation per place; cap 25 gives 0.1 s steps (probe), the accept poll is not the cause | whether a perf row is a feature row under rule 1 (north-star open item); the remedy is DEC-638's serving model |
| HOOKED-WITH-STR-JIT | KNOWN_ISSUES (found 2026-12-07 in the 6C of SET-HOOK-DURING-CONSTRUCTION) | P2 (proposed): a JIT fallback to the VM, no output or exit difference; unmeasured (OWED) | a string `with` override on an extended class leaves the unboxed tier when any class set-hooks the name | whether a perf row is a feature row under rule 1 (north-star open item) |
| SERVE-STATUS-RANGE | KNOWN_ISSUES (found 2026-12-07 in the 3C of SERVE-REASON-PHRASE); PENDING DEC-607 | P2 (proposed): the wire carries the status the program wrote, every leg alike | `Response.text(1000, "x").serialize()` writes `HTTP/1.1 1000 `, a status line clients reject (RFC 9110: 100..599) | whether an out-of-range status is a programming error (fault, like DEC-363), clamped, or the program's own business |
| PARENT-CTOR-DEFAULT-ARGS | KNOWN_ISSUES PARENT-CTOR-DEFAULT-ARGS (found 2026-12-07 planning PARENT-CTOR-AS-CALL) | P2 (proposed): a valid program is refused, no output differs | `parent.constructor(1)` into `constructor(int x, int y = 4)` is refused (`expects 2 argument(s), found 1`) where `new A(1)` runs | whether a refused valid program is a rule-1 defect or a missing feature |
| XPKG-TYPE-PATTERN | KNOWN_ISSUES XPKG-TYPE-PATTERN (found 2026-12-07 probing MI-CROSS-PACKAGE-TRANSPILE) | P2 (proposed): a valid program is refused, no output differs | `match (x) { K k => … }` with `K` imported from another package is E-MATCH-TYPE on every leg, where `x instanceof K` runs | whether a refused valid program is a rule-1 defect or a missing feature **2026-12-09 deep review (S13):** the loader never rewrites a match-arm type pattern to its package either (LOADER-PATTERN-UNRESOLVED), same class. |
| STATIC-INIT-PACKAGE-SCOPE | KNOWN_ISSUES STATIC-INIT-PACKAGE-SCOPE (found 2026-12-08 certifying XPKG-STATIC-NAME) | P2 (proposed): a valid program is refused, no output differs | in a class of a non-`Main` package, a static field initializer cannot name a class: `public static int seed = A.base() + 1;` inside `A` is E-UNKNOWN-IDENT `A`, `= new Box(4)` with `import Lib.Box;` is `unknown function Box`, on every leg; the same class in `Main` runs (`4 8`) | whether a refused valid program is a rule-1 defect or a missing feature |
| UNKNOWN-NATIVE-BLAMES-MODULE | found 2026-12-06 (a probe misspelled `Math.negativeInfinity`) | P3 (proposed): a diagnostic's wording, no program's output or exit | `Math.negInfinity()` inside a list literal reports ``unknown identifier `Math` `` with the caret on `Math`, although `Math` is imported and used two lines above; the unknown name is the member | whether a misleading diagnostic is a defect under rule 1 at all |
| DIAMOND-EXPONENTIAL | KNOWN_ISSUES | P2: a cost exponential in diamond depth (18 stacked, about 12 s), never a crash; a hang only at depths no example reaches (Conflicts, item 2) | a hang, or a cost with a bound |
| LIBRARY-REACHES-MAIN | KNOWN_ISSUES | P1: every leg agrees on a symbol used with no import; DEC-671 RULED (a) 2026-12-10 — unblocked | refuse at check: a library resolves names from its own package and imports only |
| PLAYGROUND-PHP-WASM | KNOWN_ISSUES | split: the `STDOUT`/`STDERR` constants make transpiled logging programs fail under php-fpm and mod_php, P1, awaits a ruling (the entry leaves the emit choice OPEN, Invariant 14/16); the php-wasm 8.4 / 32-bit part is the playground's environment, not a leg, and left the queue at ratification | defect or missing feature |
| FORMAT-RAW-CONTROL-CHARS | found 2026-11-23 (release binary of `bfb42c08`) | P3 (proposed 2026-11-23): no output or exit difference, no security exposure | `phg format` rewrites a `\u{…}` escape of a control or invisible character into the raw character: `"\u{0}\u{1B}\u{7F}\u{200B}x"` becomes a literal NUL, ESC, DEL and zero-width space, and `"\u{C}page\u{C}"` a literal form feed (`\t`, `\n`, `\r` stay escaped). The formatted program checks and prints the same bytes, but the source file becomes `data` to `file(1)` and the characters are invisible in an editor, so an example that trims a form feed cannot be kept format-idempotent (hit adding one to `examples/guide/trim-ascii.phg`) |
| QA-N3 LSP-HOVER-COMPLETION-GAPS | ground-prep row 8 (QA sweep, N-3); partly KNOWN_ISSUES § LSP-PRELUDE-DEFINITION (the native-hover part) | P2: mostly missing LSP surface (Invariant 17); the constructor signature-help answer is wrong, still not program output | missing surface or wrong output: Invariant 17's 100 % rule is a completeness bar, rule 1 counts wrong behaviour. New part: hover null on an instance field and an imported enum variant; completion empty after a `var`-inferred local and after an imported enum (`editors/vscode/README.md` says `myVar.` lists members); signature help on `new Rect(` shows the class, not the constructor. Record only (ruled 2026-11-16) |
| QA-N8 HELP-AND-PACKAGING-DRIFT | ground-prep row 8 (QA sweep, N-8) | P2 (`phg extensions --help` exits 2; `phg add Acme/Greet@` is accepted), the rest P3 | help text and packaging, not program output: `phg extensions --help` exits 2; `phg serve --help` says `Connection: close` though the server keeps connections alive; `phg test --help` says "the current directory's `tests/`" but runs the enclosing project's; stale `.vsix` files beside a 0.7.0 `package.json` (MASTER-PLAN queues a rebuild); `phg parse` takes 64 s on a 500-term chain; lifter refusals print Rust debug text; `phg add Acme/Greet@` is accepted; the LSP `serverInfo` has no version; `phg --help` lists none of the four package-manager verbs `add`/`install`/`update`/`remove` (each has its own `--help`, exit 0; found 2026-12-05 preparing the launch README). Record only (ruled 2026-11-16) |
| QA-N6 LIFT-ECHO-BOOL-CALL | ground-prep row 8 (QA sweep, N-6, reproduced 2026-11-16); not in KNOWN_ISSUES | P1: a lifted draft prints `true`/`false` where its PHP source printed `1`/an empty line, a silent output change across the bridge (Conflicts, item 7) | whether the lift contract covers a bool-typed call: the LIFT-ECHO-INT fix (2026-09-05) promises "the text PHP prints" for int/bool LITERALS and only "a call wrapped" for calls. Today `echo $l->isBlocked()` lifts to `Output.print("{l.isBlocked()}")`: PHP prints `1` / an empty line, the draft prints `true` / `false` (`examples/lift/enums.php`, both engines) — a silent output difference between a PHP program and its draft. Proposed P1 or P2 if it is a defect. Record only (ruled 2026-11-16) |
| PKG-VERBS-HELP | KNOWN_ISSUES ("`phg --help` omits the four package-manager verbs", graded P1 there, open since 2026-07-25) | P2: a help listing, no program output; its KNOWN_ISSUES heading still says P1 (Conflicts, item 1) | missed by the 2026-11-13 seeding (in neither the tables nor the exclusions); found again by the 2026-11-16 QA sweep. A help listing, not wrong output: P1 under the old scale, likely not under rule 1 |
| R9-A-2 HTTP-CLIENT-REQUEST | ground-prep row 9 (hunters, 2026-11-16; gitignored report), inspect A-2 | UNCONFIRMED; P1 if reproduced on a feature build, else leave | a security-shaped gap in the `http-client` feature, named by class; the detail stays in the gitignored row 9 report. |
| R9-A-3 SESSION-STORE | ground-prep row 9 (hunters, 2026-11-16; gitignored report), inspect A-3 (= forge E-1) | UNCONFIRMED; P1 if reproduced, else leave | a security-shaped resource gap in the `serve` session store, named by class; the detail stays in the gitignored row 9 report. |
| R9-D-1 FETCH-AND-CONNECT | ground-prep row 9 (hunters, 2026-11-16; gitignored report), inspect D-1, D-2 | UNCONFIRMED; P1 if reproduced, else leave | a possible hang in `git fetch` and in SQL connect, named by class; the detail stays in the gitignored row 9 report. |
| LIFT-FINALLY-EXIT | found 2026-12-03 certifying step 1b (php86 plan, Fragile); not in KNOWN_ISSUES | proposed P3: no program output differs and nothing is silent, since the draft does not check | `phg lift` of a PHP `return` inside `finally` (legal in 8.5, deprecated in 8.6) emits the draft without a `lift …` refusal; `phg check` of that draft then fails `E-FINALLY-EXIT` with its hint (DEC-595). A PHP `break`/`continue` leaving a `finally` is already a PHP compile fatal. Needs a ruling: DEC-600 PENDING (Invariant 15): refuse at lift with a named reason the census can count, or keep emitting the draft (today). |
| PROJECT-FN-OVERLOAD-DUP-DEF | found 2026-12-03 certifying PHP-BUILTIN-FN-COLLISION; not in KNOWN_ISSUES; `src/loader/assemble.rs` (`E-DUP-DEF`) | P1 (proposed 2026-12-03, ratification owed): a shipped construct is refused, so the program's exit behaviour differs by layout; DEC-670 RULED (a) 2026-12-10: the loader keys an overload set as one symbol (one package, any files) — unblocked | FEATURES lists function overloading as shipped with no project caveat, and `examples/guide/overloading.phg` overloads free functions in a single file, but the same two `function count(int n)` / `function count(string s)` in any package of a project (`Main` included) fail at load: `duplicate definition of `count` in package `Main` (a name must be unique within its package) [E-DUP-DEF]` (test harness project, 2026-12-03). Either the loader keys an overload set as one symbol, or FEATURES and the spec disclose single-file-only overloading; which is a language question, so it needs a ruling before a fix. |

**E. Deep review 2026-12-09 (DEC-644: the launch waits for every P0 and P1 here)** — found by the 2026-12-09 deep review
(plan `docs/plans/2026-12-09-deep-review.plan.md`; raw reports and repros in the git-ignored `var/claude/deep-review/`).
Grades are proposals under the ratified rubric above: P0 = the default engine (`phg run`, VM + JIT) gives wrong output,
faults or rejects an ordinary program that checks clean. The shards proposed 1 P0; the rubric makes it 38.
Security rows give id, class, grade and file only (DEC-645): the trigger is published in the commit that fixes it.
Rows that extend an existing entry are folded into it (DEEP-INPUT-CRASHES, SERVE-SPILL, XPKG-TYPE-PATTERN), not
repeated. Each report's headed findings are here; the short P3 notes a report lists in a batch are not (they stay in
the review folder). **Note codes:** D = the default engine is wrong on an ordinary clean program (P0); T = the
tree-walker only; P = the PHP leg only; N = a non-default build; A = adversarial or extreme input; E = an edge input
in an ordinary program; L = a tooling command (lsp, format, test, build, lift, serve); R = the fix needs a ruling;
S = a security exposure. *re-probe owed* = verified by the review shard only, not re-run by the main session.
Of the 38 P0 rows, 14 are shard-verified only (*re-probe owed*); the rest were re-run by the main session on the release binary.

P0 (41; JIT-FLOAT-ARITH-UNKNOWN-OPERAND, PER-TASK-STATICS and SHUTDOWN-HANDLER-EXIT-LEAKS found 2026-12-09 after the review):

| Entry | Where | Grade | Note |
|---|---|---|---|
| STATIC-INIT-CROSS-CLASS-ORDER | `src/ast/static_owners.rs` | P0 (proposed) | D: checks clean, faults at startup on every leg; review S01-S08; re-probe owed (shard-verified only) |
| CONDITIONAL-FORWARD-LEAVES-ANCESTOR-UNSET | `src/ast/field_inits.rs` | P0 (proposed) | D: checks clean, parent field initializers skipped; review S01-S08; re-probe owed (shard-verified only) |
| CONVERSION-TOSTRING-UNCHECKED | `src/checker/calls/core.rs` | P0 (proposed) | D: checks clean for any argument, the VM faults; review S02; re-probe owed (shard-verified only) |
| GENERIC-METHOD-BOUND-UNCHECKED | `src/checker/calls/overloads.rs` | P0 (proposed) | D: a bounded generic method or class bound is not enforced; run-time "no method"; review S02; re-probe owed (shard-verified only) |
| UNIFY-KEEPS-NARROW-BINDING | `src/checker/calls/unify.rs` `src/checker/calls/overloads.rs` `src/checker/calls/ufcs.rs` `src/checker/calls/variants.rs` | CLOSED 2026-12-10 (was P0, proposed) | D: a later supertype argument is accepted; null reaches an `int`; review S02. Confirmed: `unify` binds a type parameter at its first occurrence (DEC-053) and accepted a later one related to it in EITHER direction, so `second(5, n)` with `int? n = null` checked clean, kept `T = int` and handed `null` to an `int` (VM `expected int, found null`, tree-walker `cannot apply Add to null and int`, PHP printed `1`), and `Dog d = second(new Dog(), animal)` reached `fetch` on a `Cat`. Probing past the review: the same hole sat in nested positions, which the one-line fix (drop the wider direction in `unify`) would have left open: `apply<T>(T x, (T) -> string f)` took a `(Dog) -> string` after `T = Animal`, `put<T>(T x, Box<T> b)` took a `Box<Dog>`, both faulting on a `Cat`. Fixed: once the bindings are final, every argument is re-checked against its parameter with the bindings applied (`fits_final`, `check_final_fit`), which uses `ty_assignable`'s own variance; at all four sites (generic functions and methods, UFCS, generic constructors, generic enum variants). A position still naming an unbound parameter, or holding the `Ty::Error` wildcard (a lambda's `new Result.Success(x)` leaves `E` unbound), is not decided and passes, as `unify` lets it. Cost, recorded as DEC-664 (PENDING): the rule depends on argument order (`second(5, n)` refused, `second(n, 5)` clean), `second(null, n)` is refused, and a contravariant function argument is refused as function types are invariant today (DEC-619). Workaround: `second<int?>(5, n)`. Tests: `src/checker/tests/generic_arg_fit.rs` (ten: the five refused shapes across the four sites, red before; the sound directions, a lambda with an unbound type argument, and two pins). Workspace 4029/4029 with the 8.6 oracle (the example corpus included). Mutants: the re-check always passing, the wildcard skip dropped, and each of the four sites switched off, each red. Not covered by a test: the UFCS receiver's own re-check (a flip inside the first parameter's type) |
| OVERRIDE-ARITY-UNCHECKED | `src/checker/collect/overrides.rs` `src/checker/collect/override_sigs.rs` | CLOSED 2026-12-10 (was P0, proposed) | D: an override with another arity checks clean; the VM reads the caller's stack; review S02. Confirmed on three legs: `Base b = new Sub(); b.m(1)` with `Sub.m(int a, int b)` overriding `Base.m(int a)` checked clean, the VM printed `2` (JIT on and off), the tree-walker faulted `method m expects 2 args, got 1`, PHP 8.6 refused the class ("Declaration … must be compatible"). The check compared parameters only at equal arity, only for one non-generic signature on each side, only against the nearest ancestor declaring the name in the AST. Probing past the review found the same hole through six more channels, each diverging the same way: an abstract or grandparent method; a generic method (`m<T>(T)` overridden by `m<T>(T, T)`, by `m(int)`, or by `m<T>(T) -> string` over `-> int`); an overload set that drops a parent overload (a class declaring the name replaces the whole inherited set, `inherit.rs` `or_insert_with`, so `b.m("x")` reached the `int` body); the second `extends` branch of a two-parent class; a parent whose method comes from a trait; a trait's `abstract function` answered with another arity. Already refused, unchanged: an interface (`one_sig_conforms`, exact), a non-`open` static, two parents both declaring the name. Agree on every leg, kept clean: a dropped, kept or changed default (filled from the static receiver). Fixed: `E-OVERRIDE-SIG` requires the same arity, an answering overload with a fitting return for every parent overload (a generic position stays generic; child method type parameters matched by position), against every ancestor whose method table carries the name, and for each trait abstract requirement. Tests `src/checker/tests/override_arity.rs` (7; red first for `got []`); full workspace `--all-features` with the 8.6 oracle 4036/4036; seven mutants (simple arity, coverage arity, nearest ancestor only, trait requirement off, generic position accepts anything, parameter types ignored, return always fits) each compile and redden a named test, restored byte-exact. Follow-up the same day (the 6C review named three unprobed shapes; each diverged on the fixed binary, the VM printing a value): a two-parent class resolving `m` with `use A.m;` and `exclude B.m;` or `rename B.m as m2;` while `B.m` takes another arity (`B b = new Sub(); b.m(1, 2)`: VM `101`, tree-walker "expects 1 args, got 2", PHP fatal), because the walk read the class's declared members, not its resolved method table; a class method replacing a concrete trait method that the trait's own body calls (VM `2`, PHP ArgumentCountError), because only `abstract` trait methods were checked; `m<U>(List<U>)` overriding `m<T>(T)` (`b.m(5)`: VM and tree-walker `3`, PHP fatal), because a generic parent position accepted any generic child position. Fixed: the walk covers every name of the resolved table (an inherited entry skips the ancestor it was copied from and that ancestor's own ancestors), every method of a used trait, and parameters match the child's type parameters to the parent's by position when the counts agree; a return-overloaded set (same parameters, distinct returns) needs one answering overload with a fitting return; a concrete trait method the class does not declare is left to `E-MI-CONFLICT` (one diagnostic per clash). 5 more tests, the three shapes red first for `got []` (12 in all); full workspace `--all-features` with the 8.6 oracle 4041/4041; thirteen mutants (the seven above re-anchored, plus resolved walk on declared names only, concrete trait methods off, an undeclared concrete trait method checked, the inherited-entry skip off, every answering overload must fit, positional matching of type parameters off) each compile and redden a named test, restored byte-exact. Second follow-up (6C review of the first): a resolution clause between two traits (`use T1.m;`, `exclude T2.m;`, `rename T2.m as m2;`) or between a trait and a parent (`use Base.m;`) while `T2.run` calls `this.m(1, 2)` checked clean, the VM printed `101` and the tree-walker faulted ("expects 1 args, got 2"); PHP printed `101` for the two traits and refused the class for the parent. The trait check had skipped every concrete trait method the class does not declare; it now skips only an unresolved clash (`class_method_origins` conflicts, `E-MI-CONFLICT`'s). 1 more test, red first for `got []` (13 in all); fourteen mutants (the undeclared-concrete mutant replaced by two on the clash skip: skip every undeclared name, skip nothing) each compile and redden a named test, restored byte-exact. Conservative refusals recorded in KNOWN_ISSUES (permuted type parameters, a concrete parent position widened to a child type parameter). Left: DEC-665 PENDING (PHP's extra defaulted parameters); DEC-666 PENDING (a resolution clause over two signatures); VM-VIRTUAL-CALL-ARITY-UNGUARDED (regrade proposed, taken next) |
| VM-VIRTUAL-CALL-ARITY-UNGUARDED | `src/vm/exec.rs` `src/vm/runtime_class.rs` `src/value/faults.rs` `src/interpreter/call.rs` | CLOSED 2026-12-10 (was P1, proposed 2026-12-10, was P2 proposed: the checker missed the class twice, so each miss was silent wrong output on the default engine) | D: the VM runs a dispatched method with the argument count the static signature passed and never compares it with the callee's arity, where the tree-walker faults ("expects N args, got M"); a mismatch reads the caller's operand stack as parameters (silent wrong output). Found by OVERRIDE-ARITY-UNCHECKED. First graded P2 on the claim that no program checking clean reaches it; that claim was false twice (the first fix missed three channels, its follow-up a fourth through trait resolution clauses), each found only by review, so a run-time guard closes the arity part of the class (a type- or shape-narrowing override stays the checker's alone). Fixed: `CallMethod` compares the resolved method's arity with the site's argument count on a cache miss of a non-overloaded method, before the site's inline cache is filled (a hit skips it, so the cache holds only checked targets), and faults with the tree-walker's text, now one helper `faults::method_arity` both legs call (Invariant 4). The JIT already declined a mismatched site (`src/jit/analyze/mod.rs`, `Unsupported`, the VM renders the fault); `CallValue` already checked; hooks have checker-fixed arities. Test `src/cli/tests/virtual_arity.rs`: a sound override is checked, then `Sub.m` gains or loses a parameter in the checked AST, and the tree-walker and the VM (JIT on and off) run that same program; the two errors must be equal, through a `Base` receiver in a hot loop, an exact `Sub` receiver the JIT compiles while the arities agree, and a single call that never hits the cache. Red first: the VM printed `1400`. Four mutants (guard off, guard on cache hits only, `this` slot off by one, a VM-only fault text) each redden it, restored byte-exact; full workspace `--all-features` with the 8.6 oracle 4043/4043. Perf: release binaries before and after, 7 interleaved runs pinned to one core, 3M virtual calls: monomorphic site median 491.8 ms -> 465.3 ms, a site alternating two classes (a cache miss per call, so the check runs every call) 889.8 ms -> 893.7 ms, no measurable cost [Inferred: shared cloud VM, within noise]. No example: no program that checks clean reaches the guard. Follow-up the same day (6C review): the first version filled the cache before the check, so a failed check left the mismatched target cached and a later call of that site on the same `Vm` would skip it; no shipped path re-enters a site after such a fault (every entry point consumes its `Vm`, and only a `throw` is caught), so it was latent. Fixed: the check runs before the fill. An overloaded set needs none: its selector keeps only candidates of the call's argument count, so a mismatch is "no overload of `m` matches" on both legs. Tests: `src/vm/tests_arity.rs` drives the run loop twice on one `Vm` (red first: round 2 ran to completion), `an_overloaded_virtual_call_with_the_wrong_arity_matches_no_overload_on_every_leg`, and `the_exact_receiver_loop_runs_on_the_jit_while_the_arities_agree`, which proves the JIT serves `hot2` (`hits > 0`; red when the receiver is a `Base`, which the JIT declines). Mutants: guard off, fill before check, `this` slot off by one, a VM-only fault text. The perf figures above are wall-clock medians of `phg run` on the release binary, not `phg benchmark`. Coverage, from the op side: every op that carries an argument count (`compiler::stack_effect`) is baked (`Call`, `CallParent`, `SpawnCall`, `MakeInstance`, `MakeEnum`), filtered by argument count in the overload selector (`CallOverload`, `CallStaticOverload`), or checked (`CallValue`, and now `CallMethod`); `CallNative` has fixed arities; late static binding (`Self`) is specified but not built. No `Vm` outlives a non-throw fault anywhere in the workspace (every entry point consumes it, the playground's included) |
| DB-NAMING-FACT-IGNORES-MATCH-BINDERS | `src/checker/desugar_db_facts.rs` | P0 (proposed) | D: a match binder inside a lambda takes the outer connection's naming; review S03; re-probe owed (shard-verified only) |
| GENERIC-NARROW-ERASED-ARGS-UNCHECKED | `src/checker/generic_narrow.rs` `src/checker/matches.rs` `src/checker/expr/operators.rs` `src/checker/stmt/narrow.rs` | P0 (proposed); the sound part FIXED 2026-12-10, the residual waits on DEC-667 (PENDING), so it does not block (north star rule 1) | D: members of a narrowed generic class are untyped; the VM rejects the clean program; review S03. Confirmed on the release binary before the fix: a type pattern (`Box b => b.v + 1`), `instanceof Box` and `x as Box` over `Box<int> | Other` checked clean, the tree-walker and PHP 8.6 printed the sum, and the VM (JIT on and off) refused the program at compile time (`cannot infer type of field `v``, or `cannot infer numeric type of` followed by an AST dump); over `Box<string> | Other` the same programs checked clean, the VM refused them, the tree-walker faulted `cannot apply Add to string and int` and PHP printed `8`. All three narrowing sites built `Box<…erased…>`, which every check accepts. **Fixed:** a narrowing takes the class's type arguments from the value's static type when every member that could hold an instance of the class is that class with one and the same argument list (`Box<int> | Other`, `Box<int> | int`, `Box<int>?` in a `match`, `Bag<int> & Tag`); a second `Box<…>` member, a subclass of `Box`, an interface or class some subclass of `Box` also is, a type parameter or an erased type keeps them erased, as before. So the `Box<int>` programs run on every leg (the VM types `b.v` through the reified operands) and the `Box<string>` ones are refused at check. Probed on all five legs after the fix (check, VM, `--no-jit`, tree-walker, PHP 8.6), every one agreeing: `string` concatenation, `float` arithmetic and display, `int` `/` and `%`, a class payload (`b.v.n + 1`), a `List<int>` payload (index and `foreach`), `decimal` with a literal operand, `x is Box`, and `if (var b = x as Box)` / `while (var b = x as Box)`. The one split left was an `int` overflow on such a member, which the PHP leg computed with the bare operator: GENERIC-NARROW-PHP-CHECKED-ARITH, CLOSED 2026-12-10. Pinned by `src/checker/tests/generic_narrow.rs` (3 tests) and `a_generic_class_narrowed_from_its_static_type_is_a_vm_operand` (`tests/differential.rs`, three legs with the expected output); six mutants of the helper, five red; the sixth (a type parameter not erased) is equivalent: a type parameter cannot be a union or intersection member (refused), and a lone `T` names no argument list. **Residual (DEC-667):** a narrowing from a type that does not name the arguments (`Shape s`, then `s instanceof Bag` or `Bag b =>`) still erases them; `b.v + 1` over a `Bag("7")` checks clean, the VM refuses it, the tree-walker faults and PHP prints `8`. What such a member should be is a language decision. |
| GENERIC-NARROW-PHP-CHECKED-ARITH | `src/transpile/kinds_reified.rs` `src/transpile/driver.rs` `src/checker/resolutions.rs` `src/checker/expr/core.rs` `src/cli/pipeline.rs` | CLOSED 2026-12-10 (was P0, proposed) | found 2026-12-10 probing GENERIC-NARROW-ERASED-ARGS-UNCHECKED. A member of a generic class read through a narrowing (type pattern, `instanceof`, `as`) had no operand kind on the PHP leg: `match (x) { Box b => Output.printLine("{b.v * b.v}"), … }` over `Box<int> | Other` with `new Box(4000000000)` faulted `integer overflow` on the VM (JIT on and off) and the tree-walker, and PHP 8.6 printed `16000000000000000000`. The transpiler typed operands from annotations alone. It now reads the checker's proved operand types (`Reified.operands`, the table the VM compiler already falls back on) for a `Call`/`Member`/`Index` whose annotated kind is unknown; a key visited with two different types, or once with a type that is not an operand (a type parameter, `Error`), is never used (`Reified.operand_conflicts`). A postfix node is keyed at its own operator token, so `f().u` never reads `f()`'s record; a synthesized `toString` wrapper keeps its annotated `string` kind; `?.` UFCS on an `int?` receiver into a generic function, plain UFCS on a generic function and a generic `Iterator<int>` (lowered `for` and a direct `next()`) all overflow alike (each probed on every leg). Further probes agree on every leg: a narrowed `bool`, `float` and `decimal` member in interpolation, `==` and arithmetic, and `int` overflow through unary `-`, `**`, `*=`, `+=` and `-`. Every PHP emit path passes the table (`transpile_program`, `transpile_source`, `phg benchmark`). Corpus: with the read off, the emitted PHP of every tracked example is byte-identical to the pre-change binary's; with it on, 19 files change: interpolation of a now-known `int`/`string` (16) and three `int` operands outside narrowing that took the bare operator (guide/debug-dump, guide/enums-backed, guide/is-narrowing) now checked; each prints the VM's output on PHP 8.6 and 8.5. `phg benchmark`'s PHP section now emits the checked operation where it emitted the bare one; the microbench compares hand-written PHP (`bench/micro/`) and is unaffected. Pinned by `a_narrowed_generic_member_overflows_on_every_leg` (red before: "phorj faults but PHP exited 0"), `narrowed_generic_members_of_every_shape_agree`, `cmd_transpile_types_a_narrowed_generic_member_from_the_checker` and the two `kinds_reified` unit tests (`m7_emitter_uses_correctness_helpers` now pins the `__phorj_div` fallback on `(a as float) / (b as float)`: its erased-generic operand is proved `int`); seven mutants each make it fail (a non-operand visit not marked, the fallback off, `Int`/`Float` swapped in the type map, conflicts kept, a conflict never recorded, and each of `transpile_program` and `transpile_source` on the empty table) |
| COMPILE-ERROR-DUMPS-AST | `src/compiler/cty.rs` `src/compiler/cty_call.rs` | P3 (proposed) | a VM compile error `cannot infer numeric type of …` prints the expression as a Rust `Debug` dump of its AST (seven sites); it is reached only when the checker accepted a program the compiler cannot type, itself a defect, so no correct program sees it |
| STRUCT-PATTERN-REFUTABLE-FIELD-DISCHARGES | `src/checker/matches.rs` `src/checker/matches_cover.rs` | CLOSED 2026-12-10 (was P0, proposed) | D: exhaustiveness accepts a refutable struct pattern; every leg faults at run time; review S03. Confirmed on the release binary: `match (sh) { Circle { r: 0 } => "dot", Square q => "square" }` over `Circle | Square` checked clean, and on a `new Circle(3)` the VM and the tree-walker faulted `non-exhaustive match at runtime` and PHP 8.6 threw `UnhandledMatchError`. Cause: the `Type`/`Struct` arm of `check_match` pushed the class into the covered set whenever the arm was unguarded, without the all-fields-irrefutable test the `Variant` arm applies, against the rule KNOWN_ISSUES states. Fixed: a struct pattern covers its class only when every field sub-pattern is a binding or `_` (a nested struct or type pattern is refutable, as for a variant payload); a guarded one is still a guarded shape, so the `E-MATCH-GUARD-EXHAUST` hint holds. The repro is now refused `non-exhaustive match: missing Circle`. Tests `src/checker/tests/struct_pattern_exhaustive.rs` (4; red first for `got []`): refused with a refined field, alone or beside a refined and then covered `Square`, and with one refined field among bindings (`Pt { x: 0, y }`); still clean with bindings, renames, `_`, or a refined arm before a covering `Circle c` or `Circle { r }`; a guarded struct arm names the guard. `check_match`'s file passed its 619-line ratchet row, so the union-coverage report and the sealed member set moved to `matches_cover.rs` (row lowered to 542). Mutants: struct pattern always total, `any` for `all`, guarded shape dropped, type pattern never total, each red, restored byte-exact; full workspace `--all-features` with the 8.6 oracle 4049/4049 (the two-field test added after, 4/4). Checker only: transpile, lift and the VM are unchanged, and the LSP runs the same check. The other irrefutable position cannot carry a refined field: `var Circle { r: 0 } = c` is a parse error (a destructuring field takes a binding name only). No example: a refused program cannot be one |
| OVERRIDE-WIDENS-THROWS | `src/` | P0 (proposed) | D: a checked exception escapes through a base-typed call, `using` or `foreach`; review S04; re-probe owed (shard-verified only) |
| TOSTRING-THROWS-ESCAPES | `src/checker/program/attributes_invoke.rs` | P0 (proposed) | D: a `#[ToString]` that throws escapes through interpolation; review S04; re-probe owed (shard-verified only) |
| DO-WHILE-CONTINUE-TOTALITY | `src/checker/program/totality.rs` | P0 (proposed) | D: an `int` function can return nothing; review S04; re-probe owed (shard-verified only) |
| TYPENAME-PRIMITIVE-UNION-NULL | `src/checker/reflect.rs` | P0 (proposed) | D: a `string`-typed call yields null; review S04; re-probe owed (shard-verified only) |
| ALIAS-SURVIVES-IN-EXPRESSIONS | `src/checker/rewrite_alias.rs` | P0 (proposed) | D: a type alias inside an expression is never expanded; the VM faults; review S04; re-probe owed (shard-verified only) |
| UFCS-REPLACEMENT-IS-A-STALE-CLONE | `src/checker/rewrite_ufcs_fill.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: a UFCS call relying on a default parameter or variadic packing panicked the VM; review S04. Fixed for the whole combined rewrite map: a recorded site is rebuilt from its LIVE children, so a converting cast, a member-imported function and the `?.` arm-body arguments are fixed too (`a_rewritten_call_site_keeps_the_filled_and_packed_live_children`); CD-27 ended |
| DATE-PARSE-ACCEPTS-IMPOSSIBLE-DATES | `src/cli/preludes.rs` | P0 (proposed) | D: Feb 31 is rolled into March instead of null, on every leg; review S05 |
| VM-PROPAGATE-SKIPS-FINALLY-USING | `src/compiler/expr/calls.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: `expr?` returned past an enclosing `finally`/`using` on the VM (a bare `Op::Return`). It now leaves them as a `return` statement does: handlers popped, `finally` blocks run with the `Failure` spilled to a `$ret` local (`propagation_runs_every_enclosing_finally_and_using`, four shapes including a `?` in a catch body under a `finally`, three legs; sabotage: the bare return reddens it) |
| VM-STRUCT-BIND-LAZY | `src/compiler/matches.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: struct-pattern bindings were re-read on the VM after a mutation (a guard, the arm body, a lambda capture). A binding whose path reads a `mutable` field, an inherited field or a field outside the class's own table is now loaded once into a slot of its own when the arm matches (`materialize_field_bindings`), in free functions, methods, constructors and lambdas; enum-payload and own-immutable-field paths keep the re-extraction, byte-identical (283 of the 285 examples `phg disassemble` accepts give the same bytecode; the two others are the overloading programs of DISASSEMBLE-OVERLOAD-ORDER, which differ run to run before the change too). `struct_pattern_bindings_are_read_once`, three programs (the third also covers a trait's `mutable` field and a match on `this` in a constructor), three legs; sabotage of the predicate, the guard-fail pops, the collapse pops and the own-field check each reddens it; a struct pattern cannot name a hook property (E-STRUCT-FIELD-UNKNOWN on every leg), so the raw `GetField` never skips a hook; perf: mutable-field bench ratio 0.983 (interleaved A/B, core-pinned); an inherited immutable field also takes the eager load, unmeasured (OWED) |
| VM-CTOR-RETURN-BARE-JUMP | `src/compiler/stmt/core.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: a `return` in a constructor was a bare jump to the end of its body: the VM skipped its `finally`, left its `catch` handler installed, and left its locals on the stack, so the next parent's body (multiple inheritance) read the wrong slots and one shape panicked. It now unwinds like `break`: the body's `try`s are left, and a body another parent's body follows is its own scope, popped on both paths (`constructor_return_unwinds_like_break`, seven shapes, six through two parents, among them a `return` from an if-binding, a range loop, a `using` block and a let-else; sabotage of each of the three parts reddens it). A single-parent constructor whose `return`s sit outside any `try` compiles to the same bytecode as before; a multiple-inheritance body other than the last now pops its locals on exit (not measured) |
| VM-CTY-FOLLOWS-LHS | `src/compiler/cty.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: int-left arithmetic mixing a decimal faulted on the VM (Invariant 7): `(2 * d) * 3` typed the inner product `int` and the outer `*` emitted `MulI`. `ctype` now joins both operands of `+ - * / %` the way `expr/binary.rs` picks its op (a decimal on either side is a decimal). `int_left_arithmetic_with_a_decimal_operand_is_decimal`, three legs, red first; sabotage of the right-operand probe reddens it; the 285 disassemblable examples give the same bytecode before and after; review S06-S19 |
| DEBUG-DUMP-DROPS-CLOSING-BRACE | `src/ext/debug/natives.rs` | CLOSED 2026-12-09 (was P0, proposed) | `wrap_container` appended the close and then `trim_end_matches(close)`, which ate every trailing `}`, so on the native legs a map whose last value is a map or an instance lost one `}` per level (`{ "a" => { "b" => 1 }`), while PHP's `__phorj_debug_wrap` printed it right; and the inline-or-wrap threshold measured the short string, so a 61-byte form stayed inline. The inline form is now built directly, as the PHP twin does. Tests: `a_brace_container_ending_in_a_brace_keeps_every_closing_brace` (unit, with the 61-byte case) and `debug_dump_of_nested_brace_containers_keeps_every_brace` (three legs); red first, and a mutant dropping the trailing space makes five fail |
| COOP-ONSHUTDOWN-NEVER-RUNS | `src/interpreter/coop.rs` `src/vm/coop.rs` `src/green/exec.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: `Runtime.onShutdown` never ran in a program that uses concurrency, on either native leg (the PHP leg is excluded for concurrency): neither cooperative driver ran the handlers. Both now run them after `run_loop` returns, however the program ended (clean, `Runtime.exit`, fault, deadlock), as the synchronous paths do: `green::exec::run_end_phase` abandons every task still ready or blocked (`Scheduler::abandon_all`, so nothing of the ended program runs again) and drives each handler as its own task built by the driver (`Interp::for_task` / `Vm::new_cooperative` + the engine's one-handler runner), abandoning what a handler left before the next, so a handler that blocks forever is reported on stderr and the next one still runs, as on the synchronous paths (the 6C probe found a single handler task dropped every handler after a blocked one); the program's result stands. Tests: `tests/coop_end.rs` (seven, on the binary, literal stdout, exit code and stderr per leg, all red before the fix) and `green::exec::tests::the_end_phase_runs_only_the_handlers`; mutants: either driver's exit mapping, the VM handler phase skipped, `abandon_all` skipped, only the first handler task run, each red; keeping `coop.spawned` is an equivalent mutant (the id is gone from `ready`, so the executor never runs). A handler reads the run's statics (PER-TASK-STATICS below) |
| COOP-EXIT-LEAKS-SENTINEL | `src/interpreter/coop.rs` `src/vm/coop.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: `Runtime.exit(n)` in a program that uses concurrency printed `runtime error: __phorj_exit__:n` and exited 1 on both native legs: the cooperative drivers passed the clean-exit sentinel on as a fault. Both now map it to a clean completion with that code. `run_loop` stops at the first task that ends in an error, so an exit in any task ends the program at once (PHP `exit()`); a task spawned in the same resume never runs. Tests and mutants: with COOP-ONSHUTDOWN-NEVER-RUNS |
| SHUTDOWN-HANDLER-EXIT-LEAKS | `src/interpreter/mod.rs` `src/vm/shutdown.rs` `src/green/exec.rs` `src/diagnostic.rs` `src/cli/run_exit.rs` | CLOSED 2026-12-09 (was P0, proposed: the legs split) | found 2026-12-09 certifying COOP-ONSHUTDOWN-NEVER-RUNS. `Runtime.exit(9)` inside a `Runtime.onShutdown` handler (block body; an expression body is refused as `() -> never`): the VM and the tree-walker print `phg: a Runtime.onShutdown handler faulted (__phorj_exit__:9); continuing shutdown`, run the next handler and exit 0, with or without `spawn`; the transpiled PHP exits 9 and runs no later handler. DEC-238 makes `Runtime.exit` PHP's immediate `exit()`, so the native legs are the wrong ones. PART FIXED 2026-12-09: after a clean end or a `Runtime.exit`, on both native legs, with or without `spawn`, a handler's `Runtime.exit(n)` (or one in a task the handler spawned) now ends the shutdown: no later handler runs, nothing is reported, and `n` is the exit code, as on the PHP leg. Basis: DEC-238 (`Runtime.exit` is "the PHP exit() semantic") and DEC-497 (`onShutdown` maps to `register_shutdown_function`, "byte-identical on all three legs"); PHP 8.6 probed: `exit(9)` in a shutdown function after a clean end, after `exit(4)` or after a fatal error exits 9 and skips the later functions. The handler runners return the code (`run_shutdown_handlers` -> `Option<i64>` on both engines, `green::exec::run_end_phase` -> `(String, Option<i64>)`, a coop handler task hands its handler's exit back as the sentinel so `run_end_phase` reads one signal). Tests: `tests/shutdown_exit.rs` (five, the four first red before: the binary on a file per engine, the `-e` entry points, the PHP leg without concurrency, and an exit in a task a handler spawned) and `green::exec::tests::the_end_phase_runs_only_the_handlers` (a third handler after an exiting one); mutants: fourteen (each engine's runner running every handler or reading the exit as a fault, each sync and coop result ignoring the code, `run_end_phase` continuing after an exit, a coop handler task dropping its exit), each red; the two that survived the first run (a concurrent program that itself ends with `Runtime.exit`) got the fifth test. CLOSED 2026-12-09, the fault case: a fault in the program (or in a task) followed by a handler's `Runtime.exit(n)` kept exit code 1 on the native legs, where PHP 8.6 reports the fault and exits `n`. The run-failure channel now carries the code: `Faulted` is `Box<Fault>` (`diag`, `stdout`, `exit: Option<i64>`), each engine's sync and coop fault path fills `exit` from its handler runner, `RunFailure` carries it, and `RunFailure::status()` (the handler's code, else 1) is what `phg run <file>`, `phg run -e`, a built binary and an accepted `phg serve`-to-`phg run` switch exit with (the switch, `src/cli/serve_cli.rs`, is offered only when stdin and stderr are terminals, so no test reaches it). The fault is still reported first and no later handler runs. Tests: `tests/shutdown_exit.rs` three more (a fault then a handler exit, on a file and with `-e`, a task fault then a handler exit, a fault with no handler exit still exits 1), the first two red before; `tests/build.rs` `built_binary_exits_with_a_shutdown_handlers_code_after_a_fault`. Mutants: eleven (`status()` ignoring the code, each engine's sync fault path and coop fault arm dropping it, each of the four `run_exit` closures dropping it, and both `src/main.rs` exits back to 1), each red |
| TREEWALK-FAULT-LINE-AFTER-HANDLERS | `src/interpreter/mod.rs` | CLOSED 2026-12-09 (was P2, proposed: the trace only, like TRACE-FRAME-NAMES) | found 2026-12-09 probing SHUTDOWN-HANDLER-EXIT-LEAKS. With `Runtime.onShutdown` handlers registered, a fault in `main` was reported by the tree-walker at the line of the last handler that ran (`runtime error at 8`, `div line 8`, where the VM said 5): `run_program_main` ran the handlers before building `main`'s result, and the frame snapshot then read the live frames the handlers had moved. The result, frames included, is now built first. Test: `tests/shutdown_exit.rs` `a_fault_keeps_its_own_line_when_shutdown_handlers_run_after_it` (red before on the tree-walker only); mutant: the handlers run before the snapshot again, red |
| PER-TASK-STATICS | `src/interpreter/coop.rs` `src/vm/coop.rs` `src/interpreter/mod.rs` `src/vm/mod.rs` | CLOSED 2026-12-09 (was P0, proposed; the sharing half's basis is inferred, ratification PENDING as DEC-662) | D: each green task built its own engine with its own statics: a `static mutable int n` set to 10 by `main` read 0 in a spawned task, the task's write never reached `main` (both legs printed `task sees 5`, `main sees 10`), and a computed `static int n = seed()` read `unit` in a spawned task, a value that is not an `int`. Every task of a run now shares ONE store (`Interp::statics` is an `Rc<RefCell<HashMap>>`, the VM's an `Rc<RefCell<Vec>>`): the driver builds it, task 0 moves its collected literals into it before the computed initializers run, every spawned task and every shutdown handler task adopts it. The synchronous paths own the only reference, so nothing else changes. Basis: no ruling names statics under concurrency. A computed static reading `unit` as an `int` is unsound on its own; that tasks SHARE statics is inferred from UNIFIED-SPEC E-8 ("Uncolored Go-style `spawn`+channels": goroutines share package state), DEC-130 (single-threaded, "Rc-shared heap"), the spawn forms that already ran inline in the spawning task and so shared its statics, and LI-A4's deferral list (`docs/research/full-audit/raw/P-plan-verdicts.md`), which named per-task statics a gap to close; DEC-662 asks the developer to ratify it. Tests: `tests/coop_end.rs` (three red before the fix: tasks share writes, a computed static is set once for every task, a handler reads what the program wrote; a fourth, literal statics in every task, passes before too and guards the seeding line); mutants: each of the seven sharing sites dropped (spawned task, task 0's store and its seeding, handler task, on both engines), each red. Perf (Invariant 11): a loop of 5 million static reads and writes (`phg benchmark`, median of 101, interleaved, release builds before and after): VM 683/707 ms before, 685/673 ms after, unchanged within noise; tree-walker 2056/2045 ms before, 2143/2129 ms after, about 4 % slower [Inferred: two pairs, at the edge of this run's noise, the VM alone spread 673-707 ms; the cause, the `RefCell` borrow on each access, is not measured]; the tree-walker is the oracle, the default engine (VM + JIT) does not pay it |
| JIT-MOD-BAND-SLOT-REUSE | `src/jit/analyze/mod.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: the JIT computed `-7 % 4` as 1; review S09. The `RemI`-by-pow2 sign proof counted `SetLocal` writers only, while a block-scoped slot freed and re-pushed is written by the push; the proof now also requires the slot never popped after the entry prefix (`depth_at`). `range_acc` admits no `Pop` in its prefix, probed clean (`rem_by_pow2_on_a_reused_slot_keeps_the_sign`) |
| JIT-NEG-FLOAT-AS-INT | `src/jit/analyze/mod.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: float negation in a JIT graph panicked or read float bits as an int; review S09. `Op::Neg` serves both kinds: analyze keeps the operand kind, emit uses `fneg` for a float, and the provenance pre-pass marks a bare param `Int` only when its declared type is exactly `int` (compiler stamp `Function::param_scalars`, which since the same day also lets a declared `float` param prove `Float`), so `abs(int x)` and `flip(float x)` stay eligible (`negating_a_float_param_is_float_negation`, `..._local_...`, `..._loop_carried_...`, `negating_a_declared_float_param_still_compiles`) |
| JIT-FIXPOINT-PLACEHOLDER-INT | `src/jit/analyze/graph_info.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: a float return was treated as an int in a JIT graph (panic); review S09. A call sig built while a callee return was still the round-0 `Int` placeholder is recorded with `Unknown` (the join bottom) instead, and the fixpoint refuses a `Dyn` invented at a param not declared a union (`a_float_call_result_passed_on_is_not_a_union`). Behind those, a float call result passed straight into another call went as a raw `f64` into the `i64` ABI word, so the verifier refused every such graph and it ran on the VM: it now crosses as its bits (`a_float_call_result_crosses_the_next_call_as_bits`; these tests assert the root's whole graph compiles) |
| JIT-FAULT-EXIT-OPLIST | `src/jit/emit_unboxed/mod.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: a hand-kept op list missed two shapes (panic), re-probed on the release binary; review S09. The list is deleted: every unboxed function now has its fault-exit block (`a_map_write_on_a_param_in_a_jit_callee_does_not_panic`, `returning_a_borrowed_string_param_does_not_panic`) |
| JIT-ENUM-PAYLOAD-AS-INT | `src/jit/analyze/mod.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: enum payloads of type string/bool/float printed as numbers; review S09. A bare param feeding `MakeEnum` is no longer marked `Int` unless declared exactly `int` (the descriptor carries the arity, not the payload type) (`an_int_enum_payload_from_a_declared_int_param_still_compiles`, `a_float_enum_payload_keeps_its_value`, `..._bool_...`, `..._string_...`) |
| JIT-CALL-BEFORE-STICKY-CHECK | `src/jit/emit_unboxed/call_plumbing.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: an overflow that must fault hung instead, re-probed on the release binary; review S10. The sticky flag is checked before every user-function call (T-13 updated), so a wrapped argument redoes on the VM before the callee runs (`an_overflowed_argument_faults_before_the_call`) |
| JIT-FLOAT-ARITH-UNKNOWN-OPERAND | `src/jit/analyze/mod.rs` | CLOSED 2026-12-09 (was P0, proposed) | A: `phg run` panicked (exit 101) on `return p0 * (9 as float);` in a `float` function called twice. Float arithmetic accepted an unproven (`Unknown`, I64) operand, Cranelift typed the `fmul` I64, and storing it in an F64 variable panicked. Present since 2026-07-23; found by the generated differential (DEC-646). Float arithmetic now requires two `Float` operands in the analysis and again in the emit, and the provenance pre-pass models a native call instead of forgetting its stack, so `x * (n as float)` compiles (`a_float_param_times_a_converted_int_compiles`, `float_arithmetic_on_an_unproven_operand_falls_back`) |
| JIT-RANGEACC-GUARD-ANY-CMP | `src/jit/range_acc/mod.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: an overflow that must fault hung instead; review S10. The accumulator envelope bounds the trip count only under `counter < G`; the outer guard must now be `GetLocal; bound; Lt; JumpIfFalse(past the loop)`, as the inner recognizer already required (`an_unbounded_outer_guard_keeps_the_accumulator_checked`) |
| PHG-STRIPS-OWN-FLAGS-FROM-PROGRAM-ARGV | `src/main.rs` `src/cli/help.rs` | CLOSED 2026-12-09 (was P0, proposed) | `main` scanned and filtered the whole command line for its own flags (`--tree-walker`, `--no-jit`, `--json`, `--vs-php`, `--dump-on-fault`, `-h`/`--help`), so `phg run x.phg -- --help` printed phg's help, `phg check x.phg -- --json` switched `check` to JSON, and `--no-jit` after `--` vanished from `Process.arguments()`. Basis: the README `--` terminator note (examples/process/README.md) and DEC-282's argv grammar say every word after the `--` that ends the source spec is the program's. Fix: `cli::program_argv_start` finds that `--` once (a leading `--` is still the literal-path escape, `-e`/`--eval` skip their code word); all seven flag scans and `debug --dap` read the flag slice before it, and `cli::strip_phg_flags` drops phg's flags from that slice only. Behaviour change: the bare script form `phg app.phg --tree-walker` now hands `--tree-walker` to the script (it is rewritten to `run app.phg -- …`). Tests: `tests/cli_program_argv.rs` (five, three red before the fix for the stated reasons; dangling `run --`, `run -e`, `check --` exit 2 without a panic) and two unit tests in `src/cli/tests/source_resolution.rs`; four mutants (flag slice widened to the whole line, filter over the whole line, the literal-path escape dropped, `-e` not skipping its code word) each turn a named test red |
| RANDOM-FULL-RANGE-PANIC | `src/native/random.rs`, `src/transpile/runtime_php.rs` | CLOSED 2026-12-09 (was P0, proposed) | `Random.intBetween` cast its span `hi - lo + 1` to an i64: zero for the whole int range, so both native legs panicked (``remainder with a divisor of zero``, exit 101), and negative above 2^63, so `[-1, MAX]` never reached `hi`; the PHP twin overflowed the span to a float (a cast warning on stdout, then a modulo-by-zero fatal) and had no `hi < lo` check (a modulo by zero where the native legs fault `Random.intBetween: hi must be >= lo`). Both kernels now split three spans: at most 2^63 - 1 values keep `lo + draw % span` (every seeded sequence that worked is unchanged, pinned), exactly 2^63 values take `lo + draw` (the values they had, without PHP's float), and more than 2^63 values draw whole 64-bit steps until one lands in range (uniform, under two draws on average; 0 is never drawn, a 2^-64 bias); the PHP twin throws the native message. Tests: four in `tests/random.rs`, which gains a PHP leg with warnings on stdout (8.6 and 8.5), among them sixteen draws that each reject about half their raw steps, so the redraw loop runs on every leg, and a `nextInt`/`nextFloat` three-leg pin; eight mutants each make one fail (the first cut's single wide draw was accepted at once, so two loop mutants passed: caught by 6C). It left RANDOM-PHP-LEG-UNGATED |
| IFLET-GUARD-EXPONENTIAL | `src/parser/stmts.rs` | CLOSED 2026-12-09 (was P0, proposed) | security: compile-time memory exhaustion reachable from an ordinary program. The parser rewrote `if (var x = e when g) A else B` into `if (var x = e) { if (g) A else B } else B`, copying `B`, so a guarded `else if` chain doubled at every link: 16 links (52 lines) took 1.6 s and 800 MB to check, measured on the pre-fix release binary. The guard is now the if-let node's own `guard` field, lowered once per leg (a second conditional jump to the else target on the VM, `&& (g)` in PHP); 16 links take 0.03 s and 26 MB, 200 links the same. Same root cause: `phg format` wrote the expansion back, deleting the `when` and doubling the else body (it had already done so to `examples/guide/pattern-matching.phg`, now restored). `guarded_else_if_chain_is_linear` red first (8190 nodes for 12 links); the guard reaches every pass, proven by the three-leg `if_let_guard_is_reached_by_every_pass` and six whole-pipeline refusals in `src/cli/tests/if_let_guard.rs`, each tied to a mutant that skips the guard in one pass (six mutants, six reds); the pre-fix binary's output and diagnostics on the same programs are byte-identical |
| SIGNAL-HANDLER-NEVER-INSTALLED-OUTSIDE-SERVE | `src/shutdown.rs` `src/native/time.rs` `src/native/runtime.rs` | CLOSED 2026-12-09 (was P0, proposed) | D: Ctrl-C hard-kills `phg run`; DEC-487/497/498 never apply outside serve; review S16. Confirmed: `ctrlc::set_handler` ran only inside `shutdown::flag()`, which only `serve` called, so `Time.sleep` and `isShuttingDown()` read a flag nothing set; and the module's "a second Ctrl-C still hard-kills" comment was false (`ctrlc` 3.5.3 runs the handler in a `loop` and never restores the disposition), so a second Ctrl-C did nothing in `serve`. Fixed: the first checkpoint installs the handler (`shutdown::install()`, from a `Time.sleep` that really sleeps, `isShuttingDown()`, and `serve` as before), as DEC-497/DEC-498 and the guide's "what a signal does is wake `Time.sleep` early and flip `Runtime.isShuttingDown()`" dictate; a program that never reaches one keeps the default disposition; the handler exits 130 on a second signal. The choices no ruling names (a held signal between checkpoints, the second-signal exit, 130 for every signal) are DEC-663, PENDING, option (a) built. Tests: `tests/signal_cli.rs` (unix, the binary on both engines, SIGINT through `sh -c kill`): a sleep woken, a sleeping watch loop, a busy watch loop, a second signal exiting 130 (the four red before), and a program with no checkpoint dying by the signal (green before, the guard that nothing changed there); five repeats green. Mutants: the handler never exiting, always exiting, `Time.sleep` not installing, `isShuttingDown` not installing, each red. Not covered by a test: `phg test`, `phg debug` and `phg benchmark` host the program in-process, so a hosted program that sleeps installs the handler in that process too. 6C follow-up 2026-12-10: the probes found three things the first commit got wrong or left out. Two signals sent back to back exited 130 with no handler run (and cut `serve`'s drain, which ran before): a second signal within one second is now the same request. `ctrlc::set_handler` installs over a disposition the parent chose, so `nohup phg run` and a script's `phg run … &` began catching signals `phg run` never caught: a checkpoint now uses `ctrlc::try_set_handler` and leaves them, `serve` still installs over them. And a sleeper that never polls spins after one signal: SLEEP-AFTER-SIGNAL-SPINS, waiting on DEC-663. The 6C review of the follow-up found that keeping one inherited ignore drops the graceful stop on the other two signals: INHERITED-IGNORE-DROPS-GRACEFUL-STOP, waiting on DEC-663. Tests: three more (two signals at once run the handlers, a signal during work makes a 120 s sleep return at once, an inherited SIGINT ignore is kept), the file gated on `signals`. Mutants of the follow-up: listed in its commit |
| DECIMAL-OVERLOAD-NEVER-SELECTED | `src/dispatch.rs` | P0 (proposed) | D: an overload on `decimal` checks clean and is never selected, on every leg; review S17; re-probe owed (shard-verified only) |
| RETURN-OVERLOAD-OVERRIDE-BYPASSED | `src/checker/collect/override_sigs.rs` `src/checker/collect/conformance.rs` | CLOSED 2026-12-10 (was P0, proposed) | D: a base-typed receiver runs the base body of a return-overloaded method the subclass overrides, on every leg; review S03. DEC-676 RULED (a) 2026-12-10: refuse at check. Confirmed on the release binary: `Kid` return-overloading `Base`'s plain `read` checked clean and ran `Base`'s body on every leg; against an interface `R { read(): int }` the VM faulted `unknown field` and PHP was fatal; a plain `read` over `Base`'s set was refused with a misleading return-type message. Fixed: `check_override_sig` (every class ancestor at any depth, a multi-parent pick, a trait requirement) refuses a set against a single method and a single method against a set, and the interface conformance check refuses a set implementing an interface method (interfaces cannot return-overload), all `E-OVERRIDE-SIG` with the DEC-676 wording; `phg explain E-OVERRIDE-SIG` says so. A full set over a full set, a set through an untouched middle class, and a parameter-overload set are unchanged (probed). Tests `src/checker/tests/return_overload_override.rs` (four red before, for the stated reason); mutants (detection never true, each direction alone, the interface check off) each reddened their test and were restored byte-exact. Corpus: `phg check` the same on all 359 examples. |
| GENERIC-WILDCARD-ALIAS | `src/checker/calls/uninferred.rs` `src/checker/calls/variants.rs` `src/checker/calls/unify.rs` `src/checker/expr/literals.rs` `src/checker/matches.rs` `src/checker/stmt/var_decl.rs` `src/checker/stmt/core.rs` `src/checker/calls/args.rs` | CLOSED 2026-12-10 (was P0, proposed) | D: a clean program, three different behaviours (review G1-001-149). A type argument a construction's arguments do not mention was the `Ty::Error` wildcard, which binds to any argument: `var b = new Bag(); Bag<int> c = b; Bag<float> d = b; c.add(7); float f = d.first();` checked clean, the VM refused it at run time ("expected float, found int"), the tree-walker faulted ("cannot apply Div"), PHP 8.6 printed 3.5. Two more shapes split the legs the same way (probed 2026-12-10): one bag taking `add(7)` and `add("x")` with no alias, and `mutable var o = new None(); o = new Some("x"); Opt<int> q = o;` (also `var xs = [new None()]`). Fix: a generic CLASS construction takes an un-inferred parameter from the declared type of its position (an annotated declaration, `T?` included; `return`; a concrete parameter; a field, static or hook initializer; a list or map literal element under a declared type; a lambda with a declared result; an assignment to a local or `this.f`), keyed by the `new` expression's own span so a nested construction never reads it, and fills only what the arguments left unbound; anywhere else it is `E-GENERIC-UNINFERRED`. A `var` cannot take a wildcard argument where it could later hold another instantiation: a `mutable var`, or an immutable one whose wildcard sits under a collection or class (the enum shapes; `var r = new Success(1)` stays allowed, as the value never changes and holds no `E`, which the gate's injected-Result tests pinned when a first, broader rule refused it). Both stay silent after an earlier error (its poison). `assignable_with` is unchanged: its wildcard is now reached only by enum temporaries and poison. The 6C review found that an enum temporary still leaked through a MERGE: match arms, `if` branches, list and map literal elements and a generic binding (`pick(new None(), new Some("x"))`) kept the `Opt<?>` side, which then bound to `Opt<int>`, and `new Cell(new None()).swap(new Some("x"))` instantiated a class at `Opt<?>`; all four checked clean and split the legs (VM "expected int, found string", tree-walker "cannot apply Add"; probed 2026-12-10, older than this fix). A merge now fills a wildcard argument from the other side (`fill_wildcards`, in `wider_of` and in `unify`'s later occurrence), and a class instantiated at a type holding a wildcard is refused unless the declared type fills it. The silence after an earlier error now keys on an error reported while checking the constructor's arguments, not on an argument typed `Ty::Error` (that type also arises with no diagnostic, DEC-667). Corpus: `phg check` gives the same result on all 359 examples before and after. A generic parameter is not a declared type, so `Bag<int> b = wrap(new Bag())` is refused (pinned); so is a class construction in a `match` arm under a declared type (`Bag<int> b = match (k) { 1 => new Bag(), … }`, probed 2026-12-10; none in the corpus). Tests `src/checker/tests/uninferred.rs`; twenty-one mutants each reddened the test for their branch and were restored byte-exact (one, the optional branch of `fill_wildcards`, first survived; the `maybe(…)` cases were added for it). `??` fills too (2026-12-10, after the 6C: `Opt<int> q = maybe(new None()) ?? new Some("x");` checked clean and split the legs: VM "expected int, found string", tree-walker "cannot apply Add", PHP TypeError); both of its branches carry a test case and a mutant that reddened it. Two over-rejections, probed 2026-12-10, until DEC-668's `new Bag<int>()` (GENERIC-NEW-EXPLICIT-ARGS): a construction nested in another generic construction's argument (`Cell<Bag<int>> c = new Cell(new Bag());`) and one passed to a generic native's parameter (`bags.append(new Bag())` on a `List<Bag<int>>`); a list element under a declared list type and a method argument on an instantiated receiver (`c.swap(new Bag())`) are accepted. The wildcard stays bidirectional in `assignable_with`; a source-side-only wildcard was considered and not measured (Inferred risk: a poisoned target argument, an unresolved type name, would give a second diagnostic). The merge forms were enumerated after the `??` find: every two-operand type derivation in `src/checker` goes through `wider_of` (match arms, `if`, list and map literals) or `unify` (generic functions and natives); probed refused on the release binary: `List.concat` of the two, a lambda whose arms merge, a tuple destructured. DEC-668 RULED 2026-12-10: the code keeps its name. |
| CHECKED-THROW-ESCAPES-VIA-LAMBDA | `src/checker/` | P0 (proposed) | D: a checked exception escapes a clean program through a lambda |

P1 (74; FINALLY-PROPAGATE-EXIT, INIT-READ-VIA-STRUCT-PATTERN and STRUCT-PATTERN-UNUSED-BINDING-READ found 2026-12-09 after the review):

| Entry | Where | Grade | Note |
|---|---|---|---|
| FINALLY-PROPAGATE-EXIT | `src/checker/assign.rs` `src/checker/stmt/jumps.rs` `src/checker/tests/finally_exits.rs` | CLOSED 2026-12-10 (was P1, proposed); DEC-659 RULED (a) 2026-12-10 (`E-FINALLY-EXIT`, as `return`) | D: a Result-mode `?` inside a `finally` type-checks though DEC-595 refuses a `return` there; on a `Failure` it discards an error in flight and overrides the `try`'s result on every leg, and the transpiled PHP (a `return` in `finally`) prints PHP 8.6's deprecation notice into stdout. Fix built and tested, held until the ruling: `var/claude/patches/finally-propagate-exit.patch` — **CLOSED 2026-12-10**: the held patch landed as ruled. A Result-mode `?` calls the same `check_finally_exit` as `return` (`FinallyExit::Propagate`), so it is `E-FINALLY-EXIT` with its own help text; a `?` in a lambda written in the `finally` stays legal. `phg explain E-FINALLY-EXIT` names all four exits. Red re-confirmed on the 2026-12-10 tree (the refusal test fails with the `assign.rs` call removed, the other nine pass). A check error, so every leg refuses it alike; no transpile or VM change. |
| URI-AUTHORITY-CONFUSION | `src/ext/uri/kernel_norm.rs` | P1 (proposed) | security: URL authority confusion (open redirect / SSRF class); detail withheld until the fix (DEC-645) |
| URI-TWIN-GAPS | `src/ext/uri/registry.rs` | P1 (proposed) | P: six mismatches between the native and PHP Uri; review S01-S08 |
| FORMAT-DROPS-CTOR-VISIBILITY | `src/format/printer/items.rs` | P1 (proposed) | L: `phg format` deletes a constructor modifier and moves comments (already damaged examples/guide/ctor-visibility.phg); review S01-S08 |
| SPAWN-TREEWALKER-STACK-OVERFLOW | `src/interpreter/coop.rs` | P1 (proposed) | T: the tree-walker segfaults on recursion inside a spawned task; review S01-S08 |
| NAMED-ARG-EVAL-ORDER | `src/checker/calls/args.rs` | P1 (proposed) | ruled DEC-643 (written order); every leg agrees on the ruled-wrong order (precedent CAPTURE-WRITE-UNREJECTED); review S02 |
| FINAL-EXCEPTION-METHOD-VIA-TRAIT | `src/checker/collect/conformance.rs` | P1 (proposed) | P: PHP fatal; review S02 |
| TRAIT-CTOR-VISIBILITY-DROPPED | `src/checker/collect/inherit.rs` | P1 (proposed) | every leg ignores a trait constructor's visibility (a rule not enforced); review S02 |
| STATIC-AND-INSTANCE-FIELD-SAME-NAME | `src/checker/collect/types_decls.rs` | P1 (proposed) | P: PHP refuses the class; review S02 |
| TEST-RUNNER-NOT-ON-DEEP-STACK | `src/cli/test_runner.rs` | P1 (proposed) | L: `phg test` aborts on recursion `phg run` handles; review S05 |
| TEST-RUNTIME-EXIT-REPORTED-AS-PASS | `src/cli/test_runner.rs` | P1 (proposed) | L: `phg test` reports a test that exits as passed; review S05 |
| FOREIGN-DECLARE-RUNS-SILENTLY-UNDER-SERVE-AND-TEST | `src/cli/serve_pipeline.rs` | P1 (proposed) | L: serve, test and benchmark skip the guard `phg run` has; review S05 |
| BUILD-PHP-OVERWRITES-HAND-WRITTEN-SIBLING | `src/cli/build_php.rs` | P1 (proposed) | L: data loss, `phg build --php` overwrites a PHP file it did not write; review S05 |
| DSN-REDACTION-GAPS | `src/ext/` | P1 (proposed) | security: credential exposure in logs (non-default database builds); detail withheld until the fix (DEC-645) |
| KDF-LENGTH-ZERO-PARITY | `src/ext/hash/mac.rs` | P1 (proposed) | which leg is right is not settled: `pbkdf2`/`hkdf` length 0; review S07 |
| PBKDF2-HUGE-LENGTH-ABORT | `src/ext/hash/mac.rs` | P1 (proposed) | security: resource exhaustion (process abort); detail withheld until the fix (DEC-645) |
| HTTP-CLIENT-CHUNK-OVERFLOW | `src/ext/http_client/protocol.rs` | P1 (proposed) | security: malicious-server crash (non-default http-client); detail withheld until the fix (DEC-645) |
| HTTP-CLIENT-REQUEST-LINE | `src/ext/http_client/protocol.rs` | P1 (proposed) | security: request smuggling class (non-default http-client); detail withheld until the fix (DEC-645) |
| JSON-NUL-KEY-PHP-NULL | `src/transpile/runtime_tables.rs` | P1 (proposed) | P: `Json.parse` of a NUL-leading key returns null on PHP; review S07 |
| REGEX-REPLACE-GROUP-OVERFLOW | `src/ext/regex/replace.rs` | P1 (proposed) | A: an overflowing group reference emits a literal on the native legs; review S07 |
| TRANSPILE-DOLLAR-NONASCII | `src/transpile/escapes.rs` | P1 (proposed) | P: `$` before a non-ASCII letter is not escaped; review S07 |
| SERVE-STATIC-INIT-SKIPPED | `src/interpreter/entry.rs` | P1 (proposed) | L: computed static initializers never run under `phg serve`; review S09 |
| EXIT-RUNS-FINALLY | `src/interpreter/stmt.rs` | P1 (proposed) | T: the oracle runs `finally` on exit or fault; the VM and PHP skip it (ruling: skip); review S09 |
| JIT-STRCONST-SLOT-PANIC | `src/jit/compile/mod.rs` | CLOSED 2026-12-09 (was P1, proposed) | A: more than 4096 distinct string constants in one graph panicked; review S10. A graph whose short string constants exceed half the handle arena is declined before codegen and runs on the VM (`many_short_string_constants_do_not_overrun_the_arena`) |
| LIFT-FLOAT-STRING-PRECISION | `src/lift/lifter/decls/statements.rs` | P1 (proposed) | L: a lifted float-to-string prints different text; review S11 |
| LIFT-COMPOUND-TARGET-TWICE | `src/lift/lifter/decls/statements.rs` | P1 (proposed) | L: a lifted `$a[f()] += v` calls `f` twice (fix per DEC-643); review S11 |
| LSP-SIGHELP-UTF8-PANIC | `src/lsp/signature.rs` | P1 (proposed) | L: the LSP crashes on valid files with a non-ASCII comment; review S13 |
| LOADER-SYMLINK-WALK | `src/loader/fs.rs` | P1 (proposed) | security: hang on a hostile workspace (denial of service); detail withheld until the fix (DEC-645) |
| DECIMAL-NONCANONICAL-ON-PHP | `src/native/convert.rs` | P1 (proposed) | P: the PHP decimal parser keeps a non-canonical form (`-0`, `.5`, `007`) and prints it differently; review S14 |
| FILE-MUTATION-FAULT-SILENT-ON-PHP | `src/native/file.rs` | P1 (proposed) | P: a failed file mutation continues silently on PHP; review S14 |
| LINES-BARE-CR | `src/native/fs_lines.rs` | P1 (proposed) | E: `lines` and `forEachLine` disagree on a final bare CR; review S14 |
| READLINE-INVALID-UTF8 | `src/native/input.rs` | P1 (proposed) | E: `Input.readLine` truncates input at an invalid UTF-8 line; review S14 |
| PHP-ARG-ORDER | `src/native/list_registry.rs` | P1 (proposed) | P: PHP emitters reorder arguments (fix per DEC-643); review S14 |
| LOG-DUPLICATE-CHANNEL | `src/native/log/state.rs` | P1 (proposed) | P: two channels of one name: native uses the first, PHP the last; review S14 |
| PHP-EMITTER-REPEATS-ARGUMENT | `src/native/map.rs` | P1 (proposed) | P: an argument evaluated twice or not at all (fix per DEC-643); review S14 |
| PROCESS-TIMEOUT-VALUE-OVERFLOW | `src/native/registry_modules/process_run/` | P1 (proposed) | A: a huge `timeout` panics; review S14 — **CLOSED 2026-12-10**: a deadline `Instant` cannot hold is no deadline (`checked_add`, `spawn.rs`); red first (`a_timeout_too_large_for_the_clock_is_no_deadline` panicked at the add), green after; the mutant back to `+` reddens it with the same panic; `timeout: 9223372036854775807` now returns on the VM, the tree-walker and PHP 8.6 alike |
| STRING-DECREMENT-LEADING-ZERO | `src/native/registry_modules/strspan.rs` | P1 (proposed) | P: `String.decrement` accepts a leading-zero string PHP rejects; review S14 |
| SUBSTRING-FROM-ANY-NONASCII | `src/native/registry_modules/strspan.rs` | P1 (proposed) | which leg is right is not settled; review S14 |
| ORPATTERN-NESTED-EXPONENTIAL | `src/parser/exprs/primary.rs` | P1 (proposed) | security: compile-time resource exhaustion from hostile source; detail withheld until the fix (DEC-645) |
| NEG-POW-PRECEDENCE | `src/parser/exprs/climb.rs` | P1 (proposed) | R: `-x ** 2` = 4 on every leg (PHP -4); DEC-647 RULED (a) 2026-12-10: `**` binds tighter than unary minus, as PHP — unblocked; review S15 |
| FORMAT-LEFT-JUSTIFY-ZERO | `src/native/text_format.rs` | P1 (proposed) | P: `%-07.2f` pads differently; review S15 |
| FORMAT-PRECISION-ABOVE-53 | `src/native/text_format.rs` | P1 (proposed) | P: PHP prints a Notice on stdout; review S15 |
| FORMAT-WIDTH-WRAP | `src/native/text_format.rs` | P1 (proposed) | A: huge widths wrap silently natively; review S15 |
| SLEEP-USLEEP-OVERFLOW | `src/transpile/fold_php.rs` | P1 (proposed) | P: a very long `Time.sleep` dies with a TypeError in the PHP helper; review S15 |
| FREEZE-LEAKS-ACROSS-SERVE-REQUESTS | `src/native/time.rs` | P1 (proposed) | L: `Time.freeze` leaks across `serve` requests; review S15 |
| ISEMAIL-PCRE-JIT-STACK | `src/native/validate.rs` | P1 (proposed) | P, A: `Validation.isEmail` on a very long domain disagrees between the legs; review S15 |
| PHP-BUILTIN-CLASS-LIST-INCOMPLETE | `src/php_names.rs` | P1 (proposed) | P: user classes collide with PHP core classes; review S16 |
| TRANSPILE-BRACE-DOLLAR | `src/transpile/escapes.rs` | P1 (proposed) | P: `{$` next to an interpolation emits unparsable PHP; review S17 |
| GROUPBY-FLOAT-KEY-PHP | `src/transpile/runtime_php.rs` | P1 (proposed) | P: `List.groupBy` with a float key faults natively, truncates silently on PHP; review S17 |
| TRANSPILE-CLOSURE-RESULT-UNCHECKED | `src/transpile/kinds_calls.rs` | P1 (proposed) | P: overflow on a closure result becomes a float on PHP; review S17 |
| TRANSPILE-PHP-KEYWORD-CLASS-NAME | `src/checker/common.rs` | P1 (proposed) | P: a type named after a PHP keyword; review S17 |
| TRANSPILE-CLASS-CONSTANT-NAMED-CLASS | `src/transpile/classes.rs` | P1 (proposed) | P: a class constant named `CLASS` makes the PHP file fatal; review S17 |
| CASE-ONLY-NAME-CLASH | `src/transpile/collisions.rs` | P1 (proposed) | R, P: names differing only in case; DEC-648 RULED (a) 2026-12-10: refused at check — unblocked; review S17 |
| TRANSPILE-ERROR-SUBCLASS | `src/transpile/classes.rs` | P1 (proposed) | P: `implements Error` drops the parent; `file`/`line` fields; review S17 |
| TRANSPILE-MI-IMPLEMENTS-DROPPED | `src/transpile/classes_synth.rs` | P1 (proposed) | P: multiple inheritance drops the class's own `implements` list on PHP; review S17 |
| TRANSPILE-XPKG-STATIC-INIT-NEVER-RUN | `src/transpile/program_emit.rs` | P1 (proposed) | P: a multi-package project never runs its non-literal static initializers on PHP; review S17 |
| MATCH-EXPR-SCRUTINEE-REEVALUATED | `src/transpile/matches.rs` | P1 (proposed) | P: found by S17 and S18 (fix per DEC-643); review S18 |
| DECIMAL-CMP-ALIGN-OVERFLOW | `src/value/decimal.rs` | P1 (proposed) | E: decimals of very different scale compare wrong on the native legs; review S18 |
| DECIMAL-INTERMEDIATE-OVERFLOW | `src/value/decimal.rs` | P1 (proposed) | E: `%` and `divide` fault natively where the result fits; review S18 |
| NUMBERFORMAT-HUGE-DECIMALS-ABORT | `src/value/arith.rs` | P1 (proposed) | security: resource exhaustion (process abort); detail withheld until the fix (DEC-645) |
| QUERY-PARSE-QUADRATIC | `src/native/http/` | P1 (proposed) | security: CPU exhaustion in request parsing; detail withheld until the fix (DEC-645) |
| ALLOC-ABORT-KILLS-PROCESS | `src/native/` | P1 (proposed) | security: one request can abort the server process; detail withheld until the fix (DEC-645) |
| PROCESS-TIMEOUT-BYPASS | `src/native/registry_modules/process_run/` | P1 (proposed) | security: resource control bypass in `Process.runWith`; detail withheld until the fix (DEC-645) — fixed with DEC-680 (PENDING, 2026-12-10) |
| COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE | `src/` | P1 (proposed) | ruled DEC-643; every leg agrees on the ruled-wrong count |
| LEVENSHTEIN-NOT-GRAPHEME | `src/native/` | P1 (proposed) | R: DEC-675 RULED (a) 2026-12-10: DEC-243 kept, build grapheme-aware — unblocked |
| DIAMOND-INIT-LOSES-WRITE | `src/` | P1 (proposed) | R: DEC-674 RULED (a) 2026-12-10: every class's initializers run at most once per construction (supersedes DEC-586) — unblocked |
| STDOUT-HELD-UNTIL-EXIT | `src/cli/` | P1 (proposed) | R: a killed program loses all its output, and a prompt shows after its answer; DEC-673 RULED (a) 2026-12-10: stream live, line-buffered, `Output.capture` keeps its buffer — unblocked |
| RANDOM-WIDE-RANGE-PHP-WARNING | `src/native/random.rs` | P1 (proposed) | P: a wide range prints a PHP Warning |
| POSTGRES-PLAINTEXT | `src/ext/` | P1 (proposed) | security: cleartext transport (non-default database-postgres); detail withheld until the fix (DEC-645) |
| LIFT-PROJECT-READS-OUTSIDE-ROOT | `src/lift/project/discover.rs` | P1 (proposed) | security: reads files outside the project root; detail withheld until the fix (DEC-645) |
| INIT-READ-VIA-STRUCT-PATTERN | `src/interpreter/kernels.rs`, `src/checker/program/` | CLOSED 2026-12-09 (was P1, proposed) | a struct pattern that names a field a constructor has not set yet. It was wider than found: through a method the constructor calls (no check rule sees it, DEC-587 scope), `R { x: a } => a` and `R { x: 0 } => 7` printed `-1` on the tree-walker (a silent no-match) while the VM faulted ``no field `x` on `R` `` and PHP fataled. Run time: the tree-walker's `match_pattern` is now fallible: a TEST over an unset field (a literal or nested sub-pattern) faults with the direct-read body at once, in written order, and a BINDING over one faults once the whole pattern has matched, before the guard, as on the VM and in PHP (so `R { x: a, y: 5 } => a` with `y` not 5 takes the next arm on every leg); a `_` step reads nothing, as on the VM and in PHP (it printed `-1` on the tree-walker before; an interim choice DEC-660 discloses). Check time: a `match (this)` or `var R { … } = this` counts as reads the fields of each struct pattern naming a class `this` can be (the class itself, an ancestor, or in a constructor body a subclass; an unrelated class's pattern never matches, so it reads nothing): `E-FIELD-READ-BEFORE-INIT` in a constructor body, `E-FIELD-INIT-FORWARD-REF` in an initializer, `E-INIT-READ-BEFORE-SET` through an inheritance chain (a `match (this)` that binds no `this` is no longer an escape there, so a `mutable` field is judged too). Tests: `a_struct_pattern_over_an_unset_field_faults_on_every_leg` (five faulting arms, a `mutable` field among them, three arms whose later test fails, and the `_` arm; three legs; the fault body checked on both native legs) and twelve in `src/checker/tests/struct_pattern_init_read.rs`; eleven mutants each make one fail. 6C found the class filter (the first cut rejected `match (this) { Other { x: a } … }` for an unrelated `Other`), the binding order (the first cut, `841a7119`, faulted on the tree-walker for `R { x: a, y: 5 }`; fixed by the deferral) and CTOR-READS-PARENT-FIELD-BEFORE-FORWARD (P2, DEC-661). Left: an unused binding (`R { x: a } => 7`) or one before a false guard that ignores it still prints on the VM only: STRUCT-PATTERN-UNUSED-BINDING-READ, DEC-660 |
| STRUCT-PATTERN-UNUSED-BINDING-READ | `src/compiler/matches.rs` | P1 (proposed), needs DEC-660 | the legs disagree on a struct-pattern binding over a field a constructor has not set yet (only reachable while it runs) when the arm never uses it, or a false guard that ignores it rejects the arm: the VM prints the arm's (or the next arm's) value (an immutable field's binding is re-extracted lazily, so it loads only when used), the tree-walker and PHP fault. Found 2026-12-09 fixing INIT-READ-VIA-STRUCT-PATTERN; DEC-660 (a), recommended, makes the VM load it once the pattern matches |
| SLEEP-AFTER-SIGNAL-SPINS | `src/shutdown.rs` `src/native/time.rs` | P1 (proposed: a hang-shaped loop); DEC-663 Q1 RULED (c) 2026-12-10: only `isShuttingDown()` and `serve` install — unblocked | found 2026-12-10 by the 6C probes of SIGNAL-HANDLER-NEVER-INSTALLED-OUTSIDE-SERVE. A `phg run` program that sleeps but never polls `Runtime.isShuttingDown()` (`while (true) { work(); Time.sleep(Duration.seconds(60)); }`) no longer dies on one signal: the flag stays set, every later `Time.sleep` returns at once, and the loop spins until a second signal a second or more later exits 130; one `kill -TERM` left it alive and spinning (probed). Before 2026-12-09 it died on the first signal. DEC-663 option (a) (built) keeps this as the price of the cooperative model; option (c) (only `isShuttingDown()` and `serve` install the handler) removes it at the price of a sleeper being killed rather than woken |
| INHERITED-IGNORE-DROPS-GRACEFUL-STOP | `src/shutdown.rs` | P1 (proposed: the shutdown handlers DEC-497 promises do not run under the commonest supervisor shape); DEC-663 Q2 RULED (e) 2026-12-10: per-signal install via `signal-hook` — unblocked | found 2026-12-10 by the 6C advisor review of the SIGNAL-HANDLER follow-up, then probed. A checkpoint installs with `ctrlc::try_set_handler`, which checks SIGINT, SIGTERM and SIGHUP together and rolls all three back on the first one the parent set to anything but the default (ctrlc 3.5.3, its unix `init_os_handler`). So `nohup phg run …` (SIGHUP ignored) dies cold on SIGTERM (status -15) and on SIGINT (-2), with no handler run, and a script's `phg run … &` (SIGINT ignored) dies cold on SIGTERM; with nothing ignored both stop gracefully (probed with a python launcher and `sh -c "trap '' <sig>; exec …"`). Same as before 2026-12-09, so not a regression of a release; silent. A per-signal install needs `signal-hook` (a dependency ruling) or an `unsafe` `sigaction` island; overwriting, as the 2026-12-09 build did and `serve` still does, defeats `nohup`. DEC-663 options (e) and (f). Test: `tests/signal_cli.rs` pins today's behaviour (`a_nohup_program_keeps_hangup_ignored_and_dies_on_term`) |
| G4-15 | `src/ext/http_client/engine.rs` | P1 (regraded 2026-12-10: DEC-678 RULED a default change) | security: SSRF guard scope; DEC-678 rules loopback blocked by default with an explicit opt-in; detail withheld until the fix (DEC-645) |
| TEXT-ONE-INDEX-SPACE | `src/native/text_registry.rs`, `src/transpile/` | P1 (proposed): a crash on ordinary non-English text (`substring` faults mid-character) | DEC-677 RULED (a) 2026-12-10: `length`, `indexOf`, `lastIndexOf`, `substring`, `charAt` count codepoints; bytes through `Bytes`; changed outright, examples and lifter in the same change |

P2 and P3 (120; an id with no name is the review shard and its finding number):

| Entry | Where | Grade | Note |
|---|---|---|---|
| GENERIC-NEW-EXPLICIT-ARGS | `src/parser/`, `src/checker/calls/variants.rs` | P2 (proposed): a feature ruled by DEC-668(2a), no wrong output today | `new Bag<int>()` for a user generic class: arguments checked against the class's parameters, erased before any backend; inference stays the default |
| STARTUP-READS-WHOLE-BINARY | `src/bundle/mod.rs` | P2 (proposed) | every `phg` invocation reads the whole 22 MB executable |
| FORMAT-LAMBDA-LOOP-DROPS-VALUE-BINDING | `src/format/printer/stmts_inline.rs` | P2 (proposed) | a two-binding loop inside a statement-body lambda loses its value binding |
| FORMAT-BLOCK-COMMENT-REINDENT | `src/format/printer/mod.rs` | P2 (proposed) | the formatter is not idempotent on an indented multi-line block comment |
| PARENT-CALL-SKIPS-VISIBILITY | `src/checker/calls/overloads.rs` | P2 (proposed) | `parent.m()` reaches a parent's `private` method |
| COLLAPSE-INJECTED-SKIPS-EXPRESSIONS | `src/checker/collapse_injected.rs` | P2 (proposed) | a qualified injected type (`Time.Duration`) is accepted in a statement but rejected inside a lambda |
| DEFAULT-VARIANT-FORWARD-REF | `src/checker/collect/functions.rs` | P2 (proposed) | an enum-variant default parameter is rejected when the enum is declared after the function |
| INTERFACE-METHOD-DEFAULT-DROPPED | `src/checker/collect/interfaces.rs` | P2 (proposed) | a default on an interface method is accepted at the declaration and silently discarded |
| HOOK-DUP-SPAN | `src/checker/collect/types_decls.rs` | P3 (proposed) | `E-HOOK-DUP` points at the class, not the hook |
| FIXEDLIST-INVISIBLE-TO-GENERICS | `src/checker/common.rs` | P2 (proposed) | `Ty::FixedList` has no arm in `unify`, `apply_subst` or `ty_has_param` |
| CONFIG-KEY-IS-SYNTACTIC | `src/checker/desugar_config/mod.rs` | P3 (proposed) | `#[Config]` keys are spellings, not types: an alias provider is "missing" |
| S02-F16 | `src/checker/calls/visibility.rs` | P3 (proposed) | Minor notes (P3, Verified by reading unless marked) |
| DB-STALE-COMMENT-NAMINGFIND-BAD | `src/checker/desugar_db.rs` | P3 (proposed) | DB-STALE-COMMENT-NAMINGFIND-BAD (P3) |
| DB-SYNTH-NAME-IN-DIAGNOSTIC | `src/checker/desugar_db.rs` | P3 (proposed) | DB-SYNTH-NAME-IN-DIAGNOSTIC (P3) |
| INJECTED-TYPE-BARE-WALK-HOLES | `src/checker/enforce_injected.rs` | P2 (proposed) | five positions where an injected Core type is usable bare with no member-import (nothing in the wind) |
| ROUTER-WALK-SKIPS-HTML-PARTS | `src/checker/desugar_router_walk.rs` | P3 (proposed) | ROUTER-WALK-SKIPS-HTML-PARTS (P3) |
| DI-SYNTH-DIAGNOSTICS-AT-1 | `src/checker/desugar_di/synth.rs` | P3 (proposed) | 1 (P3) |
| DI-AND-ROUTER-REWRITE-MEMBER-SEP | `src/checker/desugar_di/walk.rs` | P3 (proposed) | DI-AND-ROUTER-REWRITE-MEMBER-SEP (P3, note) |
| TAGGED-TEMPLATE-FUNCTION-MODE-EMPTY-LIST | `src/checker/expr/literals.rs` | P2 (proposed) | a valid tagged template with no holes (or no literal text) is rejected E-EMPTY-LITERAL; literal positions a |
| LAMBDA-PARAM-TYPES-RESOLVED-TWICE | `src/checker/expr/lambda.rs` | P3 (proposed) | LAMBDA-PARAM-TYPES-RESOLVED-TWICE (P3) |
| GENERIC-FN-VALUE-MESSAGE-NAMES-LAMBDA | `src/checker/expr/core.rs` | P3 (proposed) | GENERIC-FN-VALUE-MESSAGE-NAMES-LAMBDA (P3) |
| INTRINSIC-IMPORT-WALK-HOLES | `src/checker/intrinsic_imports.rs` | P2 (proposed) | the fault-intrinsic import pass skips field initializers and html / tagged-template holes: a bare `todo()` there needs n |
| CHECKER-STALE-DOCS | `src/checker/mod.rs` | P3 (proposed) | CHECKER-STALE-DOCS (P3, one entry for several) |
| FN-IMPORT-PROGRAM-WIDE | `src/checker/program/imports.rs` | P2 (proposed) | a bare function import in one file is in scope in every file (wind), and the same import in two files is a false E-IMPORT-C |
| USER-ATTRIBUTE-NO-IMPORT | `src/checker/program/attributes.rs` | P2 (proposed) | a user `#[Attribute]` class resolves bare with no import (wind); the doc comment says the opposite |
| S04-F3 | `src/checker/program/attributes.rs` | P3 (proposed) | E-ROUTE-HANDLER hint shows a non-Phorj signature |
| VARIANT-IMPORT-SKIPS-HTML | `src/checker/resolve_variant_imports_walk.rs` | P2 (proposed) | an imported variant inside an `html"…"` hole is never qualified; a valid program is rejected with a diagnostic pointing |
| UFCS-REJECTS-DEFAULTED-CALLEE | `src/checker/calls/ufcs.rs` | P2 (proposed) | `x.f()` is refused when `f`'s trailing parameter has a default, while `f(x)` checks |
| CLASS-SHADOWED-BY-SAME-NAMED-VARIANT | `src/` | P2 (proposed) | a class and a user enum variant of the same name coexist with no declaration error; `new Circle(4)` then bui |
| PIPE-MULTI-PLACEHOLDER-THROWS | `src/checker/rewrite_pipe/mod.rs` | P2 (proposed) | `x /> f(%, %)` into a throwing `f` can never check — the synthesized IIFE lambda declares no `throws`, so the call |
| S04-N1 | `src/` | P3 (proposed) | P3 notes (no separate block) |
| TEST-RUNNER-PANIC-LOSES-WHOLE-REPORT | `src/cli/test_runner.rs` | P2 (proposed) | one panicking test kills the run; earlier results are never printed |
| TEST-RUNNER-HELPER-NAMED-MAIN | `src/cli/test_runner.rs` | P2 (proposed) | a file with an ordinary `function main()` (no `#[Entry]`) cannot be tested; wrong diagnostic |
| COOKIE-NAME-OUTSIDE-DEC-581 | `src/cli/http_header_prelude.rs` | P2 (proposed) | security: header injection class (cookie name); detail withheld until the fix (DEC-645) |
| BUILD-PHP-CLASSMAP-BROKEN-OUTSIDE-ENTRY-DIR | `src/cli/build_php.rs` | P2 (proposed) | the generated autoloader `require`s a nonexistent path when a class lives outside the entry's directory |
| HELP-EXAMPLES-DO-NOT-RUN | `src/cli/help.rs` | P2 (proposed) | the examples `phg run --help` and `phg disassemble --help` print fail with "no entry point" |
| BENCHMARK-VS-PHP-USES-PATH-PHP | `src/cli/benchmark.rs` | P2 (proposed) | `phg benchmark --vs-php` times whatever `php` is first on PATH, with php.ini loaded, and headlines a "N× faster" winn |
| EXPLAIN-CATALOG-TEACHES-REJECTED-CODE | `src/` | P3 (proposed) | several `phg explain` entries recommend code the compiler rejects |
| S06-S19-F5 | `src/doc_comment.rs` | P3 (proposed) | (P3) `doc_markdown_before` takes the NEAREST `/*` before the `*/` as the comment's opener: a doc comment whose body contains `/*` (a glob su |
| S06-S19-F6 | `src/dap.rs` | P3 (proposed) | security: response injection in the local debug adapter; detail withheld until the fix (DEC-645) |
| S06-S19-F7 | `src/debug.rs` | P3 (proposed) | (P3) Debugger breakpoints are line numbers only (no file), and `setBreakpoints` sent while paused is acknowledged with a `null` body and ign |
| S06-S19-F8 | `src/vm/mod.rs` | P3 (proposed) | (P3) Inline-cache keys are raw `Rc` addresses, and native-built instances get a FRESH `Rc<str>` class name and `Rc<ClassLayout>` per instanc |
| S06-S19-F9 | `src/vm/exec.rs` | P3 (proposed) | (P3) `Op::CallValue` clones the closure's whole capture `Vec` on every call |
| S06-S19-F10 | `src/diagnostic.rs` | P3 (proposed) | (P3) Two copies of the `Diagnostic` doc comment; the first sits on `Frame` |
| S07-F3 | `src/ext/database/natives/sqlite.rs` | P2 (proposed) | SQLite named binds: a placeholder with no bound value silently binds NULL |
| S07-F4 | `src/ext/database/prelude.rs` | P2 (proposed) | `Statement.query()` is quadratic in the row count (prelude `wrapRows`) |
| S07-F5 | `src/ext/database/natives/postgres_sql.rs` | P2 (proposed) | decimal binds to a NUMERIC parameter always fail with WrongType |
| S07-F6 | `src/` | P3 (proposed) | the `?` placeholder scanner rejects valid SQL (extends a known deferral) |
| S07-F7 | `src/` | P3 (proposed) | duplicate column names are kept in the Row map; first one wins |
| S07-F8 | `src/ext/database/natives/mysql.rs` | P3 (proposed) | `execute_many` undo inside a transaction leaves its savepoint open |
| S07-F9 | `src/ext/database/prelude.rs` | P3 (proposed) | stale and contradictory comments in the database prelude |
| S07-F10 | `src/` | P3 (proposed) | MySQL BINARY_FLAG on `_bin` collations may map text columns to bytes |
| S07-F13 | `src/ext/hash/mac.rs` | P3 (proposed) | PBKDF2 recomputes the HMAC key pads on every iteration |
| S07-F16 | `src/ext/http_client/protocol.rs` | P2 (proposed) | non-default http-client: a HEAD request, or a 204/304 carrying Content-Length, fails with a protocol error |
| S07-F17 | `src/ext/http_client/protocol.rs` | P2 (proposed) | security: response framing (non-default http-client); detail withheld until the fix (DEC-645) |
| S07-F18 | `src/` | P3 (proposed) | security: protocol handling (non-default http-client); detail withheld until the fix (DEC-645) |
| S07-F22 | `src/ext/regex/engine.rs` | P2 (proposed) | security: unbounded cache (memory growth); detail withheld until the fix (DEC-645) |
| S07-F23 | `src/ext/debug/natives.rs` | P3 (proposed) | `Debug.dump` of a deep chain is roughly cubic in depth (PHP equally slow) |
| S07-F24 | `src/ext/json/parser/lazy.rs` | P3 (proposed) | lazy JSON materialisation rescans subtrees (O(n x depth)) |
| S07-F25 | `src/ext/mail/prelude.rs` | P3 (proposed) | stale docs and a FileTransport name collision |
| JIT-DECLARED-PARAM-NOT-SEEDED | `src/jit/analyze/mod.rs` | P3 (proposed) | perf only, output correct: the provenance pre-pass proves a param's kind only from an arithmetic use, so `mutable int i = p0; while (i > 0) { i = i - 1; }` sees slot `i` as `Unknown` on entry and `Int` on the back-edge and the function declines (66 of 150 generated programs before the generator wrote `p0 + 0`). Fix: seed declared `int` and `float` params from `Function::param_scalars` (the checker rejects an `int` argument to a `float` param, so the declaration is the run-time kind) |
| JIT-PLACEHOLDER-DERIVED-RET-DECLINES | `src/jit/collect_unboxed.rs` | P3 (proposed) | perf only, output correct: a function whose return is itself a call (`g` returning `k(x)`) records the round-0 `Int` placeholder as its return, so `h(g(y))` over floats is declined by the invented-union backstop and runs on the VM (`a_return_derived_from_a_placeholder_is_declined_not_unioned`). Before 2026-12-09 the shape built a union and panicked. Fix: mark a return computed from a placeholder provisional without starving recursive int functions (fib) of their return kind |
| S10-F4 | `src/jit/handles/json_ext.rs` | P3 (proposed) | (P3) The `json_ext` helper family is compiled, declared and imported into every handle function but never emitted |
| S11-N1 | `src/lift/lifter/decls/statements.rs` | P2 (proposed) | sibling `if`/`else` declarations lift to an undeclared assignment in the THEN branch |
| S11-N2 | `src/lift/lifter/decls/hoist.rs` | P2 (proposed) | a second `for ($i = 0; …)` in the same function lifts with an undeclared `i` |
| S11-N3 | `src/lift/lifter/exprs.rs` | P2 (proposed) | a backed/pure enum case reference lifts to an unqualified `new Case()` |
| S11-N4 | `src/lift/lifter/enums.rs` | P2 (proposed) | enum method receiver parameter collides with a local or a `foreach` binder of the same name |
| S11-N5 | `src/lift/lifter/mappings.rs` | P3 (proposed) | `.=` lifts through the arithmetic `+`, not the DEC-511 concatenation path |
| S11-N6 | `src/lift/lexer.rs` | P3 (proposed) | hex/binary/octal/exponent number literals refused with a misleading message |
| S11-N7 | `src/lift/lifter/decls/mod.rs` | P3 (proposed) | a PHP file with `function main()` AND a top-level `main();` call is refused as ambiguous |
| S11-N8 | `src/json.rs` | P3 (proposed) | `json.rs` surrogate-pair decode does not check the low half |
| S11-N9 | `src/` | P3 (proposed) | smaller draft-quality notes (all loud, no wrong output) |
| S12-F3 | `src/lift/printer/items.rs` | P2 (proposed) | Printer drops a constructor's visibility: a `private __construct` lifts to a public constructor |
| S12-F4 | `src/lift/parser/interp.rs` | P2 (proposed) | Simple-syntax interpolation index silently re-keyed: `"$a[01]"` / `"$a[-0]"` become int keys 1 / 0 |
| S12-F5 | `src/lift/parser/names.rs` | P3 (proposed) | Explicit `use X as Alias` plus an inline fully-qualified `\X` leaves an unresolved bare name |
| S12-F6 | `src/lift/parser/items.rs` | P3 (proposed) | PHP's case-insensitive words lift verbatim: `NULL`/`TRUE`/`FALSE`/`SELF::`, and PHP-4 `var $x;` |
| S12-F7 | `src/lift/parser/interp.rs` | P3 (proposed) | `"{$a["k"]}"` (valid PHP) refused as "unterminated `{…}` interpolation" |
| S12-F8 | `src/lift/parser/docblock.rs` | P3 (proposed) | Docblock type may replace a native `array` type with any type, not only a refinement |
| S12-F9 | `src/lift/parser/closures.rs` | P3 (proposed) | Nits (P3, craftsmanship; each Verified by reading unless marked) |
| LSP-URI-NOT-DECODED | `src/lsp/rpc.rs` | P2 (proposed) | `file://` URIs are not percent-decoded, so a project path with a space loses the loader |
| LSP-AMBIENT-DECLS-SKIPPED | `src/lsp/mod.rs` | P2 (proposed) | the LSP ignores ambient `*.d.phg` files for a file with no user import |
| DECL-FILE-OPENED | `src/loader/entry.rs` | P2 (proposed) | answer to lead CHECK-DECL-FILE-DOUBLE-LOAD: CLI and LSP disagree, both wrong |
| S13-N1 | `src/loader/resolve.rs` | P2 (proposed) | explicit type arguments are not resolved through imports |
| LSP-TRAIT-MEMBER-COMPLETION | `src/lsp/catalog.rs` | P2 (proposed) | instance completion omits members a class gets from `use Trait` |
| LOADER-FIELD-INIT-UNRESOLVED | `src/loader/resolve.rs` | P2 (proposed) | instance field initializers are not resolved to their package by the loader either (same class as STATIC-INIT-PACKAGE-SCOPE) |
| LSP-LOCALS-IN-TRAIT-METHODS | `src/lsp/scope.rs` | P3 (proposed) | locals inside trait method bodies are not resolved |
| LSP-UTF16-COLUMNS | `src/lsp/symbols.rs` | P3 (proposed) | positions count Unicode scalars, LSP clients count UTF-16 units by default |
| LSP-PER-KEYSTROKE-WORK | `src/lsp/mod.rs` | P3 (proposed) | the LSP re-reads and re-parses the workspace on every request |
| S13-N2 | `src/lsp/keywords.rs` | P3 (proposed) | Minor notes (P3, no repro needed) |
| S14-F5 | `src/native/http/request.rs` | P2 (proposed) | security: memory growth on large request bodies; detail withheld until the fix (DEC-645) |
| S14-F6 | `src/native/http/request.rs` | P2 (proposed) | request parsing treats `Content-Type` and `boundary=` case-sensitively where HTTP does not |
| S14-F7 | `src/native/http/serve_register.rs` | P3 (proposed) | a stale module doc comment in `serve_register.rs` |
| S14-F11 | `src/native/log/state.rs` | P2 (proposed) | `RotatingFileHandler` with a huge `keep` loops `keep` times per rotation (a hang on both legs) |
| S14-F15 | `src/native/registry_modules/process_run/` | P2 (proposed) | `Process.runWith`'s timeout does not bound the call when a descendant keeps stdout/stderr open; the PHP leg returns at once — waits on DEC-680 (PENDING, 2026-12-10) |
| S14-F18 | `src/native/math.rs` | P2 (proposed) | Minor findings (P2/P3), grouped |
| HTML-INTERP-LINE-RESET | `src/parser/exprs/primary.rs` | P2 (proposed) | errors inside an `html"…"` hole report line 1 (checker) and the VM faults at line 1 |
| RESOLUTION-RESERVED-METHOD | `src/parser/items/types/traits.rs` | P2 (proposed) | a trait conflict on a method named like a reserved word cannot be resolved |
| TEST-ATTRS-DROPPED | `src/parser/items/decls/items.rs` | P2 (proposed) | attributes on a `test` item are parsed and silently discarded |
| GARBLED-PARSE-DIAGNOSTICS | `src/parser/mod.rs` | P3 (proposed) | sentence-shaped messages passed to `error()`, and a wrong line for E-IMPORT-GROUP-EMPTY |
| NEGATIVE-LITERAL-PATTERN | `src/parser/patterns.rs` | P3 (proposed) | `-1 =>` is not a pattern (uncoded parse error); PHP `match` accepts it |
| S15-N1 | `src/parser/patterns.rs` | P3 (proposed) | Smaller notes (P3, not separate findings) |
| SERVE-HEAD-SENDS-BODY | `src/serve/handlers.rs` | P2 (proposed) | HEAD responses carry the body |
| SERVE-TIMEOUT-INSTANT-OVERFLOW | `src/serve/idle.rs` | P2 (proposed) | a very large configured `--timeout` panics single-threaded serve — **CLOSED 2026-12-10**: same class, found by the sweep for the row above: the panic took the whole server down after its first response, on the pool path too (`await_next_request` is shared); `idle.rs` uses `checked_add`, no deadline when it fails; red first (`a_timeout_too_large_for_the_clock_waits_without_a_deadline`), mutant reddens it, and `ServeConfig(timeout: 9223372036854775807)` serves two requests and stays up. The sweep's other sites hold: `Time.sleep` of `9223372036854775807` ms fits the clock (it sleeps, no panic, probed), `fs_lock` adds a constant, and the HTTP client passes its timeout only to std's socket calls, which clamp it (read, not probed) |
| STATIC-DIRECTORY-SHADOWS-PROGRAM | `src/serve/static_files.rs` | P2 (proposed) | a directory under `public/` returns 404 instead of reaching the program |
| PM-NESTED-VENDOR-DIR-BREAKS-INSTALL | `src/pm/fetch.rs` | P2 (proposed) | a package that contains any `vendor/` directory can never install |
| SERVE-SIGNALS-CANNOT-STOP-A-STUCK-HANDLER | `src/shutdown.rs` | P2 (proposed) | a doc claim that a second Ctrl-C hard-kills a stuck handler is false |
| S16-N1 | `src/serve/static_files.rs` | P3 (proposed) | security: static file serving (minor items); detail withheld until the fix (DEC-645) |
| S17-F12 | `src/tokenizer/mod.rs` | P3 (proposed) | Tokenizer: small robustness and diagnostic notes (P3, batched) |
| FAULT-RATCHET-SINGLE-QUOTE-BLIND | `src/value/faults.rs` | P3 (proposed) | the DEC-361 "no backend re-inlines a fault body" ratchet cannot see the PHP runtime's copies |
| INT-POW-HUGE-EXP-FAULTS | `src/value/decimal.rs` | P3 (proposed) | `1 ** 5000000000`, `0 ** …` and `(-1) ** …` fault "integer overflow" on every leg |
| S18-F7 | `src/transpile/split.rs` | P3 (proposed) | split.rs `fqn` closure carries a redundant `"Main" =>` arm |
| G4-6 | `src/serve/framing.rs` | P2 (proposed) | security: request framing; detail withheld until the fix (DEC-645) |
| G4-7 | `src/native/fs_bodies.rs` | P2 (proposed) | security: filesystem walk hang; detail withheld until the fix (DEC-645) |
| G4-8 | `src/value/` | P2 (proposed) | security: hash-flooding class (map/set build); detail withheld until the fix (DEC-645) |
| G4-9 | `src/serve/` | P2 (proposed) | security: error handling (missing 500); detail withheld until the fix (DEC-645) |
| G4-10 | `src/pm/` | P2 (proposed) | security: package integrity (symlinks); detail withheld until the fix (DEC-645) |
| G4-11 | `Cargo.lock` | P3 (proposed) | security: dependency advisories (non-default features); detail withheld until the fix (DEC-645) |
| G4-12 | `src/serve/framing.rs` | P3 (proposed) | security: request-line validation; detail withheld until the fix (DEC-645) |
| G4-13 | `src/ext/http_client/` | P3 (proposed) | security: argument injection class; detail withheld until the fix (DEC-645) |
| G4-14 | `src/ext/cryptography/natives.rs` | P3 (proposed) | security: resource exhaustion (hash cost parameters); detail withheld until the fix (DEC-645) |
| CORE-FILE-REMOVE | `src/native/`, `examples/` | P2 (proposed): the uncatchable fault is disclosed; `Core.Fs` does the job | DEC-679 RULED (a) 2026-12-10: remove `Core.File`; examples and the lifter move to `Core.Fs` |
| TRANSPILE-ELSEIF-NESTED-OUTPUT | `src/transpile/` | P3 (proposed) | some conditional chains transpile to PHP far larger than their source |

**Conflicts for the developer** (2026-11-17; the grades above stand as ratified; each conflict stays open until ruled):
1. Rule 1's letter against an older or agent grade: STACKDEPTH-deep-member-chain (its own P2), R9-B-5 (FIXED 2026-12-08, moot), R9-H-4,
   R9-AE-10, R9-AE-7, R9-A-1 (each P2 there, graded P1; R9-A-1 FIXED 2026-11-20, so its grade is moot); R9-CJ-3 (P3 there, graded P1); QA-N5 (no earlier grade,
   graded P1 beside STACKDEPTH); PKG-VERBS-HELP (old P1, graded P2); R9-CJ-6 (row 9 P1, graded P2).
2. Resource bounds against PHP: DEEP-EQ-PHP-LIMIT, R9-AE-14, DIAMOND-EXPONENTIAL. One ruling could cover the class: a
   defect, or a disclosed bound.
3. DECIMAL-ORDER blocks by the ruling itself, yet its fix waits on Q-0908-3 (Invariant 16's helper trade).
4. PHP-leg differences that are ruled or disclosed yet not counted among Invariant 1's TWO exceptions:
   STRING-EQ-DECIMAL-ERASED's main shape (DEC-557) and R9-AE-7 (the Maps key-coercion caveat).
5. DEP-ADVISORIES is graded P1 by the letter, but no patched release exists and the path is the non-default `mail`
   DKIM signer, so it would block until upstream ships; the developer may rule it a disclosed exception instead.
6. R9-B-1 loses user data with no program output: P2 by the letter.
7. QA-N6: whether the lift contract covers a bool-typed call (the LIFT-ECHO-INT fix promised literals only).
8. LIBRARY-REACHES-MAIN: the 2026-07-10 "nothing in the wind" rule may already decide it.
9. Row 9 flagged the fix direction of R9-AE-2, R9-CJ-2 and R9-AE-11 as a decision; Invariant 2 makes the tree-walker
   right unless the spec says otherwise.
10. Near the line between P1 and P2: SERVE-REASON-PHRASE (FIXED 2026-12-07, so moot) was P1 by the letter, yet a client acts on the status code,
   not the phrase; SERVE-SPILL sits in Security at P2 because only the
   app's own code can forge the handle. **Superseded 2026-12-09:** the deep review found the spill files a remote exposure (any client grows the
   disk), so SERVE-SPILL is proposed P1 (see its entry).

**Rulings this pass does not make** (raised at the closing check-in, never decided here; DEC-581 was ruled at it, reject): DEC-568, R9-K6, R9-AE-14, Q-0908-3, STRING-EQ-INT-STRING-UNION, the SET-EQ-ORDER carrier,
LIBRARY-REACHES-MAIN, row 4i (STATIC-REDECL-TYPE), the PLAYGROUND-PHP-WASM `STDERR` emit, row 9b's V50, DEC-582
(HOOK-FIELD-SHADOW) and DEC-583 (a partial hook redeclaration typed as whole-property) and DEC-584 (a hooked property inherited from two
parents), all recorded 2026-11-17 while building HOOK-INHERITANCE.

**Order (ratified 2026-11-17; P0 set updated 2026-11-20):** the open P0 set is REGEX-DUP-GROUP-NAME (proposed 2026-11-19, found probing the fancy-regex bump; its fix changes which programs compile, so it is PENDING as DEC-589 and does not block) and CTOR-OVERLOAD-ACCEPTED (proposed 2026-12-09, PENDING DEC-634, does not block) (INIT-READ-BEFORE-SET, DEC-587, found closing INIT-CHAIN, its E-code name ruled as DEC-610, was FIXED 2026-12-08) (TRY-UNWRAP-OPERAND, found fixing GENERIC-PAYLOAD-OPERAND, was FIXED 2026-11-20, plan `docs/plans/2026-11-20-try-unwrap-operand.plan.md`; LAMBDA-CAPTURE-MATCH-BINDING, found the same way, was FIXED 2026-11-19); the dependency refresh (developer directive 2026-11-19) is DONE (plan `docs/plans/2026-11-19-dependency-refresh.plan.md`, pushed `dd623d27`; `gate-php86` red until DEC-588 is ruled) (GENERIC-PAYLOAD-OPERAND was FIXED 2026-11-19, plan `docs/plans/2026-11-19-generic-payload-operand.plan.md`) (IF-CLASS-ARM-TYPE, the developer's pick of 2026-11-19, was FIXED that day, plan `docs/plans/2026-11-19-if-class-arm-type.plan.md`) (INIT-CHAIN, the developer's pick, was FIXED 2026-11-18, plan `docs/plans/2026-11-18-init-chain.plan.md`); the 2026-11-17 P0 set was HOOK-INHERITANCE, INIT-CHAIN, R9-K2 and R9-K1, R9-K2 first (the
developer's choice); then P0 before P1, then the P1 quick wins (`var/claude/aggregate-findings/2026-11-16/report.md`, "Quick wins"), then the rest by
cost. Row 4c, `doing`, keeps its close round 3 (DECOMPOSED-PARENT-TRAITS: first half FIXED 2026-12-07, second half PENDING DEC-611).

**Left the queue, FIXED:** R9-K2 VM-FINALLY-AFTER-THROWING-CATCH (2026-11-17, plan
`docs/plans/2026-11-17-r9-k2-finally.plan.md`; regression `finally_runs_when_the_catch_body_throws`). It was replaced
in table A by HINT-FOO-ERROR-NAME, found while fixing it, so the count stays 72. R9-K1 CTY-MATCH-ARM-BINDING
(2026-11-17, plan `docs/plans/2026-11-17-r9-k1-match-binding-cty.plan.md`; regression
`match_binding_is_an_arithmetic_operand`); the same fix closed a divergence found while making it (a `match` over
two classes typed as its first arm's class, so the VM's `with` built the wrong class). It was replaced in table A by
IF-CLASS-ARM-TYPE, the same divergence in an `if` expression, found while fixing it; GENERIC-PAYLOAD-OPERAND, found closing it, makes the count 73. HOOK-INHERITANCE (2026-11-17, plan
`docs/plans/2026-11-17-hook-inheritance.plan.md`; regression `hooks_are_inherited_like_methods`; DEC-572 built) was
replaced in table A by HOOK-FIELD-SHADOW (DEC-582 PENDING), found while fixing it; HOOK-MI-COLLISION (DEC-584 PENDING)
MI-TRANSPILE-COMPOSITION and OWN-TRAIT-HOOK-SPLIT, found closing it, make the count 76. TRY-UNWRAP-OPERAND (2026-11-20, plan `docs/plans/2026-11-20-try-unwrap-operand.plan.md`;
regression `try_unwrapped_var_is_an_arithmetic_operand`) left the queue. R9-A-1 SERVE-STATIC-EXPOSURE (2026-11-20, plan
`docs/plans/2026-11-20-serve-static-symlink.plan.md`; regression `a_symlink_never_serves_source_or_a_dotfile`) left the queue. R9-G-1 NONUTF8-ARGV (2026-11-20, plan `docs/plans/2026-11-20-nonutf8-argv.plan.md`;
regression `a_non_utf8_argument_is_refused_not_a_panic`) left the queue. Whether non-UTF-8 process input should instead be read lossily (or through a bytes API) is PENDING as
DEC-590. R9-G-2 NONUTF8-ENV (2026-11-20, plan `docs/plans/2026-11-20-nonutf8-env.plan.md`; regression
`a_non_utf8_environment_variable_is_left_out_of_all_on_the_native_legs`) left the queue with the no-ruling fix: such a pair
is left out of `Environment.all()`, as `get()` already answers `null`. PROCESS-ARGS-PHP-SCOPE (found closing R9-G-2,
2026-11-20, plan `docs/plans/2026-11-20-process-args-php-scope.plan.md`; regression
`process_arguments_inside_a_function_match_on_the_php_leg`) left the queue. R9-AE-4 PARSE-TRAILING-NEWLINE (2026-11-23,
plan `docs/plans/2026-11-20-parse-trailing-newline.plan.md`; regression
`a_number_with_a_trailing_newline_is_not_a_number_on_any_leg`) left the queue; its class sibling
VALIDATION-regex-trailing-newline stays. TRIM-DEFAULT-SET-PHP86 (2026-11-23, DEC-588 ruled: `trimAscii` follows PHP 8.6;
regression `trim_of_a_form_feed_follows_php_8_6`) left the queue; the 8.5 lift split it leaves is disclosed as
KNOWN_ISSUES TRIM-FORM-FEED-LIFT-85. PHP86-DEPRECATED-NAMES (2026-11-23: names by DEC-594, `return` in `finally` by DEC-595) and
FINALLY-JUMP-PHP-FATAL (DEC-596) left the queue as `E-FINALLY-EXIT`; LAMBDA-BREAK-OUTER-LOOP, found building it and fixed in
the same change (a `break`/`continue` in a lambda body saw the loop around the lambda: `phg check` passed, the VM refused it
at compile time and the tree-walker ran it), never entered the queue. PHP-BUILTIN-FN-COLLISION (2026-12-03, plan
`docs/plans/2026-11-23-php86-floor-and-bridge.plan.md` step 3; regressions
`a_function_named_after_any_php_internal_function_runs_on_the_php_leg`,
`builtin_named_functions_in_a_namespaced_project_run_on_the_php_leg` and the drift guard
`every_internal_function_of_the_oracle_php_is_mangled`) left the queue: the DEC-420 mangle set is now
`src/lift/lifter/php_internal_functions.txt` (the lifter's list, plus PHP 8.6.0's `clamp` and `chroot`) instead of a
hand list. Five sites found fixing it, fixed in the same change, never entered the queue: in a project's namespaced
emit a `Main` function named after a builtin was defined unrenamed and called renamed (`Call to undefined function
Main\count_()`) and was `use function`-imported unrenamed into every other namespace, where it captured the bare
builtin calls the emitted code makes (`intdiv(` for an integer `/`); a DEC-594 word (`let`) stayed unrenamed inside a
namespace, where PHP 8.6 still prints `Deprecated:`; an overloaded builtin-named function's dispatcher was emitted
unrenamed (`Cannot redeclare`); an `#[Entry]` function named `exec` was defined `exec_` and bootstrapped as PHP's own
`exec()`. Every site now renames the leaf in both modes. R9-CJ-1 PARSEINT-INT-MIN (2026-12-03, same plan step;
regression `parse_int_accepts_the_most_negative_int_on_every_leg`) left the queue: `__phorj_parse_int` detected a clamped
`(int)` by negating the cast value, and `-PHP_INT_MIN` is a float, so `String.parseInt("-9223372036854775808")` was null
on the PHP leg only; it now compares the printed cast value with the input's canonical form (sign kept, `-0` → `0`).
R9-K4 MATH-LOG2 (2026-12-03, same plan step; regression `math_log2_matches_php_log_base_two_on_every_leg`) left the
queue: the native `Math.log2` computed ln(x)/ln(2) believing PHP's `log($x, 2)` does, but PHP calls C `log2()` for base
2, so natively `Math.log2` of 2^29 printed `29.000000000000004` and 111 of 400 random inputs differed from the PHP leg;
the native leg now calls `f64::log2` (0 of 400 differ on 8.6 and 8.5). The native leg moved, not the PHP emit: the
comment it replaces stated the intent was to equal PHP's `log($x, 2)`, and C `log2` is the exact one.
R9-K5 MATH-ATANH (2026-12-03, same plan step; regression `math_atanh_and_angle_conversions_match_php_on_every_leg`)
left the queue: `f64::atanh` is a Rust formula, not C `atanh`, and differed from the PHP leg on 135 of 400 inputs; the
native leg now runs glibc's `atanh` algorithm (0 of 20014 differ on 8.6 and 8.5, host glibc 2.39 and image 2.41).
Mirroring one libm's algorithm can expire with a libm change; the alternative is PENDING as DEC-602. A class sweep of
every `Core.Math` float native against the PHP leg found two siblings, fixed in the same change, never queued:
`degToRad` and `radToDeg` (116 and 101 of 400 differed: Rust multiplies by a folded constant, PHP's `deg2rad` and
`rad2deg` divide first). The sweep's one other hit, a `cosh` value that is an exact decimal tie, is R9-K3.
R9-K3 FLOAT-TIE-PRINT (2026-12-03, same plan step; regression `float_ties_and_powers_of_two_print_rust_digits_on_every_leg`)
left the queue: the PHP leg's `__phorj_float` took `sprintf`'s digits at the shortest length, which round an exact
decimal tie half-even where Rust's shortest Display rounds up; a corpus sweep found a second class in the same printer,
never queued: on a power of two the nearest candidate can fall outside the narrow lower rounding interval, and Rust
prints the one a unit above. The helper (now `src/transpile/runtime_php_float.rs`) picks Rust's digits in both cases:
0 of 32,800 random, power-of-two and tie values and 0 of 12,000 constructed ties differ on 8.6 and 8.5 (before: 101
and 1,517).
R9-AE-12 MATCH-ARM-AFTER-CATCHALL (2026-12-03, same plan step; regression
`match_arm_after_a_catch_all_transpiles_on_every_leg`) left the queue: the `if`/`elseif` lowering of a `match` kept
emitting the arms after an unguarded catch-all as `elseif` after its `else` (or after its bare block when the catch-all
came first), which PHP rejects at parse time, in every position (assign, operand, return, statement). The chain now
ends at the catch-all; those arms never run (W-MATCH-UNREACHABLE), and a guarded binding keeps its successors.
R9-AE-1 INT-POW (2026-12-03, same plan step; regression `int_power_faults_like_the_kernel_on_every_leg`) left the
queue: `int ** int` and `Math.integerPower` returned a float on the PHP leg (`2 ** -1` printed `0.5`, `2 ** 63` a
rounded float, `1 ** 5000000000` printed `1`) where the native legs fault. Both now erase to `__phorj_checked_pow`,
which faults like `value::int_pow` in its order (negative exponent, exponent past `u32::MAX`, overflow), and `**`
keeps its int kind in the transpiler, so `(b ** 62) * 4` takes `__phorj_checked_mul`. Seven of the ten fault cases
were silent successes on PHP before; LIFT-MATCH-DEFAULT-ORDER joined the queue (found while closing R9-AE-12).
LIFT-MATCH-DEFAULT-ORDER (2026-12-03, same plan step; regressions `a_default_written_first_in_a_value_match_is_tried_last`
and the `match_default_written_first_or_middle` round-trip) left the queue the same day: PHP tries a value `match`'s
`default` after every other arm wherever it is written, and the lift kept its position, so phorj's first-match `match`
returned the fallback (`d|d|low|d|d` where PHP prints `three|d|low|three|d`). The fallback is now emitted last, as the
`match (true)` lowering already did; `switch` is refused by name. FLOAT-POW-ZERO-NEGATIVE joined the queue.
FLOAT-POW-ZERO-NEGATIVE (2026-12-03, same plan step; regression `float_zero_to_a_negative_power_prints_no_php_notice`)
left the queue the same day: a float zero to a negative power is `inf` or `-inf` on every leg, but PHP 8.4+ `**` and
`pow` also printed `Deprecated: Power of base 0 and negative exponent` on stdout. Float `**` and `Math.pow` now go
through `__phorj_float_pow`, which returns the IEEE 754 value without the notice (`-inf` only for `-0.0` to a negative
odd integer). The test runs the PHP leg a second time with `display_errors=1`: the oracle harness sends notices to
stderr where it loads bcmath with `-d`, which hid this one on the cloud host runner.
UNTYPED-CHECKED-OPERAND (2026-12-03, found by its 6C probe; regression
`checked_ops_type_match_locals_if_values_and_one_sided_powers`) never entered the queue: the transpiler picks a
checked helper only for an operand it can type, and a local declared from a `match` or from `f()?` lost its declared
type, an `if`/`match` value had none, and `**` needed both operands typed. So `int mv = match …; mv * 4` printed a
float and exited 0 on PHP where every native leg faults, and a float zero to a negative power through such an operand
still printed the notice. Both special `VarDecl` arms now record the kind, an `if`/`match` value takes the kind its
branches agree on (an arm whose pattern binds a name is skipped: outside the arm the name is untyped, and `k + 1` with a `decimal` `k` would read as `Int`; regression `match_value_kind_ignores_arms_that_bind_names`), and `**` routes on one typed operand,
Float tried first (a guard only: without a wrong kind the checker makes the order unobservable, so it is untested).
A follow-up swept every `declare` site of the transpiler: constructor, property `set` and
synthesized-constructor parameters, the C-`for` init local, destructuring binders and the `if (var x = opt)` bind
were untyped too (a constructor case faulted on PHP only through a `TypeError` on the typed property, which is why the
regression prints the product instead of storing it); all now record their kind. Left over and queued:
GENERIC-OPERAND-CHECKED-ARITH (a binder whose initializer is a generic read was part of it until the 2026-12-05
UNTYPED-DECIMAL-OPERAND fix typed every `var` int/decimal), HARNESS-PHP-NOTICES-HIDDEN. UNTYPED-DECIMAL-OPERAND
(narrowed 2026-12-05, closed 2026-12-06; plan `docs/plans/2026-12-05-untyped-decimal-operand.plan.md`; regressions
`inferred_scalar_var_keeps_its_operator` and `match_value_with_binding_arms_keeps_its_operator`) left the queue: a
`match` used directly as an operand now takes the kind its arms agree on, each arm judged with its binders typed as its
own emission types them (`src/transpile/kinds_arms.rs`); an arm with a binder the transpiler cannot type (a generic
enum's payload) is still left out, and that shape stays in GENERIC-OPERAND-CHECKED-ARITH. The table-A count was
recounted from the rows (49): the 2026-12-03 fixes had left it at 54. GENERIC-OPERAND-CHECKED-ARITH (closed 2026-12-06;
regression `generic_member_read_takes_its_type_arguments_operator`) left the queue too: `erase_generics` keeps each class,
enum or interface parameter's position on `Type::Erased`, and the transpiler substitutes the instance's type argument into
a member's or payload's declared type (`src/transpile/kinds_generic.rs`), for the arm's emission and the match value's
join alike. Its residual, a receiver whose type the program never writes, is GENERIC-INFERRED-RECEIVER; the two other
rows its probes found are MATCH-ARM-FAULT-LINE and GENERIC-STRUCT-PATTERN-FIELD (table A, 51). SORTWITH-PANIC (P0,
found and closed 2026-12-06 probing R9-AE-8, so it never sat in table B; plan `docs/plans/2026-12-06-list-ordering.plan.md`,
regression `sort_with_a_non_total_comparator_never_aborts`): `List.sortWith` with `a <=> b` over floats holding a NaN
aborted both native legs (rc=101, std's sort panics on a comparator that is not a total order since Rust 1.81). Every
`Core.List` sort now goes through `stable_order` (`src/native/list_order.rs`), which cannot panic. The same probes added
SORT-ALGORITHM-PARITY (PENDING DEC-603), LIST-DECIMAL-ORDER (PENDING DEC-604) and GENERIC-INTERFACE-RECEIVER (table A, 54); its 6C added CLASS-DECL-ORDER (55). R9-AE-8 SORT-FLOAT-ZERO-NAN (P1) FIXED 2026-12-06 (regression `float_order_and_folds_follow_php_spaceship`, same plan): inside a sort `-0.0` and `0.0` are equal, as with PHP's `<=>` (the native comparator put every `-0` first), and `min`/`max`/`minBy`/`maxBy` run the PHP helpers' loop on PHP's `<=>` itself, NaN Greater both ways (`[NaN, 2, 1].max()` was `NaN` natively, `2` on PHP); the NaN place inside a sort stays with SORT-ALGORITHM-PARITY (table A, 54). CLASS-DECL-ORDER (P1) FIXED 2026-12-06 (plan `docs/plans/2026-12-06-class-decl-order.plan.md`, regressions `types_declared_before_their_parents_run_on_the_php_leg`, `declaration_order_moves_a_type_only_when_it_must`, `a_child_in_an_earlier_package_than_its_parent_runs_on_the_php_leg`): the transpiler emits every type after what it extends, implements or uses, otherwise in source order, in one file and across a project's namespace blocks (`Acme\Kid extends \Zed\Base` stopped PHP when `Base` implemented an interface). Its re-probe found OVERLOAD-DISPATCH-ORDER (P1), FIXED in the same change (regression `overload_dispatch_tests_the_most_specific_overload_first`): with `A extends B`, `f(new A())` took `f(B)` on PHP (`BBX` where the native legs print `ABX`), because the transpiler ordered the dispatcher by an oracle that held interfaces only, never a parent class, with a stable sort that cannot order a partial order; it now uses the backends' `instanceof_table` and the same stable topological order. Its 3C added VARIANCE-FORWARD-CLASS (PENDING DEC-605; table A stays 54). GENERIC-INTERFACE-RECEIVER (P1) FIXED 2026-12-06, widened as INTERFACE-RECEIVER (regression `interface_and_trait_method_results_take_their_operator`): a method result read through ANY interface-typed receiver, generic or not, through a parent interface, or a method or field from a used trait reached the transpiler untyped and took PHP's bare operator (`Cnt c; c.n() * 4` printed a float on PHP where both native legs fault; a `decimal` through an interface printed `3.3` for `3.30`); the transpiler now records interface and trait method results and trait fields like a class's and walks a class's interfaces and traits and an interface's parents (table A, 53). R9-CJ-4 CSV-TRAILING-CR (P1) FIXED 2026-12-06 (plan `docs/plans/2026-12-06-csv-line-endings.plan.md`, regressions `csv_parse_cuts_line_endings_like_php`, `parse_cuts_line_endings_like_php`, `parse_skips_any_c_space_before_a_quote`): `Csv.parse` now follows `str_getcsv` on line endings (one cut off the row, one more off every unquoted field: `a\r` was `a\r` natively, `a` on PHP) and skips any C whitespace before an opening quote (`\f"a"` was unquoted natively); a row that is only a line ending gives zero fields like `""`, where PHP's `[null]` is mapped to `[]`. Random rows disagreed on 2302 of 3001 before, 0 of 9003 after (table A, 52). Its 6C found TRAIT-DECIMAL-EQ (P1), FIXED in the next commit (regression `object_equality_sees_a_trait_decimal_field`): object `==` on the PHP leg used the strict helper for a class whose only `decimal` comes from a used trait (a field or a promoted trait-constructor param), so `1.10d` against `1.1d` compared unequal on PHP and equal natively; it predates INTERFACE-RECEIVER (same on the older binary). Table A had said 54 in its heading after two closures; recounted, 52. GENERIC-INFERRED-RECEIVER (P1) FIXED 2026-12-06 (regressions `an_inferred_generic_receiver_takes_its_type_arguments_operator`, `an_inferred_generic_receiver_from_another_package_takes_its_operator`): a generic instance held in a `var` whose type the program never writes (`var h = new Holder(1.25d)`) reached the transpiler as the bare class, so its generic members took PHP's bare operator (`h.v * 2` printed `2.5` for `2.50`; an `int` past i64 printed a float where both native legs fault); the checker now writes the inferred type onto the `var` when it is an instance of a class, enum or interface the program declares (`record_inferred_var`, `src/checker/resolutions.rs`), as it already did for `int`, `decimal` and tuples; a type argument the checker could not bind (`E` in `new Success(1.25d)`) or a type parameter is written as an erased hole, which types nothing. The same change fixes a generic enum, a generic interface held in a `var`, a generic function's result and a class returned by a generic function (`var b = first([new Big()]); b.n() * 2` printed `4.4` for `4.40`). Six examples' PHP changed (a `string` element no longer needs the `__phorj_str` helper); all six agree on every leg (table A, 51). Its gate found ARM-JOIN-NARROW (P1), FIXED in the same change (regressions `a_match_or_list_of_a_class_and_its_parent_is_the_parent`, `match_and_collection_literals_take_the_wider_type`): a `match`, a list literal or a map literal took its FIRST arm's or element's type, so `match (k) { 0 => new Kid(0), default => new Par(3) }` was a `Kid`, `Kid om = …` was accepted holding a `Par`, and the VM's `with` rebuilt it as a `Kid` (`kid` on the VM, `par` on the tree-walker and PHP; the same for `[new Kid(1), new Par(2)][1]` through the compiler's own first-element `CTy`). The checker now takes the wider type, as DEC-535 already did for an `if` (`wider_of`, `src/checker/expr/literals.rs`), and the compiler's list and map literal `CTy` lets every element vote (`join_arm_ctys`, which now keeps each seen type once, so a long literal stays linear); a program that stored the wider value in the narrower type is now a type error. VALIDATION-regex-trailing-newline (P1) FIXED 2026-12-06 (regression `validation_predicates_reject_a_trailing_newline_on_every_leg`): `isInt`/`isNumber`/`isAlpha`/`isAlnum`/`isHex` transpiled to `preg_match('/^…$/')`, whose `$` also matches before a final `\n`, so `isAlpha("abc\n")` was `true` on PHP and `false` natively; the five patterns now carry the `D` flag like the char-class predicates (table A, 50). LIST-CONTAINS-INSTANCES (P1) FIXED 2026-12-07 (regressions `list_searches_use_value_equality_on_every_leg`, `list_searches_use_value_equality_across_packages`, `list_search_comparison_follows_the_element_kind`): `List.contains`/`indexOf`/`lastIndexOf`/`unique`/`difference`/`intersection` and `Map.containsValue` lowered to PHP's strict `in_array`/`array_search`, identity on two instances, scale-sensitive on two decimals and order-sensitive on two maps (`[new Pt(1)]` did not contain `new Pt(1)` on PHP); the transpiler now picks the comparison from the element kind by `==`'s rule (`src/transpile/runtime_php_search.rs`, one `__phorj_search` helper), strings and scalars keeping the strict search byte for byte. Its 3C found DECIMAL-EQ-PRECISION (P1, the equality twin of DECIMAL-ORDER, awaiting Q-0908-3) and SET-ELEMENT-KIND (P0 proposed, PENDING DEC-606) (table A, 51). SERVE-REASON-PHRASE (P1) FIXED 2026-12-07 (regression `response_reason_names_every_registered_status`, plan `docs/plans/2026-12-07-serve-reason-phrase.plan.md`): `Response.reason` named only 200, 400 and 404, so every other status went out as `Internal Server Error` (`HTTP/1.1 302 Internal Server Error`) on every leg; it now names the 61 codes of the IANA registry by their RFC 9110 names and gives an unregistered code an empty phrase (`HTTP/1.1 299 `, RFC 9112). `http_prelude.rs` was split first (`32e96dfe`, Invariant 13). Its 3C found SERVE-STATUS-RANGE (table D, PENDING DEC-607) (table A, 50). NULL-SAFE-UNKNOWN-MEMBER (P1) FIXED 2026-12-07 (regression `a_null_safe_access_to_an_undeclared_member_is_null_on_every_leg`, plan `docs/plans/2026-12-07-null-safe-unknown-member.plan.md`): the checker accepts any name after `?.` on a receiver it typed `null`, and the VM compiler stopped on it (``compile error: unknown field `foo` ``, and ``cannot infer type of field`` for `(null?.a ?? 7) + 1`) where the tree-walker and PHP give the coalesced value; not only a literal `null` reached it, any receiver typed `null` did. The compiler now emits the `unreachable` fault for an undeclared name inside the safe access and types a safe field read or method call on an untyped receiver as untyped (table A, 48: recounted, the heading had said 50 for 49 rows). SET-HOOK-DURING-CONSTRUCTION (P1, audit plan row 4f, DEC-571 RULED (a)) FIXED 2026-12-07 (regression `a_subclass_set_hook_runs_at_construction_and_with_on_every_leg`, plan `docs/plans/2026-12-07-set-hook-during-construction.plan.md`): a promoted constructor parameter and a field initializer now go through the runtime class's set hook after promotion and before any body, and `with` evaluates every override before writing each through it, on both native legs as in PHP; HOOK-SELF-ACCESS (PENDING DEC-608) took its place in table A, still 48. BARE-NAME-SUBCLASS (P1, audit plan row 4g, DEC-573 RULED (a)) FIXED 2026-12-07 (regression `a_bare_name_matching_only_a_subclass_field_is_the_function_on_every_leg`, plan `docs/plans/2026-12-07-bare-name-subclass.plan.md`): the tree-walker read a field only a subclass stores where the VM and PHP called the function, and a parent constructor body run for such a subclass split all three legs; no leg resolves a bare name to a field now, and `E-BARE-FIELD` stays a lint for the class's own fields; whether it stays for a trait's users' fields is PENDING DEC-609 (unchanged meanwhile) (table A, 47). CTOR-PLAN-SHARED-SCOPE (P0, found 2026-12-07 tracing MI-TRANSPILE-COMPOSITION) FIXED 2026-12-07 (regression `each_parent_constructor_body_has_its_own_scope_on_every_leg`, plan `docs/plans/2026-12-07-ctor-plan-shared-scope.plan.md`): a class with no own constructor and several parents compiled every parent constructor body into one VM frame (`new C(4, "s")` with `A(int x)` and `B(string x)` printed `as1` for `a5`) and one PHP `__construct` (`Redefinition of parameter $x`; a local leaked forward; an early `return` skipped later bodies); the VM now hides every other entry's parameters and every earlier body's locals while a body compiles, and PHP gives each body its own `__phorj_ctor_<Class>_<k>` method. It fixes MI-TRANSPILE-COMPOSITION's unhooked diamond (with a hook on the shared base PHP now stops at that entry's hooked-property composition fatal); its probes found PARENT-CTOR-INTO-MULTI-PARENT, PARENT-CTOR-RETURN-ESCAPES and MI-CROSS-PACKAGE-TRANSPILE (all P1 proposed) (table A, 51). PARENT-CTOR-AS-CALL FIXED 2026-12-07 (regression `a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg`, fifteen shapes on the three legs, PHP 8.6 and 8.5; plan `docs/plans/2026-12-07-parent-ctor-as-call.plan.md`): `inline_parent_ctors` spliced ONE parent constructor body into the child's constructor, so a forward into a multi-parent parent ran only the first parent's body, a `return` in it ended the child's constructor, `parent` in it meant the child's parent (all three legs alike), and in PHP its parameters and locals overwrote the child's. It now evaluates the arguments once into temps, promotes, initializes (DEC-585), then calls one synthesized `__phorj_ctorbody_<Owner>` method per owner body of the target's plan, which reflection hides on every leg. Closes PARENT-CTOR-INTO-MULTI-PARENT, PARENT-CTOR-RETURN-ESCAPES, PARENT-CTOR-SCOPE-LEAK and PARENT-CTOR-PARENT-CALL; records PARENT-CTOR-DEFAULT-ARGS (P2 proposed, table D); its 6C follow-up runs the promotions and the forwarded initializers as calls too (`__phorj_ctorpromote_<Owner>`, `__phorj_ctorinit_<Class>`), in their own class's scope, which closes FORWARD-PRIVATE-INIT and a `private` promoted parameter of the target (table A, 48). Then NAMED-ANCESTOR-SKIPPED-INITS (P0, found by the follow-up's 6C read and fixed in its own change; pre-existing since INIT-CHAIN): a named-ancestor forward initialized only the classes on the first-parent chain between the forwarding class and the target, so `parent(B).constructor(4)` from `D` through `C extends A, B`, or `parent(A).constructor(1)` with a second branch `B extends M`, left their fields unset (`no field` on every leg, `Typed property … before initialization` in PHP); it now initializes every ancestor the target's own construction does not, base-first, each once (three `pcc_named_*` shapes, PHP 8.6 and 8.5). Its 6C found that the new set re-ran a direct parent's initializers after that parent's body when `C extends A, B` forwards to both (`c.a` printed `5` for `1`, every leg; the commit's "a direct-parent forward still gives none" was false): a constructor's forwards now share one set, every ancestor that NO forward of that constructor names, base-first, emitted after each target's chain (`skipped_inits`; three more `pcc_*` shapes; `forward.rs` split from `mod.rs`), recording FORWARD-MULTI-TARGET (PENDING DEC-613, table A, 49) and a fourth TRACE-FRAME-NAMES item (the synthesized frame). Its own 6C found that subtracting every forward's target broke forwards on exclusive branches, the single-chain `if (f) { parent(A)… } else { parent(B)… }` included, which `34ea4558` handled (`no field b on D`, every leg); step 9 counts on a forward only when it is a direct statement of the constructor body (and subtracts what an earlier direct forward ran), which also makes two direct forwards through one skipped class initialize it once; three more `pcc_*` shapes, FORWARD-MULTI-TARGET narrowed to forwards nested together (P1 proposed). Its 6C review (backend-parity lens, FINDINGS 4) widened it again: direct forwards whose targets overlap, and a conditional forward before a direct one, re-run an initializer after its class's body (`a=5`, every leg); recorded under DEC-613, not fixed in the lowering, because the fix would reverse DEC-585's pinned double forward. It also filed PARENT-IN-LAMBDA (table A, P1 proposed, predates the series), recorded where a named forward places the skipped initializers under INIT-READ-BEFORE-SET (DEC-587's check must model it), and raised PENDING DEC-614 (a diamond base under a named forward: once today, per arm in normal construction). Table A recounted from its rows. FORWARDER-NEVER-RUNS (P1, found probing the step-9 review, not in table A) FIXED 2026-12-07: a forwarding parent whose constructor a child's own (or a trait's) replaces no longer stops the initializer chain (`no field g on T`, every leg); three `initchain_forward*` shapes in `init_chain_keeps_the_forwarding_and_diamond_shapes`, red before the fix, mutants M1 to M4 each redden them. PARENT-IN-LAMBDA (table A) FIXED 2026-12-07: `parent.m()` in a lambda runs on every leg against the lambda's own class (the VM and tree-walker now capture the receiver for it, the tree-walker also the lexical class), and `parent.constructor(…)` in a lambda is `E-PARENT-CTOR-OUTSIDE`; table A recounted. MI-CROSS-PACKAGE-TRANSPILE (P1) FIXED 2026-12-07 (regressions `a_multi_parent_constructor_plan_faults_alike_and_runs_across_packages`, now on the PHP leg too, and `a_multi_parent_class_across_packages_runs_alike_on_every_leg`, four shapes, PHP 8.6 and 8.5): the namespaced emit path now dispatches a multi-parent or decomposed class like the flat one, and its `I`/`T` companions are namespaced references; its probes found XPKG-STATIC-NAME (P1 proposed, table A, which stays 50) and XPKG-TYPE-PATTERN (P2 proposed, table D).

**Left the queue at ratification (2026-11-17):** STATIC-COMPOSITION-PARITY (its five items FIXED; its open remainder is
DECOMPOSED-PARENT-TRAITS); DEV-PRERELEASE-FROM-BRANCH (accepted by the developer 2026-11-07); `Expr::New` inside an
attribute argument (guarded by a test, no reachable wrong behaviour); the FS de-quarantine transpile P1s (both FIXED
2026-07-22); the DEC-205 cycle leak under `serve` (a ruled build, a defect once the axis-3 soak shows growth); the
php-wasm environment half of PLAYGROUND-PHP-WASM.

**Excluded when seeding, with the reason** (challenge any of these at the grading pass): SERVE-TLS (ruled-deferred
feature); CRAFT-2026-07-20 (craft flags, no behaviour); TEST-STDIN-INHERIT (test harness, not the product);
"Native fault text differs" (recorded as not a divergence); PLAYGROUND-EQ-UNGUARDED (a missing check, no wrong
output recorded).

**Excluded at the grading pass (row 9, 2026-11-17, by the developer's scope ruling):** row 9's docs and help
stale facts (inspect E-1, sleuth CJ-11 and CJ-9), CI and gate holes (inspect F-1 and F-2, sleuth F-1, F-2 and F-9), lifter
refusals of PHP features (missing features, MASTER-PLAN W4-7), LSP surface gaps (Invariant 17 completeness, gaps N3-N8),
the owed axes and every /forge design finding stay in the gitignored row 9 report. Not swept at this pass: row 9's P3
tail (about 41 sleuth and 38 inspect items) against rule 1's letter, from which only R9-CJ-3 was lifted; the `KNOWN_ISSUES.md` headings, which
were not reconciled against the queue (at least NARROWED-REASSIGN and LIFT-TERNARY-IN-CONCAT are in neither the queue nor
an exclusion), nor the numbered items inside larger sections (two were found and added: SERVE-REASON-PHRASE,
SERVE-SPILL); and the five seeding exclusions above, which were not re-read.


## ▶ PREVIOUS CURSOR (2026-09-04 → 05) — **THE BIG WAVE**

Developer directive, 2026-09-04: *"a very big wave … perf/lsp/editors/lift/transpile/vision … a
continuous/autonomous very long session"*. Plan: `docs/plans/2026-09-04-big-wave.plan.md` (six
lanes, each landed as its own green commit; its Lanes E/F are POINTERS at readiness steps 19 and 3).
Landed so far: **Lane D** `58ed82d0` (the helper-bucket header ratcheted three ways against the
registry — it had drifted 173-vs-187 for four months under a comment claiming it could not);
**Lane C** `71fc9377` (every `lift_from` registration proven to FIRE end to end, `array_slice` →
`List.slice` claimed after a 7/7 three-leg oracle check; both of the lane's starting premises were
phantom gaps and are recorded as such). **Lane A** `39ec01a7` (LSP signature help — the last capability Invariant 17 names by name — plus
both editors, VS Code 0.6.0); **Lane B-1** `3a44a264` (the surface ratchet had been measuring the
WRONG things — it scanned the `phg explain` catalog as emit sites, saw only one of three emit forms,
and counted LSP providers from test strings; made honest: 258/311, providers 9); **Lane B-2**
`51e2efed` (the 53 truly-unasserted codes fixtured → **311/311 — Invariant 17's 100% rule for
diagnostics is CLOSED**); **Lane F** `13e913a0` (§4.20 parity recompute: ≈71 / 59 / 72); **Lane E**
`b15ff3b1` (DEC-431 B — the VM's quadratic `s = s + x` made amortised O(1) by a `Concat`/`SetLocal`
lookahead, 425 ms → 18 ms on `strappend --no-jit`; no new `Op`). **OWED at this close:** the full
pre-push gate (`nextest --all-features`, both clippies, doc-tests, `validate-infra`) — three hooked
commits were stopped externally under a 22/8 load and the developer ruled `--no-verify` with targeted
`-j2` verification (big-wave plan Decisions Log, 2026-09-05 00:48); every lane's own tests, sabotage
and three-leg checks ran green in completed jobs. Run the gate on a quiet box before the next push;
time zones (step 10) remain the next readiness step after the wave.

**Wave 2 (2026-09-05, same directive, plan `docs/plans/2026-09-05-big-wave-2.plan.md`) — the
developer's question *"is phorj 100% capable of implementing a project like scout / invoiceninja /
twes-in?"* was answered NO (parity ≈71%, readiness 9/19) and turned into **Lane R**: lift REAL scout
modules, fix what is mechanical, bank what is a ruling, stand up a real macro-benchmark twin. Landed
in this wave: **Lane T** (namespaced `Debug.dump` of enums — the `__phorj_debug_enums` table keyed by
FQN; `examples/project/reflectdump/` measures it on three legs), **Lane L** (LIFT-ECHO-INT fixed in
the lifter: a non-string echo argument becomes ONE interpolation, a bare variable and a string
literal stay as written), **Lane A** (`workspace/symbol` + `foldingRange`, providers 9 → 11, both
editors + VS Code 0.7.0, ratchet floor re-frozen and its summary now says MET at 311/311), the
Invariant-13 splits the size gate demanded (`vm/concat.rs`, `lsp/{signature,rpc}.rs`,
`transpile/helper_buckets/`, the lift test modules), and **Lane R v1** — the two parser refusals
that blocked 5/5 scout modules (`readonly class`, PHP 8.3 typed class constants) now lift; then
**R-2** `4cab4ed7` (arrow closures → lambdas), **R-3** `b5145855` (array append → `List.append`,
primitive casts → `as`, root-qualified names → implicit `use`), **R-4** (docblock generics type the
bare `array` — the wall behind all five modules; named arguments in every argument list), **R-5**
`691ea21c` (interfaces, parameter defaults, `@`-suppression dropped, root-qualified parents,
`1_000`), **R-6** `be09639b` (an empty literal takes its type from a `@var` or the declared return),
**R-7** `acf0ba00` (`self` → the enclosing class exactly, a property default → a field
initializer, root-qualified `instanceof`), and **R-8** `4cc00c6f` (the static-factory idiom: a
static method is never `open`, `new self(…)` and `self::` name the enclosing class, `static` refused
loudly in all three positions). Each step was re-measured on the five modules before the
next was chosen, and on the whole tree at each landing: **12/120 → 42/120 → 54/121 files lift**,
12 of them checking clean standalone (the rest reference siblings and check only as a project).

The Invariant-9 example for R-7 (`de8f0276`) found two lifter bugs by being RUN rather than read: a
root-qualified name pointing into the file's OWN namespace became an import of itself, and every
top-level statement got a fresh already-declared set, so a file-scope reassignment re-declared its
variable — a shape almost every PHP script contains. Both fixed and sabotage-proven; the remaining
known gap is `§LIFT-DISCARD` (a call written for effect lifts fine, then fails `phg check`).

**Lane F landed too — DEC-475**: every `Http.ServeConfig` field is nullable (`null` = unset), the
effective defaults moved to the consumption sites, and `E-SERVE-CONFIG-RANGE` validates
`port`/`workers`/`timeout`/`maxBodySize` before the socket binds. That closes
KNOWN_ISSUES §SERVE-CONFIG-PROVENANCE: `timeout: 0` ("no timeout") is expressible for the first
time, and a CLI flag overriding a hand-written default is announced instead of falling silent.
UNIFIED-SPEC's D4 is amended in the same change, as the ruling requires.

R-8 was chosen by censusing the check errors of every file that lifts, and the same census is now
the map for what follows: `E-UNKNOWN-TYPE` 36 + `E-UNKNOWN-IDENT` 22 + `E-MODULE-NOT-FOUND` 14 are
ONE wall (a file referencing a sibling that does not lift yet) and fall only to raising the lift
count; of the 67 files that still refuse, the bare `array` inference wall (12) and `array{…}` shapes
(14) are the whole ballgame, and BOTH are banked developer questions rather than autonomous work.
`E-UNUSED-VALUE` does not appear at all — `§LIFT-DISCARD` is real but is not what blocks scout. **Deferred by ruling**
(plan Decisions Log 11:10): `clone($x, [...])` → `with`, `list()`, `: never`, first-class
callables, `...$spread` (no phorj form), `?? throw` (no throw expression), and `yield` (a LANGUAGE
gap — DEC-479 generators are RULED, build QUEUED; 22 scout files). Two banked questions for the developer in the plan's *Needs input*
(Q-W2-1 `Color.Green` cross-package, Q-W2-2 `Acme\Color.Green` rendering). **The OWED gate has since RUN** (2026-09-05 12:37, on `be09639b`) and was
RED on 2 of 9 steps — the repo format sweep (8 non-canonical `.phg`) and BOTH clippy tiers. Neither
is reachable from the fast pre-commit tier, which is exactly the debt `--no-verify` under load
creates. Fixed at the root in `7f441a09` (`phg lift` now writes the formatter's canonical bytes, so
the pair gate and the format sweep stop demanding different text), after which the full ten-step
gate was green on the frozen commit and wave-1 + wave-2 were PUSHED (`39529d95..bad2ac87`).

## ▶ CURRENT CURSOR (2026-08-29) — **S3.5 SHIPPED. DEC-331 SLICE 3 IS CLOSED.**

**DEC-331 D7 built: `phg serve` terminates TLS**, feature-gated `http-server-tls`. HTTPS enables iff
BOTH `cert` and `key` are set on the registered `ServeConfig` — no `--tls` flag, no switch;
`tlsMinVersion` (`"1.2"` default, `"1.3"`) is the floor. **All five of Slice 3 are now built**
(D1/D4/D5/D6/D7).

**It added NO crate.** rustls 0.23 has no client/server feature split, so the outbound HTTP client's
existing feature set already compiled `ServerConfig`/`ServerConnection`/`StreamOwned`. PEM decoding is
hand-rolled (`src/serve/pem.rs`, ~85 lines) rather than admitting a fifteenth dependency. If someone
later proposes a PEM crate: the decoder is tested to yield FEWER blocks on malformed input, never a
wrong one, which is the only property `tls::build` relies on.

**Six things that will bite whoever touches this next:**
- **A lone `cert` is an ERROR, not plain HTTP.** D7's surface says "iff BOTH are set", and the literal
  reading is a silent downgrade to clear text on a port the operator believes is encrypted. The
  refusal is the ruling (`E-SERVE-TLS-INCOMPLETE`); do not "fix" it back toward the spec text.
- **`TlsServer` is an UNINHABITED enum without the feature** — not a struct that is never built. That
  is what makes "a non-TLS build cannot serve a TLS-configured program in the clear" a fact about the
  types; `Conn::accept` discharges the branch with `match *never {}`. Turning it into a struct would
  silently delete the guarantee while every test still passed.
- **Config errors outrank build errors**, pinned by a test: a lone `cert` on a feature-off build
  reports `-INCOMPLETE`, not `-DISABLED`, because the config is wrong however phg was compiled.
- **The stream is wrapped only AFTER blocking mode + timeouts are set on the raw `TcpStream`.** rustls
  fails outright on a non-blocking socket, and running the handshake through those same timeouts is
  what bounds a TLS-level slowloris. Both accept paths already did this; do not hoist the wrap.
- **The handshake happens in the WORKER, never the accept loop.** `StreamOwned` drives it on first
  read, so a stalled client cannot serialize `accept()` and starve the pool.
- **TLS is read directly from the config, NOT through `settings::resolve`.** That function is the
  flag-vs-config PRECEDENCE rule and D7 rules there is no TLS flag — one source, no precedence. It
  would also give `ServeSettings` (which derives `PartialEq, Eq`) a field whose type has neither.

`src/serve/transport.rs` fell 635 → 455 lines and **left `scripts/size-baseline.txt`** (the ratchet
tightens): the wire framing moved to `src/serve/framing.rs`, which is where it belonged — every
function there is generic over `Read` or pure over `&[u8]`.

**Deferred BY RULING, not oversight** (KNOWN_ISSUES §SERVE-TLS): HTTP→HTTPS redirect, HSTS,
certificate hot-reload, mTLS. Cert paths resolve against the process cwd, not the site-mode app root;
passphrase-protected keys are not supported.

### ⊳ CURSOR 2026-09-02 (evening) — panel round 3 in-repo, the readiness wave is the next body of work

**Read first:** `docs/plans/2026-09-02-php-parity-readiness.plan.md` (the delta against three real PHP
apps + cross-language + PHP ecosystem, the ruled ORDER, the questions queue) and
`docs/plans/2026-08-31-post-slice3-consolidation.plan.md` § "Panel round 3" (35 findings transcribed
in-repo, disposition per finding) + its Decisions Log (the 2026-09-02 rulings).

**Gate: CLOSED (DEC-490, 2026-09-03) on the round-4 fixes** — the readiness wave is the active body of
work; OWED at this close: the parity-% recompute (M-gap-matrix §4). History: panel round 3 ran on frozen `6a18f71a` over `0c982019..6a18f71a`: correctness 12
(1×P0 `default_fills` collision reproduced on 3 legs), completeness 16 (3×P1), safety 7. DEC-481
(fix-then-verify) ruled the closing rule: every P0/P1 fixed, freeze, ONE round. **Round 4 ran on
`bfafdd23`** (correctness 8, safety 8, completeness 13 — see the consolidation plan § "Panel round
4"): its P1s are fixed in the commits after it; whether they close the gate or a round 5 is owed is
the developer's call, asked at the end of step 1.

**ORDER (ruled 17:05):** (1) harness trust — panel disposition (C6 `default_fills` P0 FIXED `53df9ef1`+`1e62f74a`; the three ungated PHP-emit paths C7/C8/F1 FIXED `06e9e975`; the LSP/check test-mode path DONE (DEC-486); the differential floor K4 DONE; DEC-459 prelude isolation BUILT; C10/F4 malformed Content-Length FIXED; the regex cluster C1–C5/C11 BUILT with REGEX-B (DEC-461, C4 deferred); the docs pass DONE (K2/K3/K5/K6/K9/K10/K14/K15, MASTER-PLAN §0.07 mirror rows); next: FREEZE and run the ONE panel round of DEC-481 over `0c982019..HEAD`); (2) readiness wave in
leverage order — **charset BUILT 2026-09-04** (DEC-494/495 — both legs hand-rolled from one table, no crate, no ini extension); `String.foldAccents` BUILT too (step 6b, DEC-496), so DEC-468 is fully closed; `Time.sleep` BUILT (DEC-487, ladder DEC-497) and `Runtime.onShutdown` + `isShuttingDown` BUILT (DEC-204/498, step 9); next = time zones (DEC-466 + DEC-499 — the PHP leg is RULED: emit the pinned table, `Zone.of` takes a literal; the crate-vs-generate half is still open, measurements in the readiness plan's Needs research); (3) DEC-333 perf. **Register rows: DEC-460 … DEC-503** (`C-decisions.md`, the
2026-09-02 readiness rulings — 486 LSP/check test mode, 487 `Time.sleep`, 488 the Q22 split, 489 the small stdlib rows); MASTER-PLAN's §0 cursor is stale relative to this block until step 1's
docs pass — this block + the two plan files' Decisions Logs are the record meanwhile (Invariant 19
pointer, not a fork).

**The "next" block at the bottom of the 2026-09-02 cursor below is SUPERSEDED by this one** where
they differ (its `phg test` line predates the CD-31 fix; see panel K3).

### ⊳ ADDENDUM 2026-09-02 — the milestone panel RAN, and the gate is still OPEN

The 3-lens milestone panel that S3.5's plan §5 declared due was run 2026-08-31 against the FROZEN
commit `cf6875db` `feat(serve): HTTPS that refuses rather than falls back — inbound TLS (S3.5, DEC-331
D7)`, over the range `0c982019..cf6875db`. That discharges the obligation to RUN it. It does not close
the milestone.

- **security + safety-promises: CLEAN** — every promise checked against diff, source and EXECUTED
  tests (10/10 default-feature TLS refusals; 21/21 with `http-server-tls`, a real handshake included;
  no committed secrets; the `unsafe` island untouched).
- **completeness + blast-radius: FINDINGS — 8** (2×P1, 2×P2, 4×P3).
- **correctness + regression: FINDINGS — 3** (1×P1 — a live Invariant-1 spine break — and 2×P2).

**Gate status: OPEN, clean counter at zero.** DEC-268 wants two consecutive fully-clean rounds; this
was round one, with findings. Slice 3 must NOT be reported as panel-certified until the developer's
chosen closing procedure completes — and that choice is theirs, because DEC-268's two-clean rule and
the 2026-08-19 economize ruling (one panel per milestone; a second is the waste the rule exists to
prevent) genuinely conflict here. Do not resolve that alone.

The P1 spine break is FIXED (2026-09-02): `Core.Native.Http.registerServe` bypassed
`E-TRANSPILE-SERVE` and emitted PHP that fatalled at runtime. The doc findings are fixed too. Range
disclosure: the panel read only `0c982019..cf6875db`, so S3.2 Parts A/B were reviewed at HEAD state
but their diffs were never panel-read.

**G-8 remains OWED** and was re-confirmed unmeasurable on 2026-09-02: the pre-push microbench-gate
found 1-min load 10.59, waited 90s, still 4.36 against its 2.5 ceiling, and SKIPPED rather than
reporting a number. That is NO-HIDDEN-LOSS (DEC-365) working — never `--emit` a re-baseline to green
it. It needs a quiet box, gated on per-core `mpstat` idle rather than load-avg.

Full plan, ordering and the queued adjudications:
`docs/plans/2026-08-31-post-slice3-consolidation.plan.md`.

### ⊳ CURSOR UPDATE 2026-09-02 — post-consolidation state

**Slice 3's milestone gate is still OPEN.** A 3-lens panel ran against frozen `d182cd45` and returned
**24 findings** across the three lenses (1×P0, 5×P1, rest P2/P3). The P0 — a `Core.Native.Http` ladder
bypass reachable with NO import, via a leaked prelude alias — is FIXED and verified end-to-end. The
false claims it exposed are corrected in place. **The remaining findings are NOT yet worked**, and the
gate must not be reported as closed until they are.

**CLOSED since the last cursor:** KNOWN_ISSUES §TEST-RAW-CHECKER is **FIXED** — `phg test` shares the
front end (injected-prelude types resolve), the item-level desugars descend into `Item::Test` (CD-31),
and since DEC-486 `phg check` / `check --json` / the LSP check a document that declares a `test` item in
test mode, so `check ≡ LSP ≡ test` holds; `run`/`transpile`/`build` stay strict.

**RULED 2026-09-02 — build state per item** (Invariant 19: a ruled-but-unbuilt item belongs in the cursor,
not only the register):
- **DEC-457** — generic `#[Config]` providers key on the REIFIED type (`Map<string,string>` vs
  `Map<string,int>` become distinct injection keys).
- **DEC-458** — the `Core.Database` PHP twin is a `__phorj_db_stmt` wrapper
  `[PDOStatement, sql, params[], nextIndex]`. Unblocks case-1 step 2; step 3 (the `decimal` mapping)
  still needs its own ruling.
- **DEC-459** — BUILT 2026-09-02 (alias isolation at injection; F6 closed with it). Was: its own slice;
  adjacent to §span-collision. It is also the structural cure for the P0 above, whose current fix is a
  containment arm.

### ⊳ CURSOR UPDATE 2026-09-02 (later) — the panel's `Item::Test` finding was the tip of CD-31

Working the panel's *"`resolve_variant_imports`/`desugar_router` skip `Item::Test`"* finding widened
into a class. DEC-356 made `Expr`/`Stmt`/`Pattern` walks exhaustive and its ratchet lists the six
extracted `*_walk.rs` files — so the identical defect survived one level up, in the ITEM walks of
their parent files. **Five live defects, all verified end-to-end against the release binary with a
class control proving the asymmetry** (`CD-31` + addendum carry the table):

| shape | before |
|---|---|
| `html"…"` in a trait method | check clean → both backends `unreachable!`, exit 101 |
| `html"…"` in a **field initializer** | check clean → both backends `unreachable!`, exit 101 |
| UFCS in a trait method | check clean → backend `unknown field` |
| `inject<T>()` in a trait method | check clean → `unreachable!("inject() not expanded")`, exit 101 |
| generic method in a trait | **INVARIANT 1 BROKEN** — natives print `7`, PHP dies `TypeError: must be of type U`, exit 255 |

**The root cause in one line:** a trait's members are a full `Vec<ClassMember>` whose bodies EXECUTE
(they flatten into the using class), and every item walk that omitted `Item::Trait` was skipping
executable code while reading as though it were skipping a declaration.

`item_leaves!()` now joins the three macros in `src/ast/leaves.rs` — **`Import` and `TypeAlias` only**,
because `Interface` and `Enum` both carry `Expr` (`Param.default`, `Attribute.args`,
`variants[].backing_value`). Nine item walks carry explicit arms, and the DEC-356 ratchet was widened
to cover the eight parent files — it immediately caught two more `_ => {}` collection loops.

**Two behaviours left UNCHANGED on purpose, now visible as named arms** (Invariant 15 — a
user-visible change is the developer's call): a `#[Route]` static declared in a trait still does not
register, and `resolve_variant_imports` still does not collect `TypeAlias` names into its collision
set. Both are open questions, recorded in CD-31.

**What this did NOT close** (stated so it is never read as covered): no item-level pass walks param
defaults or attribute arguments — not for `Function` or `Class` either — so a rewrite needed inside
`function f(int n = <expr>)` or `#[Attr(<expr>)]` is missed uniformly. That is DEC-356 FOLLOW-UP B's
territory (one shared total visitor), not a drive-by widening.

**Still owed from the panel, NOT started:** the LSP non-test path, the playground's ungated PHP-emit
path, and the differential's missing floor assertion.

**Next: DEC-331 is done — the queue is open.** Two items are carried OWED and are the natural
candidates: the **G-8 microbench ratchet** (skipped since S3.4; needs a quiet box) and
**KNOWN_ISSUES §TEST-RAW-CHECKER** — FIXED (see the cursor above; DEC-486 closed the last gap).

---

## CURSOR (2026-08-28) — **S3.4 SHIPPED. The wrong verb now says so.**

**DEC-331 D6 built: `E-NO-ENTRY-FOR-ROLE`, symmetric.** `phg run` on a program whose only entry is
`kind: EntryKind.Web` — and `phg serve` on a `kind: EntryKind.Cli` one — no longer reports a bare
absence. It names the role that is missing, the role that IS declared, and the verb that would have
worked; on an interactive terminal it then offers to run that verb, defaulting to NO.

**`src/cli/role_mismatch.rs` is the whole rule, and it is pure.** TTY-ness and the answer are the
caller's, the way `serve::settings::resolve` takes its `cores` — so the ruling is exercised by the
suite rather than by a human at a prompt.

**Four things that will bite whoever touches this next:**
- **The guard is at each RUN VERB, not at a chokepoint, and that is deliberate.** The obvious shared
  steps — `parse_checked`, `check_and_expand{,_reified}` — are also `check`'s, `transpile`'s and
  `benchmark`'s, where a web-only program is perfectly legal. `pipeline::run_guard` is called from the
  nine run paths; `prepare_serve` carries the Web half.
- **It runs BEFORE the check.** A program that is both role-mismatched and type-broken reports the
  mismatch: the verb is wrong regardless, and the user was not trying to run this program at all.
  Pinned by `the_role_mismatch_is_reported_before_type_errors`.
- **`detect` fires only when the OTHER role is present.** A program with neither role is a library and
  keeps `no entry point` / `E-SERVE-NO-HANDLER`; a reserved kind (`Desktop`…) declares no active role
  and keeps `E-ENTRY-KIND-RESERVED`. Both pinned — the second only because `entry_declared_role` is
  `Active`-only, which a later widening could silently undo.
- **The prompt shows exactly what it runs**, so accepting goes through `cli::serve_with_defaults` →
  the SHARED `serve_preamble`. A hand-assembled preamble at the switch site would silently inherit
  `phg run`'s `Dev` profile and serve stack traces from a command typed as `serve`.
- **The serve→run direction is fixed by ORDERING, and it has to be.** `serve_preamble` disables stdin
  process-wide and `src/native/input.rs` has NO inverse, so a switch taken after it would run a CLI
  program with stdin dead. `serve_cli` therefore runs the role guard BEFORE any serve setup;
  `prepare_serve` keeps its own guard as the invariant for other callers, which is why that one never
  fires on this path. Do not "simplify" by deleting either.

`main.rs` fell from 622 to 496 lines and **left `scripts/size-baseline.txt` entirely** (the ratchet
tightens): the 140-line `serve` argv branch moved to `src/cli/serve_cli.rs`, which is where the
switch's sibling wiring belongs anyway.

**[Certified by execution both ways on a real pty]** — `n`, bare Enter, `y`→serve (which bound the
program's own `ServeConfig` port, not 8080), and `y`→run. Non-TTY never reads stdin. Sabotage-verified
twice: no-op'ing `run_guard` and deleting the `prepare_serve` guard each turn the suite red; restore
verified byte-for-byte by checksum.

**Next: S3.5** — inbound TLS via rustls, feature-gated `http-server-tls`. It is the last of DEC-331
Slice 3.

---

## CURSOR (2026-08-23) — **S3.2 Part C SHIPPED. `ServeConfig` finally binds the socket.** ⚠ SUPERSEDED by the cursor above

**DEC-455.14 — developer-ruled: the CLI flag wins, but LOUDLY.** Until this slice the registered
config was INERT: `serve_register::config()` carried `#[expect(dead_code)]` and had no caller, so
`Http.serve(new ServeConfig(port: 3000), h)` still bound 8080.

**The rule.** The config is the DEFAULT source for the four settings the loop binds — `host`+`port`,
`workers`, `timeout`. A flag that was PASSED and whose value DIFFERS wins, after one
`W-SERVE-CONFIG-OVERRIDDEN` line per field on stderr. A flag that merely RESTATES the config prints
nothing.

**Three things that will bite whoever touches this next:**
- **Ordering is load-bearing.** The config can only be read AFTER `web_*_factory` — its startup
  validation run is what executes the `Web` entry and populates the global — and that is still before
  any socket binds. Reading it earlier always sees `None`, i.e. the config silently never applies.
- **Provenance is approximated by VALUE.** A constructed object carries none, so a field is "set" iff
  it differs from D4's class default (`settings::class_defaults`, pinned against the prelude SOURCE).
  `new ServeConfig(timeout: 0)` therefore cannot express *no timeout*; `--timeout 0` can.
  KNOWN_ISSUES §SERVE-CONFIG-PROVENANCE — the real fix is a nullable D4 field set, its own Invariant
  15 question.
- **Do NOT read the config unconditionally.** D4 declares `timeout = 0` while `phg serve` defaults to
  30s, so that would have silently disabled the B4 idle-socket guard for every existing server.
  `an_all_default_config_is_indistinguishable_from_no_config` is the pin.

**Scope is those four fields and no more:** `cert`/`key`/`tlsMinVersion` await D7 (inbound TLS is
unbuilt — `rustls` is linked only by the outbound http-client), `maxBodySize` belongs to the wire
parser, `serverName` has no consumer. Wiring a field whose reader does not exist is a config that
still does nothing.

Resolution is a PURE function (`src/serve/settings.rs`, `cores` injected) — 9 tests, red-first
against a stub reproducing the ignore-the-config behaviour, sabotage-verified twice.
**[Verified end-to-end on a real socket both ways.]** `src/cli/serve_pipeline.rs` was split out
because the wiring pushed grandfathered `pipeline.rs` past its size-baseline row.

**Next: S3.4.** *(Done — 2026-08-28, see the current cursor.)*

---

---

## Older cursors

Everything before the cursors above lives in
[`docs/archive/plans/SLICE-STATE-ARCHIVE.md`](../archive/plans/SLICE-STATE-ARCHIVE.md) — about two
dozen dated cursor, session and handoff blocks, moved there 2026-09-02 so this file is the live
cursor and nothing else. Nothing was deleted. The Json-ADT JIT build plan that used to sit among them
is live design and was promoted to [`json-adt-jit.plan.md`](json-adt-jit.plan.md).
