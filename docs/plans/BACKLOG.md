# BACKLOG — rows that are not scheduled yet

> **This file states no order.** The order of work is the NOW section of `docs/plans/MASTER-PLAN.md`; open defects
> are in the DEFECT QUEUE of `docs/plans/SLICE-STATE.md`; decisions and open questions are rows of the register
> (`docs/research/full-audit/raw/C-decisions.md`).
>
> **What this is.** On 2026-12-14 fifty plan files were archived (DEC-753). Every row they still held open is listed
> here once, with the archived file that holds its detail, so that archiving lost nothing. A row leaves this file in
> the change that schedules it (it gets a milestone in MASTER-PLAN or a queue row), builds it, or rules it out.
> Nothing is added here that could be a queue row or a register row instead.

## 1. Bridge: lift and transpile (milestone M4 in MASTER-PLAN)

| Row | What | Needs | Detail |
|---|---|---|---|
| Lift census as a ratchet | the share of the reference PHP corpora that lifts and checks, as a number CI holds (DEC-593; the checker of north-star axis 8) | build | `docs/archive/plans/2026-11-23-php86-floor-and-bridge.plan.md` step 3 |
| Scout lift rows | rows 4, 4f2, 4h2, 4p2, 4p3, 4r, 4l-b4, 4l-b5, 4l-b7, 4l-c, 4m (DEC-542), 4o2 and the classifier depth oracle; rows 6 to 9 (HTML, Net/Mime/Imap, breadth census, perf twins) | build; resumes only if the scout lift resumes | `docs/archive/plans/2026-09-07-scout-forcing-function.plan.md` status block |
| Scout row 4l-b9 | PHP `==` and `===` both lift to `Eq`; `(string)$bool`, float to string, `empty($s)`: a silent change of meaning across the bridge | build | same file |
| Symfony application rows T3 to T12 | vendor stubs (DEC-551), member and parameter attributes (DEC-552), `Any` and `Object` (DEC-335), generators, bare `array`, and the smaller rows | build; T12 needs a ruling | `docs/archive/plans/2026-09-27-twes-in-forcing-function.plan.md`; `docs/archive/plans/2026-11-23-php86-floor-and-bridge.plan.md` step 5 |
| Census numbers | scout 64 of 125 files lift; the Symfony application 483 of 1037 files lift and 10 of 114 packages check (recorded, not re-measured on 2026-12-14) | re-measure when the ratchet is built | `docs/archive/plans/2026-09-02-php-parity-readiness.plan.md` (census table, capability matrix A1 to A31, the list of places worse than PHP); `docs/archive/plans/2026-09-04-big-wave.plan.md` |
| PHP 8.6 features not in the gap matrix | partial application, readonly defaults, `#[\Override]` on constants, URI builders, the stream-error and polling APIs | docs | `docs/archive/plans/2026-11-23-php86-floor-and-bridge.plan.md` |
| Forward probe | run the suite on PHP 8.7 once an official image exists | external | same file |
| DEC-517 fixtures | conformance fixtures for the ordering refusals (decimal, operands, tuple shape, spaceship operands): no test under `tests/` names them | build (tests only) | `docs/archive/plans/2026-09-07-scout-forcing-function.plan.md` row 11 |
| Lists of members | `const A = 1, B = 2;` and `public int $a = 1, $b = 2;` in a class are refused by `phg lift` (found 2026-12-24) | build | `src/lift/parser/` |

## 2. Owed measurements (need the PC on a quiet box)

