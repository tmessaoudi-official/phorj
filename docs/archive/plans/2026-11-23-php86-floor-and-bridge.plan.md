> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# PHP 8.6 floor, rulings, defects, then the bridge at full strength (2026-11-23) Plan

> Developer ask, 2026-11-23, after the status report of the same day (PHP 8.6.0 GA 2026-11-19; parity ≈71 %;
> twes-in lifts 1026 of 2556 files, 29 of 313 packages check, none runs): *"target php 8.6 floor first! then we do
> option 1 and 2 [the rulings session and the defect burn]! and improve the lift/transpile to the maximum level with
> formatting and everything!"* The order below was proposed with its challenges and approved the same day
> (DEC-591, DEC-592, DEC-593). It does not amend DEC-578: lift and transpile FEATURE rows wait for step 4, their
> DEFECTS enter step 3 like any other.
>
> Inputs: the census `var/claude/twes-census-2026-11-23/REPORT.md` (gitignored; twes-in at `8a9cabf6f`, phorj
> release binary of `8c6cf04d` plus the R9-AE-4 fix); the PHP 8.6 survey of the same day (not in the repo: 8.6.0 GA,
> UPGRADING mapped to phorj by keyword, so its NOT TRACKED list is a lead, not a census).

## Decisions Log
- [2026-11-23 11:51] AGREED: DEC-591 — programme order: 0 secure R9-AE-4, 1 PHP 8.6 floor (its rulings, then the build), 2 rulings session, 3 defect burn with the lift and transpile defects pulled forward plus the census ratchet, 4 first stable pre-release, 5 lift and transpile features measured by the ratchet. DEC-578 is not amended: bridge features wait for step 4. Alternatives: amend DEC-578 for the lift; 8.6 only and re-plan.
- [2026-11-23 11:51] AGREED: DEC-592 — PHP floor policy: 8.6 is the primary oracle and gate, 8.5 stays a second CI gate until the first stable release, and generated PHP stays 8.5-compatible until then (twes-in declares php >=8.5). Alternatives: 8.6 only, dropping 8.5; 8.6 primary with 8.5 kept permanently.
- [2026-11-23 11:51] AGREED: DEC-593 — the bar for 'lift and transpile to the maximum level' is a census ratchet on a PINNED twes-in commit (files lifted, packages checking, zero drafts that do not parse, format idempotency, transpile round-trips), run on a read-only copy; bumping the pin is a deliberate step. It is the checker of north-star axis 8. Alternatives: a hand-kept percentage target; fixtures only.
- [2026-11-23 12:00] AGREED: DEC-588 RULED (option b): String.trimAscii follows PHP 8.6's default set, form feed included; the transpiled PHP passes the set explicitly so the 8.5 gate agrees. A form feed trimmed by lifted 8.5 code now changes (disclosed). Alternatives: keep 8.5's set; a lift target version picking a second native.
- [2026-11-23 12:00] AGREED: DEC-594 — PHP86-DEPRECATED-NAMES fix style: a user function named let, is or readonly is renamed in the PHP output like clamp (let_); a user type named Let or Is (case-insensitive class names) is E-RESERVED-NAME on every leg like SortDirection. Alternatives: reserve the names in Phorj itself; rename classes too (rejected: a printed class name would differ on the PHP leg).
- [2026-11-23 12:00] AGREED: DEC-595 — a return inside finally is a check error on every leg (it silently discards a pending exception; C# CS0157; PHP 8.6 deprecates it). break and continue leaving a finally are NOT included by this ruling. The E-code's name is asked with the build. Alternatives: keep it and silence 8.6 in the transpiled PHP; reject break and continue too.
- [2026-11-23 14:05] AGREED: DEC-596 — a break or continue that leaves a finally block is a check error on every leg, the same rule as DEC-595's return (option a; developer, AskUserQuestion). Found probing DEC-595: the native legs ran it, the transpiled PHP is a compile fatal on 8.5 and 8.6. A loop wholly inside the finally stays legal.
- [2026-11-23 14:05] AGREED: DEC-595/596 code name: E-FINALLY-EXIT, one code for return, break and continue leaving a finally; the message names the statement (developer, AskUserQuestion). Rejected: E-RETURN-IN-FINALLY (+ a second code for jumps), E-FINALLY-CONTROL-FLOW.
- [2026-12-03 17:05] ASSUMED (review): step 1c: a new docker/Dockerfile ARG FLOOR_PHP_MINOR=8.5 names the compatibility floor beside PHP_MINOR=8.6 (the oracle); compose dev85, scripts/dk --php 8.5, CI gate-php85 and .claude/cloud-setup.sh read or are checked against it (scripts/validate-infra.sh compares every minor literal) — because DEC-592 keeps 8.5 as a second gate until the first stable release and a one-place version is the dockerize rule. Alternatives: keep 8.5 as a literal in compose and CI only (no guard against drift).
- [2026-12-03 17:05] ASSUMED (review): step 1c: FORWARD_PHP_MINOR stays 8.6, equal to the new oracle, so scripts/php-forward-probe.sh probes nothing (it SKIPs loudly: no newer build) and cloud-setup installs no forward PHP, until an official php:8.7-cli-trixie image exists; CI oracle-nightly (8.7-dev via setup-php) is the only next-PHP signal until then — because no official 8.7 image or sury package exists to pin to. Alternatives: point the probe at a phpbrew php-master build (PC only, not reproducible in CI or the cloud).
- [2026-12-03 17:36] ASSUMED (review): after step 1c (cloud part done, PC rebaseline owed), the next session work is step 3's first bridge defect that needs no ruling, PHP-BUILTIN-FN-COLLISION (P1), ahead of step 2 — because every step-2 row is an Invariant-15 question only the developer can rule, and north-star rule 1 says a defect whose fix needs a ruling does not block the next one. Alternatives: stop and wait for the rulings session; INIT-READ-BEFORE-SET (P0, but its E-code name is PENDING).
- [2026-12-03 17:47] ASSUMED (review): PHP-BUILTIN-FN-COLLISION: the DEC-420 rename set is the lifter's internal-function list (extensions included; a rename never rejects a program, so covering a function some PHP lacks costs only a trailing _), and the rename now applies in the namespaced project emit too (definition, call, reference, overload dispatcher, use function), because the namespaced emit was split (defined count, called count_) and imported Main functions under bare builtin names into every other namespace. Generated PHP of a project with such a function changes (count -> count_); DEC-420 ruled the rename, this widens where it applies. Alternatives: rename only in the flat emit (keeps the use-function shadowing and the namespaced let deprecation); core-only list (leaves getopt-class misses).
- [2026-12-03 18:01] ASSUMED (review): PHP-BUILTIN-FN-COLLISION follow-up (6C round 1): the namespaced rename is a correctness fix, not a discretionary scope choice. PHP resolves an unqualified call to the current namespace's function first, case-insensitively, so an unrenamed library function intDiv captures the intdiv( the emitted code writes for an integer division (a PHP probe printed 1000 instead of 4 on 8.6.0 and 8.5.13). Pinned by builtin_named_functions_never_capture_the_builtins_the_emitted_code_calls. The entry bootstrap (an #[Entry] exec called PHP's exec) was the fifth site. Alternatives: none that keeps the PHP leg correct. CORRECTED by 6C round 2: qualifying every builtin the emitter writes (`\intdiv(`) would also stop the capture and keep a split build's host-facing names; recorded as DEC-601 PENDING (Invariant 15), shipped code = its option (a).
- [2026-12-03 18:27] ASSUMED (review): Step 3 defect burn: R9-CJ-1 PARSEINT-INT-MIN fixed (helper compares the printed cast with the input's canonical form instead of negating it); taken next as the first P1 in queue order that needs no ruling. Alternatives: R9-K4 MATH-LOG2 first (also P1, no ruling; queue order decided).
- [2026-12-03 18:42] ASSUMED (review): R9-K4 MATH-LOG2: the NATIVE leg (the Invariant-2 oracle) moved to f64::log2 to equal PHP's log($x, 2), not the PHP emit to ln/ln2 — the replaced comment stated PHP-equality was the intent, C log2 is the exact function (2^29 printed one ulp above 29 natively), no prior ruling (git log -S, register). Alternatives: emit log($x)/log(2) in PHP and keep the native formula (keeps today's native digits, keeps the inexact powers of two). Found alongside: phg lift refuses a two-argument log() (CANNOT LIFT), a lift gap, not this defect.
- [2026-12-03 19:02] ASSUMED (review): R9-K5 MATH-ATANH: native atanh mirrors glibc's e_atanh.c algorithm (shipped option (a) of DEC-602, recorded PENDING under Invariant 16 since it trades cross-platform identity against lifted-program digits); degToRad/radToDeg, found by a class sweep of every Core.Math float native, follow PHP's divide-first formulas (no ruling: pure IEEE, platform-independent). Alternatives: one owned atanh formula on both legs via a PHP helper (DEC-602 b).
- [2026-12-03 19:27] ASSUMED (review): R9-K3 FLOAT-TIE-PRINT: the PHP leg's __phorj_float moved to the native digits (Invariant 2; no ruling needed): an exact decimal tie rounds up like Rust's shortest Display instead of sprintf's half-even, and a power of two takes the candidate a unit above when the nearest falls outside its narrow lower interval (found by the corpus sweep, same printer, never queued). One function, no new __phorj_* name (DEC-377 registry unchanged); moved to src/transpile/runtime_php_float.rs. Alternatives: a separate helper per case (three new registry rows); bcmath exact arithmetic (an ini extension, refused under php -n).
- [2026-12-03 19:40] ASSUMED (review): R9-AE-12 MATCH-ARM-AFTER-CATCHALL: the if-chain lowering stops at an unguarded catch-all (the arms after it never run, W-MATCH-UNREACHABLE already says so), instead of emitting an elseif PHP cannot parse; a guarded binding is not a catch-all and keeps its successors. The native match/match(true) forms already bailed on a non-trailing catch-all. Alternatives: refuse the program at transpile (an E-code; a warning-level construct would then stop transpiling).
- [2026-12-03 20:01] ASSUMED (review): R9-AE-1 INT-POW: int ** int and Math.integerPower erase to a new __phorj_checked_pow (DEC-377 registry row, bucket 1) that faults like value::int_pow, in its order: a negative exponent, an exponent past u32::MAX (so `1 ** 5000000000` faults on every leg, as the kernel has always done natively), then a float result. A float ** stays bare. ** now keeps its int/float kind in the transpiler so an enclosing + - * still takes the checked helpers. integerPower leaves the __phorj_checked_int wrapper. Alternatives: lift the kernel's u32 bound instead (a language/runtime change, Invariant 15); keep pow and add only the exponent checks around it.
- [2026-12-03 20:17] ASSUMED (review): LIFT-MATCH-DEFAULT-ORDER (found closing R9-AE-12, graded P1 proposed): phg lift now emits a PHP value-match's default arm LAST, wherever it was written, because PHP tries default only after every other arm while phorj's match is first-match; the arm conditions are literal patterns, so no evaluation moves. Same rule the match(true) lowering already applied. switch is refused by name by the lifter, so it has no such case. Alternatives: refuse a non-last default by name (loses a lift that has an exact form).
- [2026-12-03 20:41] ASSUMED (review): FLOAT-POW-ZERO-NEGATIVE (P1 proposed) fixed with a separate `__phorj_float_pow` helper, not a float branch in `__phorj_checked_pow` — because two float-typed values that reach PHP as ints must never take the int fault path, and the old `pow()` never faulted. Alternatives: one shared helper with an is_int test; cast float operands with (float).
- [2026-12-03 20:59] ASSUMED (review): UNTYPED-CHECKED-OPERAND (found by the FLOAT-POW-ZERO-NEGATIVE 6C probe, P1 proposed) fixed in a follow-up commit landed before the branch goes up: the two special VarDecl arms record the declared kind, if/match values join their branch kinds (arms that bind a name skipped), and ** routes on one typed operand. One-sided routing is NOT extended to +, -, * because decimal mixes with int there; the generic-field residual is queued as GENERIC-OPERAND-CHECKED-ARITH (P1 proposed), the harness masking as HARNESS-PHP-NOTICES-HIDDEN (P2 proposed). Alternatives: widen generic_member_kind now; one-sided routing for every operator.
- [2026-12-03 21:19] ASSUMED (review): UNTYPED-CHECKED-OPERAND follow-up (the 6C review of its first commit): Float tried first under one-sided **; var x = f()? takes Result's T; the match-arm filter skips only an arm whose body is a name its pattern binds; every untyped transpiler declare site now records its kind (constructor, set and synthesized-constructor params, the C-for init, destructuring binders, the if (var x = opt) bind). Each fixed site was probed on PHP 8.6 first and is guarded by a mutant. Generic-read binders stay with GENERIC-OPERAND-CHECKED-ARITH.
- [2026-12-03 21:40] ASSUMED (review): Reverted the propagate kind of the UNTYPED-CHECKED-OPERAND follow-up: typing var x = f()? from the Result's first type argument broke a program's own enum Result<E, T> (PHP printed 411 for 42, found by the 6C probe after the branch went up). var x = f()? stays untyped and joins GENERIC-OPERAND-CHECKED-ARITH; new queue row HARNESS-FAULT-KIND-NOT-COMPARED (P2 proposed). Alternative rejected: keeping it with an enums check, because Core.Result may itself be collected as an enum [Unverified: not probed] and the type-parameter order is still unknown to the transpiler.
- [2026-12-03 21:51] ASSUMED (review): The match-value join leaves out every arm whose pattern binds a name (back to the first filter). The narrower filter (skip only A(k) => k) let A(k) => k + 1 in: outside the arm k is untyped and expr_kind reads k + 1 as Int even for a decimal k, so decimal arms routed r * 2 to the checked int helper (OverflowException on PHP 8.6 where both native legs print 4.50). The pre-existing untyped-decimal shapes are queued as UNTYPED-DECIMAL-OPERAND (P1 proposed). Alternative not taken: typing bound names inside the join, which needs the arm scope classify_pattern builds.