| Row | What | Detail |
|---|---|---|
| Carried losses | the 22 losses and 4 ties of the PHP 8.6 baseline; the largest are `constmap`, `rngdraw`, `throwexpr` and `coalesceor`, 37 to 140 times slower than PHP | rows `PERF-LOSS-*` in `docs/plans/SLICE-STATE.md`; `_owed` in `bench/micro-baseline.json` |
| Five large carried losses | `coalesceor`, `constmap`, `mapunion`, `throwexpr`, `trimascii` were 14 to 125 times slower than PHP; `coalesceor`, `throwexpr` and `constmap` are built (the PC measures them), the other two are rows of the queue | same file; `_owed` in `bench/micro-baseline.json` |
| Perf rows owed by closed fixes | init-chain, the two row-9 `finally` and match-binding fixes, if-class-arm, generic-payload, try-unwrap, untyped-decimal, hook-inheritance, the serve reason-phrase ratio, the hooked-string JIT row, cranelift (the 0.137 bump and the `is_pic` setting), Zone, TOML, Rng | the archived plan of each fix, under `docs/archive/plans/`; `docs/archive/plans/2026-11-19-dependency-refresh.plan.md`; `docs/archive/plans/2026-09-29-dependency-refresh.plan.md`; `docs/archive/plans/2026-11-18-init-chain.plan.md` |
| HTTP throughput report | the first measured PC report against the PHP servers, then the serving-model ruling (DEC-638) | `docs/archive/plans/2026-12-09-http-throughput-bench.plan.md` step 6 |
| IPv6 bind probe | readiness row R6 | `docs/plans/2026-12-09-first-real-app-readiness.plan.md` |
| Parity ledger | the per-group ledger and a recompute of the parity numbers since 2026-09-25; `scripts/parity-percent.py` exits 1 today (its tier scores add to 272, its raw floor carries 267.5) | `docs/archive/plans/2026-12-10-disk-and-docs-cleanup.plan.md` row 10 |

## 3. The developer's own actions

| Row | What | Detail |
|---|---|---|
| GitHub ruleset | the signed-commits ruleset and its bypass for `master` (set in the GitHub UI) | `docs/archive/plans/2026-11-23-cloud-readiness-fixes.plan.md` CR5 |
| Proxy CA | wire the proxy certificate when a cloud image build is needed; recover the text of findings F4 to F7; prove the cloud-unproven list in a fresh cloud session | same file, CR4 |
| Cross stubs | republish the prebuilt cross-compile stubs | `docs/archive/plans/2026-11-20-nonutf8-argv.plan.md` |
| Reviewer agent text | two lines of `.claude/agents/completeness-reviewer.md` still name a host `cargo`; an agent definition is edited only on the developer's go | `.claude/rules/gate-mechanics.md` (the dockerize section) |
| Old host toolchain | drop the phpbrew glob in `scripts/toolchain.env` and the host toolchain on this machine | same |

## 4. Build rows with no milestone yet

| Row | What | Needs | Detail |
|---|---|---|---|
| Windows served binary | readiness row R5: a Windows served binary and a Windows kind-1 binary | build and CI | `docs/plans/2026-12-09-first-real-app-readiness.plan.md`; `docs/archive/plans/2026-12-13-build-packs-project.plan.md` |
| IANA zone table | readiness row R2b | build | `docs/plans/2026-12-09-first-real-app-readiness.plan.md` |
| Every diagnostic has a code | code the uncoded checker and parser errors, with a ratchet (north-star axis 10; prerequisite of DEC-565) | build | `docs/archive/plans/2026-10-08-audit-remediation.plan.md` row 13 |
| Audit rows 14 to 17 | the builds of DEC-563, DEC-564, DEC-565 and DEC-566 | build | same file |
| Architecture stages | the staged architecture of DEC-562 (rows 10 to 12 there; T3 in the launch review); its place in the order is DEC-630, not ruled | ruling, then build | same file; `docs/archive/plans/2026-12-08-launch-review.plan.md` |
| LSP residue | hover for prelude and native members (K16), go-to-definition into the prelude, and rows K12, F2, C4 | build | `docs/archive/plans/2026-08-31-post-slice3-consolidation.plan.md` |
| Dead JIT code | delete the unused JSON kinds in the JIT (`Kind::Json*`, `rt_u_json_*`) inside the unsafe island | build | `docs/archive/plans/json-adt-jit.plan.md` |
| Playground leftover | remove `playground/web/php-run.js` | build | `docs/archive/plans/2026-11-19-dependency-refresh.plan.md` |
| Advisory check in CI | `cargo-audit` or `cargo-deny` as a CI job (north-star axis 13) | build; a tool choice | same file |
| `rustup-init` checksum | the image fetches it over TLS with no checksum | build | `.claude/rules/gate-mechanics.md` (the dockerize section) |
| Edition 2024 | ruled as its own slice; measured cost 199 files reformatted, 7 file splits, 55 sites | build, after the port | `docs/archive/plans/2026-09-13-dependency-upgrade.plan.md` row 11 |
| Deep-review synthesis | the scorecard and a public summary of the 2026-12-09 review | docs | `docs/archive/plans/2026-12-09-deep-review.plan.md` |
| KNOWN_ISSUES and CHANGELOG | split history out of both files; bring `docs/ARCHITECTURE.md` up to the code | docs; needs a ruling on the split | `docs/archive/plans/2026-12-08-known-issues-shrink.plan.md` steps 4 to 7; `docs/archive/plans/2026-12-08-launch-review.plan.md` T4 |
| Stale-entry re-probes | NARROWED-REASSIGN, R9-H-5 and the P3 tail of ground-prep row 9 were never re-read against the grading rubric | probes | `docs/archive/plans/2026-11-17-defect-grading.plan.md` (Needs research) |
| The 84 spec cross-check findings | found by ground-prep and kept only in a git-ignored folder: triage before they are lost | triage | `docs/archive/plans/2026-11-14-ground-prep.plan.md` |
| Stdlib steps from the parity plan | HTTP client cookies and redirects, the crypto step (JWT, wanted by M3), money, Intl; `Core.Xml` and Net/Mime/Imap are parked | build; several need rulings | `docs/archive/plans/2026-09-02-php-parity-readiness.plan.md` steps 13 to 18 |
| First stable pre-release | needs no open P0 or P1; the tag is the developer's instruction | ruling | `docs/archive/plans/2026-11-23-php86-floor-and-bridge.plan.md` step 4 |

## 5. Questions that lived only in a plan file

None of these has a register row. Each is asked in Invariant-15 form before anything is built on it; until then it
is a proposal. (The 2026-12-14 rulings session prepares them; a question the developer does not answer that day gets a
PENDING register row.)

| Id in the plan | Question | Detail |
|---|---|---|
| Q-W2-1, Q-W2-2, and four calls marked "AGREED (autonomous)" | made by a session, never put to the developer | `docs/archive/plans/2026-09-05-big-wave-2.plan.md` |
| Q-0908-4 | the associativity of `<=>` against PHP (built without a ruling) | `docs/archive/plans/2026-09-07-scout-forcing-function.plan.md` |
| Q-L1c-1 | `phg format` rewrites `is null` to `instanceof null` | same file |
| Q-1001-1 | PCRE against the Rust regex engine on Unicode classes | same file |
| An `if` expression with a `T` branch and a `null` branch under a declared `T?` | refused today | same file (known issues) |
| A function-typed field cannot be called (`(this.f)(x)`) | relates to DEC-222 | same file (known issues) |
| V50, K6, AE-14 | a pseudo-type question; whether a fault runs `finally` (it does: DEC-762, built 2026-12-21); the call-depth bound against PHP (queue row R9-AE-14) | `docs/archive/plans/2026-11-14-ground-prep.plan.md` |
| Q1 (a, c), Q6, Q7, Q9, Q13, Q14 | configuration, Postgres TLS, XAdES, streaming bodies, the naming of DEC-403 | `docs/archive/plans/product-driven-gap-programme.plan.md` |
| T12 | what a bare PHP `array` lifts to | `docs/archive/plans/2026-09-27-twes-in-forcing-function.plan.md` |
| ARM-JOIN-NARROW | a narrowing rule built without a ruling | `docs/archive/plans/2026-12-06-generic-operand-checked-arith.plan.md` |
| The helper trades | five PHP helpers added without the ruling Invariant 16 asks for (constructor bodies, checked and float power, search) | `docs/archive/plans/2026-12-07-ctor-plan-shared-scope.plan.md`; `docs/archive/plans/2026-12-07-parent-ctor-as-call.plan.md` |
| The unratified picks | about 95 decisions a session took alone and logged for review, in the Decisions Log of the archived fix plans | every `*.plan.md` under `docs/archive/plans/` |
| Phase B options | ahead-of-time compilation stages and the interpreter campaign (value tagging, register bytecode) | `docs/archive/plans/2026-08-31-post-slice3-consolidation.plan.md` |

## 6. Defect families

Copied from the known-issues-shrink plan (`docs/archive/plans/2026-12-08-known-issues-shrink.plan.md`), where it was the only copy.
It groups queue rows by root cause: each family gets one fix, not one patch per entry. The table is as written on
2026-12-08; several entries have closed since, and the build specs under `docs/specs/build/` re-ran every open row on
2026-12-14.