## Formal Plan

0. **Secure R9-AE-4** — its fix existed only in the working tree after `target/` was wiped: sabotage, full gate,
   commit, push.
1. **PHP 8.6 floor (DEC-592)** — first the open rulings, asked in Invariant-15 form: DEC-588 (`trim`'s default set)
   and the fix style of PHP86-DEPRECATED-NAMES. Then: the toolchain image's base to `php:8.6-cli-trixie` (tag
   floats the patch), `gate-php86` becomes the primary gate and a `gate-php85` keeps 8.5 until the first stable
   release, generated PHP stays 8.5-compatible until then, `scripts/php-forward-probe.sh` targets the next PHP, the
   microbench baseline re-measured against 8.6 with its JIT (Invariant 18: a new loss is flagged, never hidden),
   every floor statement in the always-loaded files and docs updated in the same change (CLAUDE.md, INVARIANTS,
   UNIFIED-SPEC, KNOWN_ISSUES, `.claude/rules/php-oracle.md`, README, FEATURES).
2. **Rulings session** — every PENDING row that blocks a P0/P1 or a gate (DEC-587's code name, DEC-589, DEC-590,
   DEC-582, DEC-584, and the six P1 entries graded "needs a ruling"), each with its failing program.
3. **Defect burn** — the queue in north-star order; the bridge's defects pulled forward: the two lifted drafts that
   do not parse (a function named `open`; `Map<string, true>`), the ~30 raw parser errors of the census (agent-
   reported, to reproduce), MI-TRANSPILE-COMPOSITION, the twelve natives that compute something else on the PHP
   leg, a transpiled `match` arm after a catch-all, whether a directory lift formats its drafts. Plus the census
   ratchet (DEC-593), the checker of north-star axis 8.