| # | Family | Entries | Root cause [grade] | Shared fix | Blocked by |
|---|---|---|---|---|---|
| F1 | Overloads across inheritance and on PHP | overloaded parent method (`parent.m(1)`: VM `str`, tree-walker and PHP `int`); overriding one overload (PHP fatal); two constructors (OVL-1, PHP `Cannot redeclare __construct`); an ambiguous call faults at run time (OVL-4) where DEC-058 rules compile time | [Inferred: triage-3/4 probes] overload choice is made per backend, and the PHP emitter writes one method per name | resolve the overload in the checker, carry the choice on the AST, reject what PHP cannot express | none (DEC-058 ruled) |
| F2 | Package-qualified names | STATIC-INIT-PACKAGE-SCOPE, XPKG-TYPE-PATTERN, F-029 item 2, qualified injected names skipping the import check | [Inferred] each site resolves a type name its own way; some bypass the package's import map | one resolver for a type name in a package, used by every site | none |
| F3 | Regex on the PHP leg | RX-4 (optional named groups), RX-7 (empty matches), RX-1 (`\u` scan), RX-2 (Unicode classes) | [Inferred] the PHP helper iterates matches unlike the crate | align the helper's iteration; back-port DEC-295 | RX-2 only: Q-1001-1 |
| F4 | Codepoints on the PHP leg | ITER-2 (string iteration is bytes on PHP), DEC-616 (`substring`, ruled 2026-12-08) | [Inferred] no codepoint primitive in the PHP helpers | one PCRE `/u` codepoint helper | none (DEC-256, DEC-616 ruled) |
| F5 | Depth (closed 2026-12-23) | DEEP-INPUT-CRASHES, STACKDEPTH-deep-member-chain, QA-N5 LIFT-DEEP-CHAIN | [Inferred] recursive walkers outside the `on_deep_stack`/`limits` guard | route every recursive entry through the guard (DEEP-EQ-PHP-LIMIT left: ruled a resource limit, DEC-842) | none |
| F6 | Hooks across traits and parents, native side | OWN-TRAIT-HOOK-SPLIT (VM half), MI-TRANSPILE-COMPOSITION (both closed 2026-12-21) | [Inferred] hook lookup order differs between VM and oracle | VM follows the oracle (Invariant 2) | none for these two |
| F7 | PHP-reserved class names | `class Null`/`Static`/`True`/`False` pass `E-RESERVED-NAME`, then PHP refuses the file | [Verified: triage-3 probe] the reserved list is incomplete | complete the list | none (DEC-202 ruled) |
| F8 | Initializer reads | INIT-READ-BEFORE-SET (P0) | DEC-587 ruled the check error | built 2026-12-08 (`E-INIT-READ-BEFORE-SET`); 6C recorded CTOR-OVERLOAD-ACCEPTED and INIT-READ-AFTER-ESCAPE | DEC-633, DEC-634 (PENDING) |
| F9 | Captured writes | CAPTURE-WRITE-UNREJECTED (closed 2026-12-21), CAPTURE-ELEMENT-WRITE-UNREJECTED (closed 2026-12-22) | DEC-357/368 ruled and built 2026-12-21 (`E-CAPTURE-WRITE`, `Core.Mutable`) | done | none |
| F10 | Equality and order on the PHP carrier | DECIMAL-ORDER, DECIMAL-EQ-PRECISION, LIST-DECIMAL-ORDER (PHP half), SET-ELEMENT-KIND, R9-AE-7 / MAP-6 key coercion (FIXED 2026-12-22; open: DUMP-UNSAID-TYPE-PHP) | [Inferred] PHP loose comparison and array keys carry Phorj values | one comparison kernel on the PHP leg dispatching on the static kind (`bccomp` for decimal, order-free for `Set`) | none for the decimal entries (DEC-631) and SET-ELEMENT-KIND (DEC-606); SET-EQ-ORDER and the key-coercion entries still need the Set carrier |
| F11 | Hook semantics | DEC-582, 583, 584, 608, 611, 612, 613; STATIC-REDECL-TYPE | design | one umbrella answer (DEC-624) | rulings |
| F12 | Native edge contracts | R9-AE-2 splitOnce, R9-CJ-2 round, R9-AE-11 base64, R9-CJ-3 pow deprecation, `String.format` of ±inf | the edge behaviour was never specified | fault where either side rejects, one Phorj fault text (DEC-632); re-probe each entry first | none (DEC-632 ruled 2026-12-08) |