4. **First stable pre-release** (DEC-579): gate green, no open P0/P1; the tag is the developer's instruction.
5. **Bridge features**, each measured by the ratchet: T7 `Any`/`Object` (DEC-335), T6 attributes on members and
   parameters (DEC-552), T3 vendor stubs (DEC-439/551), T12 bare `array` (needs a ruling), T4, T11, T5, T10.

## Status
<!-- progress-block v1 -->
| # | Step | Size | State | Evidence | Files |
|---|------|------|-------|----------|-------|
| 0 | Secure R9-AE-4 (`fix(transpile): a number with a trailing newline is not a number on the PHP leg`) | S | done | cc443044 | src/transpile/runtime_php.rs tests/differential.rs |
| 1 | PHP 8.6 floor: 1a DEC-588 + DEC-594 built; 1b DEC-595 + DEC-596 built and certified 2026-12-03 (see Fragile); 1c image, CI, host resolver, docs BUILT 2026-12-03 on the cloud branch (CI run 47149632623 on `153143a6`, landed as `f3a257b9`, green: `gate` built `php:8.6-cli-trixie`, `gate-php85` `php:8.5-cli-trixie`; outstanding: the PC perf rebaseline (Needs input), and the forward probe, deferred until an 8.7 image exists) | M | doing | - | src/native/registry_modules/trim_ascii.rs src/php_names.rs src/checker/common.rs docker/** .github/workflows/** compose.yaml scripts/dk scripts/toolchain.env scripts/validate-infra.sh .claude/cloud-setup.sh |
| 2 | Rulings session for the PENDING rows blocking P0/P1 | M | todo | - | docs/research/full-audit/raw/C-decisions.md |
| 3 | Defect burn, bridge defects first, plus the census ratchet | L | doing | PHP-BUILTIN-FN-COLLISION fixed 2026-12-03 (SLICE-STATE § DEFECT QUEUE, "left the queue") | src/php_names.rs src/transpile/names.rs tests/differential.rs |
| 4 | First stable pre-release | M | todo | - | - |
| 5 | Bridge features measured by the ratchet | L | todo | - | src/lift/** src/transpile/** |
<!-- /progress-block -->
### Blocked
### Needs input
- Step 1: DEC-588, DEC-594, DEC-595 and DEC-596 RULED 2026-11-23, code `E-FINALLY-EXIT`. None open.
- Step 2 additions (recorded 2026-12-03 during step 3, none blocks): DEC-602 PENDING (`Math.atanh` mirrors
  glibc's algorithm, shipped, or one owned formula on both legs through a PHP helper); DEC-601 PENDING (rename a builtin-named
  function in the namespaced emit, shipped, or qualify the emitted builtins and keep a split build's host-facing
  names); PROJECT-FN-OVERLOAD-DUP-DEF (SLICE-STATE defect queue: overloads are refused in any project; fix the loader
  or disclose single-file-only overloading).
- Step 1c, on the PC after landing (the cloud cannot judge ratios, DEC-597/598). The image now says
  `PHORJ_PHP_SOURCE="docker php:8.6-cli"` while `bench/micro-baseline.json` was recorded on `docker php:8.5-cli`, so
  the dk microbench leg SKIPs as a source mismatch and the landing push records it OWED. On a quiet box: (1)
  `scripts/dk --php 8.5 bash scripts/microbench-leg.sh --verify`, which judges the landed code against the 8.5
  baseline it was recorded on (the `dev85` image labels itself `docker php:8.5-cli`); (2)
  `MICROBENCH_RUNS=7 scripts/dk bash scripts/microbench-gate.sh --emit`, the 8.6 baseline: every feature with a ratio
  below 1.0 lands in `_owed` and is disclosed (Invariant 18, never re-baselined to hide a loss); (3) a plain push, whose
  leg then compares 8.6 with 8.6. The out-of-image fallback `MICROBENCH_PHP_IMAGE` default (`php:8.5-cli` in
  `scripts/microbench.sh` and `scripts/microbench-gate.sh`) moves to `php:8.6-cli` in the same commit as (2), since it
  must name the comparator the baseline was recorded on. The cloud push of `153143a6` (landed as `f3a257b9`) printed, not recorded (DEC-597),
  two unconfirmed timing verdicts measured on PHP 8.6 on a shared VM against the 8.5 baseline: `constmap` (an owed loss
  0.008 -> 0.005) and `mapinsert` (1.096 -> 0.840, a possible WIN->LOSS flip); the PC's `--verify` (1) judges both.
  `scripts/test-docker.sh` (its new check reads `PHP_MINOR`) has not run anywhere yet: the cloud's docker build stops
  at the rustup download (`curl: (60) SSL certificate problem`, the agent proxy's CA is not handed to that step), a
  machine condition; it first runs on the PC push after landing. Step (1) labelling itself `docker php:8.5-cli` inside `dev85`
  is [Inferred: `scripts/microbench-gate.sh` sets `MICROBENCH_PHP_BIN=$PHORJ_PHP` when docker is unusable and then takes
  the image's `PHORJ_PHP_SOURCE`, which `docker/Dockerfile` derives from `PHP_MINOR`; not executed in the cloud].
### Needs research
- The PHP 8.6 features the survey found untracked (partial function application, readonly property defaults,
  `#[\Override]` on constants, the URI builders, the stream-error and polling APIs): which belong in the gap
  matrix. A lead, graded by keyword search only.
- Leads for the next session (2026-11-30; ideas, not rulings, none measured): (a) step 1c could single-source the
  floor and forward PHP versions in the `docker/Dockerfile` ARGs and have CI and the docs guard read them, so the next
  floor move is a one-line change with a guard that catches a stale floor statement; (b) the census ratchet (DEC-593)
  could print a histogram of refusal reasons per file, so step 5's feature order comes from counts; (c) `constmap`
  at 0.008 suggests a constant map rebuilt on every iteration: check whether constant aggregates can live in the
  constant pool before treating the five losses one by one.
### Fragile
- `/stack`'s image tagged `php8-5` reports PHP 8.6.0 (2026-11-23): never use it as an 8.5 oracle; phorj's own image is 8.5.13.
- RESOLVED 2026-12-03 (cloud session, host runner): **step 1b's certification is finished.** The two mutants that
  gave no result in 2026-11-23's series were re-run, each restored byte-exact (sha-checked) and the restored tree
  re-run green (8 passed). `jump-never` (`Some(_) => { let _ = base; false }` in `src/checker/stmt/jumps.rs`): 7 passed, 1 failed,
  `a_break_or_continue_leaving_finally_is_refused`. `lambda-finally` (`src/checker/expr/lambda.rs` copies
  `finally_loop_base` instead of `take()`): 6 passed, 2 failed, `a_return_inside_a_lambda_written_in_finally_is_legal`
  and `a_lambda_written_inside_finally_may_loop_and_break`. The earlier `jump-never` attempt's missing tally was not
  re-established; this mutant keeps `base` in use so it compiles whatever the field's type. A `?` or a `throw` inside
  a `finally` is outside DEC-595/596 and agrees on every leg: the new error replaces the pending one (VM, tree-walker,
  PHP 8.5.13 and 8.6, no deprecation), so it is no defect. The lambda is the only expression-level callable boundary
  (every other `cur_ret` save is an item body; no `Expr`/`Stmt` variant other than `Lambda` holds a body, `Spawn`
  wraps a call). The lift surface was probed: queue entry LIFT-FINALLY-EXIT (proposed
  P3), its ruling DEC-600 PENDING for step 2. The 6C `advisor()` ran on this evidence.
- 2026-11-30: the box had no `target/` and no toolchain image. The first `scripts/dk` call rebuilds the image (about
  6 min), a release build takes about 4 min more; neither is a regression.
### Known issues
- RESOLVED 2026-12-03 (step 1c, cloud branch): the touchpoint list below was worked through and widened by grep of
  `scripts/`, the hooks, the `scripts/test-*` suites, `tests/*.rs` comments and the always-loaded files. The
  transpile-floor statements that stay true (the floor IS still 8.5: INVARIANTS, UNIFIED-SPEC, FEATURES) and dated
  measurements (KNOWN_ISSUES, the archives) were left as written. `.claude/skills/domain-phorj-php-bridge/SKILL.md`
  and `.claude/agents/backend-parity-reviewer.md` say "the PHP 8.5 floor", still true; the agent definition is not
  edited from a session. The forward probe is inert until an official 8.7 image exists (Decisions Log, ASSUMED); in the
  `dev85` image it still lints the 8.6 forward build against 8.5. CI's `oracle-nightly` runs the differential on
  8.7-dev, so a `Deprecated:` line 8.7 prints for a program the differential runs (compile-time ones included, since
  `php` compiles the file it runs) makes that program differ there, in a NON-gating job; the probe's extra reach is
  every transpilable file, run or not [Inferred: from the job's `cargo test --test differential` step, not observed].
- Step 1c touchpoints found by grep on 2026-11-30 (NOT exhaustive: `scripts/dk`, `scripts/gate-legs.tsv`, the
  `scripts/test-*` suites and the pre-push hook were not searched): `docker/Dockerfile` (`ARG PHP_MINOR=8.5`,
  `ARG FORWARD_PHP_MINOR=8.6`; `.claude/cloud-setup.sh` reads `PHP_MINOR` from it), `.github/workflows/ci.yml` (job
  `gate-php86`, and a `php-version: '8.7'` job), `scripts/toolchain.env` (the host-runner resolver, still "MUST be the
  8.5 transpile-floor build"), `scripts/php-forward-probe.sh`, `scripts/validate-infra.sh`,
  `bench/micro-baseline.json` (`_baseline_php` is `docker php:8.5-cli`; re-emit on a quiet PC with
  `MICROBENCH_RUNS=7`, compare with a `--verify` run first), and the floor statements in `CLAUDE.md`,
  `.claude/rules/php-oracle.md`, `docs/INVARIANTS.md`, `docs/specs/UNIFIED-SPEC.md`, `KNOWN_ISSUES.md`, `README.md`,
  `FEATURES.md`, `tests/php_86_compat.rs`.
- Five benches entered `_owed` at the 2026-11-23 re-emit, losing to PHP by 14x to 125x (coalesceor 0.026, constmap
  0.008, mapunion 0.07, throwexpr 0.025, trimascii 0.059); nobody has looked at why. North-star axis 1 lets no flag
  survive to the goal, so each needs a cause before the goal; whether they gate the first stable pre-release is not
  ruled (north-star, "Open": whether a perf row is a feature row).
