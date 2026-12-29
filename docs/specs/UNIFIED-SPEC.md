# Phorj — Unified Design Specification

> **One document, twenty frozen designs.** Consolidated 2026-07-03 (unification-audit Stage D,
> HEAD `0691228`) from every spec under `docs/specs/2026-*.md`, per the developer's ruling to fold
> all of them into a single navigable SSOT (+ the Core.Database and Core.Mail locked specs, folded
> 2026-07-16 post-audit — dated specs are folded at ship-time, never left as parallel SSOTs).
> The original files now live in
> [`../archive/specs/`](../archive/specs/README.md) (2026-07-04) — each section's bare "Source: …md" citation names a
> file under `../archive/specs/`; **this document is the reference from now on** — external pointers target
> section anchors here.
>
> **Reading conventions**
> - Every section opens with a **Status** line: `SHIPPED` (implemented, gated green) ·
>   `ADOPTED` (a governing policy in force) · `DESIGNED — not implemented` (ruled, pending build) ·
>   `PARTIALLY SUPERSEDED` / `SUPERSEDED by X` (kept for rationale; the named section/spec is current) ·
>   `HISTORICAL` (a frozen record; the living SSOT has moved elsewhere).
> - Staleness found by the 2026-07-03 unification audit (`docs/research/2026-07-03-unification-audit/`)
>   is **resolved inline, not preserved** — where an original spec asserted something now false
>   (e.g. "zero external dependencies"), this document states current reality and notes what changed.
> - Code samples inside `HISTORICAL` blocks may use retired syntax (`->` returns, `fn` lambdas,
>   pre-overhaul names). They are labeled. Canonical current syntax: `function` (never `fn`),
>   `: T` return annotations, `(A) => B` function types, mandatory `new`, `Core.` stdlib root,
>   PascalCase packages/types, camelCase functions.
> - Rationale and rejected alternatives are deliberately preserved — this is a *design* record,
>   not a rulebook. For the pure delivery rules see `CLAUDE.md` and `docs/INVARIANTS.md`; for the
>   roadmap see `docs/plans/MASTER-PLAN.md` (the roadmap SSOT).

> **⚠ PENDING SURFACE CHANGES — 2026-07-13 language-reconsideration batch (RULED, build-pending).**
> The following developer rulings SUPERSEDE the current text of the affected sections; each section's
> prose is rewritten in the same change that implements it (G-5). Canonical rulings + alternatives:
> `docs/research/full-audit/raw/C-decisions.md` §"2026-07-13"; implementation queue: MASTER-PLAN §0.1.
> - **DEC-207** — class/type-level access uses `::` (statics/consts/enum-variants/`parent`); instance
>   stays `.`/`?.`; module functions stay `.`. Partially supersedes the naming-overhaul "unified `.`".
> - **DEC-214 (supersedes DEC-201)** — empty collections via `new List<T>()`/`new Map<K,V>()`;
>   `[]`/`{}` contextual typing and `List.empty`/`Map.empty` REMOVED; `[1,2,3]` kept.
> - **DEC-209** — match: bare PascalCase arm rejected (`E-MATCH-BARE-VARIANT`); standalone catch-all
>   keyword is `default` (not `_`); `_` is an ignore-placeholder only.
> - **DEC-211** — generic type bounds `T: Interface`/trait (def-site + instantiation, erased).
> - **DEC-826** — ordered types: `int`, `float`, `string`, `bool`, `decimal`, `bytes` and tuples of them. The
>   elements of `List.sort`/`sortDescending`/`min`/`max` and the keys of `sortBy`/`minBy`/`maxBy` must be ordered
>   (`E-NOT-ORDERED`), with one order on every leg; a sort puts every NaN last. The compiler-known bound
>   `Ordered` (`import Core.Bound.Ordered;`) says it of a type parameter, whose values then take the ordering
>   operators. It is no type (`E-BOUND-AS-TYPE`) and its function no value (`E-BOUND-FN-VALUE`).
> - **DEC-691** — the compiler-known bound `Key` (`import Core.Bound.Key;`): met by `int`, `bool` and `string`, asked
>   wherever a set element or a map key is built from a type parameter (`Set.of`, `Set.add`, `Map.set`,
>   `List.groupBy`, a map literal, `m[k] = v`). It implies `Ordered`. An override asks no bound its ancestor
>   does not ask (`E-OVERRIDE-SIG`).
> - **DEC-212** — `html"…"` generalizes to a tagged-template primitive; `html` becomes a first-party
>   library keeping the same escaping kernel. No hardcoded domain literals. A tag NAME resolves like a
>   bare identifier in its own package (scout row 5h1): same-package or imported type, same-package
>   function (visibility enforced), member-imported function (DEC-197), else as written.
> - **DEC-208** — the SQL query builder leaves the language (not a first-party lib either); Core gains
>   an enhanced-PDO DB primitive. Supersedes the Core.Sql DBAL sections. Strict imports; nothing inferred.
> - **DEC-210** — `++`/`--` ratified statement-only (already the impl). **DEC-213** — PHP-name collision:
>   one shared builtin-class list feeds both the reject and the variant-mangle (closes a live byte-identity
>   bug); reject/mangle axis kept. **DEC-215** — DI stays compile-time, L1/L2 refactor scheduled Ω-4/Ω-7.

> **⚠ PENDING SURFACE CHANGES — 2026-07-16 full-reopen-audit batch (DEC-239…267 + META-7, RULED,
> build-pending).** Same convention as the batch above: each ruling SUPERSEDES the current text of any
> affected section; the prose is rewritten in the same change that implements it. Canonical rulings +
> alternatives: `C-decisions.md` §"2026-07-16"; ordered build queue: MASTER-PLAN §0.2 AUDIT BUILD QUEUE.
> - **Security (Tier 1):** DEC-263 universal `Secret` redaction on ALL render surfaces (supersedes the
>   Secret-type section's dump behavior) · DEC-264 HttpClient cross-origin redirect credential-strip ·
>   DEC-265 SMTP require-TLS when credentials set (amends the Core.Mail transport table's TLS row).
> - **Language surface:** ✅ DEC-239 pipe `|>` PHP-aligned + `%` placeholder + contextual pipe lambda
>   (DEC-235 REVOKED) — **SHIPPED 2026-07-16** (see the Pipe row below) · DEC-248 loop alignment
>   (typed `foreach` + `k=>v`; `for-in` retires) ·
>   DEC-253 nullable unions `(A|B)?` · DEC-254 `ref` copy-out params + mutability triad + slice-1b ·
>   DEC-249 method default params · DEC-245 intersection overload-set resolution · DEC-250
>   `Optional<enum>` variant match · DEC-257 Iterator interface — **slices 1–2 SHIPPED 2026-07-16**
>   (generic interfaces `interface I<T>`/`implements I<int>`; injected `Core.IteratorModule<T>` with the
>   dev-ruled `hasNext(): bool`/`next(): T` shape — nullable elements sound; since DEC-774 interface methods may declare
>   `throws`, enforced at calls through the interface, and a source whose reads can fail implements
>   `ThrowingIterator<T, E>` (`hasNext`/`next` declare `throws E`; `Iterator` throws nothing; `FileSystem.lines` is one); foreach lowers to a
>   while-pull pre-backend; throwing iterators legal under try-or-declares; exhausted `next()` =
>   fault contract; PHP leg emits `Iterator_`, RoundingMode-mangle precedent; slice 3 = Db stream
>   reshape) · DEC-244 extension methods (✅ RESOLVED 2026-07-16: UFCS ratified AS the story, no new syntax) ·
>   DEC-241 asymmetric visibility (already spec'd, now build-committed) · DEC-234 member-error namespacing.
> - **Stdlib:** DEC-240 `Core.UriModule` (RFC 3986, typed errors) · DEC-247 `Core.DateTime` (immutable +
>   Duration + tz) · DEC-256 Unicode FULL (codepoint `length` + case + graphemes) · DEC-243
>   `String.levenshtein`/`similarText` · DEC-242 partitioned cookies · DEC-258 Db column-naming opt-in.
> - **Architecture / process:** DEC-262 file cap soft-300/hard-500 · DEC-260 folder moves · DEC-261
>   DI/router L1/L2 advanced · DEC-246 clippy::pedantic · DEC-251 three PHP-enforcement-ahead checks ·
>   DEC-252 check≡LSP · DEC-259/266/267 perf doctrine + loss levers + suite expansion · DEC-216 RULED
>   (SPLIT: vendor/manifest → companion tool; language keeps import resolution + offline `vendor/`).
> - **META-7 (standing):** before designing anything meant to beat PHP, scan how other languages solved
>   it; byte-identity is a TOOL (a `__phorj_*` helper is acceptable) — the trade is always surfaced to
>   the developer, never self-decided.

> **⚠ ARCHITECTURE RULING — 2026-07-16 eve, DEC-273 (the biggest structural decision since DEC-208).**
> Phorj adopts a **minimal-core / extension architecture**: an irreducible Rust CORE + everything else
> as flag-gated, plugin-registerable EXTENSIONS (all Rust+JIT). See the new
> [Core vs Extension architecture](#core-vs-extension-architecture) section. This supersedes the
> "PHP extension tiers" framing (which governed only the transpile leg) as the primary
> core-membership model. Also this batch: DEC-270 (HttpClient SSRF, security), DEC-271 (icu4x/Core.Intl
> admitted via policy amendment), DEC-272 (four mandatory security riders). Build order: MASTER-PLAN §0.2.

## Table of contents

- **Part I — Foundations**
  - [Founding language design](#founding-language-design) *(2026-06-15)*
  - [Ecosystem strategy](#ecosystem-strategy) *(2026-06-15)*
- **Part II — Language surface, naming, imports**
  - [Naming overhaul](#naming-overhaul) *(2026-06-30 — SHIPPED)*
  - [Nothing in the wind](#nothing-in-the-wind) *(2026-07-01 — principle in force; closure = W2-6)*
  - [Unified import and injected-type discipline](#unified-import-and-injected-type-discipline)
    *(2026-07-03 — the CURRENT import model, SHIPPED S0–S2)*
  - [Import roots and PSR-4 mapping](#import-roots-and-psr-4-mapping) *(2026-07-01 — needs re-base)*
  - [Public-surface file-naming rule](#public-surface-file-naming-rule) *(2026-06-28 — SHIPPED)*
  - [Comment syntax](#comment-syntax) *(2026-07-31 — DEC-419, SHIPPED)*
- **Part III — Type system & semantics**
  - [Comprehensive statics](#comprehensive-statics) *(2026-06-28 — A+B SHIPPED, LSB deferred)*
  - [Runtime-class dispatch — `with` and property hooks](#runtime-class-dispatch--with-and-property-hooks) *(2026-10-26 — row 4b, SHIPPED; row 4e built 2026-11-17, row 4f built 2026-12-07, row 4g built 2026-12-07)*
  - [Secret type](#secret-type) *(2026-06-28 — SHIPPED)*
  - [Nested-value index-assignment](#nested-value-index-assignment) *(2026-07-01 — SHIPPED)*
  - [`using` — the scope guard](#using--the-scope-guard) *(2026-07-30 — DEC-364, SHIPPED)*
  - [Mechanical exhaustiveness for `Expr`/`Stmt`/`Pattern`](#mechanical-exhaustiveness-for-exprstmtpattern) *(2026-07-26 — DEC-356; SHIPPED, the sweep closed by CD-31 and CD-32 on 2026-10-08, per the 2026-10-07 audit census)*
  - [Ordering, `<=>`, and named-field tuples](#ordering--and-named-field-tuples) *(2026-09-07 — DEC-504/DEC-505, QUEUED)*
  - [Block-scope shadowing — the redeclaration rule](#block-scope-shadowing--the-redeclaration-rule) *(2026-07-26 — DEC-339, SHIPPED)*
  - [`#[Invoke]` and `#[ToString]`](#invoke-and-tostring) *(2026-07-23 — DEC-331 D9; slice 1 SHIPPED, 1b DEFERRED)*
  - [Visibility and access model](#visibility-and-access-model) *(2026-07-24 — SHIPPED + certified)*
  - [Wildcard and group imports](#wildcard-and-group-imports) *(2026-07-24 — Q-A SHIPPED; follow-ups open)*
- **Part IV — Standard library & policy**
  - [Standard library charter](#standard-library-charter) *(2026-06-29 — ADOPTED, governing)*
  - [Typed auto-escaping HTML](#typed-auto-escaping-html) *(2026-06-19 — SHIPPED)*
  - [External dependency policy](#external-dependency-policy) *(2026-06-27, amended 2026-07-03, icu4x DEC-271)*
  - [Core vs Extension architecture](#core-vs-extension-architecture) *(2026-07-16 — RULED DEC-273; migration pending)*
  - [PHP extension tiers](#php-extension-tiers) *(2026-06-19 — scope narrowed to transpile-leg by DEC-273)*
  - [PHP parity and beyond gap audit](#php-parity-and-beyond-gap-audit) *(2026-06-21 — HISTORICAL)*
  - [Core.Sql — SQL DBAL (instance model)](#coresql--sql-dbal-instance-model) *(2026-07-11 — SUPERSEDED by DEC-208)*
  - [Core.Database — the enhanced-PDO database primitive (DEC-208)](#coredatabase--the-enhanced-pdo-database-primitive-dec-208) *(2026-07-14 — SHIPPED, slices A–K)*
  - [Core.Mail — native mailer (DEC-223)](#coremail--native-mailer-dec-223) *(2026-07-15 — SHIPPED)*
  - [Dependency injection & attribute reflection (DI v2 / L1–L2)](#dependency-injection--attribute-reflection-di-v2--l1l2) *(2026-07-11 — DESIGN; DI v1 SHIPPED; L1/L2 advanced by DEC-261)*
  - [Response-side header injection guard](#response-side-header-injection-guard) *(2026-07-26 — DEC-363, SHIPPED)*
  - [Entry kinds, `Http.ServeConfig`, and inbound TLS](#entry-kinds-httpserveconfig-and-inbound-tls) *(2026-07-23 — DEC-331 Slice 3, SHIPPED)*
  - [Rich `Request` — bags, uploads, eager vs lazy parsing](#rich-request--bags-uploads-eager-vs-lazy-parsing) *(2026-07-23 — DEC-331 D8, SHIPPED)*
  - [Transaction depth semantics](#transaction-depth-semantics) *(2026-07-26 — DEC-340; Rust legs SHIPPED, PHP leg mid-slice)*
- **Part V — Build & distribution (M2.5)**
  - [phg build master design](#phg-build-master-design) *(2026-06-16)*
  - [Phase 2 cross-OS builds](#phase-2-cross-os-builds) *(2026-06-16 — SHIPPED v0.4.0)*
  - [Phase 3a stub registry](#phase-3a-stub-registry) *(2026-06-17 — SHIPPED; 3b deferred)*
  - [Transpile-into-project — file-by-file adoption inside a live PHP app](#transpile-into-project--file-by-file-adoption-inside-a-live-php-app) *(2026-07-22 — v1 SHIPPED, DEC-320/329)*
- [Appendix A — source-file map and supersession chains](#appendix-a--source-file-map-and-supersession-chains)

---

# Part I — Foundations

## Founding language design

**Status: HISTORICAL — the frozen v0.1 origin (2026-06-15).** The vision, philosophy, and most core
decisions stand; several surface details were deliberately superseded by later ratified designs
(noted inline). Source: `2026-06-15-phorj-language-design.md`.

### Vision & intent

Phorj is a **new general-purpose programming language inspired by PHP**, built as a **learning
journey that produces a real, runnable socle** while **fixing specific, well-known PHP limitations**.
Explicit non-goal: "dethrone Java and Rust" — the honest target is to **borrow the best ideas from
Java and Rust to fix PHP's worst weaknesses** and prove it with a working compiler. Two intents:
(1) deeply understand language/compiler design by building one end-to-end; (2) give the language a
concrete reason to exist by fixing PHP pains.

### Design philosophy

- **Familiar + explicit wins.** Across every syntax decision the owner chose the PHP/Java-familiar,
  explicit option (`function`, semicolons, type-first, always-typed).
- **Managed now, systems later.** GC first (fast path to a runnable language); ownership/no-GC is a
  deliberate **v2** research branch.
- **Sound over convenient.** No type juggling, no truthiness, no implicit coercion.

The later, sharper formulation (which governs all subsequent work): *Phorj is to PHP what TypeScript
is to JavaScript — a pragmatic, legible, provably-correct upgrade. Familiarity-first IS the adoption
strategy. Phorj removes surprises, never capability.*

### Frozen v0.1 surface (with supersession notes)

| Concern | v0.1 decision | Current state |
|---|---|---|
| Variable sigil | none (no `$`) | stands |
| Member + static access | `.` for everything; `::` dropped | stands |
| Function keyword | `function` | stands (lambda `fn` later retired too — [naming overhaul](#naming-overhaul)) |
| Terminator | semicolons required | stands |
| Modules | `import a.b.c` dotted paths | stands; model refined by [unified import](#unified-import-and-injected-type-discipline) |
| Concat | interpolation `"Hello {name}"` | stands |
| Pipe | `\|>` (from PHP 8.5) | stands — **DEC-239 package SHIPPED (2026-07-16)**: PHP-8.5-aligned callable application at PHP's exact precedence slot (tighter than comparison, looser than arithmetic; probed live on php-8.5.8) + bare-`%` placeholder (`x \|> f(%, 2)` ≡ `f(x, 2)`, whole top-level-argument slots only, several `%` single-eval; `E-PIPE-PLACEHOLDER` otherwise) + contextually-typed pipe lambda (`x \|> (v => v * 2 + 1)`, param type flows from the piped value). AST node kept for formatter fidelity, expanded pre-backends (`lower_pipes`). Recorded phorj-better divergences: compile-time single-arg arity, void-mid-chain rejection, no string-callables |
| Power | `**` | stands — right-associative and binds tighter than `* / %` **and unary minus** (DEC-647, built 2026-12-19): `-x ** 2` is `-(x ** 2)`, `(-x) ** 2` is the negative base, as PHP and Python. `~` against `**` is PENDING (DEC-771). |
| Local declaration | type-first `int n = 5;` | stands |
| Mutability | mutable by default, `const`/`final` | **superseded**: Phorj is immutable-by-default with `mutable` (GA-direction ruling) |
| Return annotation | `-> float` in samples | **superseded**: canonical `: T`; `->` retired (W2-4, parser-reject pending) |
| Construction | `Greeter g = Greeter("Tak")` | **superseded**: `new` is mandatory |
| Concurrency | "model TBD" | **resolved**: uncolored `spawn`+channels on cooperative green threads (see [Ecosystem strategy](#ecosystem-strategy) E-8) |

Type system (as founded; superseded rows struck below): sound static typing, no juggling/coercion; **erased** generics (type-checked
then rewritten to `Type::Erased` before any backend — NOT monomorphized; the pragmatic engineering
choice per the philosophy, `checker/resolve.rs`);
null safety `T?` + unwrap-before-use; ADT `enum` with payloads + compiler-verified exhaustive
`match`; `==` value equality / ~~`is` identity~~ **superseded** (DEC-051/DEC-184 — `is` is a shipped TYPE TEST, full synonym of `instanceof`); strict `bool` only (no truthiness); `int` = 64-bit
signed (+`decimal` for money; sized `i8..u64` deferred to v2); UTF-8 `string`. Collections split the
PHP `array` wart: `List<T>` / `Map<K,V>` / `Set<T>` (+ tuples, since shipped — DEC-288); a map-literal key and a set element are `int`, `bool` or `string` (`E-MAP-KEY`, `E-SET-ELEMENT`; DEC-606), or a type parameter bounded `Key` (DEC-691). OOP: single
inheritance + traits (the safe multiple-inheritance answer, no diamond problem) **superseded on inheritance** (DEC-062 — real multiple `class C extends A, B` shipped; see conflict C-1), method overloading
by arity+exact type, `constructor(...)` with promotion + visibility, asymmetric visibility,
statically-typed property accessors, value types, `this` (no `$this`). Errors: exceptions-familiar
surface — later refined into the ratified three-tier model (`throws E` checked + `Result<T,E>` +
unchecked faults; see [gap audit §2.1](#php-parity-and-beyond-gap-audit)). Removed PHP footguns (no
debate): `@` suppression, `$$x`, loose `switch` fallthrough, verbose `use(...)` capture,
function-scoping.

### Execution architecture (as founded)

```
M1: tree-walking interpreter  ← THE SOCLE   (lexer → parser → checker → evaluator)
M2: bytecode + stack VM                     (single self-contained binary via bundling)
v2: native/systems research                 (AOT or JIT; ownership/no-GC; sized ints)
```

The "Go model" server thesis: Phorj compiles to **one binary that IS the web server** — no FPM
per-request model, no resident app server; `scp` one binary and run it.

### v0.1 decisions log (kept verbatim — the founding record)

| # | Decision | Choice | Rationale |
|---|---|---|---|
| 1 | Project intent | Learning journey + real socle, scoped to fix PHP pains | Best ROI for a solo dev; gives the language a reason to exist |
| 2 | Memory model | Managed GC first; ownership/no-GC = v2 | Fastest path to runnable; defers the hardest part |
| 3 | PHP lineage | Clean break + one-way migration tool | Syntax changes make a strict superset impossible |
| 4–6 | Sigil / access / concat | No `$`; `.` for all; interpolation | One operator; `.` is member access so concat = interpolation |
| 7–9 | Keyword / terminator / modules | `function`; `;` required; `import a.b.c` | Familiarity + explicitness |
| 10–12 | Locals | Type-first, no implicit vars, no inference | "Every var typed" rule |
| 13 | Collections | Split `List`/`Map`/`Set`/tuples | Fixes PHP `array` wart |
| 14–15 | Constructor / overloading | `constructor(...)` + promotion; arity+exact type | Decoupled from class name; ad-hoc polymorphism PHP lacks |
| 16–18 | Errors / equality / truthiness | Exceptions-familiar; `==` value · ~~`is` identity~~ (superseded — DEC-051/DEC-184: `is` = type test, synonym of `instanceof`); strict bool | No juggling; kills a bug class |
| 19–20 | Ints / decimal | `int` + sized (v2); native `decimal` | Money math without bcmath |
| 21–22 | "MI" / power feats | Traits; value types + accessors + operator overloading¹ | MI power without the diamond problem |
| 23–25 | Exec model | Tree-walker first → bytecode VM; ambitious POC scope | Crafting-Interpreters path; max learning |
| 26–28 | Impl language / name / location | Rust; Phorj (`.phg`); `/stack/projects/phorj` | AST fit, learning synergy, native-v2 alignment |

¹ Operator overloading was later **rejected** by the gap audit (no deterministic PHP target — hidden
`__add` action-at-a-distance); derived `equals`/`compareTo` cover the pragmatic slice.

Prior art studied: **Hack** (the closest older sibling), **Crafting Interpreters** (the M1→M2 path),
**Rust** (impl language + traits/ADT reference), **Go** (server model + concurrency inspiration).

## Ecosystem strategy

**Status: HISTORICAL strategy record (2026-06-15) — the strategic frame stands; the milestone table
was superseded by later roadmaps and today's SSOT is `docs/plans/MASTER-PLAN.md`.** Source:
`2026-06-15-ecosystem-roadmap-design.md`.

### The strategic reframe — two backends, one asset

- **Phorj → PHP transpiler**: runs anywhere PHP runs; the PHP-ecosystem bridge.
- **Native VM**: the standalone "Go model" single-binary server.

Same source, two targets. **Bootstrap lever:** while native infra matured, real Phorj apps could
test/deploy via the PHP backend — the native track was never on the critical path. A later standing
ruling sharpened this: **the PHP transpile/lift legs are migration + test bridges ONLY, never a
runtime Phorj depends on** — every feature must run natively on the Rust backends.

### PHP interop — kept vs rejected (the founding verdicts, all still in force)

| Idea | Verdict | Why |
|---|---|---|
| Transpile-to-PHP backend | ✅ first-class | The ecosystem bridge |
| Native Rust connectors for the VM | ✅ build | Clean, no PHP-engine coupling |
| PHP→Phorj migration tool (typed subset, batch/offline) | ✅ (shipped as `phg lift`) | One-way, best-effort, human-reviewed |
| "Rebuild PHP→Phorj on the spot" (live transpile) | ❌ reject | Sound static typing vs dynamic PHP is undecidable |
| PHP C-extensions via FFI / embed the PHP engine | ❌ reject | Drags the whole engine in; shatters the clean break |
| Dynamic `.so` plugins | ❌ park (v2+) | Breaks single-binary; Rust has no stable ABI |

### The extension-system crux

Unlike PHP's loose registration, every native module in statically-typed Phorj registers **both** a
type signature (for the checker) and an implementation (interpreter + VM) plus an optional
PHP-emission mapping. This dual+ registration is the foundation the stdlib rides on — realized as
the single-sourced `NativeFn` registry (signature + `eval` + `php` in one entry; see the
[stdlib charter](#standard-library-charter) §5).

### Founding ecosystem decisions (E-1…E-8)

| # | Decision | Choice | Current note |
|---|---|---|---|
| E-1 | Backends | Two, behind a clean `Backend` trait | Trait **still not present** at HEAD (per Rule of Three — three pipelines remain free functions; `docs/ARCHITECTURE.md`). The old "grep `trait ` = 0" verification is stale: three *other* traits now exist (`Transport`, `DebugFrontend`, `Suspend`) — but no Backend trait, which was the substantive claim |
| E-2 | PHP ecosystem | Bridge via transpile; native connectors for the VM; batch migration | In force |
| E-3 | Packages | Git-based/decentralized first behind `PackageSource`; registry-capable later | Shipped M5 as `phg vendor`; since retired (DEC-282) and superseded by the DEC-316 package manager (`phorj.json` + `phg add`/`install`, registry-capable) |
| E-4 | Sequencing | Extension API + stdlib → modules → packages → connectors | Followed |
| E-5 | Architecture | Pluggable traits *where earned* | Tempered in practice: only 4 traits in ~75K LOC, each earning its keep (audit-attested no premature abstraction) |
| E-6 | Testing | One Phorj test surface; PHPUnit-bridge then native | `phg test` shipped (M-Test) |
| E-7 | First connector | HTTP server + Postgres | HTTP server shipped (M6 `phg serve`); DB = W3-1 SQL DBAL (designed, dep amendment approved) |
| E-8 | Concurrency | **Uncolored Go-style `spawn`+channels**, pluggable scheduler, **no async/await coloring** (irreversible — deliberately avoided) | Shipped as cooperative single-threaded green threads (`corosensei`). `spawn` takes any call that returns a value (function, method, closure value, native, `parent` call): receiver and arguments are evaluated at the `spawn`, left to right, and the call runs later. A checked error of the call is thrown by `join`, which must handle it; one nothing joins is reported when the program ends (DEC-862). PHP leg excluded under the LADDER rule via **`E-CONCURRENCY-NO-PHP`**, for any use of `spawn`, `Task` or `Channel` (note: some docs cite a nonexistent `E-TRANSPILE-CONCURRENCY` — the real code is `E-CONCURRENCY-NO-PHP`) |

The founding milestone/ROI table (M2→M8) is retired — numbering drifted (two competing M7/M8
meanings across docs) and the live plan is `docs/plans/MASTER-PLAN.md` waves 0–6. The founding CLI
names it used (`phorj fmt`, `phorj test`, `bench`) predate the [naming overhaul](#naming-overhaul):
canonical verbs are `format`, `benchmark`, `disassemble`, `tokenize`.

---

# Part II — Language surface, naming, imports

## Naming overhaul

**Status: SHIPPED — all 7 stages landed green + byte-identical (2026-06-30).** This remains the
**naming SSOT** for code Claude writes and for W2-9 (re-verification of remainders). Source:
`2026-06-30-naming-overhaul-design.md`.

### Policy (locked)

1. **No abbreviations / shortcuts** in user-facing names — spell out (`recv`→`receive`,
   `args`→`arguments`).
2. **EXCEPT universal mathematical notation** — `sqrt` `abs` `pow` `sin` `cos` `tan` `exp` `log`
   `log10` `gcd` `lcm` `pi` `e` (those ARE the clear names).
3. **EXCEPT type-referencing names** — `toInt` / `parseFloat` / `nextInt` / `asBool` mirror the kept
   primitive type names, so they are consistent, not shortcuts.
4. **EXCEPT universal acronyms** — `Json` `Html` `Url` `Csv` `Regex` `Http`; hash `md5`/`sha256`/`crc32`.
5. **Packages are nouns** (`Validation`, not `Validate`).
6. **Familiarity-first** where it doesn't conflict (kept `Channel`/`Task`/`spawn`/`join`/`Some`/`None`).

### The change list (all confirmed via ask-human, all landed)

**Types.** `Empty` → lowercase keyword **`empty`** (the holdable unit type; collision-proof because
user classes are PascalCase; coexists with `void`). New rule: **`void` may NOT appear in a union**
(uninhabited — `E-VOID-IN-UNION`); **`empty` MAY** (inhabited). The `empty` value is not `null`: `is
null`, a `null` arm, `??` and `!` tell them apart on every leg (the generated PHP holds an object of its own
for it, DEC-801) and `Debug.dump` prints it as `empty`. A `void` function whose result a type parameter keeps
gives it too; the one place PHP has no form for is such a function inside an instance (`new Box(function(): void {
})` handed to code that calls the function and keeps the result), which `phg transpile` refuses: declare the
function to return `empty`. Nor may a field, a property hook or a
parameter be typed `void`, directly or through an alias (`E-VOID-CAPTURE`, VOID-TYPED-DECLARATION); a
lambda parameter, a variadic and `void?` are PENDING (DEC-694). Result variants **`Ok`/`Err` →
`Success`/`Failure`** (no abbreviation, symmetric; `Error` is reserved as the exception root so it
can't be reused). Kept: `int float bool string bytes decimal void never List Map Set Optional Error
Channel Task`; `Some`/`None`.

**Keywords.** Lambda **`fn` → `function`** (the `fn` token retired; named functions already used
`function`).

**Reserved words as member names (DEC-531, 2026-09-24).** A reserved word (the 43 in
`src/tokenizer/keywords.rs`) is a legal MEMBER name where nothing else can stand: right after
`function` in a class, interface or `declare` body; as a field or property-hook name; as a PROMOTED
constructor parameter (`constructor(public string type)`); after `.`, `?.`, `::` and `parent.`; as a
`with { f = … }` field; and as a named argument (`new C(type: 1)`). PHP 8 allows the same, so
`C.match(5)` transpiles to `C::match(5)`. Everywhere else a reserved word stays reserved: top-level
function and type names, locals, plain parameters, pattern binders and struct-pattern field names.
`constructor` itself stays reserved as a member name (`parent.constructor(…)` is the parent-constructor
call). The lifter renames a PHP local or plain parameter named with a reserved word to `<word>Value`
(`$type` → `typeValue`; `E-NAME-CASE` forbids `_`), and refuses by name when that is already taken.

**Concurrency.** `recv` → `receive`. Kept `spawn send join Channel Task` — deliberately `Task` not
`Thread` (cooperative green tasks, not OS threads) and `Channel` not `Observable` (CSP queue, not
reactive streams).

**CLI subcommands.** `fmt`→`format` · `bench`→`benchmark` · `disasm`→`disassemble` · `lex`→`tokenize`.
(The old names are **dead** — docs teaching them are wrong, per the 2026-07-03 audit B3-3.)

**Packages.** `Core.Console`→**`Core.Output`** (output-only; future stdin = `Core.Input`) ·
`Core.Validate`→`Core.Validation` · `Core.Convert`→`Core.Conversion` · `Core.Reflection`→
`Core.Reflection` · `Core.Crypto`→`Core.Cryptography` · `Core.Text`→**`Core.String`** · NEW
**`Core.Environment`** (absorbed `Process.get/all` as `Environment.get/all` — a dedicated flat
module, NOT a `Process.environment.*` object path, rejected D-L9). Kept: `Math File Bytes Html List
Map Set Json Time Http Regex Path Process Random Encoding Hash Url Csv Decimal Test`.

**File errors (DEC-842, DEC-907).** The class of a `FileSystemError` says what went wrong, and is what a program decides
on. `message` is Phorj's own: the operation, the path and, when Phorj itself refused, the reason; it is the same on
every system and every leg. `systemMessage` (`string?`, read-only) is what the operating system said, for a log: its
words differ between systems and are no contract. It is null when the system was not asked, or gave no words.

**`Core.Process` failures (DEC-758, DEC-767).** `Process.runWith(program, arguments, options)` throws a
`ProcessError` when the call does not run to its end: `ProcessTimeoutError` past `timeout`,
`ProcessOutputLimitError` past `maxOutput`, both holding the `stdout` and `stderr` captured until then, and the
plain `ProcessError` when the program cannot be started. A non-zero exit is a result, never an error.
The call waits for the end of the output too, which a process the program started can hold open; the timeout bounds
that wait, and its error says that the program itself had ended (DEC-680). Once the program has polled
`Runtime.isShuttingDown()`, a signal ends the wait: the child is killed and `runWith` throws a `ProcessError`, and a
`FileSystem.withLock` that waits for another process throws a `FileSystemError` (DEC-863; native legs only, PHP has no
signals without an extension).
`Process.run(program, arguments)` takes no options, so it faults in these cases. A negative `timeout` or `maxOutput`
is a fault (DEC-878; `0` means no limit). A kill ends the program itself: what that program had started runs on.
`ProcessOptions.stdin` (`bytes?`, DEC-759) is what the child reads on its standard input, then end-of-file; `null`,
the default, is an empty input, and a child that stops reading early is not an error.

**File permission bits (DEC-763).** `FileSystem.setMode(path, mode)` sets them; `createDir`, `createNew` and
`createNewBytes` take a trailing `int? mode = null`, the exact bits the entry is created with, whatever the umask.
`createDir` gives them to every folder it creates and refuses an existing folder that is open wider. On Windows only
the read-only flag exists: `setMode` sets it from the owner's write bit, a mode at creation changes nothing.

**Native functions** (per module): Output `println`→`printLine`; String `upper`/`lower`→
`upperCase`/`lowerCase`; Html `el`→`element`, `voidEl`→`voidElement`, `attr`→`attribute`,
`boolAttr`→`booleanAttribute`; Decimal `div`→`divide`; Math `ipow`→`integerPower`,
`intdiv`→`integerDivide`, `negInfinity`→`negativeInfinity`, `isNan`→`isNaN`; Path
`basename`→`baseName`, `dirname`→`directoryName`, `stem`→`fileStem`; Process `args`→`arguments`;
Map `getOr`→`getOrDefault`; Random `next`→`nextInt` (+ added `nextFloat`); Time
`nowMillis`→`nowMilliseconds` (whole `millis` family); Url `urlEncode`→`encodeForm`,
`rawUrlEncode`→`encodeUriComponent`, `urlDecode`→`decodeForm`, `rawUrlDecode`→`decodeUriComponent`.

**Kept (challenged but correct):** math notation; type-referencing names; universal acronyms;
`Some`/`None`; `of` factories; Html `raw`/`render`/`text`; hash digest names.

### Why the codemod was safe

The PHP transpile target of each native was **unchanged** — only the Phorj-surface name changed —
so transpiled output stayed byte-identical. Staged by category (natives → packages → Output/
Environment → CLI → `fn` keyword → `empty` + `Success`/`Failure` → living-docs sweep), full gate per
commit, always verifying the `phg` binary itself (the A1 loader-path lesson). Distributable
coordinates (manifest `module`, vendor dirs) stay lowercase. Key commits: `4eec4f3` (fn→function),
`21bb2c2` (receive), `e8bfcc8` (milliseconds), `6ac717a` (`empty` + `E-VOID-IN-UNION`), `5c17351`
(`Success`/`Failure`). Follow-up: W2-9 re-verifies the full matrix against the tree.

## Nothing in the wind

**Status: PRINCIPLE IN FORCE; fault-intrinsic imports SHIPPED (DEC-196 Q3, 2026-07-05).**
Design-locked 2026-07-01. The import-mechanics half was **superseded by the
[unified import model](#unified-import-and-injected-type-discipline)** (2026-07-03), which also
*reversed* one decision (bare function imports). The intrinsics half **shipped 2026-07-05** as the
two-mode `Core.Assert`/`Core.Abort` model (decision 1 below) — the original single-`import Core;`
qualified-only proposal was superseded by developer ruling. Source:
`2026-07-01-no-wind-namespace-and-language-surface-design.md`.

### The governing principle (developer's definition — authoritative, still in force)

**"In the wind" = a name (function/value/type) usable WITHOUT an explicit `import`.** The rule:
*nothing is usable without an explicit import*, with the single closed exception of **the language
grammar itself** (keywords + built-in type words), which cannot be imported because it is syntax.

Corollary (as originally stated): a name imported to a bare call site is NOT in the wind — the sin
is the *absence* of an import, not a bare call site. **⚠ Later refinement (2026-07-03, supersedes
the corollary for functions):** bare *type* imports are exactly that shape (`import Core.Http.Router`
→ bare `Router`), but **functions were ruled NOT bare-importable at all** — a bare `trim(x)` is
maximally in-the-wind even when imported; functions stay module-qualified or UFCS. See
[unified import §3](#unified-import-and-injected-type-discipline).

### Decisions and their fate

1. **Fault intrinsics behind explicit imports (two-mode) — ✅ SHIPPED (DEC-196 Q3, 2026-07-05).**
   The four intrinsics live in two reserved language-core modules — **`Core.Assert`** = { `assert` }
   and **`Core.Abort`** = { `panic`, `todo`, `unreachable` } — and follow the SAME two-mode discipline
   as types/variants (the model the developer ruled after this section's original *single-`import Core;`,
   qualified-only* proposal was surfaced as conflicting with DEC-196 Q3):
   - **whole-module import → QUALIFIED call:** `import Core.Assert;` ⇒ `Assert.assert(cond[, "msg"])`;
     `import Core.Abort;` ⇒ `Abort.panic("msg")` / `Abort.todo()` / `Abort.unreachable()`.
   - **member import → BARE call:** `import Core.Abort.panic;` ⇒ `panic("msg")` (grouped:
     `import Core.Abort.{ panic, todo };`, DEC-186 syntax).
   Any intrinsic call not covered by the matching import = **`E-UNIMPORTED`**. This honors *nothing in
   the wind* (a bare intrinsic requires an explicit member import naming it; the module import gives the
   attributed qualified form), preserving the special semantics (`never`-typing; compile-time literal
   message for `--dump-on-fault`; guaranteed-not-stripped; lowers to PHP `throw`) and staying disjoint
   from `Core.Test.assert`. Implemented as a raw-program pass (`resolve_intrinsic_imports`) that
   validates coverage and normalizes the qualified form to the bare intrinsic every backend already
   lowers — backends unchanged, byte-identity preserved. `is_intrinsic_name` still reserves the four
   names against user-function shadowing. The earlier "single `import Core;`, qualified-only" text is
   superseded by this (broader) two-mode model.
2. **Deep imports + dual call form** — `import Core.A.B.C` to any depth; no wildcards. The
   *type*-leaf case shipped via the unified import model (member-imports), and the *function*-leaf case
   with DEC-197 (`import Core.List.reverse;` → bare `reverse(...)`). **An import counts in the file that
   writes it** (DEC-905): a module, function, type, intrinsic or variant another file or a prelude imports
   is not a name there, and two files may give one name to two things. (Still open: a qualified library type and
   the types with a module of their own, LIBRARY-TYPE-QUALIFIED-ANYWHERE.) A module import may not bind the name
   of a type the file can write bare, a foreign class included (`E-IMPORT-SHADOW`, DEC-906), nor the name of another
   module of the file (`E-IMPORT-CONFLICT`).
3. **Import aliasing** — `import a.b as c;` existed (M5 S2c); extension to stdlib + deep paths is
   part of W2-6.
4. **De-reserve built-in type names that belong to importable modules** (developer-selected):
   **`Attr` → `Core.Html`** (no literal-syntax justification; `Html` itself STAYS built-in — it
   backs the `html"…"` typed literal, like `bytes`↔`b"…"`); **`Error` → `Core.Error`**;
   **`Channel`/`Task` → `Core.Async`** — the developer explicitly rejected `Core.Concurrent` as a
   misnomer: Phorj green threads are cooperative + single-threaded (`Value` is `Rc`, not `Send`), a
   `Task` is never parallel, and `Core.Async` names what it actually is. Primitives and
   `List`/`Map`/`Set` KEEP reserved status (literal syntax justifies them).
   **NOT YET IMPLEMENTED** — W2-6 (whose inventory must also account for the 9 reserved numeric
   words `double`, `i8`–`u64`).
5. **Real parallelism — ON HOLD.** The `Rc` memory model is a *commitment* that selects the
   concurrency model: shared-memory threading is off the table unless the 2.4× object fast-path is
   abandoned. Models brainstormed for the eventual M-Parallel plan: async-I/O reactor (1 core,
   Node-style), **actor/message-passing (best structural fit — per-heap threads + owned-value
   channels, no data races by construction, Erlang precedent)**, data-parallel `List.map` (rides
   immutability, shippable soonest), shared-memory `Send`/`Sync` (worst fit, kills the `Rc` win).

Same-session context decisions (recorded here because the spec was their SSOT): Q1 — NO
string-instantiate/string-call dynamic dispatch (un-typeable/un-erasable); ADD method-references-
as-values + a typed-registry guide. Q2 — `Core.File` stateless namespace ops shipped (`a23ca00`).
Q3 — full HTTP client direction: admit `rustls` under the crypto clause (realized in the 2026-07-03
[dependency-policy amendment](#external-dependency-policy)); reuse M6 `Request`/`Response`; socket
quarantined behind a `Transport` trait; milestone W3-2 (design draft exists).

## Unified import and injected-type discipline

**Status: ADOPTED 2026-07-03 (developer, interactive adjudication) — the CURRENT import model.
SHIPPED: S0 `11a6c71`, S1 `cd29f3c`, S2 `0cedcb8`+`202ec2b`+`20ecfe0`+`bc523c1` (feature-complete;
`type_only` vestige removed).** Supersedes the split `import`/`import type` surface and the
import-mechanics parts of [Nothing in the wind](#nothing-in-the-wind). Source:
`2026-07-03-unified-import-and-injected-type-discipline.md`.

### Motivation

The developer found `#[Route(...)]`, `Router`, `Request`, `Response` (from `import Core.Http`)
usable **bare** — no qualifier, no member import — violating "nothing in the wind", which was
already enforced on injected **enum variants** (`Json.Object`, `E-INJECTED-VARIANT-BARE`).
Inspection found six injection preludes and two pre-existing import kinds; the fix unifies the
import surface and extends the discipline to all injected Core types.

### The model (locked)

**1. One `import` keyword — `import type` is REMOVED (no back-compat).** The resolver classifies
each `import PATH [as ALIAS];` by resolving `PATH`:
- resolves to a **module/package** ⇒ bind a **call-qualifier** (last segment or alias):
  `import Core.Http` → `Http.foo()`;
- resolves to a **type** (class/enum/interface/trait) ⇒ bind the **bare type name**:
  `import Core.Http.Router` → `Router`; `import Acme.Geometry.Rect` → `Rect`;
- neither ⇒ `E-IMPORT-UNKNOWN`.

The former `import type PATH` is deleted from the grammar (**it no longer parses** — any doc
teaching it is wrong); the four `E-TYPE-IMPORT-*` codes re-homed as `E-IMPORT-BUILTIN` /
`E-IMPORT-UNKNOWN` / `E-IMPORT-CONFLICT` / `E-IMPORT-SHADOW`.

**2. Injected Core types get import discipline.** The six preludes (`src/cli/mod.rs`
`inject_*_prelude`), classified by module-leaf vs member-name:

| Module | Injected | Leaf | Discipline |
|---|---|---|---|
| `Core.Json` | `Json` enum | `Json` | leaf==type ⇒ compliant as-is; variants stay `Json.Object` |
| `Core.Regex` | `Regex` class | `Regex` | compliant as-is; `compile` (linear) / `compileBacktracking` (DEC-461); BUILT (DEC-554, row 4l-b1, 2026-09-27): `first(re, s): RegexMatch?`, `all(re, s): List<RegexMatch>`, and `RegexMatch.at(int): string?` / `start(): int` / `startOf(int): int?` — byte offsets, the unit of `String.substring` |
| `Core.Secret` | `Secret<T>` class | `Secret` | compliant as-is |
| `Core.Decimal` | `RoundingMode` enum | `Decimal` | member ⇒ `Decimal.RoundingMode` (or member-import) |
| `Core.Http` | `Request`,`Response`,`Route`,`Router`,`ParamBag`,`HeaderBag`,`AttrBag`,`FileBag`,`RequestBody`,`UploadedFile`,`MultipartPart`,`Cookie`,`SameSite` (+ `#[Route]`) | `Http` | members ⇒ `Http.X` / `#[Http.Route]` (bags: DEC-331 s2) |
| `Core.Time` | `Duration`,`Date`,`Instant`,`Zone`,`ZoneError`,`OffsetDateTime` (the last three: R2a, DEC-708, 2026-12-12) | `Time` | members ⇒ `Time.X` |
| `Core.Toml` | `Toml` class, `TomlValue` enum, `TomlError` (R9, DEC-736; `Toml.parse` and `Toml.render` BUILT 2026-12-12/13: `docs/specs/2026-12-12-toml.md`) | `Toml` | leaf==class ⇒ `Toml.parse` as-is; members ⇒ `Toml.TomlValue` / `Toml.TomlError` in a type or `catch` position (probed on the three legs 2026-12-12); a `match` arm on a variant needs the member import `import Core.Toml.TomlValue;` (`Toml.TomlValue.Table(m)` does not parse as a pattern) |
| `Core.Mutable` | `Mutable<T>` class (one public `mutable T value` field; DEC-368, BUILT 2026-12-21) | `Mutable` | leaf==class ⇒ compliant as-is; the shared box a lambda changes when a captured local, a copy, may not be written (DEC-357, `E-CAPTURE-WRITE`) |
| `Core.ErrorModule` | `RuntimeError`,`LogicError`,`MathError`,`TypeMismatchError`,`InvalidValueError`,`IoError` (DEC-421) | `ErrorModule` | members ⇒ member-import (`import Core.ErrorModule.RuntimeError;`). Named `ErrorModule`, not `Error`: `Error` is already the built-in marker interface these six implement, so that leaf would bind one name to two things |

Rules for the multi-type modules: **default = qualified by leaf** (`Http.Router`, `Time.Duration`,
`Decimal.RoundingMode`, `#[Http.Route(...)]`); **bare only via member-import**
(`import Core.Http.Router;` → bare `Router`); violations = **`E-INJECTED-TYPE-BARE`** (mirror of
`E-INJECTED-VARIANT-BARE`) with a fix-it. The preludes' own internal references are exempt (they are
the declaring block). **A program may not declare a type (class, enum, interface, trait or alias) named
like a type an imported module injects** — whether the program imports that module itself or another
`Core` module brings it in — that is `E-DUP-TYPE`, naming the module (DEC-686 (a), BUILT 2026-12-13; it
replaced the rule under which a program's own type silently took the injected one's place, so the
prelude's code ran against it). A library package's own type of that name is its own (it lives under
the package's name), and passing it where the native expects the injected type is a type error.
For the same reason a **class and an enum variant of one package may not share a name**: a bare
`new Point(…)` beside `enum Shape { Point(…) }` could build either, and a class has no qualified form, so
the declarations are refused at the variant with `E-VARIANT-AMBIGUOUS` (DEC-737 (a), reading (i), BUILT
2026-12-13). An injected enum's variant is always written qualified and never clashes with a user class;
a class imported from another package beside a local variant of its name is PENDING (DEC-740). The qualifier is **Phorj-surface only** — the transpiler erases it; PHP stays
bare (`new Router()`). This required new **qualified type resolution** `Qualifier.Type` in type
position (S1) — parser preserves the dotted `Type::Named{name:"Http.Router"}` (so `phg format`
prints the qualified form and the migration is fmt-idempotent); a dedicated collapse pass
(`src/checker/collapse_injected.rs`, modeled on `expand_aliases`) rewrites it to the bare name
after `desugar_auto_router` and before `check_resolutions`, so the checker and every backend see
bare `Router`. The injected-type registry is single-sourced in
`checker::enforce_injected::module_of`.

**3. Functions are NOT bare-importable; no associated functions.** Functions/natives stay
**module-qualified** (`String.trim(s)`) or **UFCS** (`s.trim()`, method-first per DEC-087) — always
traceable. A bare imported free call (`trim(s)`) is exactly the in-the-wind problem and is rejected
*by omission* (no function-import form exists). **No associated functions**: `MyClass.stringify(x)`
does NOT resolve a free `stringify(MyClass x)` — a class is not a free-function namespace; only
modules are. Use `x.stringify()` (UFCS) or a `static function`. `Module.fn(x)` works only because
`Module` is a module.

**UFCS reaches the CURRENT package's free functions** (DEC-527, 2026-09-14). `x.f()` resolves a user
free function `f` declared in the calling code's own package, from any of its files, under the
declaration-visibility lattice: a `private` `f` is callable method-style only from its own file
(`E-VIS-PRIVATE`). A free function of another package is not UFCS-eligible, imported or not — call it
module-qualified. Whether a member function import should make it eligible is deferred (scout L7;
KNOWN_ISSUES §ufcs-cross-package).

### Acceptance (all met at HEAD)

`import type` no longer parses (repo grep = 0 in code); bare injected member types without a
member-import → `E-INJECTED-TYPE-BARE`; `Http.Router` + `#[Http.Route]` + qualified
`new Http.Router()` resolve; member-import enables bare use; single-type modules unchanged; full
PHP-oracle gate green at each slice; migrated examples byte-identical. Minor deferred:
`instanceof`/`as` with qualified names (0 usages in the corpus).

## Import roots and PSR-4 mapping

**Status: DESIGNED, NOT IMPLEMENTED — and it PRE-DATES the unified import model: it MUST be
re-based/re-adjudicated before build (audit finding B4-5; tracked as MASTER-PLAN W2-7) or it becomes
"import redesign #5".** Breaking change to the M5 import/package model; needs a migration codemod.
Source: `2026-07-01-import-roots-psr4-design.md`.

### The two orthogonal axes (the core clarification — still valid)

- **Namespace** — the logical package name written in code and emitted as the PHP namespace
  (`App.Data` → `namespace App\Data`).
- **Root / origin** — which *directory* the files physically live in (`src/`, `bin/`, `vendor/`).

Origin is conveyed **by the namespace root + a `vendor:` marker**, not by a per-import prefix on
everything. By eye: `Core.` = stdlib · `vendor:` = dependency · everything else = first-party.

### The designed model (SUPERSEDED by DEC-282 — kept for the record)

> **DEC-282 (2026-07-17)** shipped the real model: NO manifest at all. App root = walk-up to the
> nearest `src/`-bearing directory; three ordered search roots (entry dir → `src/` → `vendor/`);
> import-driven lazy loading; folder = package. The `[packages]` map below was never built —
> `phorj.toml` is retired entirely (the developer's standing ruling: no toml anywhere, including
> the future package-manager extension, which gets a full re-adjudication).

Optional `[packages]` map in `phorj.toml` (HISTORICAL):

```toml
[packages]
App        = "src"        # App.*  ⇒ files directly under src/ (App.Data = src/Data.phg)
Console    = "bin"        # additional root
Migrations = "migrations"
```

Resolution: (1) **no entry → default convention**: source root `src/`, folder = namespace path —
zero-config projects keep working (**LOCKED** by the developer 2026-07-01: the "mandatory, no
default" alternative was rejected as too heavy for small projects); (2) an entry aliases that
directory (decoupling namespace from folder — the PSR-4 move); (3) extra entries add roots;
(4) **`vendor:` imports** (`import vendor:Acme.Strutil;`) resolve from the vendored tree, required
for deps (they're outside your control and could collide with first-party roots — the prefix both
disambiguates and signals "external" by eye). **Emitted PHP namespace is always the namespace path,
never the folder** — folder mapping is a loader concern; PHP output is folder-independent (PSR-4).
New codes: `E-PKG-ROOT-*`, `E-UNKNOWN-ROOT` (with did-you-mean), `E-VENDOR-MISSING`. `vendor:` is
the only prefix this slice; `package Main;` stays a reserved root at the project source root.

**Re-base requirement:** the design's loader/checker surfaces reference the pre-S0 import
classification (`import type`-era maps). The semantics above are namespace-root/loader-level and
largely orthogonal to the unified model, but the implementation plan and the `vendor:` parser
surface must be re-derived against the shipped S0–S2 loader before any build.

## Public-surface file-naming rule

**Status: SHIPPED (approved 2026-06-28, hard errors; `E-FILE-*` live in the loader + `phg explain`).**
Source: `2026-06-28-public-surface-file-rule-design.md`.

### Goal & rule

Make a file's name tell you its public surface **without** importing PSR-4's micro-file tax or
contradicting Phorj's Go-shaped, function-heavy, folder=path package model — "Go packages,
PSR-4-ish public-type files". A non-`main` file is exactly one of two kinds, decided by what it
exports:

- **Type module** — exactly **one** public named type; the file stem must equal that type name
  **byte-exactly, casing included** (`class Circle` ⇒ `Circle.phg`).
- **Function module** — **zero** public types, any number of public free functions; lowercase/topic
  stem.

Both kinds may contain any number of `private`/`internal` helper types and functions (single-file-
scoped, invisible across files — the ergonomic allowance). A file may NOT mix a public type with a
public free function, nor declare two public types. **A file carrying an `#[Entry]` attribute is fully exempt** (covers every single-file guide example,
loose `phg run`, `-e`/stdin). The NAME `main` grants no exemption and no entry status — only the
attribute does (DEC-415). As built, the exemption is scoped to `EntryKind.Cli`; the Web case is an
open question in the register.

| code | when |
|---|---|
| `E-FILE-NAME` | type module's stem ≠ its public type's name (incl. casing) |
| `E-FILE-MULTI-PUBLIC` | non-`main` file declares ≥2 public types |
| `E-FILE-MIXED-PUBLIC` | non-`main` file declares a public type AND a public free function |

### Why non-contradictory, and where it lives

`folder=path` (`E-PKG-PATH`) governs *packages*; this rule governs *the public surface within a
package* — orthogonal axes. The two things that made PSR-4 impossible for Phorj (free functions,
helper types) are explicitly carved out. Enforced in the **loader**, project mode only, in the same
per-file pass as `E-PKG-PATH`; front-end only — the byte-identity spine is untouched (a renamed file
produces identical output). Deferred: a per-project opt-out; applying the rule inside `package
Main`; auto-rename tooling.

---

# Part III — Type system & semantics

## Comment syntax

**Status: SHIPPED — DEC-419, ruled and built 2026-07-31.** This is the comment SSOT.

Phorj has exactly **three** comment forms and no others:

| Form | Meaning |
|---|---|
| `// …` | line comment, to end of line |
| `/* … */` | ordinary block comment — a note to the next reader, may span lines |
| `/** … */` | **DOC comment** — the documentation of the declaration that follows it |

### `#` is not a comment

A bare `# …` is a **lex error** (`unexpected character '#'`). `#` exists solely as the attribute sigil
`#[`. This is a deliberate divergence from PHP, which accepts `#` as a line comment: phorj also uses
`#[` for attributes, so accepting both would force the reader — and the lexer — to decide which kind of
`#` they are looking at from what follows it. One meaning per sigil.

### Why `/** … */` and not `///`

PHPDoc's spelling, chosen on purpose. Phorj transpiles to PHP, where `/** … */` **is** the docblock, so
the same bytes mean the same thing on both sides of that boundary, and a PHP→phorj lift can read them
back without translation. `///` was considered and rejected: it has no PHPDoc counterpart, so it would
need converting in each direction. Only one form was adopted, per the same "one mechanism beats two"
reasoning that rejected `defer` in favour of `using` (DEC-364).

### The rule, single-sourced

A `/*` comment opens a DOC comment iff the bytes are `/**` **and** the next byte is not `/`. The
exclusion keeps `/**/` an ordinary EMPTY block comment. `/***/` does count as a doc comment whose body
is `*` — a harmless corner, recorded so it is a decision rather than an accident.

That predicate lives in exactly one place, `token::opens_doc_comment`, and BOTH consumers call it: the
tokenizer to pick `CommentKind::Doc`, and the LSP to find the doc text above a declaration. Two
spellings would drift, and the drift would be invisible — highlighted as documentation by the editor
while hover showed nothing.

### What the doc form does

`phg lsp` renders a declaration's doc comment on **hover** (markdown, under the signature) and in the
**completion** detail pane (`documentation`). A plain `/* … */` above the same declaration is NOT
documentation and is not surfaced — that distinction is the entire reason the two forms differ.
Attribute lines between the doc comment and the declaration (`#[Entry(…)]`) are skipped when looking
upwards, since that is where they sit in real code.

Doc comments are **not AST nodes**: comments are a side channel keyed by span (what the formatter
consumes), and hover already holds the buffer text plus the declaration's span, so the doc is
recoverable without a field on every declaration kind and without the backends carrying data they can
never use. The byte-identity spine is untouched by construction — comments of every form are invisible
to `run`, to the VM, and to the transpiled PHP.

### Both directions across the PHP boundary (developer-ruled 2026-07-31, BUILT)

The two sub-questions raised with the original ruling were both answered **yes**, and both are built:

- **`transpile` EMITS** a doc comment as a PHP docblock (`transpile::emit_with_source`). Since `/** … */`
  IS PHPDoc, this is a re-emission rather than a translation — the star column is re-added around the
  same body. Comments produce no output, so the byte-identity spine is untouched.
- **The lifter READS** PHPDoc back into a phorj doc comment. A plain `/* … */` in the PHP source is
  deliberately NOT lifted as documentation, mirroring PHP's own convention.

Verified as a fixed point: PHP → phorj → PHP returns the same doc body at both ends
(`lifter_tests::phpdoc_round_trips_through_a_lift_and_back`). That fixed point is the payoff of choosing
PHPDoc's spelling over `///`.

**How the doc reaches each emitter, and why they differ.** Doc comments remain non-AST, so each side
uses the key it actually has: the transpiler works from the original phorj source and keys by SPAN
(`ast::item_decl_span`), while the lifter has no phorj spans at all — it works from parsed PHP and keys
by declaration NAME (`ast::item_decl_name`, `PhpProgram::docs`). Top-level names are unique, so the
name key is total.

`emit` (no source) is preserved exactly: it produces the same PHP it always did, and the doc-bearing
form is opt-in via `emit_with_source`. A test asserts the two outputs differ ONLY by the comment lines.

**Known limitation, pre-existing and unrelated:** a phorj → PHP → phorj round-trip is not generally
possible, because transpiled output contains fully-qualified names (`\ArithmeticError` from the
checked-arithmetic helpers) and the lifter's Tier-1 lexer rejects `\`. That gap predates DEC-419 and is
a lifter-tier matter, not a doc-comment one; the doc round-trip is therefore asserted in the
PHP → phorj → PHP direction, which the lifter's tier does support.

## Comprehensive statics

**Status: Areas A + B SHIPPED (inherited + overloaded statics; tests in
`src/checker/tests/static_methods.rs`); Area C (late static binding) DEFERRED as a documented
non-feature.** Research delivered 2026-06-28; the header's "awaiting scope fork" is stale — the
recommended scope was built (audit B3-13). Source: `2026-06-28-statics-research-design.md`.

### Baseline (B0, pre-research)

`ClassName.method(args)` called a `static` method, gated on a per-class **own-only**
`static_methods` set; a static call lowers to a single direct call. Three deferrals were researched:

### Area A — inherited static methods (`Child.parentStatic()`) — BUILT

PHP-faithful: statics are inherited. Design: flatten `static_methods` across ancestors exactly as
`methods` already flatten (reuse `class_supertypes`); resolution + lowering target the **declaring**
class's static function (walk `cls`→ancestors for the first owner — most-derived wins on override).
No runtime concept needed, no new `Op`/`Value`. Low cost, closes the most common gap.

**Static FIELDS follow the same rule (plan row 4c, 2026-10-26/27; DEC-574 for multiple parents).** `C.f`
names the ONE slot of the first class that declares `f` in `[C]` then its ancestors depth-first in
`extends` order (`ast::class_lookup_order`, the order the checker types it in); a redeclaring subclass
has its own slot, and a trait's static is a per-using-class copy: in the trait's own body `T.s` (a static field, a
constant or a static method) is the copy of the class the code runs for, PHP's `self::$s`, and anywhere else it is
`E-TRAIT-STATIC` (DEC-612, built 2026-12-22). Computed static initializers run once
before `main`, class by class in program order: the class's traits' statics, then its own (DEC-576). Under
`phg serve`, which runs no `main`, they run in the same order before the web entry and again before every request,
each on its fresh machine, so a request starts from freshly set statics (once per worker instead is PENDING DEC-695). An initializer
that directly reads a static set by itself or a later initializer is `E-FIELD-INIT-FORWARD-REF` (DEC-085; dependency
order instead is PENDING DEC-693). A read the check cannot see, made through a function, a method, a called closure or a
construction, of a computed static whose initializer has not run yet faults at run time on every leg: the native legs
raise `static \`A.x\` read before it is set` (naming the slot's owner, as PHP does), PHP its own uninitialized typed
static error; on the native legs it is a fault, like an index out of range, not an exception
(STATIC-INIT-INDIRECT-READ, closed 2026-12-10). Instance
field initializers run traits' first (forced: a trait initializer cannot name its user's fields), then the class's own, for
EVERY class of the chain, base-first, in the constructor prelude (after promotion, before any body; DEC-575, built in
plan row 4h, 2026-11-18). A constant value of a field without a hook applies before all of that, for the whole chain, as
a PHP property default does (DEC-834, built 2026-12-22). A constructor that forwards with `parent.constructor(…)` initializes its ancestors at the
call instead (DEC-585), when it runs: a subclass's own constructor (or a trait's) replaces it, and then its
ancestors are initialized in the prelude like any others (FORWARDER-NEVER-RUNS, 2026-12-07), and every class's initializers run at most once per construction, a diamond's shared base included (DEC-674 (a), which superseded DEC-586's once per arm; built 2026-12-19). Constructor bodies still run once per forward. The forward then
runs the target's constructor plan body by body, each as its own call, as `new` runs it: its own parameters, locals and
`return`, and `parent` inside it is that body's class's parent (PARENT-CTOR-AS-CALL, 2026-12-07). Single source:
`ast::field_initializers` / `ast::init_chain_classes`; PHP: `__phorj_init_<Class>()` per class plus the virtual
`__phorj_inits()` called from every constructor prelude. So "every class, base-first" holds only above a
forwarding constructor: an initializer that reads a field not yet set at its point in the chain (below a forward, or
under a constructor that never forwards over a promoted parent field) faults today on every leg and is ruled a check
error, `E-INIT-READ-BEFORE-SET` (DEC-587, RULED 2026-11-19, built 2026-12-08). The check covers `this.f` reads; a
read through a method (`this.getA()`) stays a runtime fault. A call on `this` and a hook are followed, and count the
`mutable` fields they assign on every path that comes back (DEC-633); an `open` or overloaded method, `parent.m()`,
`this` handed on and a lambda that captures it count every `mutable` field.

### Area B — overloaded static methods — BUILT

One selection serves every call form, free functions, methods and statics (`src/checker/calls/select.rs`,
design in `docs/specs/build/members-family.md`): the declared types of the arguments choose the overload
(DEC-824), visibility, `throws` and the result are its own, and every leg runs the **resolved** one. The byte-identity risk B0 flagged ("silently calling one
overload") is exactly what compile-time resolution removes: the chosen overload is fixed at check
time, identical on all backends. (Shipped; mixing static and instance overloads of one name is
rejected.)

**Free-function overload sets in a project (DEC-670 (a), built 2026-12-19).** The loader keys a set as
one symbol, so a project overloads as a single file does: same-named functions of one package join one
set when they share a visibility, a `private` set stays in one file, and anything else is `E-DUP-DEF`.
A `package Main` file never merges with its siblings (DEC-525), so `Main`'s sets live in the entry file.

### Area C — late static binding (`static::`, `new static()`) — DEFERRED, documented non-feature

The real fork. LSB is a genuine PHP idiom (ORMs, active-record factories) — familiarity argues for
it — but: it is subtle/surprising (`self::` vs `static::` is a classic PHP footgun); it introduces a
**runtime "called class" concept** threaded through static dispatch — the first static feature that
isn't pure compile-time resolution, against "legible, no new runtime machinery unless necessary";
and `new static()`'s type is an F-bounded-polymorphism shape Phorj doesn't have. **Ruling: defer +
reject cleanly** — the factory-returns-subclass pattern is achievable by overriding the static in
each subclass (explicit > magic). Revisit as its own milestone only if a concrete need appears.

## Several parents and traits — the `use`, `rename` and `exclude` clauses

*(DEC-780, DEC-823; built 2026-12-22.)*

A class gets a method from its parents (`extends A, B`) and its traits (`use T;`). Two of them giving the same name is
`E-MI-CONFLICT`, unless both reach one declaration, until the class says which it wants or declares its own:

- **`use P.m;`** picks `P`'s `m`. The checker types `m` as `P` declares it, and every leg runs that body.
- **`rename P.m as n;`** adds the name `n` for `P`'s `m`, as PHP's `as` does. It removes no name, so it never settles a
  conflict on `m`. `n` keeps the method's visibility and `static`; subclasses inherit it. A name the class already gets
  elsewhere cannot be `n` (`E-MI-CONFLICT`).
- **`exclude P.m;`** leaves `P`'s `m` out.

What the class writes or takes from a trait under a parent's method name needs that method to be `open` in **every** parent
that has it (`E-OVERRIDE-FINAL`, DEC-857): a call through any of them runs the class's.

`E-MI-CLAUSE` refuses a clause whose `P` is no parent or trait of the class or has no `m`, and clauses that together
leave `m` with no source at all. A type is named once in one `extends` or `implements` list
(`E-DUP-SUPERTYPE`, DEC-861). On PHP the clauses are `insteadof` and `as` for traits, and a forwarding method for a
parent class.

## Shutdown handlers — `Runtime.onShutdown`

*(DEC-204, DEC-497, DEC-850.)*

Handlers run in the order they were registered: after `main` ends, after `main` faults, and on `Runtime.exit`. One that a
handler registers runs too. A handler that faults is reported on stderr and the others still run; an exit code of 0 then
becomes 1. A signal runs no handler by itself: the program sees it at its next checkpoint (`Time.sleep` returning early,
the accept loop of `serve`). On PHP the handlers go through `register_shutdown_function`.

## Runtime-class dispatch — `with` and property hooks

*(2026-10-26, plan `docs/archive/plans/2026-10-08-audit-remediation.plan.md` row 4b; KNOWN_ISSUES VM-WITH-STATIC-CLASS.)*

A value typed as a class may hold a subclass, so the two members that depend on the class are decided by the
**runtime** class on the native legs (and in PHP, except for the ruled-but-unbuilt shapes below), never by the
static type:

- **`obj with { f = e, … }`** copies the runtime instance (a `Dog` behind an `Animal` stays a `Dog`) and evaluates the
  overrides in **source order**; then it writes each override, again in source order, through the runtime class's set
  hook when that class has one, as PHP's `clone($o, [...])` does (DEC-571, built 2026-12-07).
- **Construction writes through the set hook too** (DEC-571): each promoted constructor parameter, after every
  promotion and before the body of the constructor that promotes it (so at the call, when a subclass constructor calls
  `parent.constructor(…)` after statements of its own), and each field initializer, as PHP's promotion assignment does, so a
  subclass that re-declares a parent's promoted field with a hook sees the parent constructor's value in its setter.
- **A property hook** (`T name { get => …; set(T v) { … } }`) is looked up on the runtime class's own members and the
  traits it `use`s, then inherited from its parents like a method, **per accessor** (DEC-572, built 2026-11-17: a child
  that redeclares only `get` keeps its parent's `set`); the stored field is used when no class on the chain has the
  hook. A constant follows the same rules, and a `private(set)` field is not declared again (DEC-888). Refused at check time (DEC-852): a hooked property inherited from two parents, unless the class declares it, and a
  stored field that takes the name of an inherited hook. A read through a supertype, an untyped
  receiver (an erased generic binder, `null ?? …`) or a trait body's `this` all follow this rule. A hook-only property
  read on a class without the hook faults `no field`. Inside `name`'s own hook, `this.name` is the
  property's stored value (DEC-608), as in PHP; a function the hook calls, another object, and any other hook run the hook.
  A read before the first write faults on every leg.
- **A backed enum's `.value`** reads its backing (DEC-302) whatever the receiver's static type, including one the
  compiler cannot type (a `Result` binder, `m ?? …`), and whatever members named `value` the program's classes declare.

The VM decides at compile time only when it is exact (a class no class extends) and otherwise emits
`CloneInstance` / `GetFieldOrHook` / `SetFieldOrHook`. The hook-aware ops are emitted when some class in the program has
the hook (an exact class decides from its own hooks, constructors and `with` included), which is an implementation
detail with no observable effect.

**RULED 2026-10-26 (developer, option (a) each):** DEC-571 — a subclass's set hook runs during
parent-constructor promotion and `with`, as in PHP (plan row 4f, BUILT 2026-12-07); DEC-572 — a subclass inherits its
parent's hooks, as in PHP (row 4e, BUILT 2026-11-17); DEC-573 — a bare name never reads a field, so a name matching only a subclass's field is the top-level
function on every leg (row 4g, BUILT 2026-12-07; no leg keeps a bare-field path, and `E-BARE-FIELD` stays a lint for
the class's own fields; for a trait's users' fields, PENDING DEC-609).

## Secret type

**Status: SHIPPED (design-locked 2026-06-28, developer-resolved Fork B; `inject_secret_prelude` +
checker tests live).** Source: `2026-06-28-secret-type-design.md`.

### The resolved fork — opaque & non-printable (loud)

Not a runtime-`***`-rendering wrapper (that would need a new `Value` variant + a *silent* `***`).
Instead: a `Secret<T>` value simply **isn't a string and has no display**, so any attempt to
print/interpolate it is a clean **compile error** — the strongest, loudest guarantee, falling out of
the type system for free. Decided after an implementation discovery reopened the earlier
"displays as `***`" wording: Phorj's display path renders only primitives, so a class-typed `Secret`
is already unprintable — no `***` machinery is needed or wanted. Loud > silent; zero new
`Op`/`Value`/`Ty`.

### Model — an injected generic class

```phorj
class Secret<T> {
  constructor(private T value) {}
  function expose(): T { return this.value; }
}
```

Injected when a program imports `Core.Secret` (a program's own `Secret` beside that import is `E-DUP-TYPE`, like every injected type).
`new Secret(apiKey)` infers `Secret<string>` via the generic-class unifier. The field is `private`
⇒ `.expose()` is the only read path. Non-printable by construction: `Output.printLine(s)` / `"{s}"`
is a type error. Under the [unified import discipline](#unified-import-and-injected-type-discipline)
`Secret` is a single-type module (leaf==type) — compliant as-is.

**`W-SECRET` lint (secondary nudge):** warns when `<recv>.expose()` appears as a **direct argument
to a known sink** (`Output.printLine`/`print`, `Core.File.write`) with a `Secret<_>` receiver —
"exposing a Secret directly into a sink". Documented scope limit: the lint is *syntactic* on the
direct argument — laundering through a local is not flagged; full taint analysis is out of scope
(by-construction `Secret` dominates taint tracking, per the gap audit's rejection of
K-taint-tracking). The type-level non-printability is the real guarantee.

**Transpile (peer target):** a PHP `final class Secret` whose promoted constructor parameter is
annotated `#[\SensitiveParameter]` (value redacted in PHP stack traces — the K-secrets-type intent);
`T` erases to `mixed` via ordinary generic erasure; `final` because a secret wrapper must not be
subclassable; keyed to the injected class only.

## Nested-value index-assignment

**Status: SHIPPED (`Op::SetPath` live in `vm/exec` + `chunk::validate` + `compiler::stack_effect`).**
M-DOGFOOD follow-on, surfaced by porting `benchforge` (the Matrix benchmark). Source:
`2026-07-01-nested-value-index-assign-design.md`.

### Problem

A value-type element set previously required the container to be a **simple local**: `this.f[i]=e`,
`grid[i][j]=e`, `m[k1][k2]=e` were `E-ASSIGN-TARGET` compile errors, blocking in-place matrix/2-D
algorithms and field-held-collection mutation. (Field *paths* `a.b.c=e` and `map[k].field=e` already
worked — handle semantics.)

### Model — a place is a base + a chain of steps, made mutable root-to-leaf

An assignment target is a **place expression**: a base binding, then steps (`.field` | `[index]`),
ending in a settable step. Two invariants make this sound under Phorj's memory model:

- **Instances are shared-mutable handles** — `.field` navigation mutates the shared instance in
  place. No copy.
- **Lists/Maps are value-type (COW)** — nested value containers are made unique with `Rc::make_mut`
  **at each level, root-first**: after `make_mut` on the outer container *in its slot*, the inner
  `Rc` is uniquely held, so the inner `make_mut` is in-place too. COW preserved — a genuinely shared
  level still copies, correctly. The root must be mutated in its slot so the outer `make_mut` sees
  refcount 1, else the whole chain copies.

Supported: all forms of `base (.field | [index])* <final settable step>` at arbitrary depth (no
artificial cap beyond the recursion guard). Checker: a generalized **place walker** (types each
step, requires a `mutable` root binding, `E-ASSIGN-PATH-TYPE` for mid-path mismatches;
`E-ASSIGN-TARGET` narrowed to genuinely-illegal bases — call results, literals). Interpreter:
recursive lvalue eval descending with `make_mut`/`borrow_mut`, setting via the shared
`value::list_set`/`map_set` kernels; eval order = all index expressions left-to-right, then RHS
(matching the VM). VM: one new op **`Op::SetPath(PlaceDesc)`** (root = local slot or eval-base-off-
stack marker + ordered `Field`/`Index` steps), navigating in place, never putting a `&mut` on the
value stack; extends the three coupled matches per the Op-coupling invariant. Compound-assign on a
deep path (`grid[i][j] += 1`) rides the same walker (read-path + set-path desugar).

## Wildcard and group imports

**Status: Q-A SHIPPED 2026-07-25 (DEC-268-certified); dev-owned follow-ups P-Q-A-1..5 remain open.**
Source: `2026-07-24-wildcard-imports.md`.

**Cross-language survey (META-7).** Go has no wildcard at all (package-qualified `p.Name`); Rust has
`use p::*` but Clippy warns and `use p::{A,B}` is idiomatic; Java allows `import x.*` while style
guides forbid it; TypeScript's `import * as ns` binds a namespace object; C# and Kotlin import flat.
The consensus: **the group form is the safe idiom, flat `*` is convenient but collision-prone, and
namespace-binding is collision-free but changes call syntax.**

### The unifying principle — zero new semantics

> `import X.Y.*` ≡ writing an explicit `import X.Y.Z;` for **every member Z of `X.Y` you would be
> allowed to import individually** — same visibility rules, same collision rules.

It is **compile-time sugar expanded before any backend** (Invariant 5), so the interpreter, the VM and
the transpiled PHP never see a `*`; PHP `use` stays per-symbol and byte-identity is preserved. The
expanded set is **sorted** (Invariant 10).

### The rulings

- **Both forms.** `import X.Y.*;` and `import X.Y.{A, B};`, sharing one resolver and one expansion.
- **Collisions are an EAGER error.** If two wildcard imports bring the same name, the program does not
  compile (`E-IMPORT-AMBIGUOUS`) **whether or not the name is used** — deliberately stricter than the
  lazy use-site alternative. The escape hatches are naming the winner explicitly, or `except`.
- **What `*` binds:** every member an individual import could reach, **shallow** — public
  cross-package, and public + `internal` within the declaring package **or a descendant** package,
  since `internal` is subtree-scoped. Never `private` (file-scoped). Not sub-packages. `protected` is
  N/A, being a class-member modifier rather than a top-level visibility. *(The earlier shorthand "all
  PUBLIC + INTERNAL" was rewritten by DEC-392 because it read as a cross-package `internal` grant,
  which would have made `*` a visibility bypass **wider than a named import**.)*
- **Scope: submodules only.** Project packages, vendored packages and stdlib SUBMODULES
  (`import Core.Http.*;`) are allowed; bare-root `import Core.*;` is `E-WILDCARD-STDLIB-ROOT`, since it
  would flood the file with the entire stdlib.
- **`except { A, B }`** (the keyword is `except`, not `hiding`) removes names before expansion — the
  ergonomic escape hatch for the strict eager-collision rule. Excepting a name **not** in the resolved
  set is a hard error (`E-EXCEPT-UNKNOWN`) with a did-you-mean hint.
- **Aliasing is group-and-re-import only.** `import X.{A as B, C};` is fine; `import X.* as Y;` is
  `E-WILDCARD-ALIAS`, because a flat wildcard has no single name. Namespace-object `* as ns` is
  explicitly not this slice.
- **An empty or no-op wildcard is a HARD ERROR** (`E-WILDCARD-EMPTY`) — a `*` or `except` set binding
  zero new names fails to compile. (The developer overrode a warn-only proposal.) This is distinct
  from `E-IMPORT-GROUP-EMPTY`, which is a literal empty `{}`.
- **`E-IMPORT-UNKNOWN` lands here too.** `import Acme.Nothing;` was silently accepted while unused; an
  import naming a non-existent package or member is now a compile error at the import line whether or
  not it is used, across single, group and wildcard forms, in loose, project and vendored modes. This
  is the Go model, and it beats PHP's silent `use`.
- **`W-UNUSED-IMPORT`**, scoped to the wildcard and group forms. This is phorj's **first** unused-*
  lint. Recorded coherence note: a future `W-UNUSED-*` family should ABSORB it and extend the warning
  to single imports, so the language does not settle permanently into "warns on an unused `*` but not
  on an unused single import".
- **`phg format` sorts members alphabetically** inside both `{ … }` and `except { … }` — canonical,
  deterministic, and matching the sorted `*` expansion, so there is zero re-run churn.

**Implementation placement.** Group expansion is purely syntactic and happens in the parser; `*` needs
the target package's member set and visibility, which the loader already indexes, so `*`/`except`
expand in the loader and produce plain per-symbol imports before any backend. That was an
implementation-placement call, not a user-visible fork — the ruled semantics are unchanged.

## Visibility and access model

**Status: SHIPPED — ruled 2026-07-24, built and DEC-268-certified 2026-07-25.** Source:
`2026-07-24-visibility-model.md`. It was spawned from the wildcard-import design when the developer
spotted that the visibility matrix was incomplete and asymmetric.

### A package HIERARCHY is introduced

`Acme.App` is an **ancestor** of `Acme.App.Sub` (and of `Acme.App.Sub.Deep`) by dotted-prefix relation.
This is genuinely new machinery: before it, the loader compared packages by **exact string equality**
and had no parent/child notion at all, so a child package could not see its parent's internals. Any
subtree-visibility rule required introducing that relation first.

`internal` is REDEFINED to mean "this package **and all its descendants**" (it previously meant the
exact package). For user PROGRAMS this is **loosening only**, so it is backward-compatible; a handful
of negative conformance tests re-baseline.

### The ruled matrix

| Level | Top-level items | Class members |
|---|---|---|
| `private` | this **FILE** only — not importable elsewhere, even in the same package | this **CLASS** only |
| `protected` | — (N/A: no inheritance at top level) | this class **+ subclasses** |
| `internal` | this package **+ descendant packages** (redefined) | this package **+ descendant packages** (new) |
| `public` (default) | everywhere | everywhere |

`internal` is deliberately the **same concept and the same keyword on both axes**. `protected` stays
members-only. The member default stays `public`. Additionally, `private(set)` (DEC-241) reads at the
declared visibility but permits assignment only in the owning class, mapping to PHP 8.4's
`private(set)`.

**The C#-style combinations `protected internal` and `private protected` were REJECTED** — four clean
levels, no combinations.

### Overriding and private members

An override is never narrower than what it overrides (`E-OVERRIDE-VISIBILITY`, DEC-819), judged on the
overload that answers. A private member is invisible to subclasses (DEC-818, DEC-827): a subclass may
declare the name again, each class runs its own, and `private open` is refused (`E-PRIVATE-OPEN`).

## `#[Invoke]` and `#[ToString]`

**Status: slice 1 SHIPPED + byte-identity-green (DEC-331 D9, ruled and built 2026-07-23); slice 1b
DEFERRED and reopenable — see below.** Source: `2026-07-23-invoke-tostring.md`.

Attributes designate conventional methods — phorj's unified model, with **no magic method names**:

```phg
class Adder {
    constructor(public int bias) {}
    #[Invoke]   function add(int x): int { return x + this.bias; }
    #[Invoke]   function addPair(int x, int y): int { return x + y + this.bias; }
    #[ToString] function describe(): string { return "Adder(+{this.bias})"; }
}
// a(5) → 15 · a(1, 2) → 13 · a.add(5) → 15 (direct call ALWAYS stays legal) · "{a}" → Adder(+10)
```

### Semantics

- **`#[Invoke]`** — `x(args)` on a class instance is statically rewritten by the CHECKER to the
  matching method call. Multiple `#[Invoke]` methods with DIFFERENT signatures are all call targets
  (their method names are arbitrary); two with the SAME signature is `E-INVOKE-DUPLICATE`.
- **`#[ToString]`** — STRICT signature: zero params, returns `string`, no `throws` (`E-TOSTRING-SIGNATURE`; the `throws` refusal is DEC-702 (a)),
  exactly one per class (`E-TOSTRING-DUPLICATE`), auto-called in string context. An object WITHOUT
  one in string context is a **compile error** (`E-NO-TOSTRING`) — deliberately stricter than PHP's
  runtime warning.
- Both attributed methods **stay normally callable by name**; the attribute adds sugar only.
- Attributes are **inherited with the method**, and a subclass override keeps the role. A subclass may
  not add a second `#[ToString]` — the override IS the one.
- Legal only on instance methods — not statics, not free functions, not constructors
  (`E-ATTRIBUTE-TARGET`).
- **One stringification story:** `Conversion.toString(x)` takes what interpolation takes, by every route (the
  qualified call, a function import `toString(x)`, UFCS `x.toString()`): a primitive, a union of primitives, or a
  class with `#[ToString]` (not through UFCS); anything else is `E-NO-TOSTRING`, and `u as string` on a union needs
  every member to be a primitive (`E-CAST-TYPE`). Over-rejections PENDING DEC-698.
  `Conversion.toString(obj)` lowers to the same `#[ToString]` call, and
  string context is lowered EVERYWHERE it occurs — method, constructor and hook bodies **and field
  initializers**, on classes and traits. (The field-initializer case was a real gap caught in review
  and fixed before ship.)

**Resolution rule, recorded because it is observable:** `#[Invoke]` marks a method NAME callable, so
all overloads of a marked name participate, and the call picks the **first arity/type match in
declaration order**. That is deterministic and there is no runtime re-dispatch — the rewrite names one
concrete method, so every backend runs the checker's pick.

### The ladder check for transpile

PHP has ONE `__invoke` per class, so this needed a ruling rather than an assumption. Single
`#[Invoke]` emits a native `__invoke` (faithful, tier 1); **multi-`#[Invoke]` emits
`__invoke(...$args)` plus a `__phorj_invoke_dispatch` arity/type shim** — a `__phorj_*` helper is an
accepted tool under META-7, and the trade was surfaced and ruled rather than self-decided.
`#[ToString]` emits a native `__toString`.

### Slice 1b — DEFERRED, and what it costs today

The deferred cluster is "instance as a first-class callable VALUE": function-type assignability (a
class with exactly one matching `#[Invoke]` being assignable to `(T…) => U`, for route handlers and
callbacks), the PHP `__invoke` emit including the multi-invoke shim, and lifting PHP `__invoke` back
to `#[Invoke]`. The emit and lift halves were deferred **together, deliberately, to keep transpile and
lift symmetric**.

**The consequence, stated rather than discovered:** a phorj `#[Invoke]` class does **not** round-trip
through transpile→lift in slice 1 (`#[ToString]` does). Slice-1 direct calls transpile as ordinary
`$x->method(args)`.

**Known slice-1 limitations, all over-rejection and never unsound:** an interface- or enum-typed
receiver used as `x(args)` or in string context reports `E-NOT-CALLABLE`/`E-NO-TOSTRING` with
class-oriented wording; and a class that acquires `#[ToString]` ONLY via a `use`d trait gets no PHP
`__toString` delegate emitted, because the emitter scans the class's own members — phorj-internal
string context still works through the named-method rewrite, so only external PHP-host coercion
(`echo $obj`) is affected.

## Block-scope shadowing — the redeclaration rule

**Status: SHIPPED — DEC-339, ruled 2026-07-26, built 2026-07-29 as `E-SHADOW-LOCAL` in the checker
(`src/checker/plumbing.rs`).** Source: `2026-07-26-block-scope-shadowing.md`; original P0 evidence
`docs/research/2026-07-25-global-review/P0-block-shadow-byte-identity.md` (immutable). **This section is
the rule and carries the complete case list** — the canonical home moved here when the spec was folded.

**Why it exists.** Phorj has true lexical block scoping; PHP has function scoping only. The transpiler
emits a nested declaration as a plain `$a = …`, which clobbers the enclosing binding — so a program
correct under both Rust backends produced **different output** under the PHP leg. That is an Invariant-1
break. It escaped the gate because the differential globs `examples/**/*.phg` and **no example shadowed a
variable**: block scoping had zero spine coverage.

### The rule

> A declaration is **rejected** if its name is already bound by a **live local or parameter binding** in
> the same function — whether in the **same** scope or an **enclosing** one.
>
> - **Class fields are never local bindings**, so they never conflict.
> - **A lambda starts a new function**, so enclosing names do not reach into it.

Scopes are opened by: the function body, a bare block, an `if`/`else` body, a `while` body, a `for`
header+body, a `for…in` header+body, a `match` arm, a `catch` clause, and a binding-`if` body.

**Chosen over alpha-renaming in the transpiler** because shadowing is not one construct but **ten
declaration forms**: a renamer must be correct in every one of them forever, while the rule makes all ten
*unrepresentable* at a single chokepoint — and protects any future backend or codegen path for free.

**Enforced in the checker, not the transpiler.** That is the one pipeline every surface shares, so a
single implementation reaches `run`, `--tree-walker`, `transpile`, `build --php`, the LSP, the formatter
and the test runner. A transpiler-only guard would let `phg run` accept a program that cannot transpile —
a worse asymmetry than the bug being fixed.

The 2026-07-26 probing widened the known blast radius from the 6 shapes in the P0 report to **10**,
adding four nobody had considered: the `for…in` loop *variable*, `match` arm bindings, binding-`if`
bindings, and `catch` bindings. One shape **changes control flow**, not just printed output.

### REJECTED — 1–10 diverged (correctness), 11–14 were byte-identical (hygiene)

| # | Case | Example | Before the rule (vm/tw → php) |
|---|---|---|---|
| 1 | `if` block shadows an outer local | `int a=1; if(true){int a=2;}` | `1` → **`2`** |
| 2 | `while` body shadows an outer local | `int a=1; while(…){int a=9;}` | `1` → **`9`** |
| 3 | Nested bare blocks shadow an outer local | `int a=1; {{{int a=3;}}}` | `1` → **`3`** |
| 4 | Nested `for` reuses the counter name | `for(mutable int i…){for(mutable int i…){}}` | `6` → **`3`** — **changes iteration count** |
| 5 | `for` counter shadows an outer local | `int i=42; for(mutable int i=0;…)` | `42` → **`3`** |
| 6 | `for…in` body local shadows an outer local | `int x=7; for(int v in …){int x=v;}` | `7` → **`2`** |
| 7 | `for…in` loop **variable** shadows an outer local | `int v=77; for(int v in [1,2]){}` | `77` → **`2`** |
| 8 | `match` arm binding shadows an outer local | `float r=100.0; match(s){Circle(r)=>…}` | `100` → **`2`** |
| 9 | binding-`if` shadows an outer local | `int x=100; if(var x=j){…}` | `100` → **empty** — clobbers even when the bind **fails** |
| 10 | `catch` binding shadows an outer local | `int e=7; try{…}catch(BoomError e){…}` | `7` → **exception dump + stack trace + absolute path** |
| 11 | Same-scope redeclaration | `int a=1; int a=2;` | identical — rejected as the "meant to assign, accidentally re-declared, possibly at another type" typo class |
| 12 | Local redeclares a parameter | `function f(int a){ int a=2; }` | identical — the argument is silently discarded |
| 13 | Local redeclares a **non-promoted** ctor param | `constructor(int seed){ int seed=5; }` | identical — same as 12 |
| 14 | Local redeclares a **promoted** ctor param | `constructor(public int myVar){ int myVar=5; }` | identical — see the note below |

| 14b | A lambda body declares a name it also **captures** (a local, a loop variable, a `match` or `catch` binding) | `int x=7; var f = function(): int { int y = x; { int x=5; } return x+y; };` | `14` → **`12`**: PHP copies a captured variable into the lambda's own scope, which has one `x` (2026-12-22, DEC-855) |

### ACCEPTED — all byte-identical, all must keep working

| # | Case | Why it is safe |
|---|---|---|
| 15 | Sibling blocks reuse a name, even at different types | The first binding is dead — it can be declared after |
| 16 | Sequential `for` loops reuse the counter | Same; ubiquitous idiom |
| 17 | Sibling `match` arms reuse a binding name | Arms are siblings; never both live |
| 18 | Sibling binding-`if`s reuse a name | Same |
| 19 | Lambda param shadows an outer local (expr body) | Emits PHP `fn($x) => …`; arrow-fn params shadow correctly and auto-capture excludes params |
| 20 | Lambda param shadows an outer local (block body) | The capture list is `free_vars` **minus params** |
| 20b | A lambda body declares a name of an outer local it does **not** read | Nothing is captured under that name, so the lambda's PHP scope holds only its own |
| 21 | Nested lambda params shadow each other | A new function boundary each time |
| 22 | Method local named like a class field | `this.n` is **mandatory** (Invariant 12) — the field is not a local binding, so nothing is shadowed |
| 23 | Loop body re-declares per iteration | Safe **because** `int a;` (uninitialized) is a parse error — a declaration always initializes, so a stale PHP `$a` is never readable |

**Row 14 vs row 22 — why they differ.** A promoted ctor param is *also* a live parameter, bare-readable
in the constructor body, so inside the constructor there IS a live binding of that name and a local
redeclares it (row 12). In a *method*, the field name is not a local binding at all — nothing is
shadowed, and rejecting it would poison every field name inside every method for zero correctness gain.
The dividing line is the rule's own words: *is there a live local binding with that name?* Two
alternatives were rejected and are recorded so they are not re-litigated — carving promoted params out
of the rule (byte-identical and free, but the rule gains an exception), and making promoted params
field-only inside the body (keeps the rule exception-free, but breaks a form that works today and that
every peer language allows).

**Row 23's dependency is load-bearing.** If uninitialized declarations (`int a;`) were ever admitted,
loop-body declarations would stop being safe and would need their own rule. Any future proposal to allow
them must revisit this section.

## Mechanical exhaustiveness for `Expr`/`Stmt`/`Pattern`

**Status: core SHIPPED (DEC-356, ruled 2026-07-26, built 2026-07-30). The remainder recorded below as
owed was closed in later slices, the last six files by CD-32 on 2026-10-08, as far as the 2026-10-07 audit's
census (a heuristic scan read by hand, lens 5) can show; see "Status 2026-10-08".** Source: `2026-07-26-ast-exhaustiveness.md`; original
analysis `docs/research/2026-07-25-completeness-register.md` §6.4.

**The class, not the instances.** Every P0/P1 in the 2026-07-25 agenda shipped because *a match arm
silently passed something through*. **A named catch-all (`other => other`, `leaf => leaf`) is worse
than `_`**: it compiles cleanly, reads as deliberate, and greps as a *handled* case. One checker file
literally declared the invariant it then broke — `desugar_db.rs` documented "keep the rewriter TOTAL …
a new expression-bearing AST node → add its arm here" and closed with `other => other`.

### The ruling

> Fix the known catch-all sites **AND** land the gate that keeps them fixed, as ONE slice.

D, C and B were presented as ranked alternatives; they are not alternatives. **D alone decays** —
nothing prevents catch-all #19. **C alone ships a gate over known-broken sites**, so it passes while
the bugs remain. **B (a single shared total visitor) becomes safe only after D**, because only once
every site has explicit arms does the compiler *enumerate* the blast radius a shared visitor must
preserve. B is a separately-ruled follow-up, recorded as QUEUED rather than dropped.

- **D — the fix.** Explicit arms in place of the catch-alls. At `walk.rs`'s `collect_pattern_bindings`,
  explicit **named no-op** arms, NOT `unreachable!()`: the pattern forms that bind nothing (wildcard,
  literal, …) are perfectly *reachable*, they simply contribute no bindings, so `unreachable!()` would
  be factually wrong and would put a panic on a checker path.
- **C — the gate.** A never-constructed probe variant behind `#[cfg(test)]` whose addition must break
  the build in every rewriter that should care. Honest limitation, stated at ruling time: a match that
  still carries a catch-all keeps compiling, so C enforces "a new variant is considered" only in
  matches D has already made total — which is exactly why they ship together.
- **Invariant 3 was widened in the same change** to name `Expr`/`Stmt`/`Pattern` alongside `Op`, in
  both `CLAUDE.md` and `docs/INVARIANTS.md` — written down rather than remembered.

### What the ruling under-rated

It called the class *structural*. It was in fact hiding **a compiler panic on valid user code**:
`var (a, b) = (html"<p>{n}</p>", 1);` reached `unreachable!("html literal not resolved before
compilation")`, because `rewrite_html`'s catch-all swallowed `Expr::Tuple` while `erase_tuples` runs
after it.

### The prediction came true before the fix shipped

"D alone decays" was measured, not theorised: named catch-alls in `src/checker/` went from **17 at
ruling time (2026-07-26) to 26 four days later (2026-07-30)** — five new ones arrived during the
interval, and four `Ty` sites the original count never listed at all.

### What is NOT done — carried OWED, deliberately a slice of its own

`walk.rs`'s `collect_pattern_bindings` is fixed as ruled. **The 26 rewriter sites are not.** The reason
is measured rather than assumed: the pass order runs `erase_tuples` AFTER `resolve_html`,
`erase_generics`, `rewrite_ufcs`, `desugar_db`, `desugar_di`, `desugar_router` and
`resolve_variant_imports`, so `Expr::Tuple` is live at all seven and their catch-alls really do swallow
it; statically each also misses `NamedArg`, and most miss `NewColl` / `Pipe` / `Inject` /
`TaggedTemplate`.

**But a static miss is not automatically a live bug, and the first probe proved it** — a generic call
inside a tuple works on both backends despite `erase_generics` statically missing `Tuple`. So each cell
needs its own reproduction before a fix is written (Rule 14), and that per-cell probing plus a
differential case per real find is what makes the remainder a slice rather than a mechanical sweep.

**Status 2026-10-08 (CD-32).** The sweep this section owed has been done in pieces: the DEC-356 build,
CD-31's item walks, K8's loader, the pipe walk (2026-09-04), and CD-32's last six files (`rewrite_new`,
the field-init forward-ref walk, `qualify_variants`, the `phg rewrite-new` tool, and the statement
predicates in `totality`/`common_flow`). CD-32 found two live defects that a probe confirmed:
`(new Box(4), 2)` panicked all three backends, and `E-FIELD-INIT-FORWARD-REF` was bypassed through
`new`/named arguments/tuples. `no_fixed_rewriter_regrows_a_catch_all` now lists 24 files. Still open,
by design or by ruling: classifier fallbacks that give the safe answer (`expr_is_never` keeps two,
each under a `// catch-all exempt (CD-32): …` comment; `transpile/kinds.rs` degrades to its runtime
helper; `compiler/cty.rs` was listed here too until the panel showed its error arm split the VM from
the tree-walker on `(null ?? 4) + 1`, so it now names every variant and types `a ?? b` by a SCALAR `b`
(`int`/`float`/`decimal`/`string`) when `a` says nothing — never a class `b`, which may subclass `a`'s
runtime class (panel round 2)), the shared total visitor B
(QUEUED), and two limits of the ratchet: it sees only the inert forms (`_ => {}`, `_ => false|true`,
`other => other`), and a NEW walking file is ratcheted only once someone adds it to the list.

**Technique for that fix when it happens:** an `e @ (Expr::A(..) | Expr::B(..) | …) => e` or-pattern arm
gives full compiler enforcement — a new variant not in the list is a non-exhaustive-match error — at
~10 lines per site instead of 37, which is what keeps the fix compatible with Invariant 13's caps.

## Ordering, `<=>`, and named-field tuples

> **Status: QUEUED, 2026-09-07 — DEC-505 (`<=>` + ordering) and DEC-504 (named-field tuples).**
> Ruled by the developer while scoping the scout forcing-function campaign
> (`docs/archive/plans/2026-09-07-scout-forcing-function.plan.md`, DEC-508). Recorded here so the surface is
> settled before the slices start; neither is built yet, and this section says so rather than
> reading as shipped.

### Two things a comparator needs, and phorj has neither

Measured on `target/release/phg` at `6c49816d`, 2026-09-07:

```
1 <=> 2          → parse error: expected an expression, found `>`
(1,2) < (1,3)    → type error: comparison requires matching int or float operands,
                   found `(int, int)` and `(int, int)`
```

So the ordinary sort-comparator idiom cannot be written. PHP writes it in one line —
`[$a->tier, $a->position] <=> [$b->tier, $b->position]` — and a phorj program has no equivalent for
either half.

### DEC-505 — `<=>` and lexicographic tuple ordering

- `a <=> b` yields `int`, one of `-1` / `0` / `1`, for two operands of a single comparable type.
- **TUPLES** compare **lexicographically, element-wise**, so `(1, 2) < (1, 3)`, and `<=>` works over
  them. **LISTS DO NOT COMPARE AT ALL** — see DEC-512 immediately below, which amends this bullet.
- The transpile leg emits **PHP's own `<=>`**, not a `__phorj_*` helper, so the leg stays
  byte-identical by using the operator PHP already has (Invariant 16's "byte-identity is a tool"
  does not need spending here). This is *sound only because the operands are tuples* — see DEC-512.

### DEC-512 — ordering is a TUPLE capability; `List<T>` is not orderable (amends DEC-505)

DEC-505 ruled two things that cannot both hold for lists: *lexicographic element-wise* ordering, and
a transpile leg that emits PHP's own `<=>`. **PHP's array `<=>` is COUNT-FIRST, then element-wise**
[Verified 2026-09-08 on `php-8.5.9`, the gate oracle]:

```
[2]     <=> [1,1]     PHP: -1    lexicographic: +1
[1,2,0] <=> [1,3]     PHP: +1    lexicographic: -1
[9]     <=> [1,1,1]   PHP: -1    lexicographic: +1
```

For **tuples** the conflict does not arise: a tuple's arity is static, so both operands always have
the same length and count-first and lexicographic **provably coincide**. The divergence is confined
entirely to `List<T>` of unequal length.

**RULED (developer, 2026-09-08): tuples order, lists do not.**

- `(1, 2) <=> (1, 3)` → `-1`. Ordering and `<=>` are available on tuples of equal arity whose
  **element leaves are `int`, `float`, `decimal` or a type parameter bounded `Ordered`, recursively** — a
  tuple of tuples of those orders, and nothing else does. Over `int` and `float` the operators transpile
  to PHP's own `<=>` with **no divergence on any input**; the other two go through `__phorj_ordered`.
- **`decimal` orders like the rest** (DEC-811 (a), 2026-12-21): `10d <=> 3.5d` and `(1, 3.5d) < (1, 10d)`
  compare exactly on every leg. PHP carries a decimal as a numeric *string* and would compare it as a
  float, so the PHP leg takes `bccomp` there, as `d1 < d2` does (DEC-631). Both sides are decimals: a
  `decimal`/`int` pair stays with `< > <= >=`.
- `xs <=> ys` and `xs < ys` on `List<T>` are a **checker error naming this ruling**. A list has no
  static arity, so no ordering can be both lexicographic and byte-identical to PHP's operator.
- Four diagnostic codes carry the refusals, each with a `phg explain` entry: `E-ORDER-LIST`,
  `E-ORDER-OPERANDS`, `E-ORDER-TUPLE-SHAPE`, `E-SPACESHIP-OPERANDS`. One leaf
  predicate (`Checker::unorderable_leaf`) serves both `<=>` and tuple `< > <= >=`, so
  the two admit exactly the same operands and cannot drift apart.
- `phg lift` maps a positional array literal in an ordering-operand position to a **tuple**
  (`[a, b] <=> [c, d]` → `(a, b) <=> (c, d)`). A literal's arity is syntactically present, so this
  reads no intent and does not violate DEC-166. This is what makes **the comparator on scout's
  `Rent/Core/Classification.php:48`** liftable — the operator on that line, not the file: `usort`
  itself had no lift mapping, so the enclosing call still refused. That closed with scout row 5f
  (2026-09-13): the statement `usort($xs, $cmp);` lifts to `xs = xs.sortWith(cmp);`.

REJECTED: **count-first everywhere** (byte-identical and nothing refused, but phorj would inherit
PHP's rule that a shorter list is smaller regardless of contents — `[9] < [1,1,1]` — and DEC-505's
ruled wording would have to be amended to match PHP rather than the other way round);
**lexicographic everywhere with a `__phorj_cmp` helper on the PHP leg for lists** (keeps the ruled
semantics and refuses nothing, but spends Invariant 16's helper budget on a case scout does not
exercise, and the transpiled PHP stops showing an operator PHP already has).

**NaN, pinned with it** [Verified same run]: PHP yields `1` for `NAN <=> 1.0`, `1.0 <=> NAN` **and**
`NAN <=> NAN` — its `(a==b) ? 0 : (a<b ? -1 : 1)` shape, where every NaN comparison is false.
`compare_ord` returns `Ok(None)` for NaN, so the `None → 1` projection must be written identically at
all three call sites (`interpreter/kernels.rs`, `vm/mod.rs`, `jit/boxed.rs`) or the legs split.
- `compare_ord` already lives in `src/value/` and is the single-sourced kernel (Invariant 4). This
  slice is surface plus tuple ordering; it introduces no second comparison implementation.

**The obligation the build must discharge:** `List.sort` must be **stable**. PHP 8's `usort` is
stable, and a tie on the leading tuple element is exactly where a differential against PHP would
break silently rather than loudly.

**BUILT `eba09d4e`** (2026-09-08, scout-forcing-function L2). `List.sortWith` stability is pinned by
`spaceship_tuple_comparator_sort_byte_identical` in `tests/differential.rs`, which sorts a tied
leading element and compares the full ordering across all three legs — nothing pinned it before.

### DEC-504 — named-field tuples, structural

**Status: SHIPPED — ruled 2026-09-07 (build shape 2026-09-08), built 2026-09-08.**

```phorj
(tenure: Tenure, source: string, bp: int) t = classify(text);
Tenure which = t.tenure;
```

**Field ORDER is part of the type.** `(a: int, b: string)` and `(b: string, a: int)` are different
types and neither is assignable to the other, because erasure is positional: a field's index IS its
written position. A named tuple is likewise not assignable to the positional `(int, string)`. Making
order insignificant would mean canonicalizing at erasure, divorcing the order fields are EVALUATED in
from the order they are stored in — a byte-identity surface.

**Everything else is the positional tuple's behaviour, unchanged.** The labels are a front-end fact:
`t.bp` resolves to a POSITION during checking and is rewritten to `t[<i>]` before erasure, so the
interpreter, VM, JIT and transpiler never learn the fields had names. The PHP leg is positional —
`(bp: 3, source: "x")` transpiles to `[3, 'x']` — which is the Invariant-16 trade the developer ruled
explicitly: transpiled PHP loses the field names, and a PHP→phorj→PHP round-trip of a keyed shape
returns a positional array. Destructuring (`var (a, b) = t`) binds by POSITION and ignores the names.
Ordering (`<=>`, `< > <= >=`) extends to named tuples, sound precisely because order is significant
and erasure positional, so DEC-512's static-arity argument carries unchanged.

**Refused by name**, each because it would otherwise do something quieter and worse:

| Written | Code | Why |
|---|---|---|
| `(a: 1, 2)` | *(parse error, no code)* | a tuple names all of its fields or none — caught in the parser, so it never reaches the checker |
| `(a: 1, a: 2)` | `E-TUPLE-DUP-FIELD` | a duplicate makes `t.a` ambiguous; picking a winner would be a silent semantic choice |
| `t.nope` | `E-TUPLE-UNKNOWN-FIELD` | the field set is part of the type, so a typo is a compile error, not a runtime miss |
| `(int, string)` `.bp` | `E-TUPLE-POSITIONAL-FIELD` | a positional tuple has positions, not names — a different mistake from a typo |
| `this.t.bp = v`, `f().bp = v` | `E-ASSIGN-TARGET` | since DEC-536 (2026-09-25) `t.bp = v` and `+=` ARE allowed through a `mutable` local place — see below; a class-field or call base is not a place yet |
| `t?.bp` | `E-TUPLE-SAFE-FIELD` | a field read erases to an `Index`, which carries no null short-circuit — `?.` would type as `int?` while faulting at runtime. Narrow first, then read with `.` |

**Field assignment (DEC-536, 2026-09-25; scout row 5s).** A named tuple's field is assignable through a
`mutable` place — a local, then any chain of `[i]` and named-tuple `.f` steps: `t.bp = 4`, `t.bp += 1`,
`kept[0].tags = List.append(kept[0].tags, "x")`, `t.inner.x = 5`, `t.tags[0] = "z"`. It rebinds that
tuple with the field replaced — Swift struct semantics: the tuple is a value, so a copy taken before the
write keeps its old field, and nothing aliases. Mechanically it is DEC-504's own rewrite applied to the
TARGET: the checker records each `.f` step's position, so every backend receives the positional chain
`kept[0][1] = …` it already supports, and the PHP leg is `$kept[0][1] = …` (positional per DEC-504 — the
19:02 ruling text said `['tags']`, which was wrong). A place that starts at a class field or a call
(`this.t.bp`, `b.row.id`, `f().bp`) is still `E-ASSIGN-TARGET` — the same boundary as `this.xs[0] = …`;
copy into a `mutable` local, assign, store back.

**Lift.** A keyed `array{…}` shape lifts to the named tuple its own keys describe, and a `$row['bp']`
read against such a parameter lifts to `row.bp` — without that second half a lifted body would not
check against its own lifted signature. The names come from the docblock and are never invented
(DEC-166): a half-keyed shape, a key that is not a legal phorj field name (`'total-cost'`), and a
duplicate key are each refused rather than half-named, mangled or collapsed.

A **structural** type: two named-field tuples with the same field names and types are the same type,
wherever they are written. This is the phorj form of PHP's keyed docblock shape
`array{tenure: Tenure, source: string, bp: int}`, and it exists so `phg lift` can map such a shape
**1:1 with no invented name** — DEC-166 forbids the lifter from guessing, and synthesising a class
per distinct shape is guessing about naming and about identity both.

Positional shapes (`array{int, string}`, `array{0: float, 1: float}`) already have a phorj form: the
existing tuple, shipped as DEC-288. Nothing new is needed for those.

**Structural, not nominal.** PHP's `value class` RFC (recorded in the readiness plan §5 ecosystem
scan) is nominal, and is a different feature; adopting it would not close this gap. No prior phorj
ruling collides — a search of this document for `named tuple`, `value class` and `record` returned
nothing before this section was written.

## `using` — the scope guard

**Status: SHIPPED — DEC-364 / DEC-203, ruled 2026-07-30, built 2026-07-31.** Source:
`2026-07-30-using-scope-guard.md`.

`using (T h = expr) { … }` closes `h` at **every** exit path from the block — normal fall-through,
`return`, `break`/`continue` out of the block, a throw, and a fault (a division by zero, an index out of
bounds; DEC-762, every leg since 2026-12-21: the fault stays uncatchable and goes on after the cleanup). `Runtime.exit` (and `Debug.dd`, which calls it) is not
an exit from the block: it ends the program at once and runs no pending `close()` or `finally`, as PHP's `exit()`
does (DEC-238; every leg since 2026-12-20, EXIT-RUNS-FINALLY). It was deliberately built BEFORE
`FileSystem.lines` (DEC-347) and `withLock` (DEC-348) so those landed on a real release guarantee
instead of the hand-rolled `try`/`finally` every open slice was using.

**`defer` stays rejected**, and its reason was re-examined rather than inherited: DEC-371 struck the
"no PHP analog" argument as illegitimate, so the rejection now rests only on its real merits — LIFO
ordering plus capture timing is a genuine footgun, and `using` covers the same need with block-scoped
clarity. One mechanism beats two. This is therefore the WHOLE scope-guard surface; there is no second
slice waiting behind it.

```phorj
using (Connection db = new Connection(":memory:")) {
    db.exec("INSERT INTO t VALUES (1)");
}   // db.close() has run — normal path, `return`, and throw alike
```

### The rules

- **The type is mandatory** and must implement `Closable` from `Core.ClosableModule` (the `Module`
  suffix is DEC-278's namesake rule: a module whose leaf equals its one bound type). Rejecting anything
  else **at compile time** is what makes the synthesized `close()` total — there is no runtime "does it
  have a close()?" probe.
- **The binding is block-scoped**, so it cannot outlive its own release.
- **`using` is CONTEXTUAL, not reserved** (DEC-364.1). It is significant only immediately before `(`,
  and reserves nothing — reserving would break any identifier spelled `using`, and DEC-344 was
  simultaneously *de*-reserving `main`, so a new reserved word cut against the direction of travel. The
  lexer gains no keyword; the parser decides at statement position with one lookahead. Both
  `int using = 1;` and `using (Connection db = open()) { }` must parse, and `using(1);` must stay a
  CALL — the gate checks the header's `Type name =` shape, not merely the `(`, so a function named
  `using` keeps working.

### Why it needs no new `Op` and no new `Value`

It lowers to the shape a hand-written guard already has — `try { … } finally { h.close(); }` — so all
three backends reuse `Stmt::Try`'s machinery and the PHP leg is a literal `try`/`finally`. Invariant 1
stays cheap because there is no new failure ORDERING to reconcile: the ordering is `Try`'s, which is
already differentialled.

### The blast radius is the receipt for DEC-356

Adding the variant and letting `rustc` enumerate gave **34** sites [Verified 2026-07-31: `cargo check
--all-targets --all-features` reported `E0004` at 34 distinct locations; the prior estimate of 35 was
one high] — four `ast/walk.rs` arms, fifteen checker rewriters, the two `checker/stmt/core.rs` sites
doing the real work, the compiler lowering, three formatter printers, and the two `rewrite_new` sites.

That count is the point. **Before DEC-356 landed, most of those checker walks carried `leaf => leaf`,
so `Stmt::Using` would have compiled fine and been SILENTLY PASSED THROUGH** — generics erasure, DI
desugaring, html resolution and UFCS would each have skipped the inside of a `using` block, and nothing
would have failed until a user hit it. The compile errors are the feature working as designed, which is
exactly the argument for Invariant 3's no-catch-all rule.

### One obligation the interface does not cover, found while building

Interface conformance compared parameters and the return type but **not** `throws`, so an implementor
could declare `function close(): void throws IoError`. Since DEC-774 (2026-12-21) an interface method
may declare `throws`, a call through the interface must handle it, and an implementation that throws
more than its interface is refused (`E-OVERRIDE-SIG`), so `Closable.close` (which declares none) can no
longer be widened; `E-USING-CLOSE-THROWS` stays as the check for the synthesized call, though no
program that passes the interface checks reaches it any more: an interface extending `Closable` may not add a `throws`
either. That call is synthesized into a `finally`,
so without a check a *checked* fault would escape a function that neither catches nor declares it.
`E-USING-CLOSE-THROWS` applies the rule DEC-257 already ruled for a throwing iterator's `foreach`:
caught by an enclosing `try`, or declared by the enclosing function.

### LIFT is deferred, with its reason

Raising a PHP `try`/`finally`-with-one-`close()` back to `using` is blocked on the whole exception
family entering the lift subset: the lift parser rejects `try` and the lift printer lists it as outside
its subset. This is a **lifter-wide gap, not a `using` gap**, and it is recorded in the register and
`KNOWN_ISSUES.md` rather than left as a silent Invariant-17 miss.

---

# Part IV — Standard library & policy

## Standard library charter

**Status: ADOPTED 2026-06-29 — the governing policy for every `Core.*` module.** Descriptive of the
conventions already practised and prescriptive for everything added next. When a new native
disagrees with the charter, change the native — or amend the charter in the same change with a
rationale. Source: `2026-06-29-m4-stdlib-charter.md`. (The charter's module list used pre-overhaul
names; canonical names are post-[naming-overhaul](#naming-overhaul): `Output`, `String`,
`Conversion`, `Validation`, `Cryptography`, `Reflection`, etc. The tree now has 26 native module
files.)

Five axes govern every stdlib addition:

### 1. Naming

Modules are `Core.<Pascal>` — reserved `Core` root + jargon-free, domain-obvious PascalCase leaf
(`Output` not `Io`, `File` not `Fs`). Functions are `camelCase`; predicates start
`is`/`has`/`starts`/`ends`/`contains` and return `bool` — never `0`/`1` or `int?`. A name must not
collide with a PHP-reserved symbol after erasure. No abbreviations that aren't already idiomatic;
match the sibling module — consistency beats individual preference. (See the
[naming overhaul](#naming-overhaul) for the binding no-abbreviation policy.)

### 2. Argument order — subject-first

Every native takes its **subject first**, then operands, then options; the **closure/callback goes
last** (longest, most-likely-multiline argument):

```
String.split(s, sep)          List.map(xs, f)             Map.getOrDefault(m, key, default)
String.replace(s, from, to)   List.reduce(xs, init, f)    Decimal.divide(a, b, scale, mode)
```

This is the order UFCS method sugar (`s.split(sep)`) desugars to, and it reads left-to-right. Native
calls take POSITIONAL arguments only (named arguments — DEC-297 — are a language feature of
user-declared functions and constructors); order the most-likely-omitted argument last.

### 3. Optional vs fault — the recoverability rule

The single most important stdlib decision:

- **Return `T?` when absence is an ordinary, expected outcome** the caller routinely handles:
  `List.first(xs) -> T?`, `Map.get(m,k) -> V?`, `String.parseInt(s) -> int?`,
  `File.read(p)`. The default for any parse/lookup/IO that can fail on normal input; composes with
  `??`/`?.`/if-let/`match`.
- **Return `Result<T, E>` when `null` would hide the reason, or is itself a value**: `Json.parse(s)`,
  `Json.parseLines(s)` and a request's `body.json()` give `Result<…, JsonError>` (DEC-503); the error
  carries the byte `offset`, the `reason` and a `message` with both.
  `Json.decode<T>(s)` gives `Result<T, JsonError>` too (DEC-760, DEC-769): the reader of `T`, and the writer
  behind `Json.encode(value): string`, are generated at compile time from the constructor's public parameters,
  whose names are the keys. Lenient on shape, strict on type: an unknown key is ignored, an absent one takes the
  default, else `null` when nullable, else it is an error; a wrong type is an error naming its place
  (`owner.id: expected int, found string`, `offset` null). A type with no settled JSON form (`decimal`, `bytes`, a
  library type, a union, a generic class, an enum with values or payloads) is `E-JSON-TYPE` at check time.
- **Fault when the precondition is a programmer error**: index OOB, `m[k]` on a required key,
  division by zero, overflow, a negative scale. A fault aborts with a stack trace — a *bug*, not a
  condition.
- **Two surfaces for the same data are allowed and encouraged** when both modes are legitimate:
  `m[k]` (faults — "I know it's there") AND `Map.get` (`null` — "it might not be").
- **`throws E` is the third tier** — a recoverable error carrying *information* (not just absence),
  enforced up the call chain. Never where `T?` suffices.
- A fault message is a **compile-time string literal, byte-identical across both backends**
  (compared by `FaultKind` in the differential harness); the transpiled PHP throws a matching body.

### 4. Determinism tiers — what may enter `differential.rs`

The byte-identical `interpreter ≡ VM ≡ real PHP` spine is sacred.

- **Tier 1 — pure & deterministic**: byte-identity-gated; MUST ship a runnable guide example.
- **Tier 2 — deterministic but representation-sensitive** (float printing: irrationals, `NaN`/`inf`,
  `1e20`): the `interpreter ≡ VM` spine is always identical (both Rust); only PHP's native formatter can
  differ. Never printed raw in an example — exercise through a predicate or formatter; documented in
  `KNOWN_ISSUES.md`.
- **Tier 3 — impure/non-deterministic** (clock, external-state FS, network, randomness, env,
  process): **quarantined** — excluded from `differential.rs` (`uses_impure_native`), validated by
  dedicated tests with seeded/injected/fixture inputs. Network was forbidden until M6 — the
  determinism, not the dependency, is the gate.

### 5. Native (Rust) vs injected `.phg` prelude

- **Native** (`src/native/<module>.rs`) when the operation needs Rust primitives or must be a single
  typed op. A native single-sources checker signature + `eval` (`Pure`/`HigherOrder`/`Reflective`) +
  `php` mapping in one `NativeFn`.
- **Injected `.phg` prelude** (`cli::inject_*_prelude`, gated on the import) when best expressed in
  Phorj itself — a type with methods (`Json`, `RoundingMode`, `Time`'s `Instant`/`Duration`) — riding
  the existing backends with no new plumbing, itself byte-identity-gated. (Injected types now carry
  the [import discipline](#unified-import-and-injected-type-discipline). The audit flagged the
  injected-prelude *mechanism* as a watch item (B2-2): the per-type special-case rules exist only
  because stdlib types inject as AST preludes instead of resolving through the loader — a unification
  decision is recommended before the W3/W4 waves.)
- **Higher-order natives** run closures via the backend-supplied `ClosureInvoker` (re-entrant VM
  `run_until`) — results AND faults byte-identical by construction. No new `Op`.
- **The PHP mapping uses only `php -n`-available core** (PCRE, not mbstring — see
  [PHP extension tiers](#php-extension-tiers)); documented exception: `decimal` (BCMath, loaded
  explicitly).
- **Erasure-safety**: a native's `Ty::Param` is registry-only; the compiler types native calls by
  shape and the transpiler emits via the `php` closure, so no type variable reaches a backend.

### 6. Every native ships complete (developer rule)

A Tier-1/2 native lands in the **same change** as: a runnable `examples/guide/<topic>.phg` line
(auto-gated by the differential glob), an `examples/README.md` coverage-matrix entry, unit tests,
and any Tier-2 `KNOWN_ISSUES` note. Tier-3 ships its dedicated non-differential test instead.

**Quick decision tree for a new stdlib function:** name it camelCase (predicate → `is…` → `bool`);
subject first, closure last; fails on normal input → `T?`, programmer bug → fault, information to
enforce → `throws E`; pure → Tier 1 + example, representation-sensitive → Tier 2 never printed raw,
impure → Tier 3 quarantine; Rust primitives → native, Phorj-expressible → prelude, takes a closure →
higher-order; ship example + README + tests same change.

## Typed auto-escaping HTML

**Status: SHIPPED IN FULL — Waves 1 (escape kernel), 2 (builders), 3 (`html"…"` sugar) + the named
per-tag helper set. Names below are post-overhaul canonical (`element`/`voidElement`/`attribute`/
`booleanAttribute`; the original spec used `el`/`voidEl`/`attr`/`boolAttr`, renamed 2026-06-30).**
Source: `2026-06-19-core-html-design.md`. Trigger: *"in a `.phg` file, if I want to write HTML, how
do I do it, like in PHP?"* — locked answer: all three layers together.

### Problem & thesis

PHP's headline feature — a `.php` file IS an HTML template — is also its most infamous footgun:
`echo "<h1>$name</h1>"` with untrusted `$name` is stored XSS, and escaping is opt-in, so the
*unsafe* path is the *short* path. Phorj's contract (TypeScript:JavaScript) fixes the footgun at the
type level: the answer to "how do I write HTML" is **a distinct type `Html` that you cannot produce
from untrusted text except through an escaping boundary**. The unsafe path stops compiling.

### The kernel — `Html` as an erased newtype

`Html` is a distinct checker type (`Ty::Html`) that **erases to PHP `string`** — structurally like
`bytes`. No new AST variant, no new `Value`, **zero new `Op`**, zero VM/interpreter divergence: the
safety lives entirely in the type, erased before the backends run. One rule the checker enforces:

> **`string` is not assignable to `Html`, and `Html` is not assignable to `string`.** The only
> bridges are the named natives.

| Native | Signature | Meaning | PHP emission (tier-1) |
|---|---|---|---|
| `Html.text` | `(string) => Html` | Lift untrusted text in, **auto-escaped** — the safe boundary | `htmlspecialchars($a, ENT_QUOTES, 'UTF-8')` |
| `Html.raw` | `(string) => Html` | **Audited trust opt-out** — greppable | identity |
| `Html.render` | `(Html) => string` | Exit boundary | identity |
| `Html.concat` | `(List<Html>) => Html` | Join fragments | `implode('', $a)` |

### The escaping table — THE byte-identity invariant

`Html.text`'s Rust `eval` and its PHP emission **must produce byte-identical output** — the single
highest-risk point of the feature. Pinned exactly: PHP side always emits
`htmlspecialchars($s, ENT_QUOTES, 'UTF-8')` (flags pinned — PHP's defaults have changed across
versions; pinning is version-stable and `php -n`-safe). Rust side replicates that exact
five-character table, **`&` first** (else its own insertions double-escape):
`&`→`&amp;` · `<`→`&lt;` · `>`→`&gt;` · `"`→`&quot;` · `'`→`&#039;`. Phorj strings are valid UTF-8,
so `htmlspecialchars`' invalid-byte handling never triggers. A unit test pins the Rust table against
`php -n` over an adversarial fixture.

### Builders

`Html.element(tag, attrs, children)` + `Html.voidElement(tag, attrs)` cover all of HTML;
`Html.attribute(name, value)` / `Html.booleanAttribute(name)` produce `Attr` — a **second erased
newtype**, so attribute values are also auto-escaped and a raw string cannot be smuggled into
attribute position. Tags/names are author-supplied literals (trusted); only values and children
carry untrusted data, and both have boundaries. A curated named per-tag set (`div p span a h1…` +
void `br img input hr`) ships as native registry entries (one-line macro to extend) — NOT a
`.phg`-stdlib bootstrap, staying consistent with the rest of `Core.*`.

### Sugar — `html"…"` (the "like PHP" layer)

A prefixed string literal, lexed like `b"…"`, **desugared in the parser** into kernel calls — after
desugaring the AST contains only `Html.raw`/`Html.text`/`Html.concat`, so all backends and the
byte-identity gate see ordinary native calls. Literal chunks → `Html.raw` (author markup is trusted
by definition); each hole `{e}` resolves **by type** in the checker: `Html` → embedded; `string` →
`Html.text(e)` (escaped — the safe default); `int`/`float`/`bool` → escaped via to-string; anything
else → compile error `E-HTML-HOLE`. **The crucial safety point: the default hole behavior is
escape** — injecting trusted markup requires visibly writing `{Html.raw(x)}`. Unsafe is long, safe
is short — the inverse of PHP. Multi-line came free (ordinary `"…"` already accepts raw newlines —
verified in the lexer, which retired the separate multi-line-strings backlog item).

### Challenged alternatives (all rejected)

| Alternative | Why rejected |
|---|---|
| `Html` = plain `string` | No compile-time safety — collapses to PHP's footgun |
| New `Value::Html` runtime variant | Pointless runtime cost + a new divergence surface; the property is static — erase it like `bytes` |
| Sugar-only | Can't compose programmatically (build `List<Html>` in a loop, factor helpers) — templating-in-strings is PHP's dead-end |
| Kernel-only | Verbose for real pages; the sugar is the "like PHP" payoff |
| Builders as `.phg` stdlib | No stdlib-in-Phorj bootstrap exists; native entries erase cleanly |

**Open (documented, not silent):** v1 covers text + attribute-value contexts (both under
`ENT_QUOTES`); URL context (`javascript:` URLs), CSS, and `<script>` bodies need context-specific
escaping — a later wave (`Html.url_attr`/typed URLs; gap-audit row K-html-context-escape). A
`W-HTML-RAW` audit lint is deferred.

## External dependency policy

**Status: ADOPTED 2026-06-27; AMENDED 2026-07-03 (SQL driver + TLS domains) and 2026-07-06 (native
codegen / JIT — domain #7).** This policy is why "zero external dependencies" claims in older docs are
**false and must not be repeated**: Phorj's *core stays `std`-only*, but fourteen vetted, feature-gated
crates ship **by default** (of 17 admitted — re-derive from `Cargo.toml`, the SSOT). Source:
`2026-06-27-dependency-policy.md`.

### The rule

Phorj's core (lexer, parser, checker, interpreter, VM, transpiler, loader, bundler) **remains
`std`-only**. An external crate is admitted **only** when ALL hold:

1. **The domain is a primitive `std` lacks where the responsible implementation is a vetted crate,
   not hand-rolled code.** The admitted sub-domains (each with the same shape — *dangerous or
   impossible to implement safely from phorj's own code*):
   - **Crypto** — "never roll your own"; `std` ships none.
   - **Untrusted-input parsers where a safe engine cannot be built in `std`** — specifically
     **regex**: a hand-rolled matcher over attacker-controlled patterns is a ReDoS + correctness
     hazard; a vetted linear-time finite-automaton engine is strictly safer.
   - **OS-signal handling** (2026-06-29) — `std` exposes no signal API; the only native path is
     hand-rolled `unsafe` `sigaction`, piercing phorj's own unsafe-free code (then
     `forbid(unsafe_code)`, now `deny` roots + the JIT island). Scoped to signal
     handling, NOT general OS integration/async runtimes/I-O frameworks.
   - **Stackful coroutines** (2026-06-29) — green-thread suspension mid-evaluation, deep in the
     interpreter/VM stack; `std` has no primitive and the alternative is `unsafe` stack switching.
     A low-level primitive, NOT an async runtime (tokio et al. remain disallowed).
   - **Embedded SQL engine + SQL drivers** (2026-07-03 amendment) — see below.
   - **TLS** (2026-07-03 amendment) — see below.
   - **Native codegen (JIT/AOT)** (2026-07-06 amendment) — see below. Admitted as a *mandate-driven*
     exception to the "no performance crates" rule directly below: `std` has no codegen primitive, and
     hand-emitting machine code is the unsafe-est possible hand-rolling — a vetted codegen crate
     (`cranelift`) is strictly safer than rolling one.

   Convenience, performance, general-purpose, or *format-parsing* crates (JSON, TOML, YAML, HTTP
   parsing) do **not** qualify — those are done in `std`. The **one exception** is *native codegen*
   (domain #7, 2026-07-06): admitted not for "performance" convenience but because the G-8 mandate —
   *the VM must beat release-php+JIT, per feature* — is provably impossible on a `std`-only bytecode VM
   under `forbid(unsafe)`, so beating PHP is a committed requirement `std` cannot meet. See the
   amendment below.
2. **The crate is independently audited / widely vetted** with an active maintenance record. An
   unaudited crypto implementation is *more* dangerous than the dependency — never admitted.
3. **No `std`-only path is both secure and Phorj-native.** Delegating to the PHP transpile target is
   NOT a substitute — the bridges exist only to migrate and to test; Phorj's own runtime must
   implement every feature natively.
4. **Feature-gated** so the WASM playground stays tiny + browser-safe.

If a candidate fails any clause, the feature is deferred — it does not justify a dependency.
Anything outside the admitted domains requires revisiting this policy itself, not just adding a row.

### Admitted dependencies (default features `cryptography`,`regex`,`signals`,`green`,`jit`,`database`,`unicode`,`http-client`,`html`)

| Crate | Domain | Used by | Gate | Key justification |
|---|---|---|---|---|
| `argon2` (RustCrypto) 0.6.x | Argon2id password hashing | `Core.Cryptography` | `cryptography` | OWASP #1 KDF; audited; emits standard PHC strings → interoperates with PHP `password_verify` |
| `regex` (BurntSushi) 1.x | ReDoS-safe regex | `Core.Regex` (`Regex.compile`) | `regex` | RE2-style finite automaton, guaranteed linear-time, exhaustively fuzzed; its restricted feature set (no backref/lookaround) is exactly the regular subset PHP `preg_*` matches identically, so the byte-identity spine holds; PCRE-only syntax is rejected at CHECK time for a literal pattern (`E-REGEX-UNSUPPORTED`) and at run time for a dynamic one, on every leg; syntax the crate and PCRE read differently (class-set operators, POSIX classes, `\v`, …) is rejected on BOTH constructors. ReDoS-immunity is a native-leg property — the PHP leg inherits PCRE, and a catastrophic regular pattern is a loud, named PHP-leg fault (KNOWN_ISSUES §Core.Regex) |
| `fancy-regex` 0.22 | opt-in backtracking regex (DEC-461, 2026-09-02; 0.11 → 0.19 on 2026-09-13; 0.19 → 0.20.2 on 2026-11-19, a crash and two PHP divergences fixed; 0.20.2 → 0.22.0 on 2026-12-22, more PHP divergences fixed) | `Core.Regex` (`Regex.compileBacktracking`) | `regex` | PCRE-class syntax (look-around, back-references, atomic groups, possessive quantifiers) on a backtracking VM that delegates the regular subset to `regex`; a STEP BUDGET (`backtrack_limit`, 1 000 000 — PHP's default `pcre.backtrack_limit`) raises a typed fault instead of hanging for the patterns the backtracking VM runs (those using PCRE-class syntax), and the PHP twin maps `PREG_BACKTRACK_LIMIT_ERROR` to the same fault; a regular-subset pattern is delegated to `regex` (linear natively) and its PCRE limit hit is a separate, named PHP-leg fault |
| `ctrlc` 3.x | OS signals (SIGINT/SIGTERM) | `phg serve` graceful shutdown | `signals` | Confines the unavoidable `unsafe`; serve is outside the byte-identity spine (quarantined), so this never touches `interpreter ≡ VM ≡ PHP` |
| `signal-hook` 0.4.x (Linux only) | OS signals, one at a time (DEC-663 Q2, DEC-877) | `Runtime.isShuttingDown`, `phg serve` | `signals` | `ctrlc` catches SIGINT, SIGTERM and SIGHUP together or not at all; this keeps a signal the parent ignored (`nohup`) ignored and catches the others, with no `unsafe` in phorj; its registry was already in the tree under `postgres` |
| `corosensei` 0.3.x | Stackful coroutines | `spawn`/channels (green threads) | `green` (non-wasm) | Miri-tested, by the hashbrown/parking_lot author; wasm32 has no native stack to switch (verified) — on wasm the interpreter delegates to the VM's frame-swap; green threads are quarantined from the PHP oracle |
| `cranelift-*` (Bytecode Alliance) | Native codegen (JIT) | `phg run`/`serve`/`build` hot paths | `jit` (non-wasm) | The G-8 lever — native codegen beats php+JIT (a spike showed ~3× even with boxed `Value`); `std` has no codegen and hand-emitting machine code is the unsafe-est hand-rolling. phorj's FIRST **first-party** `unsafe`, confined to the `src/jit/` island (crate root `forbid`→`deny`; CI-enforced). **In tree since codegen slice 1** (2026-07-06, `jit` feature; pure-int leaf codegen — since WIRED: `jit` is a DEFAULT feature of `phg run` as of 2026-07-09, opt out `--no-jit`) |
| `unicode-segmentation` 1.14.x | UAX #29 grapheme clusters, Unicode 18 (DEC-256, admitted 2026-07-17) | `Core.Text` graphemes | `unicode` | Pure data tables, zero transitive deps, unicode-rs org; graphemes only — everything else Unicode is std |
| `rusqlite` 0.44.x | Embedded SQL — SQLite (8th domain, admitted 2026-07-03; DEC-208; 0.40 → 0.43 on 2026-11-19 for RUSTSEC-2026-0459, 0.43 → 0.44 on 2026-12-22; empty or comment-only SQL is a `DatabaseError` reading "SQL is empty or comment only") | `Core.Database` | `database` | `bundled` compiles vendored SQLite C source (no system libsqlite3); its `unsafe` is the C-FFI boundary internal to the crate; spine-quarantined (`pure:false`) |
| `postgres` 0.19.x (sync) | SQL driver — Postgres (DEC-208 slice I) | `Core.Database` `DriverConn` seam | `database-postgres` (non-default) | Native wire protocol, no libpq; async/tokio is its INTERNAL blocking-wrapper detail — the phorj-facing API stays sync |
| `mysql` 28.x (sync, `minimal-rust`) | SQL driver — MySQL/MariaDB (DEC-229, 10th-domain completion) | `Core.Database` `DriverConn` seam | `database-mysql` (non-default) | Pure-Rust wire protocol, no TLS/compression extras — the smallest surface; same seam as postgres |
| `lettre` 0.11.x | Native mailer (11th domain, DEC-223) | `Core.Mail` | `mail` (non-default) | RFC-correct MIME/multipart, blocking SmtpTransport (no tokio at the API), rustls TLS, DKIM; native-only (`E-TRANSPILE-MAIL`) |
| `rustls` 0.23.x | TLS (6th domain, admitted 2026-07-03) | `Core.HttpClient` https (outbound) **and `phg serve` inbound TLS — BUILT in S3.5, DEC-331 D7** | `http-client` (default since DEC-745, 2026-12-13) **and `http-server-tls`** (non-default) | Memory-safe TLS; admitted to gate the HTTP client, and the SAME crate at the SAME feature set now terminates inbound TLS. **S3.5 added NO crate and NO rustls feature**: 0.23 has no client/server split, so `ServerConfig`/`ServerConnection`/`StreamOwned` were already compiled in. PEM decoding is hand-rolled in `src/serve/pem.rs` rather than admitting a 15th crate for it. Native-only, spine-quarantined. Crypto backend: `ring`, named only in `src/tls_provider.rs`; rustls deprecates it since 0.23.48 because it has no post-quantum key exchange, and replacing it (`aws-lc-rs`, `rustls-graviola`) is an open dependency question |
| `webpki-roots` 1.x | Mozilla trust anchors | `Core.HttpClient` cert validation | `http-client` (default since DEC-745) | No OS cert-store dependency — deterministic trust anchors alongside rustls |
| `html5ever` 0.40 | HTML5 parsing (DEC-469, ruled 2026-09-02; admitted with G8, 2026-12-13) | `HtmlDocument` (parse, visible text) | `html` | The WHATWG tree-construction algorithm (error recovery, foster parenting, the adoption agency, implied tags), the one browsers and PHP's `Dom\HTMLDocument` (lexbor) run; Servo project, MIT/Apache-2.0, its own tree too (12 lock entries: `markup5ever`, `web_atoms`, `tendril`, `string_cache`, `phf`/`phf_shared` 0.14, `new_debug_unreachable`, `precomputed-hash`, and the build-time `phf_codegen`/`phf_generator`/`string_cache_codegen`). Phorj supplies its own `TreeSink` (`src/ext/html/`), never the test-only `markup5ever_rcdom` |

Transitive: argon2 → `password-hash`, `base64ct`, `rand_core`/`getrandom`; regex →
`regex-automata`, `regex-syntax`, `aho-corasick` — same audit umbrellas. Full list:
`THIRD-PARTY-NOTICES.md`.

**Scope note (audit B3-8):** the `phorj-playground` workspace member additionally uses
`wasm-bindgen` + `serde_json` for the browser boundary — build-target tooling for the playground
artifact, outside the core policy's four-plus-two domains; recorded here so the dependency surface
is stated completely.

### 2026-07-03 amendment (developer-ruled)

**Admitted domains #5 and #6 — SQLite (`rusqlite`) and TLS (`rustls`)** — the corosensei/ctrlc
shape: native-only, feature-gated, quarantined from the byte-identity spine. Gating both W3-1
(DB access) and W3-2 (HTTP client); **the crates enter the tree with those builds** (not yet present
at HEAD). Companion rulings: the DB layer is a multi-driver **SQL DBAL** (PDO/Doctrine-DBAL analog):
SQLite (P1) + Postgres (`postgres` sync) + MySQL/MariaDB (`mysql` sync) — ALL sync, no tokio at the
phorj-facing API (the `postgres` crate wraps `tokio-postgres` in a single internal blocking runtime —
its own impl detail, feature-gated, non-default, non-wasm). **Realized 2026-07-14 (DEC-208 slice I):
`rusqlite` (`database`) + `postgres` (`database-postgres`) are now in the tree behind a `DriverConn` seam** (SQLite
shipped earlier). **Realized 2026-07-15 (DEC-208 slice J, fable run — DEC-229): `mysql` (`database-mysql`,
`minimal-rust`: pure-Rust wire protocol, no TLS/compression extras) completes the ruled three-driver set**
— the same `DriverConn` seam, `?` native + `:name`→`?` translation, MySQL-error→taxonomy mapping,
DECIMAL-as-exact-text cells, `BEGIN`-at-depth-0 bulk path, credential redaction. `database` itself became a
DEFAULT feature 2026-07-15 (DEC-227; flag renamed `db`→`database` 2026-07-17).
**Oracle deferred** (closed Instant Client → clause 2 fails); **MongoDB is a separate LADDER item**
(non-SQL, no PDO analog → native-only `E-TRANSPILE-MONGO`; async-driver problem) requiring its own
future design. Both W3-1/W3-2 ship a pure zero-dep P0 first (`Core.Sql` Tier-A value; `Core.Url`).
Design drafts: `docs/research/wave3-4-drafts/`.

### 2026-07-06 amendment (developer-ruled)

**Admitted domain #7 — native codegen (`cranelift-jit`).** The ruled path to the G-8 perf mandate: the
bytecode VM is ~28× slower than release-php+JIT on hot numeric loops (measured), and no `std`-only
bytecode-VM micro-opt under `forbid(unsafe)` closes that — only native codegen does (a spike proved
boxed-`Value` native fib is already ~3× faster than php+JIT; `docs/research/jit-aot-design-exploration.md`).
Unlike domains #1–#6, this introduces phorj's **first first-party `unsafe`**: a JIT's call path
(`finalize → transmute(buf → fn ptr) → call`) is unsafe in phorj's own code, not confined to a
third-party crate. Ruled mechanism:

- **In-tree, `src/jit/`** — NOT a separate `phorj-jit` crate. The JIT couples to `Op`/`Value`/chunk
  (invariants #3/#4/#6), all in the single `phorj` lib crate, and the CLI dispatch +
  bench/disassemble/playground compile paths are lib code; a separate crate would force those `pub`
  and create a `phorj → phorj-jit → phorj` cycle whose cleanest fix is a vtable in the hot path.
- **`#![forbid(unsafe_code)]` → `#![deny(unsafe_code)]`** at the crate root, with a single audited
  `#![allow(unsafe_code)]` island in `src/jit/`. `deny` (unlike `forbid`) permits that scoped `allow`;
  the CI `unsafe-island` gate (`.github/workflows/ci.yml`) fails the build if an `allow(unsafe_code)`
  escape hatch appears anywhere outside `src/jit/`, machine-enforcing "first-party unsafe lives only in
  the JIT."
- **`jit` is a DEFAULT feature (AMENDED 2026-07-09, developer-ruled).** Originally admitted
  feature-gated; promoted to a default feature so the shipped binary JITs hot functions out of the box
  (the default `cargo build --release` fibrec dropped ~695ms→~14ms, ~49×, vs the previous JIT-less
  default — the same php-beating wins now ship without a build flag). Non-wasm still holds: the WASM
  playground builds with `default-features = false` and the Cranelift deps are non-wasm target-gated, so
  the flip cannot reach it. Opt out at runtime with `phg run --no-jit` (byte-identical VM fallback, no
  rebuild) or at build time with `--no-default-features` (a jit-off build is verified to still compile
  via `cargo check --no-default-features`). This makes Cranelift's `unsafe` island part of every default
  build (still confined to `src/jit/`, still CI-`unsafe-island`-gated).
- **The crate + the `forbid`→`deny` change landed WITH JIT codegen slice 1** (2026-07-06): `cranelift`
  0.133 is in-tree behind the `jit` feature, the crate roots are `#![deny(unsafe_code)]`, and the sole
  `src/jit/` allow-island carries the first codegen (pure-int leaf functions; since WIRED — `jit`
  is a DEFAULT feature of `phg run` as of 2026-07-09, opt out via `phg run --no-jit`).
  A dedicated `jit` CI job builds + lints + tests `-p phorj --features jit`.
- Staged build: Cranelift IR for arithmetic/control-flow → boxed-`Value` runtime → wire into
  `phg run`/`serve` (hot-fn compile) → AOT for `phg build` → unboxing for statically-typed hot paths.
  Reject LLVM; reject C-transpile-as-the-shipped-answer (production-only). Plan: MASTER-PLAN
  §"THE FINISHING WAVE" + `KNOWN_ISSUES` §"Parked perf" (the retired `perf-wave.plan.md` folded there).

### 2026-12-13 admission (DEC-469, developer-ruled)

**`html5ever` — an untrusted-input parser where a safe one cannot be built in `std`.** Rule 1 excludes
*format-parsing* crates because a format such as JSON or TOML is small, fully specified and safe to
write by hand. HTML is the exception DEC-469 rules: what a page means is defined by the WHATWG
tree-construction algorithm (a tokenizer and insertion-mode state machine with error recovery for every
malformed input, foster parenting, the adoption agency), every page on the web leans on that recovery, and the PHP leg's own
parser (`Dom\HTMLDocument`, lexbor) implements the same algorithm. A hand-written approximation would
build a different tree from the PHP leg on malformed pages, which is a correctness defect (Invariant 1),
not a style choice. Clause 2: the Servo project's parser; its README states it passes all html5lib-tests tokenizer tests and
most tree-builder tests, with known differences tracked in its bug tracker.
Clause 3: no `std` path. Clause 4: feature `html`, in the default build (the first real application
reads fetched pages, as `http-client` since DEC-745); the WASM playground builds with
`default-features = false`, so it carries none of it. The parity evidence: `src/ext/html/tests.rs`
compares html5ever's tree and visible text with PHP's `Dom\HTMLDocument` on 48 malformed-input cases.
`selectors` (CSS selection, also named by DEC-469) is not admitted yet: its MPL-2.0 licence is
PENDING as DEC-752 (2).

### Process to admit the next one

(1) a table entry above with clause-by-clause justification; (2) a `CHANGELOG.md` note;
(3) feature-gating verified against the playground build.

## Core vs Extension architecture

**Status: RULED 2026-07-16 (DEC-273); physical migration PENDING (own slice, after Tier-1 security +
docs-cleanup).** The governing structural model — an irreducible Rust **core** + everything else as
**extensions**. Full ruling + the complete core list + per-module classification: `C-decisions.md`
DEC-273. Summary:

- **CORE** = what phorj-the-language cannot function/do-real-work without (can't be a `.phg` lib):
  the language kernel (lexer/parser/checker/backends/JIT), primitive value types + their VM Ops,
  raw OS/runtime seams (thin I/O, entropy, exit, raw Output/Log write), Reflection primitive, the
  Secret type + redaction, Option/Result + the `?`/error-model, Conversion/Bytes coercions,
  Math-over-primitives, and the attribute/generics machinery. Minimal by design.
- **EXTENSION** = anything expressible as a `.phg` library on the kernel — every distinct capability,
  format, or framework: rich String/List/Map methods, Json/Csv/Ini/Encoding/Decimal/BigInt/Uri/Path,
  Regex/Intl/I18n, Hash/crypto, Debug/Test/Bench, Db/Http/HttpClient/Mail/Session/Serialize/Template,
  Image/Net, DI/Cache/observability/Signals/concurrency-framework, FFI/embeddable.
- **Classification ≠ implementation.** `.phg`-expressibility only CLASSIFIES a module as an extension;
  **every module (core and extension) is written in Rust + JIT-optimized** — the flag gates
  build-inclusion, never language or speed (Core.Database = a fast Rust extension). The perf mandate is
  untouched. Third-party plugins may be `.phg` or Rust.
- **Seam/module split:** where a capability needs an irreducible primitive, the SEAM stays core and the
  module is an extension — Html (interpolation auto-escape hook core; engine extension), Debug
  (introspection primitive core; formatting extension), concurrency (spawn seam core; framework
  extension), Output/Log (raw write core; leveled logging extension).
- **Mechanism:** in-repo modules behind Cargo features, each registering via a public trait seam
  (DriverConn/Transport/MailTransport already prove it) + a manifest so `phg` and third-party rust-phorj
  plugins discover them. `cargo build --release --di --http …`. Default = batteries-included; importing a
  disabled extension = `E-EXTENSION-DISABLED` (compile-time, names the flag). Extensions keep the
  `Core.` namespace root. **Future:** mandatory-vs-opt-in extension tiering (which are default-installed)
  — deferred.

## PHP extension tiers

**Status: SCOPE NARROWED by DEC-273 — this section now governs only the TRANSPILE-LEG question**
(which PHP functions emitted code may use); core-membership is governed by
[Core vs Extension architecture](#core-vs-extension-architecture) above. The core rule is IN FORCE
(since `0bb620b`); the tier-3 declaration/guard mechanism is DESIGNED, NOT IMPLEMENTED (lands with the
first tier-3 module). Source: `2026-06-19-extension-policy-design.md`.

### Problem

Phorj's transpile contract — every feature maps to **idiomatic PHP that runs anywhere** — was
silently violated: `Core.Bytes.toString` emitted `mb_check_encoding` (mbstring), which is *usually
present but not guaranteed*. The correctness oracle runs **`php -n`** (no ini ⇒ shared-module
extensions absent), and minimal real-world PHP (Alpine, hardened containers) ships without mbstring.
The example passed locally (statically-compiled mbstring survives `-n`) and fataled on CI — a
statically-linked local extension **masks** the portability gap entirely. The deeper issue: no
policy existed for which PHP functions emitted code may use.

### The tiers

| Tier | Examples | Availability | Phorj stance |
|---|---|---|---|
| **1 — always-compiled** | `Core`/`standard` (`strlen`, `substr`, `str_*`, `intdiv`, `explode`…), PCRE (`preg_*`), `json_*` | Every PHP; survives `php -n` | **Allowed in core stdlib** |
| **2 — default-but-removable** | mbstring, ctype, tokenizer, fileinfo | Usually present; absent under `php -n` / minimal builds | **Forbidden in core stdlib** — pick a tier-1 equivalent |
| **3 — genuinely optional** | gd, curl, intl, pdo_* | Installed deliberately | **Allowed only in an extension-bound module that declares + guards it** |

Tier-2 is the trap — "works on my machine" is precisely its failure mode. The rule collapses it
away: core targets tier-1; anything beyond is tier-3 and must be explicit. In force concretely:
UTF-8 validity → `preg_match('//u', $s) === 1`, **not** `mb_check_encoding`; string length/slice →
codepoints through PCRE `/u` (DEC-677, built 2026-12-19: `String.length`, `indexOf`, `lastIndexOf` and
`substring` share one codepoint index space; `preg_match_all('/./us')` counts, `substring` finds
its two byte offsets by counting UTF-8 lead bytes in 64 KB chunks; the byte count is `Bytes.length`).
`String.levenshtein`, `similarText` and `similarTextPercent` count codepoints too (DEC-847). `padLeft` and `padRight` count characters too
(DEC-775, built 2026-12-22; the rest of that ruling, what `strlen` and `substr` lift to, Regex offsets and `charAt`, is queued). Case folding beyond ASCII wants mbstring,
the W4-4 design question (a LADDER-quarantine candidate).

### The tier-3 mechanism (proposed; for `Core.Image`/intl-class modules later)

Three coordinated pieces make a genuine extension need honest: (1) **declare** the requirement
(surface OPEN — `phorj.toml` is retired per DEC-282 and the developer ruled no toml anywhere;
the declaration format is part of the package-manager-extension re-adjudication); (2) **preflight guard** in emitted
PHP — `if (!extension_loaded('gd')) { fwrite(STDERR, …); exit(1); }` — a clean diagnosable exit,
never an undefined-function fatal mid-run; (3) **transpile-time gate** — a `// requires: ext-gd`
header + `--php-target=baseline|full` where `baseline` (default/CI) rejects tier-3 use at transpile
time. Also proposed: a denylist transpile-scan regression test (transpile every example, assert no
`mb_*`/`ctype_*`/`gd_*`/`curl_*` in output) — the static analogue of the value oracle. Non-goals: a
Cargo-feature matrix for Phorj's own build (YAGNI); vendoring PHP extensions; touching `interpreter ≡ VM`.

## PHP parity and beyond gap audit

**Status: HISTORICAL (2026-06-21/22) — the definitive 20-track gap audit that seeded the roadmap.
Superseded as a plan by `docs/plans/MASTER-PLAN.md` (which executed its verdicts — see the P-plan
ledger, MASTER-PLAN §12); the decision register `docs/research/full-audit/raw/C-decisions.md` is the
canonical rulings record. Preserved here: the philosophy lens, the verdict vocabulary, the ratified
error-model decision, the rejection catalogue with reasons, and the cross-track themes — the parts
with enduring design value. The full ~800-row triage table remains in the source file (the largest
of the 18; its per-row statuses are heavily stale — many "adopt" rows have since SHIPPED: match-
position, decimal, LSP, formatter, lift, serve, set algebra, traits-construct, statics, secrets…).
Its closing "GA ~72% · Global ~58%" figures are obsolete; the live model is
`docs/research/full-audit/raw/M-gap-matrix.md` §4.** Source: `2026-06-21-php-parity-and-beyond.md`.

### The philosophy lens (authoritative, quoted by later work)

Every candidate is judged by: *a pragmatic, legible, provably-correct upgrade of PHP; the
relationship TypeScript has to JavaScript.* Familiarity-first IS the adoption strategy. Phorj
removes **surprises**, never **capability**. Every feature must map to idiomatic PHP (PHP-absent
features are compile-time-only, erased before the backends, preserving the byte-identity spine).
The filter is **"what is the most PHP-familiar, legible, pragmatic form of this?"** — not "what is
the most powerful?". PL-theory maximalism that doesn't earn its surprise budget is rejected.

**Verdict vocabulary** (reused by later audits): `kind`: `port` (a PHP feature we lack) / `new`
(beyond-PHP) / `map` (maps to a shipped feature or a doc/emission refinement) / `omit` (PHP
capability deliberately reshaped). `rec`: adopt / defer / reject. `fit`: strong / ok / weak.

### The ratified error model (DECIDED 2026-06-22, developer, locked)

**Three tiers, one enforced-failure principle:**
1. **`throws E`** — enforced, *typed* exception declaration (the fix to PHP's unchecked `@throws`
   docblock), checker-enforced at the call site, `?`-propagable, **specific error type required**
   (no bare `throws Exception` swallow), transpiling to idiomatic PHP exceptions. The PHP-familiar
   *default* surface.
2. **`Result<T, E>`** — error-as-value (functional, `match`/`?`), transpiling to a PHP value; for
   data-flow / `?`-chain code.
3. **Unchecked faults/panics** — programmer bugs / invariant violations (index-OOB, force-unwrap-
   null) that *crash* with a stack trace, never declared up the call chain — **the explicit fix to
   Java's "everything is checked" mistake**.

Both checked tiers are typed + checker-enforced + `?`-composable; `throws` erases before the
backends (front-end-only ⇒ byte-identity-safe, no new `Op`). `try/catch` handles the `throws`
surface and the imported-PHP interop bridge.

**What `Error` carries (DEC-828, 2026-12-21).** A class that implements `Error` has a public `string message`,
its own or inherited (`E-ERROR-MESSAGE` otherwise; an abstract class is asked through its subclasses). So
`e.message` reads on a value known only as an `Error` or as a union of errors, and an error nobody caught prints
it on every leg: ``uncaught exception `ConfigError`: port 80 is taken``. On the PHP leg the field is `Exception`'s
own `message`; a value that may be a PHP error (`declare`d code) is read through `getMessage()`. The lifter turns
`catch (\Exception $e)` into `catch (Error e)` and a PHP parent class into the union of the types its subclasses lift
to; where the two languages would pick different clauses, or the clause waits for a fault phorj does not let a
program catch, the draft says CANNOT LIFT.

`throw e` of a variable bound by `catch (Error e)` throws what the `try` can throw at that clause (DEC-887): a
function that logs an error and throws it on declares those types, and `throws Error` stays refused. A copy of `e`
in another variable is an `Error` and nothing more.

**Throw-expressions (DEC-532, 2026-09-24; scout row 5l).** `throw e` is also an EXPRESSION, of type
`never`, in exactly four positions — where abandoning the value is the point: the right operand of
`??` (`s ?? throw new MissingError("key")`), an arm of an `if` expression (phorj has no `?:`; this is
PHP's ternary branch), a `match`-arm body (`default => throw …`) and a lambda's `=>` body. Anywhere
else it is `E-THROW-POSITION` (`1 + throw e`, `f(throw e)`, `var x = throw e;`, `return throw e;`,
`c || throw e`); the `throw e;` statement is unchanged. The operand is a full expression, as in PHP:
`s ?? throw f(1) + 2` throws `f(1) + 2`, and `a ?? throw e ?? f` throws `e ?? f`. `never` is the
bottom, so the non-throwing side decides the type in either order (`if (c) { throw e } else { 1 }` is
an `int`). The checked-exception rules are the statement's, shared code (`E-THROW-TYPE`,
`E-THROW-UNDECLARED`, `E-UNCAUGHT-THROW`; a lambda body discharges against the lambda's `throws`).
Backends: the interpreter and VM unwind exactly as for the statement (no new `Op`); the PHP leg is
PHP 8's native throw-expression, emitted parenthesized — `(throw $e)` — which PHP accepts in all four
positions. The lifter maps PHP's throw-expression 1:1 in those positions and refuses it by name
elsewhere. Rejected: throw-expression in ANY position (admits `f(throw e)`); a lifter-only lowering.

**Collection constants (DEC-533, 2026-09-24; scout row 5m).** A class `const` holds a literal
constant — `int`/`float`/`decimal`/`bool`/`string`/`bytes`/`null`, a negative number included
(`const int FLOOR = -5;`) — or a List/Map literal built only from such constants, nested to any depth,
under an explicit type: `const Map<string, List<int>> BANDS = ["A" => [44344, 66276]];`. Not a call, an
interpolated string, an empty `[]` (`E-EMPTY-LITERAL`) or a reference to another constant (Q-0924-1,
unruled). The literal is checked against the DECLARED type exactly as a typed local's initializer is,
so `const Map<string, string?> M = ["a" => "x", "b" => null];` checks and a stray element is reported
at the element. The value is folded once (`value::const_value`, which builds a Map through the shared
`build_map`: a duplicate key keeps its first position and last value, PHP's rule) and shared; a copy is
a value, so mutating it never reaches the constant. Transpiles to PHP's own `const array` (PHP 8.3
typed constants; floor is 8.5). A negative number is a literal constant everywhere one is required —
a backed-enum value (`Low = -1`), a static default, a default parameter — and transpiles to a bare
negative literal, never a helper call, so it stays a PHP constant expression. The lifter lifts a PHP
`const array` keeping its name, with the type from an `@var` docblock or inferred from the literal:
one type per level to any depth, one scalar type plus `null` as `T?`; a mixed, empty or
constant-referencing literal is refused by naming its shape. No Set literal exists (`Set.of` is a
call), so List and Map are the kinds. Rejected: lowering to a `static` field (renames members,
changes a public PHP API); keeping the refusal.

**Map union (DEC-534, 2026-09-25; scout row 5q).** `Map.union(a, b): Map<K, V>` is PHP's array `+`:
`a`'s entries in their order, then the entries of `b` whose key `a` lacks — on a shared key the LEFT
value wins. It is the mirror of `Map.merge(a, b)`, where the right value wins. PHP leg: `($a + $b)`
(Invariant-14 ladder case 1); int keys are kept on every leg. `+` stays arithmetic-only — map union is
a named function, not an operator overload. The lifter rewrites PHP `$a + $b` to `Map.union` only where
it knows both operands are maps (a keyed array literal, or a class constant of the same file whose type
lifts to a `Map`); a PHP `array` parameter or property may be a list, so it stays `+`.

**Constructor-once fields (DEC-524, ruled 2026-09-13, shape 2026-09-25; scout row 5j).** An immutable
instance field with no initializer that is not ctor-promoted may be assigned through `this` in its OWN
class's constructor body — exactly once on every path. Both arms of an `if` is once; a second assignment
on any path, or one inside a loop body, is `E-ASSIGN-IMMUTABLE-TWICE`; not assigning it on every path
stays `E-FIELD-UNINITIALIZED`. Reading `this.x` before `x` is assigned on every path is
`E-FIELD-READ-BEFORE-INIT`, for immutable and `mutable` fields alike (an optional field starts as `null`
and is exempt). A helper method, a lambda, a subclass constructor, or a field that has an initializer or
is promoted gets no permission (`E-ASSIGN-IMMUTABLE`). Not tracked: reads through a method call, `this`
escaping before the fields are set, reads inside a lambda body. Every leg is unchanged — immutability is
the checker's guarantee and phorj emits no PHP `readonly` — so this is PHP's `readonly` property set in
`__construct`, and Java's blank `final`; the lifter's non-promoted PHP `readonly` property lands here.

**Narrowing through operators (DEC-535, 2026-09-25; scout row 5r).** A test (`x instanceof null`,
`x is int`, `x instanceof C`, combined with `!`, `&&`, `||`) narrows a variable in the right operand of
`&&` by its left side being TRUE, in the right operand of `||` by its left side being FALSE, and in each
arm of an if-expression by the condition's own side — exactly as it narrows an `if` statement's blocks
and the code after a guard `if (…) return;`. The expression's type is the WIDER arm, so
`if (x is int) { x } else { x }` is still `int | string`. Nothing narrows past its operator, and no union
complement is derived (`x is int || x + 1` stays an error). Checker and VM compiler narrow at the same
places (`checker/stmt/narrow.rs` ↔ `compiler/narrow.rs`), so nothing the checker accepts is refused by
the VM; the transpiled PHP needs no narrowing.

**Assigning inside a narrowed block (DEC-537, 2026-09-25; scout row 5t).** An assignment that is a
DIRECT statement of the block that narrowed a variable — an `if` branch, or the rest of a block after a
guard — is checked against the variable's DECLARED type, and from there the variable has the assigned
value's type: in `mutable Row? seen = null; if (seen instanceof null) { seen = r; … }` the assignment is
checked against `Row?` and `seen` is a `Row` for the rest of the block (PHP's first-match idiom). Scope
ruled 2026-09-25 20:01: a NESTED assignment (inside an inner block or a loop within the narrowed block)
keeps the narrowed check and names DEC-537 in its hint, and so does any assignment while a second
narrowing of the same variable is live — changing the type there would need flow merging (an outer
narrowing left stale, a loop's earlier reads typed against the old narrowing). The VM compiler retypes
the slot at if-branch direct statements (`compiler/narrow.rs` `stmt_narrowed`); a guard tail needs none, because
the checker narrows no union to a primitive there — DEC-184's lockstep bound, since the VM mirrors no
tail; the general fix is W2-12 (`if (!(x is int)) { return 0; } x + 1` is refused on every leg,
[Verified 2026-09-25]) — and an optional's or a class's narrowing is VM-invisible.

### The rejection catalogue (with reasons — the enduring negative space)

**Dynamic-PHP footguns (defeat static checking — the exact surprise Phorj removes):**
`__get`/`__set`/`__call` magic; `compact`/`extract`/`$$x`; function-`static` + `global`;
`isset`/`empty` truthiness predicates; `&$x` references (contradicts the value/handle split);
`(int)` cast operators (named conversion functions instead); C-style `switch` (fall-through —
`match` covers it).

**No deterministic PHP target / breaks the spine:** operator overloading (hidden `__add`
action-at-a-distance; derived `equals`/`compareTo` cover the pragmatic slice); guaranteed TCO (a
recursive program succeeding under TCO fails under transpiled PHP); async/await (colored functions
contradict uncolored `spawn`); algebraic effects; reactive signals; `__destruct` (`Rc`/`Drop` has no
deterministic finalization).

**Cannot honor the `php -n` oracle:** ICU collation/transliteration (no tier-1 approximation);
other ICU-locale features defer to the tier-3 policy rather than reject.

**PL-theory maximalism (overruns the surprise budget for a PHP audience):** solver-backed refinement
types (newtypes cover the slice); units-of-measure; typestate; GADTs/declared variance (erased
generics are invariant by design); open proc-macros (the *closed* derive channel is the answer);
lazy sequences/fibers (fight the eager-array transpile target); a Rust-style borrow checker
(narrowed v2 goal: a cycle collector if needed); structural "shapes" (clash with nominal identity);
reflection-based mocking (interface fakes are legible); taint tracking (strictly dominated by
by-construction `Secret`/`Html`/parameterized SQL); OTel-style tracing machinery.

**Reverses a deliberate decision / over-scoped for a single dev pre-1.0:** hosted package registry
(M5 chose git+vendor+offline); FaaS adapters; LTS backports; live PHP FFI; importing dynamic PHP
(`eval`/`$$x` — un-importable into a closed no-`eval` language); gradual/optional typing
(`allowJs`-style `mixed` holes punch through the static spine — decl-files + import is the Phorj
answer); versioned/i18n/video docs.

### Cross-track themes (the programmes, not rows — still the best strategic summary)

1. **The error model is the keystone fork** — resolved (above); Result-first with try/catch as the
   PHP-interop bridge.
2. **Generics aren't done until enums are generic** — `Result`/`Option`/typed containers all ride
   `erase_generics` (since shipped).
3. **Narrowing completeness is "provably-correct upgrade" made concrete** — flow narrowing + union
   exhaustiveness + equality refinement + sealed hierarchies as one programme, paired with
   return-totality (the audit's #1 soundness leak, since fixed).
4. **The stdlib must become a *product*, not an accretion** — a written charter precedes the breadth
   push (delivered: the [stdlib charter](#standard-library-charter)); the "Hack HSL was the killer
   feature" lesson.
5. **Determinism quarantine is the universal mechanism for impure batteries** — random, clock, env,
   network, process all break the spine the same way; one seam (exclusion from `differential.rs` +
   seedable/injectable inputs) unblocks all of them AND makes user tests deterministic.
6. **Lexer-only ergonomics are free wins** — numeric separators, base literals, exponents, `\u{…}`:
   front-end-only, byte-identical by construction, pure familiarity.
7. **Tooling-as-adoption-lever must be sequenced** — fmt first (it de-risks the AST printer LSP
   needs), then scaffold/completions, then LSP, then editor clients, then doc-gen; the test runner
   is the biggest ecosystem table-stake (all since shipped except doc-gen).
8. **Governance/stability is cheap docs, GA-blocking, and a genuine PHP upgrade** — semver +
   breaking-change definition + a *frozen conformance corpus* (Phorj can state BC *provably* via the
   byte-identity spine — PHP can't) + stable diagnostic codes + an honest differentiation statement
   (don't claim speed). Editions: policy at GA, build post-1.0.
9. **Incremental adoption is the whole thesis** — the TypeScript-beat-Hack lesson: decl-files,
   codemod, migration report, mixed projects, and the deploy direction (front-controller, PHAR,
   `--php-target` floor) must be first-class tested workflows.
10. **Clusters of deferred corners are one mechanism each** — union follow-ups, mutation corners,
    transpile hazards: bundle by shared fix, don't track ~12 independent rows.

## Core.Sql — SQL DBAL (instance model)

**Status: SUPERSEDED by DEC-208 (2026-07-13) — kept for rationale.** The in-language SQL query
builder (both the 2026-07-10 static-factory slices AND the instance model below) **left the language
entirely**: DEC-208 ruled a query builder is 100% userland; Core gained the enhanced-PDO
[`Core.Database` primitive](#coredatabase--the-enhanced-pdo-database-primitive-dec-208) instead (SHIPPED — see
that section). The shipped `Core.Sql` prelude was REMOVED in the DEC-208 supersession commit. What
survives from this design: always-alias + `E-SQL-AMBIGUOUS-COLUMN` thinking informed the
`W-SQL-INJECTION` lint; the decoupled-dialect principle became `DriverConn` dispatch-at-execute;
the `throws DatabaseError` Q6 ruling carried over verbatim. Historical text follows. Source: the retired
`web-spine` + `finishing-wave` plans' Decisions Logs (folded into this file on 2026-07-03; the originals
were deleted, no archive copy exists — panel K14); drafts under
`docs/research/wave3-4-drafts/w3-1-db-access.md`.

### Instance model (developer-ruled 2026-07-11 — reaffirms Invariant 12 "prefer instances + mandatory `new`")

- **Entry = `new QueryBuilder("users", "u")`** — table-anchored, alias first-class. Under `Core.Sql`,
  usable via imported leaf (`import Core.Sql.QueryBuilder;` → `new QueryBuilder`) OR parent
  (`import Core.Sql;` → `new Sql.QueryBuilder`) — leaf-or-parent import, nothing in the wind.
- **Typed sub-builder per verb** (each exposes ONLY its valid methods — a SELECT can't call `.values()`,
  a compile error): `.select([...])` → **`SelectQuery`**, `.insert([...])` → **`InsertStatement`**,
  `.update(...)` → **`UpdateStatement`**, `.delete()` → **`DeleteStatement`**. Immutable threading
  (Phorj immutable-by-default: each method returns a new value).
- **`SelectQuery` fluent surface** (per-op methods, no ambient symbols): `select` / `from` /
  `where{Eq,Ne,Gt,Ge,Lt,Le,Like}` / `orderBy{Asc,Desc}` / `limit` / `toQuery`.
- **Always-alias + ambiguity error.** Every table (primary + joined) has an alias; columns qualify by
  alias; an unqualified column with >1 table in play = build-time **`E-SQL-AMBIGUOUS-COLUMN`**; a
  single-table query auto-qualifies (bare `id` still fine). A Phorj upgrade over PHP's silent ambiguity.
- **Decoupled dialect (auto at execute, NOT at build).** The builder is dialect-agnostic; `.toQuery()`
  yields a portable immutable **`Query`** value (SQL template + binds); `new Connection(SqliteConfig(...)).execute(q)`
  renders `?`-vs-`$1` / LIMIT / quoting automatically per the connection's dialect. The builder stays
  offline-buildable + testable + `new`-able (NOT born from a connection — that coupling was challenged +
  rejected). Dialect-SPECIFIC features (PG `RETURNING`, MySQL `ON DUPLICATE KEY`) = a later LADDER item /
  `.raw()` escape — **parked**, not forced now.
- **Raw queries:** `new Query(sql, [binds])` (instance-consistent; both paths produce a `Query`). Binds
  come in two forms: positional `bind` (shipped) and named **`bindNamed`** (Q4 default — remaining P1).
- **Joins:** `.join / .innerJoin / .leftJoin("orders", "o").on("u.id", "=", "o.userId")`.

### Q1–Q7 adjudication (developer-ruled 2026-07-10; the entry-surface reworked to the instance model above)

- **Q1 — dependency amendment:** ADMIT (`rusqlite` + `rustls`, feature-gated, spine-quarantined; adopted).
- **Q2 — driver:** `rusqlite` (bundled SQLite; the amendment's first realization).
- **Q3 — Sql surface:** FULL fluent builder (developer chose the full surface — XL, multi-slice).
- **Q4 — param binding:** ship BOTH positional `?`/`bind` AND named — **named is the default** (`bindNamed`).
- **Q5 — lifecycle:** interim `Connection.close` + `Connection.transaction` closure.
- **Q6 — error model:** **`throws DatabaseError` + try/catch** — CATCHABLE (corrected from an earlier "fault").
- **Q7 — constructor:** true overload on a typed config — `Connection.open(string dsn)` + `Connection.open(SqliteConfig)`.

### Tiers

- **P1 (Tier-A, shipped-partial):** the pure builder + raw `Query` — prelude-only `Core.Sql`, zero natives,
  byte-identity-clean. Remaining P1 = `bindNamed`, joins, `groupBy`/`having`/aggregates.
- **P2 (Tier-B):** `Core.Database` execution over `rusqlite` (`database` feature; Tier-3 fixture-tested, NOT in the
  byte-identity differential), then Postgres + MySQL/MariaDB (all sync; Oracle deferred; MongoDB = a
  separate LADDER item).

## Core.Database — the enhanced-PDO database primitive (DEC-208)

**Status: SHIPPED (slices A–K, 2026-07-13…15).** Locked with the developer over ~10 AskUserQuestion
rounds; per-round rulings + alternatives in `C-decisions.md` (DEC-208, DEC-220-S3, DEC-221, DEC-227,
DEC-229). Governing philosophy: `Core.Database` is a **primitive**, not an ORM — richer + faster + safer +
more correct than PHP's PDO; ORMs/builders/migrations stay **userland** (DEC-208, META-6).
Source: `../archive/specs/2026-07-14-core-db.md` (the full locked build spec, all 11 slices with
per-slice realization notes — the authoritative slice-level record).

- **Connection & drivers**: `new Db(dsn) throws DatabaseError` (throwing ctor, DEC-221 — fail-fast,
  `new PDO`-faithful) dispatches on the DSN scheme behind a `DriverConn` trait
  (`src/ext/database/{natives,sqlite,postgres,mysql}.rs`): bundled rusqlite SQLite (`database` — a DEFAULT feature
  since DEC-227; flag renamed `db`→`database` 2026-07-17) · sync `postgres` (`database-postgres`) · sync `mysql` v28 minimal-rust (`database-mysql`,
  DEC-229; `mariadb://` normalized). All sync (no tokio at the phorj-facing API), spine-quarantined,
  fixture-tested. A new backend = one `DriverConn` impl + one dep admission. Credentials:
  `Connection.withPassword(dsn, Secret<string>)` — plaintext never retained on the handle; every error path
  prints a redacted DSN (PDO leaks the DSN in exceptions). A text meant for a server no driver knows (another
  scheme, a wrong case, PDO's `pgsql:host=…`, `host=… password=…`) is a `ConnectionError` that does not
  repeat it; it is never taken for a SQLite file name. The Postgres driver has no TLS yet, so a DSN that
  carries a password is refused over the network unless it says `sslmode=disable` (DEC-454.7, the
  fail-closed half; a Unix socket and a DSN without a password connect as before). A connect to a server that
  does not answer is a `ConnectionError` after 30 seconds for each of its addresses (DEC-909); the DSN sets another limit:
  `connect_timeout` in seconds for Postgres, `tcp_connect_timeout_ms` for MySQL. The lookup of its names
  has the same time again. Once 32 given-up attempts for one DSN are still without an answer, a connect is refused at
  once for 10 seconds after each further one that is given up, and for 10 seconds longer each time, unless the server
  answers in between.
- **Statements & binding**: prepared-first `db.prepare(sql)` → `Statement`; positional `.bind(v)` (`?`)
  and named `.bindNamed("n", v)` (`:name`); typed `IN`-list `.bindList([1,2,3])` auto-expands `IN (?)`
  (PDO can't bind arrays). Compile-time `W-SQL-INJECTION` lint on interpolated SQL (import-gated,
  type-directed; steers to a bind). Placeholder/bind arity check DEFERRED (runtime `DatabaseError` covers it).
- **Results — hydration**: dynamic `query()` → `List<Row>` with strict typed getters (incl. Postgres
  array accessors `get*List[OrNull]`, slice K); typed-generic `queryInto<T>()`/`queryOneInto<T>()`
  (contextual OR turbofish, strict by-field-NAME; flat-or-nested chosen by T's shape — dotted
  `"order.total"` aliases, EAGER-only, zero N+1; lazy relations REJECTED as ORM territory) +
  `queryScalar<T>()` + `queryMap<K,V>()`; lazy `stream()`/`streamInto<T>()` (`RowStream`/`DatabaseStream<T>` —
  since DEC-807 they implement `ThrowingIterator<Row, DatabaseError>` / `ThrowingIterator<T, DatabaseError>`
  (`hasNext()/next()` declare `throws DatabaseError`, foreach-able, the loop catching or declaring it; exhausted `next()`
  faults); hydrate-on-pull, hydration only in `next()`; drivers currently materialize at `stream()` —
  disclosed, surface-stable); column
  naming strategy = the DEC-258 COMBINED model: `naming` is a real promoted field
  (`new Connection(dsn, new Naming.SnakeToCamel())` = whole-connection; `prepare` copies it onto each
  Statement; per-statement `namingStrategy(...)` overrides) — statically-traceable strategies BAKE
  at compile time (zero runtime cost), untraceable ones dispatch on
  the statement's `naming` field at run time (dual baked helpers + one branch per hydration call;
  `E-DB-NAMING-NOT-CONST` retired, never a silent downgrade); value mapping enum/decimal/Json
  at compile time (timestamp→DateTime gated on DEC-247's build).
  **DEFAULT since DEC-403 (2026-07-29, supersedes DEC-258's polarity): `Naming.SnakeToCamel` —
  camelCase in phorj, snake_case in the database.** That pairing is the convention on both sides
  (phorj already mandates camelCase; SQL schemas are snake_case), so it is the default and every
  other strategy — including strict `Naming.Exact` — is the OPT-IN. Precedence, most-specific first:
  `#[ColumnName("…")]` on the field → per-statement `namingStrategy(…)` → the connection's `naming`
  → this default. A derived lookup that misses MUST show its work in the error (the failing name was
  derived by the compiler, not written by the user): it names the field, the derivation, the columns
  the row actually has (`Row.columnNames`), and both escapes.
- **Writes**: `exec()` → affected count · `lastInsertId()`/`execReturningId()` · bulk
  `executeMany(rows)` (prepare-once, savepoint-atomic).
- **Transactions**: BOTH the closure form `db.transaction(fn)` (commit-on-return, auto-rollback +
  re-throw the ORIGINAL typed error; nested = SAVEPOINT; via DEC-222 throwing closures) AND manual
  `begin`/`commit`/`rollback`; `db.transaction(fn, retries)` retries `SerializationFailureError` only
  (→ collapses into `transaction(fn, retries=0)` when DEC-249 method defaults land — queue item 13).
  Isolation levels deferred until multi-driver semantics matter.
- **Errors**: catchable `throws DatabaseError`, subtyped (UniqueViolationError / ConstraintViolationError /
  ConnectionError / TimeoutError / Deadlock / SerializationFailureError / SyntaxError) — never PDO's silent
  false/null. Observability: `db.onQuery((sql, ms) => …)` + `db.timeout(ms)`.
- **Spine/LADDER**: case-1 (faithful → PHP PDO transpile). Natives `pure:false` → auto-quarantined
  from the byte-identity differential; `interp ≡ VM` holds; correctness via `tests/database.rs` (+
  live round-trips gated on `PHORJ_PG_TEST_DSN`/`PHORJ_MYSQL_TEST_DSN`, skip-loud).
- **Out of scope (userland or later)**: ORM/relations/migrations/query-builder DSL · pooling/replica
  routing/caching · compile-time SQL-vs-schema checking (needs a schema source) · Postgres
  COPY/LISTEN/NOTIFY.

## Core.Mail — native mailer (DEC-223)

**Status: SHIPPED (2026-07-15, fable run spine 4).** Design locked with the developer via
AskUserQuestion; twin-of-Core.Database architecture (where a decision matches Core.Database, the implementation
follows it verbatim). Deviations under bounded autonomy recorded as DEC-230 (REOPENABLE; re-verdicted
by the 2026-07-16 audit): `SmtpConfig.withAuth(...)` factory + `SendmailTransport.at(path)` (no ctor
default params at build time — DEC-249 now queued), `MailTimeoutError`/`MailIoError` subtype names,
`Address.of(email)`. Source: `../archive/specs/2026-07-15-core-mail.md` (the full locked spec).
**Pending amendment: DEC-265** (audit Tier 1) — SMTP will REQUIRE TLS when credentials are set
(+ an explicit opt-out knob); the transport table's "TLS-by-default (STARTTLS)" row hardens from
downgradeable-opportunistic to required-with-credentials.

- **LADDER case-2, native-only**: transpile is a hard `E-TRANSPILE-MAIL` (PHP `mail()` has no
  auth/TLS and is header-injection-prone — no faithful map; a text-only downgrade is rule-14
  forbidden). Natives `pure:false` → differential-quarantined; validated by `tests/mail.rs`
  (MIME goldens via the `file` transport; Mailpit round-trip opt-in via `PHORJ_MAILPIT_SMTP`).
- **Module split (nothing in the wind)**: `Core.Mail` prelude (`Mailer`/`Email`/`Address`/
  `Attachment`/`MailError`/`SmtpConfig` + transport constructors + prelude-local `MailResult<T>`) ·
  `Core.Native.Mail` natives + reserved `MailHandle`. Error mechanism = the prelude-wrapper exactly as
  Core.Database (natives return a result-value; the prelude throws catchable `MailError`).
- **Four transports** behind a `MailTransport` trait: SMTP (optional auth; TLS — see the DEC-265
  amendment above) · sendmail · `file` (deterministic `.eml` — the offline test transport) · `null`.
  SMTP passwords are `Secret` (redacted everywhere, the Db slice-G discipline).
- **Composition**: instance-based builder — `.from/.to/.cc/.bcc/.replyTo` (typed injection-safe
  `Address` — the #1 PHP `mail()` footgun is unrepresentable) · `.subject` · `.html(body)`
  auto-derives a plaintext alternative (`.text` overrides) · `.attachInline(cid, …)` CID images ·
  `.attach(…)` (`Attachment.fromFile`/`fromBytes`) · `m.send(e)` / batch `m.sendAll(List<Email>)`
  over a reused connection (a primitive, NOT a queue — queuing/templating is userland).
- **Typed taxonomy** `MailError`: ConnectionFailedError / AuthFailedError / RecipientRejectedError / TlsError /
  InvalidAddressError / MessageBuildFailedError / MailTimeoutError / MailIoError / Other.
- **Dependency**: `lettre` 0.11 ADMITTED (feature `mail`, non-default, non-wasm; blocking
  `SmtpTransport` — no-tokio; rustls TLS; optional DKIM). Rejected: Stalwart `mail-send` (tokio),
  hand-rolled SMTP+MIME (RFC/MIME bug surface).

## Dependency injection & attribute reflection (DI v2 / L1–L2)

**Status: DESIGN — DI v1 SHIPPED; v2 + the generic L1/L2 programme to build in the finishing wave (Ω-4 +
Ω-7).** Source: the retired `di-attributes` plan (§0 generic thesis, §3 v2 layers; folded here, original deleted — panel K14) +
`finishing-wave.plan.md`.

### The generic thesis (ruled) — build the primitive, not a bespoke DI feature

DI, controllers/routing, entities/ORM, templates, validation, serialization are the SAME shape:
**attribute-driven, whole-program-discovered metadata processors.** Build the generic primitive; each
framework feature is a *consumer* of it, not a compiler special-case.

- **L1 — the generic primitive:** compile-time attribute reflection + **reverse discovery**
  **`subjectsWith<Attr>()`** → every class/method/function/field carrying `#[Attr]`, with its structural
  metadata (type, ctor param types, methods, fields). Resolution kind (ruled): **BOTH, compile-time-FIRST**
  — the compile-time core is byte-identity-safe (discovery feeds codegen, expands to plain construction
  BEFORE backends per Invariant 5 → transpiles to ordinary PHP, NOT quarantined; missing/ambiguous/cyclic =
  COMPILE error). The runtime reflection API (`subjectsWith<A>()` callable at runtime) is a LATER layer,
  Invariant-14-quarantined when used.
- **L2 — framework libraries ride L1:** DI (`#[Injectable]`), routing (`#[Route]`), ORM (`#[Entity]`), etc.

### DI v1 — SHIPPED (slices 1–4, 2026-07-10)

Under `Core.DependencyInjection` import discipline (member-import `import Core.DependencyInjection.Injectable;` / `import Core.DependencyInjection.inject;` →
bare, OR qualified `#[DI.Injectable]` / `DI.inject<T>()` via `import Core.DependencyInjection;`; un-imported bare →
`E-INJECTED-TYPE-BARE` / `E-DI-NO-IMPORT`). `#[Injectable]` + `inject<T>()`/`inject()` → synthesized
`phorjInject<T>()` factories (`src/checker/desugar_di.rs`); default-SHARED (diamond → one instance);
single-impl interface auto-bind; `#[Provides]` static factories (precedence over `new`/single-impl);
`#[Transient]` fresh-per-use via a let-float codegen; field injection via a synthesized construction-init
(immutable-safe). Byte-identical interp ≡ VM≡php-8.5.8.

### DI v2 — DESIGN (later layers, Ω-4/Ω-7)

- **Interface binding (multi-impl / contextual):** **(B) a binding/qualifier attribute** —
  `#[Inject(FileLogger)] public Logger logger` or `#[Uses(Logger => FileLogger)]` on the subclass — is the
  **v2 default** (sound, standard = .NET `AddScoped<ILogger,FileLogger>` / Symfony bind, zero covariance
  machinery). **(A) covariant type-override** (subclass redeclares `public FileLogger logger`, narrowing
  the interface type — Liskov-safe only because injected fields are write-once) is **v2-sugar on top of B**.
  (v1 = single-impl auto only.)
- **Abstract-base flow:** an abstract class is never directly `inject`-able; its injected inputs flow into
  any concrete `#[Injectable]` subclass's dependency graph.
- **`#[Provides]` factories** for non-injectable values — shipped in v1 as a scope addition; v2 extends.
- **Generics injectables** (`Repo<T>`).
- **App-wide `#[Singleton]`** (one instance across ALL `inject` calls / process lifetime) — needs a RUNTIME
  singleton store + init ordering; NOT pure compile-time → the runtime-lifetime layer.
- **Request/session scopes.**
- **Runtime reflection API** (`subjectsWith<A>()` at runtime) — the Invariant-14-quarantined dynamic layer.
- **Field-injection cycle-breaking; lazy/proxy; decorators.**
- **Other L2 consumers:** routing (`#[Controller]`/`#[Route]`), ORM (`#[Entity]`/`#[Column]`), templates,
  validation, serialization — each a consumer of L1 discovery (feeds Ω-7's framework stack).

## Bytes.format — byte-precise formatting (DESIGN — build in Ω-3)

**Status: DESIGN, RESOLVED (developer, commit `dbc5215`) — build byte-identity-critical, multi-leg.**
Source: the retired `web-spine` plan (folded here, original deleted — panel K14). Complements `String.format` (the `%`-sprintf engine,
SHIPPED); `String.charCount` (codepoint count, `é`=1) ships alongside as a companion to
`String.length` (byte-based when this was written; codepoints since DEC-677).

**`Bytes.format(spec, [bytes…]) -> bytes`** — a SEPARATE function from `String.format`, formatting each
argument **byte-by-byte** (raw; precision truncates to exact bytes, no UTF-8 char-boundary rounding),
mirroring the `String.length`/`Bytes.length` and `String.count`/`Bytes.count` pairing.

- **Return type is `bytes`, NOT `string` — FORCED, not a preference.** `Value::Str` is a Rust `String` =
  UTF-8-validated (`value.rs:123`); a byte-precise truncation can split a multibyte codepoint → invalid
  UTF-8 → unstorable in `Str`. So the result is `bytes`; the template's literal text contributes its own
  UTF-8 bytes.
- **Byte-identity-safe by construction.** Every argument is `bytes` *by the function's type*, so the PHP
  helper always raw-truncates (plain `sprintf` `%s` on a PHP byte-string) — no per-argument type dispatch,
  correct for literal AND dynamic argument lists.
- **Rejected: type-directed `%s` in `String.format`** (string→char-safe, bytes→raw in one function). It
  has a byte-identity HOLE: PHP can't distinguish a `bytes` from a `string` at runtime (both are PHP
  strings), and per-argument static types exist only for list-*literal* args — so `bytes`-`%s` on a
  dynamic `List<union>` would char-truncate on PHP but raw-truncate on the Rust backends → `run ≠ php`.
- **Composition = NEST; the type boundary picks the direction.** A byte-exact field inside a mostly-text
  line → make the WHOLE line `Bytes.format` (text literals are just their bytes; result is `bytes`).
  Pulling a byte result into a `String.format` template requires an explicit `bytes → string` conversion
  that FAULTS on invalid UTF-8 (correct: a half-codepoint isn't text — never a silent broken string).
- **`%b` is NOT available** for this — it is already taken for binary-integer formatting (`5`→`101`).

## Transaction depth semantics

**Status: the RULE and the Rust legs SHIPPED (DEC-340, ruled 2026-07-26, built 2026-07-29). The PHP
leg is MID-SLICE and its remaining step needs a developer ruling — see the end of this section.**
Source: `2026-07-26-transaction-depth-semantics.md`.

### The bug — P1, silent data loss, reproduced live

`db.transaction(fn)` called `rollback_inner` exactly ONCE on the throw path, and `rollback` unwound
only the innermost level. So a `begin()` leaked anywhere inside the closure — including inside a helper
the closure calls — consumed that single rollback, leaving the transaction's **own** level open with
its work live. A later `commit()` from unrelated code then made it permanent, *after* the error handler
had been told the transaction rolled back.

**Correction to the register's framing, recorded because it changes how ordinary the bug is:** GR-2
described this as "leaving an outer tx open". There is **no outer transaction** in the repro — the leak
is inside the closure and the surviving work is the transaction's own. The trigger is ordinary, not an
exotic nesting scenario.

### The rule

> **Auto-rollback unwinds to the depth recorded on ENTRY** — "restore the depth I found" — not to
> depth 0.

**Depth 0 was the register's original recommendation and is explicitly REJECTED.** A caller that owns
an outer transaction (`db.begin(); db.transaction(fn);`) would have *its* transaction rolled back too,
destroying work `db.transaction` was never given authority over — trading this bug for a rarer but
worse one. That nesting case is handled correctly today, and entry-depth unwinding keeps it correct
while still fixing the leak.

### API additions

| API | Semantics |
|---|---|
| `rollbackAll(): void throws DatabaseError` | Unwind to depth 0. For the **manual** `begin`/`commit` path, where the caller does own the outermost level. **Not** what auto-rollback uses. |
| `transactionDepth(): int` | Current depth (0 = none). Depth had been unobservable from phorj — the native returned it and the prelude discarded the payload — so the invariant could not be asserted by a test or by user code. |

**Sequencing note:** `using` (DEC-364) was deliberately sequenced immediately AFTER this slice. A
leaked `begin()` is only expressible because no scope guard existed; fixing the depth arithmetic closes
the live data-loss bug but does not prevent the next leak.

### The PHP leg — a Ladder case-2 → case-1 move, in progress

`Core.Database` is not merely unimplemented on the PHP leg, it is deliberately **QUARANTINED**:
transpiling any program importing it is a clean `E-TRANSPILE-DB`. So the original plan to "emit a
savepoint helper" was incomplete — the placeholder emitter it would have replaced was **unreachable**,
because the quarantine fires first. Only lifting the quarantine makes the leg work, and that is a
case-2 → case-1 move for the *entire module*, which Invariants 14 and 16 put with the developer. The
developer has since ruled: **go for case 1.**

Two findings shaped the slice, and both came from running real oracles rather than reading code:

- `SplObjectStorage::contains()` is **deprecated as of PHP 8.5 — the transpile floor** — so every depth
  read printed a deprecation notice onto **stdout**. Lifting the leg with that in place would have
  broken byte-identity outright, in the subtlest possible way. It is now `offsetExists()`.
- Keying "unique violation" on SQLite's driver code 19 mis-classified a **NOT NULL** violation: 19 is
  the GENERIC `SQLITE_CONSTRAINT`, and the extended codes the Rust driver keys on are **not exposed
  through PDO's `errorInfo`**, so on SQLite the message is the only discriminator. A handler catching
  the wrong error type is exactly the silent downgrade this work exists to prevent.

**The real blocker was never savepoints — it is the ERROR CONTRACT.** The Rust legs reconstruct a
7-kind taxonomy and every native returns `DatabaseResult.Ok/Err` which the prelude turns into a typed
throw; the PHP emitters were raw PDO calls with zero mapping. Lifting as-is would mean
`catch (UniqueViolationError)` never matches and `db.transaction(fn, retries)` — which retries only
`SerializationFailureError` — silently never retries. That is the same forbidden downgrade relocated
from "no transactions" to "wrong error types", which is worse because it looks like it works.

**Step 1 BUILT** — `__phorj_db_classify` maps a real PDO exception onto the same 7-kind taxonomy with
the same `<<Kind>>` marker the prelude already parses, driver-agnostic SQLSTATE first. An unmatched
error stays UNTAGGED deliberately, mapping to the base `DatabaseError` exactly as an unmatched Rust
error does; inventing a kind would be worse than staying generic. A drift guard asserts the PHP
classifier can still produce every kind the Rust side tags.

**Step 2 STARTED, then STOPPED — and the earlier estimate was wrong.** It was described as "~20
emitters; mechanical". That is false: three emitters are outright placeholders, and most of the rest
are *wrong* rather than merely unwrapped. The reason is a genuine design mismatch — phorj's `Statement`
binds onto a SHARED raw handle in place and returns it (a deliberate DEC-266 allocation lever), while
PDO's `bindValue` needs a 1-based index, so the PHP twin must carry its own parameter accumulator and
positional counter, and `prepare` must return a **wrapper object** rather than a bare `PDOStatement`.
That wrapper's shape determines what every other emitter can assume.

> **Open: step 2 needs a design ruling before it is written.** Recommended shape, NOT ruled: a
> `__phorj_db_stmt` wrapper holding `[PDOStatement, sql, params[], nextIndex]`, with `prepare` returning
> it, the bind family appending, and `query`/`exec`/`executeMany` calling `execute($params)` — which is
> also what makes `executeMany` expressible at all.

**Step 3 also needs a ruling:** the `decimal` mapping. Ints and floats are NOT a problem (PDO+SQLite
returns native `int`/`float` — an earlier assumption to the contrary was wrong), but a `NUMERIC` column
returns float `19.99` where phorj `decimal` is exact fixed-point. Bind and fetch decimals as TEXT and
reconstruct exactly, or accept float on the PHP leg and disclose it.

**Then** `E-TRANSPILE-DB` can be flipped off. The DIFFERENTIAL quarantine stays regardless — it rests
on its own separate reason (live DB I/O is not byte-identical across drivers), which none of this
changes.

One property is pinned by test and worth keeping: **only `PDOException` is caught.** A `TypeError` or a
bug in an emitted expression is not a database error, and laundering it into `DatabaseResult.Err` would
let a real defect be caught by `catch (DatabaseError e)` and misreported.

## Rich `Request` — bags, uploads, eager vs lazy parsing

**Status: SHIPPED — DEC-331 D8, ruled 2026-07-23, built 2026-07-24, three-leg byte-identity-green.**
Source: `2026-07-23-rich-request.md`.

### The type

`Request` is a native-backed class that REPLACED the thin original.

| member | type | notes |
|---|---|---|
| `method` | `string` | uppercase |
| `path` | `string` | decoded path, no query |
| `query` | `ParamBag` | first-wins `.get`, plus `.getAll` |
| `headers` | `HeaderBag` | **case-insensitive** keys (ParamBag keys are case-SENSITIVE) |
| `cookies` | `ParamBag` | split on the FIRST `=` |
| `form` | `ParamBag` | urlencoded + multipart fields |
| `files` | `FileBag` | `get(k): UploadedFile?`, `getAll(k)` |
| `body` | `RequestBody` | `.bytes()`, `.text()`, `.json(): Result<Json, JsonError>` (memoized) |
| `attributes` | `AttrBag` | `string → string`; the ONE mutable bag — middleware scratch **and** route params (PSR-7 convention) |
| `localPort` | `int` | the port the request arrived on (DEC-655), `0` when unknown (DEC-690): under `phg serve` the listener's port, which with `ServeConfig(port: 0)` is the one the OS picked; `0` for `Request.fake`. `withLocalPort(port)` sets it for a test, the other withers keep it. On PHP it is `$_SERVER['SERVER_PORT']` under nginx with php-fpm and under `php -S`, and `0` elsewhere: Apache and Caddy may take that value from the request's `Host` |

Two names in that table were **forced by language rules, not preference**, and are recorded rather
than silently absorbed: `Body` is built as **`RequestBody`** because a bare `Body` would capture user
classes under the injected-type discipline (the FS-taxonomy / DEC-202 precedent); and `get(k, default)`
is built as **`getOrDefault(k, fallback)`** because `E-OVERLOAD-RETURN` forbids return-type-differing
overloads (the `Core.Map.getOrDefault` precedent).

Uniform bag API: `.get(k): string?` · `.getOrDefault(k, fallback): string` · `.has(k): bool` ·
`.all(): Map<string, List<string>>`. **Query and form values are always `string`** — the caller
coerces. `UploadedFile { name, size: int, contentType: string, bytes(): Bytes }`, with a **256 KiB
temp-spill threshold** and `ServeConfig.maxBodySize` as the cap.

A spilled body lives as long as its request: its file has no name on the disk, its space is freed when
the request ends, and reading it later (a `Request` kept in captured state) is a fault, on every leg that
serves. A body the web entry made itself lasts as long as the handler.
Uploads spill behind **deterministic integer handles — the temp path never enters a phorj value**,
which is what keeps Invariant 10 intact. `body.json()` goes through the always-registered
`Core.Native.Http.jsonParse`, so with the `json` feature off it is a flag-naming fault rather than a
method that silently vanished.

`Request.fake(method, target)` plus `withHeader`/`withCookie`/`withBody` withers exist so handlers can
be unit-tested without a socket. **The withers REBUILD from the original raw target, header lines and
body through the same parse** — one parsing story, and decode is never round-tripped. CR/LF in a
header name or value FAULTS.

### Eager vs lazy

`ServeConfig.requestParsing = RequestParsing.Eager (default) | RequestParsing.Lazy` — an **identical
handler API**; only WHEN parsing happens changes. Eager 400s malformed input before the handler runs;
lazy surfaces bad input at the access point as `null` or a canonical fault.

**Why lazy is sound:** one request = one worker thread = one heap, and the `Request` never crosses
threads, so parse-on-first-access cached in a `OnceCell`-style slot is observationally immutable.

### Backends

Construction happens native-side in the serve loop, and both engines call the same native builder — so
interpreter ≡ VM by construction. For transpile, `Http.serve` is already native-only, so `Request`
exists only behind serve and adds **no new transpile surface**; the TYPE still transpiles as a class
shape for code that merely mentions it.

### Recorded deviations and deferrals

- `Router.handle` now **MUTATES its argument** (route params into `attributes`) rather than copying
  via the old `withParams` — a deliberate change, recorded.
- A multipart content-type with an EMPTY body parses to empty form/files: **no body ≠ malformed body**.
  The multipart part cap is 1024, and over-cap is malformed, deliberately.
- **Superglobal lift mappings are DEFERRED.** The lifter recognizes no `$_GET`/`$_POST`/`$_FILES`/
  `getallheaders()` today, so the spec's "where already recognized" was vacuously satisfied. A faithful
  mapping needs an ambient→parameter transform — the enclosing function must gain a `Request` param —
  which is a design slice of its own.
- **Perf, honestly recorded:** the initial `queryparse` microbench was a HARD-FLAGGED ~8× loss against
  an idiomatic PHP full-request parse. It was then fixed rather than suppressed — DEC-338's nativized
  `Request.parse` moved it from 0.10× to ~0.88× (near parity, ~9× faster); a WIN over PHP is **not**
  claimed, and the exact ratio remains owed on the dev-box harness.

## Entry kinds, `Http.ServeConfig`, and inbound TLS

**Status: SHIPPED — DEC-331 Slice 3 (D1/D4/D5/D6/D7), ruled 2026-07-23, completed 2026-08-29.**
Source: `2026-07-23-entry-kinds-serve-tls.md`. The per-slice BUILD STATUS ledger that spec carried is
SLICE-STATE-class content and deliberately does not travel here; the archive README's row records the
final status. This slice contained the cluster's **two breaking changes**: `respond(bytes)` retired,
and bare `#[Entry]` now requiring `kind:`.

### The surface

```phg
#[Config]
function serveConfig(): Http.ServeConfig {
    return new Http.ServeConfig(host: "0.0.0.0", port: 8443,
                                cert: "certs/site.pem", key: "certs/site.key");
}

#[Entry(kind: EntryKind.Web)]
function web(Http.ServeConfig cfg, AppSettings app): void {
    Http.serve(cfg, function(Request req): Response {
        return Response.text("{app.greeting} {req.path}");
    });
}
```

**The kind is an INJECTED enum variant** (DEC-337), reached QUALIFIED and import-gated — `import
Core.Runtime.EntryKind;` then `kind: EntryKind.Cli`. A bare `kind: Cli` is `E-INJECTED-VARIANT-BARE`
("nothing in the wind", like `Option.Some`); an unimported `EntryKind.Cli` is `E-UNIMPORTED`; the
fully-qualified `Core.Runtime.EntryKind.Cli` is self-gating. It is a compile-time-only marker
(Invariant 5).

### The rulings

- **D1 — roles and config.** Active kinds `Cli` and `Web` (and `WebStart`, below); `Desktop`/`Mobile`/`Worker`/`Embedded` are
  RESERVED — recognized and parsed, refused with `E-ENTRY-KIND-RESERVED`. Config arrives as **typed
  entry parameters** (DEC-318 injection): the parameter TYPE is the config declaration, so nothing is
  named twice. `#[Entry]` and `#[Config]` work on class static methods too. Precedence, highest
  first: **CLI flag > env var > `#[Config]` provider > `phorj.json` static block > attribute inline
  default.** Injection happens in DECLARATION order, and every unresolved parameter gets its own
  `E-CONFIG-MISSING`.
- **The run-once start (DEC-761).** `#[Entry(kind: EntryKind.WebStart)] function start(): T` is run once by
  `phg serve`, before the `Web` entry, which every worker runs. A program with one declares its `Web` entry
  with a parameter of type `T`, and each worker receives a copy of the value. `T` is plain data: `string`,
  `int`, `bool`, `bytes`, `List` and `Map` of them; anything else, a parameter that is not `#[Config]`, a class
  method, or a missing `Web` entry is `E-ENTRY-SIG`. A fault in it stops the server before it listens.
- **D4 — `Http.ServeConfig`**, the runtime's contract as ordinary stdlib source. **Every field is
  NULLABLE and defaults to `null`, which means UNSET** (amended by DEC-475, 2026-09-05): `host?`,
  `port?`, `workers?`, `timeout?`, `cert?`, `key?`, `serverName?`, `maxBodySize?`, `tlsMinVersion?`,
  `requestParsing?`. The EFFECTIVE defaults are applied where each value is consumed —
  `host="127.0.0.1"`, `port=8080`, `workers=<cores>` (`0` is that same AUTO sentinel written by
  hand), `timeout=30s`, `maxBodySize=8_388_608`, `tlsMinVersion="1.2"`, `requestParsing=Eager`.
  **App settings are a SEPARATE injected parameter and are never mixed into `ServeConfig`.**

  Why nullable rather than defaulted-in-place: a field carrying its default value is
  indistinguishable from one the program never wrote, so `phg serve` could not tell a deliberate
  setting from an absent one. Two things follow that the previous shape could not express — the
  ruled `timeout: 0` ("no timeout") is now sayable, where before it WAS the class default and read
  as unset; and a CLI flag overriding a value the program wrote by hand is announced, where before
  the override notice fell silent whenever the two happened to agree.

  **Range validation ships with it** (`E-SERVE-CONFIG-RANGE`, checked before the socket binds):
  `port` 0..=65535 (0 = a free port the OS picks, named by the startup banner and `req.localPort`;
  DEC-655, 2026-12-10 — it was 1..=65535), `workers` >= 0, `timeout` >= 0 seconds, `maxBodySize` >= 1 byte. A value outside
  its range is refused rather than reinterpreted — which only became possible once `null` carried
  "unset", since refusing a nonsense number previously meant refusing the class default too.
- **D5 — one handler model (BREAKING).** The typed `(Request): Response` is THE web handler — as the
  **closure passed to `Http.serve(cfg, handler)`**, not as the entry itself. A `Web` entry is a
  `(): void` closure FACTORY. `respond(bytes): bytes` and the `handle(Request): Response` entry are
  RETIRED; an unservable program is refused at startup with `E-SERVE-NO-HANDLER`. Immutable
  `Response` makes "headers already sent" structurally impossible.
- **D6 — role-mismatch UX.** `phg run` on a Web-only program (and `phg serve` on a Cli-only one) is
  `E-NO-ENTRY-FOR-ROLE`, naming the missing role, the declared one and the verb that works. On an
  interactive terminal it then offers to run it, **defaulting to NO**; a pipe or CI gets the error and
  a non-zero exit and is **never blocked on stdin**.
- **D7 — inbound TLS.** Native-only, inheriting `E-TRANSPILE-SERVE` (ladder tier 2: a loud refusal,
  never a silent downgrade to PHP's built-in server). HTTPS enables **iff BOTH `cert` and `key`** are
  set — there is no `--tls` flag and no switch — with `tlsMinVersion` as the floor. Terminating TLS
  only, via rustls behind the non-default `http-server-tls` feature.

### One deliberate deviation from D7's surface text

D7's "iff BOTH are set" is **NOT** read as "a lone `cert` means plain HTTP". A lone `cert` or `key` is
`E-SERVE-TLS-INCOMPLETE`. The literal reading is a silent downgrade to clear text on a port the
operator believes is encrypted — a security footgun of exactly the shape the header-injection guard
was written about. **Do not "fix" this back toward the spec sentence.** Ruled and deferred alongside
it: HTTP→HTTPS redirect, HSTS, certificate hot-reload, mTLS.

### The diagnostics this slice names (panel K6)

`E-SERVE-NO-HANDLER` (D5), `E-NO-ENTRY-FOR-ROLE` (D6), `E-SERVE-TLS-INCOMPLETE` (the deviation above),
`E-SERVE-TLS-DISABLED` (a `cert`+`key` pair on a build without `http-server-tls`), `E-SERVE-TLS-CERT`
(an unreadable or malformed certificate/key), `E-SERVE-TLS-MIN-VERSION` (a `tlsMinVersion` outside `1.2`/`1.3`),
`W-SERVE-CONFIG-OVERRIDDEN` (a `ServeConfig` field overridden by a flag — §SERVE-CONFIG-PROVENANCE),
and — from the test surface this slice's harness work touched — `E-TEST-OUTSIDE-TESTS`: a `test` item
reaching `run`/`transpile`/`build`; `phg check`, `check --json` and the LSP accept a document that
declares one (DEC-486). Every code has a `phg explain` entry (ratcheted).

### Checker and CLI rules

1. Multiple entries are allowed **iff their kinds differ**; two of the same kind is
   `E-DUPLICATE-ENTRY-KIND`. `Cli` and `Web` may coexist in one program.
2. Every entry parameter must resolve to exactly one `#[Config]` provider (or a precedence-chain
   source) **by type**; ambiguity or absence is a compile error naming the type. A GENERIC parameter
   type is accepted — it keys on the bare head, so `Map<string, string>` resolves. (A filter that
   rejected generics deleted a working surface and was reverted; the resulting sharp edge — two
   `Map<…>` providers colliding under one key — is DEC-455.4, **pending a ruling**.)
3. `phg run` selects the `Cli` entry, `phg serve` the `Web` entry; otherwise D6's mismatch UX.
4. **Bare `#[Entry]` is `E-ENTRY-KIND-REQUIRED`** — DEC-191 signature inference is retired.

### Backends

Roles and config are host-side (the CLI and the serve loop), so interpreter ≡ VM by construction.
`Cli` entries transpile as before; a **call** to `Http.serve` hits `E-TRANSPILE-SERVE`. That refusal is
keyed on the CALL — an earlier version of this text said `Web` *entries* hit it and called that
"already the rule", and both halves were false.

**Still unbuilt from this slice:** the env and `phorj.json` tiers of the precedence chain. Their
env/CLI reads are runtime reads inside a spine DEC-318 keeps pure, so for a `Cli` entry the PHP leg
would have to read the same sources or Invariant 1 breaks, and an env-reading example is not a
deterministic input (Invariant 10). That parity story needs a ruling before it is built.

## Response-side header injection guard

**Status: SHIPPED — DEC-363, ruled 2026-07-26, built.** Source:
`2026-07-26-response-header-injection-guard.md`; original analysis
`docs/research/2026-07-25-completeness-register.md` §7.3. Code: the `HeaderSafety` class in
`src/cli/http_header_prelude.rs`.

**The vulnerability this closes.** `Response.withHeader(name, value)` interpolated BOTH arguments
straight into a header line with zero validation, `Cookie.render()` did the same for its string
fields, `serialize()` CRLF-joined the lines, and `respond_once` returned the handler's bytes verbatim —
so no Rust-side serializer existed that could re-validate. A CR/LF payload in a header value therefore
terminated the head early and appended a second body while `Content-Length` still described the first,
making this a **request-smuggling / desync primitive**, not merely response splitting. The header NAME
was equally unvalidated. What raised its priority was the asymmetry: the request side
(`src/ext/http_client/natives.rs`) had rejected CR/LF in names and values all along.

### The rule

> Guard **in the phorj prelude**, as a panic-class fault, at `Response.withHeader` and at the `Cookie`
> constructor. Rejected class: **CR, LF, NUL** in any value, plus **`:`** in a header name. Diagnostic
> wording mirrors the request-side gate: ``header `{name}` contains a forbidden character``.

Three of `Cookie`'s six fields need guarding — `name`, `value`, `cookiePath`; the other three are
`bool` and cannot carry CR/LF/NUL.

**Why the prelude, not Rust.** One implementation in phorj source means all three legs (`run`,
`run --tree-walker`, transpiled PHP) behave identically *by construction*. A Rust-side guard in
`respond_once` was REJECTED because `phg build --php` never executes `respond_once` — the PHP leg would
have stayed fully exploitable, which is an Invariant-1 breach and a security asymmetry between two
supported deployment paths.

**Why the `Cookie` constructor, not `render()`.** Every builder (`path()`, `secure()`, `httpOnly()`,
`partitioned()`) re-constructs via `new Cookie(...)`, so the constructor is one chokepoint covering all
three string fields and all four builders.

**Why panic-class, not a checked throw** — settled by evidence rather than taste. `respond_once`
already documents and implements "a runtime fault degrades to a 500 — never a panic", and the server is
resilient by design, so a fault here is *a 500 on that one request, never a server kill*. It is
therefore not a remote DoS vector, which was the only real argument for making the builders throw; and
keeping them non-throwing avoids rippling `throws` into every handler and every `examples/web/` file.

**Rejected, recorded so it is not re-litigated:** guarding only in `serialize()`. One chokepoint,
covers future fields, still byte-identical — but it fires at respond time, so the diagnostic cannot
name the `withHeader` call that built the bad value. Worse debugging for identical safety.

**Amended 2026-10-08 (audit A1, `2a20ee85`) — `serialize()` checks too, in ADDITION, not instead.**
The builder guard left a hole. The public constructor `new Response(status, body, lines)`, and
`status()`, which re-constructs from the stored lines, put raw lines on the wire unchecked. So
`serialize()` now runs `HeaderSafety.requireLine` over every line (a CR/LF/NUL fault naming the text
before the first `:`). The builder guard stays, so its fault still names the `withHeader` call. The
rejection above is therefore about choosing serialize-ONLY, and it still stands.

**Widened 2026-12-22 (DEC-568 (a)): three shapes that need no CR/LF.** `serialize()` also faults on
- a line that STARTS with a space or tab, which an obsolete-line-folding parser reads as a continuation of
  the previous header;
- a line with no `:`;
- a `Content-Length` or `Transfer-Encoding` line (any case, blanks before the `:` ignored): `serialize()`
  writes its own `Content-Length`, and a second word on where the body ends lets a proxy and a client split
  the same bytes differently.

`withHeader` faults on the first and the third at the call, and `HeaderSafety.isValidName` is false for such
a name. A `Cookie` name is not a header name: `Content-Length` stays a legal one.

An empty name (`: value`) is the same class: `serialize()` and `withHeader` fault, `isValidName("")` is
false.

**Cookie attributes (DEC-581).** The `Cookie` constructor also faults on `;`, `,` or a blank (space, tab,
vertical tab, form feed) in `name`, `value` and `cookiePath`, the set PHP's `setrawcookie` refuses, and on
a `name` that is empty or holds `=`: a `;` in a value ends it and starts an attribute, so user input could
set `Domain` or drop `HttpOnly`. The fault names the cookie, never its value. A program encodes such a
value first; `HeaderSafety.isValidCookieName` / `isValidCookieValue` answer without a fault.

### Two ruled extras

1. **NUL joins the rejected set on BOTH sides.** The request-side gate rejected CR/LF but not NUL,
   while PHP's own `header()` does reject it; the request side was widened in the same change so the
   two gates stay identical and a known header-truncation trick is closed.
2. **Pre-check helpers ship** — as `HeaderSafety.isValidName(string): bool` and
   `HeaderSafety.isValidValue(string): bool` (`src/cli/http_header_prelude.rs`). ⚠ The ruling text said
   `Http.isValidHeaderName`/`isValidHeaderValue`; the SHIPPED spelling differs, recorded as CD-12 in
   the register. This section carried the ruled names verbatim when the spec was folded on 2026-09-02
   and a milestone panel caught the SSOT advertising an API that does not exist. Because a violation is a 500 rather than a 400, a handler
   holding user-derived input would otherwise have no way to validate first and return a clean 400.
   These make the 400 path expressible without making the builders throw.

---

# Part V — Build & distribution (M2.5)

> **Dependency-claim correction (applies to all three sections below):** these specs predate the
> [dependency policy](#external-dependency-policy) and describe the artifact as "std-only /
> zero-dependency". The accurate current framing: the **hand-rolled object-format readers, container,
> CRC-32, SHA-256 stay std-only by policy** (no `object`/`goblin`/`sha2` in code that runs inside the
> artifact), while the *crate as a whole* ships the vetted feature-gated deps (14 by default of 17 admitted — see §External dependency policy). The
> tooling-exemption principle (§ boundary below) is unchanged and remains the governing test.

## phg build master design

**Status: ADOPTED architecture — Phases 1–3a SHIPPED (see the two sections below); Phase 3b
(signing + macOS stubs) DEFERRED.** Source: `2026-06-16-m2.5-phorj-build-design.md`.

### Goal

`phg build foo.phg` produces a self-contained executable that runs `foo.phg` on the VM with no
Phorj install on the user's machine — Linux (gnu+musl, x86_64+aarch64), Windows (x86_64), macOS
(x86_64+aarch64). Non-goals at design time: argv/exit-code surface (later shipped as language
features), multi-file bundling pre-M5, replacing the transpiler.

### The unifying decision — payload is a named **section**, never an appended overlay

A raw overlay (bytes after EOF + footer) works on ELF/PE but is a **dead end on Mach-O**: arm64
macOS mandates a code signature at exec, the signature must be the last content in the file, and
anything appended after it invalidates it. Therefore: **the payload is always a named section in the
host object format** — `.phorj` on ELF and PE/COFF, `__PHORJ,__source` on Mach-O — added with
`llvm-objcopy --add-section`. A section lives *inside* the signed region, so one mechanism is
Authenticode- and `codesign`-compatible everywhere. The invariant is **section-first, sign-last**.
One uniform model: *locate a named blob inside my own image → validate → run it*; only retrieval
(object-format parsing) differs per OS, and that reader is hand-rolled std.

### The payload container (forward-compatible)

A **versioned, CRC-guarded container**, not raw source — so "embed source" can become "embed
bytecode", gain argv/exit metadata, or add compression without a format break. Little-endian:

```
 off  size  field
   0     8  magic             = "PHORJ\0\0"
   8     2  container_version = 1
  10     2  header_len        = 32     (may grow; old readers skip unknown tail)
  12     1  payload_kind      0=source_utf8  1=bytecode(future)
  13     1  compression       0=none  1=deflate(future)  2=zstd(future)
  14     1  encryption        0=none
  15     1  flags             bit0=has_argv_spec  bit1=has_exitcode
  16     8  payload_len (u64)
  24     4  payload_crc32
  28     4  header_crc32      (of bytes [0..28))
  32   var  payload
```

Reader contract: locate section → absent ⇒ behave as the normal CLI (fall-through) → check magic →
`header_crc32` (guards against trusting a garbage `payload_len`) → bounds-check → `payload_crc32` →
refuse newer `container_version` → dispatch on `payload_kind`. Any failure **falls through to the
normal CLI; never panics**.

**v1 payload = the `.phg` source text.** The binary already contains the full
lex→parse→check→compile→VM pipeline, so it re-runs the source at startup (~17µs — negligible). This
avoids a fragile hand-rolled bytecode serializer that would track every `Op`/`Value`/desc change —
a *fourth* coupled match surface beyond the three in `docs/INVARIANTS.md`. Source→bytecode is later
a `payload_kind` flip, not a format change. Documented limitation: the source is recoverable from
the artifact (acceptable v1; bytecode raises the bar later).

### Orchestration — the stub-registry model

`phg build` does not invoke a compiler at build time in the end state: CI builds one **runtime
stub** per target per release (a phorj with no embedded section), publishes them with a hash
manifest **baked into the phg binary**; `phg build` validates the program first (fail with
diagnostics, emit nothing), fetches the stub from cache-or-registry, embeds the container, `chmod
+x`. The **host-target stub is the running binary itself**, so building for your own OS is offline
from first run. Optional `--sign` shells out to platform signers with user credentials (default =
runnable unsigned; ad-hoc on macOS so it launches). **Signing without a Mac:** `rcodesign` performs
macOS sign + notarize + staple *from a Linux runner*. Because the embedded payload changes the file
hash, **CI cannot pre-sign final PE/Mach-O artifacts** — CI signs stubs; final-artifact signing is
the opt-in `--sign` step.

**Cache key includes the phg binary's own hash**, not just the triple — otherwise a stale stub
embeds your source into an **old VM**, silently breaking the parity spine (`docs/INVARIANTS.md` #1)
at the distribution layer. This is decision B-6, load-bearing across all three phases.

### The std-only ethos boundary

*The produced binary and the runtime code stay std-only; everything that builds, embeds, signs, or
ships an artifact is host build-tooling and exempt.* Inside the line: the VM, the hand-rolled
object-format readers, container + CRC-32 (+ later SHA-256). Outside: `zig`/`cargo-zigbuild`,
`llvm-objcopy`, `rcodesign`, `osslsigncode`, CI, `curl`. **Test: does it end up linked into the
artifact or its runtime?** No → exempt. Watched leakage risk: pulling `object`/`goblin` in to *read*
the section (that code runs inside the artifact) — forbidden; the reader is hand-written std.

### Master decisions log

| # | Decision | Choice | Rationale |
|---|---|---|---|
| B-1 | Embedding | Named section, not overlay | Only sections are signing-compatible on Mach-O; uniform across formats |
| B-2 | Payload (v1) | Source text | Full pipeline already in the binary; avoids a 4th coupled match surface |
| B-3 | Container | Versioned + dual-CRC + reserved fields | Forward-compat: format evolution = value flips, not breaks |
| B-4 | Section tooling | `llvm-objcopy` (rustup `llvm-tools-preview`) | One tool, all three formats, from Linux |
| B-5 | Orchestration | Stub registry (CI builds/signs once per release) | Instant builds, offline-once-cached, signing-ready (bun/deno model) |
| B-6 | Cache key | Includes the phorj **binary hash** | A stale stub breaks the parity spine at distribution |
| B-7 | macOS signing | `rcodesign` from Linux | No Mac in the pipeline; Notary API is HTTPS |
| B-8 | Final signing | Opt-in `--sign`; default runnable unsigned | Payload changes the hash ⇒ CI can't pre-sign finals |
| B-9 | std-only boundary | Artifact/runtime hand-rolled; build tooling exempt | "Does it link into the artifact?" |
| B-10 | Phasing | ELF-only P1 → cross P2 → CI+signing P3 | Each phase a strict subset of one architecture; no rework |
| B-11 | argv/exit | Not in v1 (documented) | No language surface existed yet (since shipped) |

## Phase 2 cross-OS builds

**Status: SHIPPED (v0.4.0) — Linux (x86_64-musl, aarch64-gnu/musl) + Windows (x86_64-gnu) cross
builds; Mach-O/fat readers shipped fixture-tested, macOS stub production deferred to 3b.** Source:
`2026-06-16-m2.5-phase2-cross-os-design.md`.

### Module structure — `bundle.rs` → `bundle/`

Phase 2 roughly tripled the module; a single 700+-line file mixing three binary formats, CRC logic,
and subprocess orchestration does too much. Split into focused, independently-testable units:
`mod.rs` (public surface) · `container.rs` (magic/CRC/encode/decode, moved verbatim) · `section.rs`
(`find_section` — the magic-sniffing dispatcher) · `elf.rs` / `pe.rs` / `macho.rs` (per-format
minimal section lookup) · `cross.rs` (orchestration + cache; named to avoid confusion with Cargo
build scripts).

`find_section` sniffs leading magic (`7F ELF` / `MZ` / `CF FA ED FE` Mach-O-64-LE / `CA FE BA BE`
fat-BE) and delegates; unknown magic → `None` → normal CLI, never panics. All readers do **minimal
section lookup, not full parsing**, with `checked_add`/`checked_mul` on every offset — adversarial
input returns `None`, never overflow-panics (EV-7). The per-format field-offset walkthroughs (PE:
`e_lfanew`→COFF header→40-byte section headers matching `.phorj`; Mach-O: load-command iteration to
`LC_SEGMENT_64`/`__PHORJ,__source`; fat: BE header, recurse per slice) live in the source file and
in `bundle/*.rs` itself — each offset pinned by a fixture during TDD. `embedded_source()` dispatches
via `find_section` on the *running image's own* format — which is why all reader arms shipped even
though the macOS stub is deferred.

### Cross-build orchestration & the stub cache

No CI in Phase 2 ⇒ **build the stub locally on demand, then cache** — the natural precursor to
Phase 3's download-and-cache (same cache, same embedding). Driver: **`cargo-zigbuild`** + zig
(pinned 0.16.0) — it owns the rustc→zig linker plumbing, glibc floor pinning, and windows-gnu/musl
link config; preferred over a bespoke `zig cc` wrapper. Stub builds run with
`RUSTFLAGS=--cap-lints=warn` **on the subprocess only**, so the tracked `[lints]
warnings = "deny"` can't fail a cross build on a target-specific lint without editing the manifest.
Cross targets require a **source checkout** in Phase 2 (a distributed binary errors precisely,
pointing at Phase 3); the host build reuses the running binary and needs no source. Missing rustup
target → a precise `rustup target add <T>` error, not a cryptic cargo failure.

Cache layout: `${XDG_CACHE_HOME:-~/.cache}/phorj/stubs/<key>/<triple>/phg[.exe]`, `<key>` =
**FNV-1a-64 of the running phg binary's own bytes** — any source/VM change ⇒ different bytes ⇒
cache miss ⇒ rebuild (B-6). FNV, not SHA-256, deliberately: a cache key is not a security boundary;
a collision's blast radius is local + recoverable (P2-3). (Contrast Phase 3a, where download
integrity IS a security boundary and gets a real hash.)

### Phase-2 decisions log (kept — several are trap-documenting)

| # | Decision | Choice / lesson |
|---|---|---|
| P2-1 | Scope | Linux+Windows real stubs now; macOS reader-ready/stub-deferred (needs `rcodesign` + a macOS SDK) |
| P2-2 | Structure | `bundle/` split per format behind one `find_section` |
| P2-3 | Cache key | FNV-1a-64 of host phorj bytes (identity, not security) |
| P2-4 | Provisioning | Local on-demand `cargo-zigbuild` + cache |
| P2-5 | Driver | `cargo-zigbuild` + pinned zig |
| P2-6 | Lints | `--cap-lints=warn` on the subprocess only |
| P2-7 | Outputs | host/single → `-o` or `./<stem>[.exe]`; `--all` → `dist/<stem>-<target>[.exe]` |
| P2-8 | Robustness | Checked arithmetic everywhere; endianness-explicit readers (LE Mach-O bodies vs BE fat headers is the trap) |
| P2-9 | Sourceless cross | Precise error pointing at Phase 3 |
| P2-10 | `--all` host naming | `dist/<stem>-<host-triple>` (resolved from `rustc -vV`), never a literal `-host` |

**Resolved risk worth remembering (F5):** `llvm-objcopy --set-section-flags <n>=noload,readonly` is
**required on PE**, not cosmetic — without it, `--add-section` writes a section header with zero raw
data and the embedded program is silently lost. An earlier attempt to *skip* the flags on PE (on an
unverified theory) was itself the bug; the flags apply unconditionally on ELF+PE, verified by the
tier-2 Windows round-trip against a real `cargo-zigbuild` PE — fixture tests could not catch this
(they don't invoke `llvm-objcopy`). **Standing caveat:** the Mach-O/fat readers have only
synthetic-fixture validation — fixture leakage (a self-consistent-but-wrong offset shared by fixture
builder and reader) would pass unit tests yet fail on a real Mach-O; the deferred macOS-stub session
MUST re-verify offsets via a real tier-2 dump round-trip before shipping Mac binaries.

Test strategy (3 tiers, all still the pattern for this area): (1) offline synthetic-fixture reader
tests incl. adversarial truncation/overflow/wrong-endianness; (2) toolchain-gated real-binary
round-trips (`cargo-zigbuild` → embed → `--dump-section` → decode == source), graceful skip when
tooling is absent; (3) native execution where the host can run the artifact (musl on this box ⇒
full byte-identity vs the VM across the gnu→musl libc boundary).

## Phase 3a stub registry

**Status: SHIPPED (2026-06-28) — `bundle/sha256.rs`, `bundle/manifest.rs`, `build.rs`, the
`cross.rs` 3-way branch, CI as `.github/workflows/stub-registry.yml` (the spec's `release.yml` name
was taken by the human-archive workflow). Phase 3b (signing + macOS stub) remains DEFERRED.**
Source: `2026-06-17-m2.5-phase3a-stub-registry-design.md`.

### Goal & the seam

A **distributed** phg binary (no source checkout) can cross-build by **downloading a prebuilt stub**
from a CI registry, verifying it against a **baked sha256 manifest**, caching it, and embedding —
closing Phase 2's P2-9 limitation. `build_stub`'s miss path becomes a 3-way branch: cache hit →
return; inside a phorj checkout → build locally (Phase 2); else → `download_stub`.
Everything downstream is unchanged — a downloaded stub is interchangeable with a locally-built one.
The host build never downloads.

**Amended 2026-10-08 (audit A4, `395b52ef`; panel round 1).** Three things changed:
- **"A checkout" is now recognised positively.** "`Cargo.toml` present" let any Rust project qualify,
  so `phg build --target` there ran that project's cargo build and cached the result as the stub.
  Now the running `phg` must live under `<cwd>/target/`, `<cwd>/Cargo.toml`'s `[package]` must be
  named `phorj`, and the resolved `target` must sit directly inside the resolved cwd. That last
  condition came from the panel: a `target` symlinked into a real checkout passed the first two.
  A `CARGO_TARGET_DIR` build therefore takes the download branch.
- **A cache hit is re-verified.** Every published stub carries a `<stub>.sha256` sidecar. A hit is
  re-hashed against the sidecar, and off a checkout also against the baked manifest. A mismatch
  refills the cache, publishing the sidecar before the stub. Nothing is ever deleted.
- **The embed payload is staged in an owner-only directory** (`crate::tempdir`), not at a
  `<pid>`-named path in the shared temp dir.

### Download-and-cache client

manifest lookup (miss → precise "no prebuilt stub … needs the `phg` built in a phorj checkout" error) → resolve base →
fetch to a **temp file in the same directory** (same-fs rename) → **verify sha256 on the temp file**
→ only then atomic-rename into the cache. A corrupt/tampered/partial download never poisons the
cache; the cache stays keyed on the phorj-hash path, so a rebuilt phorj re-downloads (B-6). All
failure modes are precise, embed nothing, exit 1 — the sha256-mismatch message ("refusing to embed")
is the parity-spine refusal.

**Transport:** std has no TLS, so HTTPS shells out to **`curl`** (`-fSL --proto =https
--proto-redir =https` since 2026-10-08; the original `=https,http` allowed a plaintext hop) —
host tooling, exempt exactly like zig/objcopy; `PHORJ_CURL` override mirrors `PHORJ_OBJCOPY`.
`file://`/local paths use `fs::copy` — the **hermetic test seam** (fixture-dir registry, no network,
no curl). Registry base defaults to `{CARGO_PKG_REPOSITORY}/releases/download/v{version}/`
(single-sourced via the `repository` field); `PHORJ_STUB_REGISTRY` overrides. Asset name
`phg-stub-<triple>[.exe]` is a constant shared by client and CI (a rename touches both in one
commit).

### Integrity — why a real hash here (unlike the cache key)

The artifact is an **executable**, and a wrong stub silently embeds your source into a mismatched
VM — breaking the parity spine at the distribution layer. Integrity is a real security boundary
(unlike the FNV cache key, which is identity-only): **`bundle/sha256.rs`** is a hand-rolled
FIPS 180-4 SHA-256 (~70 lines std, known-vector tested) — same hand-rolled-std ethos as the CRC-32,
honoring the reader-side std-only line. The manifest is tolerant line-based text
(`<triple> <sha256-hex>` + optional `version` sanity line); verified downloads must match exactly.

### Manifest baking — the circularity break (P3-3, the clever bit)

A stub IS a phg binary; if the manifest were compiled into *every* binary, a stub's bytes would
depend on the manifest whose entries are the hashes of those bytes — an unsolvable fixpoint.
Resolution: **`build.rs` + `PHORJ_BAKE_STUB_MANIFEST`** — set (CI's primary build only) → bake the
file; unset (every other build, including all cross stubs) → bake an **empty** manifest. So cross
stubs are manifest-independent ⇒ stable hashes ⇒ no fixpoint; dev builds get an empty manifest but
are run from their checkout (build locally — correct by construction); only the `x86_64-linux-gnu`
primary carries the manifest (P3-7 — other hosts get the clear source-checkout error). Runtime
`PHORJ_STUB_MANIFEST` overrides the baked one — the test seam. *Rejected alternatives:* a committed
`include_str!` file CI rewrites (parks release data in git; manual circularity discipline);
post-build manifest-section injection (lives in a strippable section, not `.rodata`).

### CI (2-pass, no secrets)

Pass 1: matrix-build the 4 cross stubs (`cargo-zigbuild`, env unset). Pass 2: hash them with host
`sha256sum`, write the manifest, build the primary with the env set, publish stubs + primary as
release assets with `GITHUB_TOKEN`. The client verifies with its own hand-rolled SHA-256 — a
built-in **cross-implementation check** (if `sha256sum` ≢ the hand-rolled hash, verification fails).
Unsigned stubs need no certs; that is exactly why 3a/3b split (P3-1): signing without certs would be
unverifiable scaffolding — YAGNI on cert-gated code.

### Phase-3a decisions log

| # | Decision | Choice |
|---|---|---|
| P3-1 | Split | 3a registry only (complete, verifiable); signing + macOS stub → 3b when certs/SDK exist |
| P3-2 | Integrity | Baked sha256 manifest + hand-rolled std SHA-256 (a real security boundary) |
| P3-3 | Baking | `build.rs` + env; empty when unset (automatic circularity break) |
| P3-4 | Dev vs distributed | `Cargo.toml` presence (reuses P2-9) |
| P3-5 | Transport | `curl` (exempt host tool) + `fs::copy` for local (hermetic tests) |
| P3-6 | Registry base | `CARGO_PKG_REPOSITORY` + version; env override |
| P3-7 | Manifest reach | Baked only into the x86_64-linux primary in v1 |
| P3-8 | CI | GitHub Actions, 2-pass, no secrets |

---

## Transpile-into-project — file-by-file adoption inside a live PHP app

**Status: v1 SHIPPED 2026-07-22 (DEC-320, defaults ruled in DEC-329).** Source:
`2026-07-22-transpile-into-project.md`. Scope is **COMPILE-TIME ONLY** — the TS→JS playbook. The
earlier live-interop rejection (on-the-spot rebuild, per-file gradual typing) STANDS untouched and is
not reopened by this section.

**Why this shape.** TypeScript did not win by being better than JavaScript in a vacuum; it won because
`tsc` dropped `.js` files exactly where the build already expected them, so a million-line app could
adopt it one pull-request at a time. Kotlin did the same inside javac projects, Swift inside ObjC
targets. The common property is the one being copied here: *the new language's output lands in the old
build's addressing scheme, and the old code is importable from the new code on day one.* For PHP that
addressing scheme is composer PSR-4 — namespace path ≡ directory path.

### The rules

- **Sibling emit.** `src/Billing/Invoice.phg` emits `src/Billing/Invoice.php` — same directory, same
  basename. The class's PSR-4 autoload path is therefore UNCHANGED, which means **zero composer.json
  edits**; that is the whole point, and an out-dir emit (`build/php/**` plus a second PSR-4 root) was
  rejected for v1 because it reintroduces exactly the friction this removes. Generated files carry a
  `/* @generated by phg build --php — edit the .phg source, not this file */` marker (the line after
  `<?php`) and a recommended `.gitattributes` `linguist-generated` entry. Committing them or ignoring
  them is the team's policy — both work. The marker is also how the build knows a file is its own: it
  replaces a file at a sibling or runtime path only when that file carries the marker (CRLF endings
  and a BOM are tolerated). A file there without it was written by hand, and the build stops with an
  error before writing anything; move or delete that file, then build again.
- **Explicit one-shot rebuild.** `phg build --php [paths…]` transpiles the project's `.phg` files into
  their siblings, skipping outputs already current. Deterministic and CI-friendly. **Composer
  install-time hooks are REJECTED** on supply-chain grounds; that stance is recorded, not incidental.
  A `phg watch --php` dev loop is queued as sugar over the same command, never as a second mechanism.
- **ONE shared runtime file.** Single-file transpile embeds the gated `__phorj_*` helpers per file, so
  two generated files loaded by one request would fatally re-declare them. The build therefore emits a
  single `src/_phorj/runtime.php` carrying every helper, registered through composer's `files`
  autoload. That registration is the ONLY composer.json touch, it happens once, and **phg prints it as
  a diff rather than editing composer.json itself** — the same hand-the-command discipline used for
  classifier-blocked commits.
- **Typing not-yet-migrated PHP** uses the M8.5 foreign-interop surface that already exists:
  `declare class Cart { function total(): float; }` and `declare function legacy_tax(float x): float;`.
  Foreign refs emit `\Cart` global forms and are never re-declared. Writing declare-blocks by hand
  works today; a `phg stubs` generator (the `.d.ts` analog, parser-based and reflection-free) is the
  follow-on slice, and it must surface untyped params as adjudicated `mixed`-policy errors rather than
  guessing.

### Contract with the spine

Per-file byte-identity holds exactly as before: a pure `.phg` is compared under the differential, and
impure modules keep their quarantines and content-parity tests. The generated sibling is REGULAR
transpile output. This feature adds **placement and a shared runtime — never new semantics**, so
Invariant 5 is untouched.

### Two disclosed deltas from the original spec

1. **A classmap autoloader supersedes the host-PSR-4 coupling** described in the original F1/F2 text.
2. **The `phpInterop` namespace-prefix knob (F2) is DEFERRED as a pending adjudication.** v1 keeps
   package path = namespace, one law, loudly checked. Until that is ruled, do not add per-file
   overrides — the original spec's own rule was "no per-file overrides in v1", and the deferral does
   not relax it.

## Appendix A — source-file map and supersession chains

| Original file (in `../archive/specs/`) | Section here | Status |
|---|---|---|
| `2026-06-15-phorj-language-design.md` | [Founding language design](#founding-language-design) | HISTORICAL (vision stands; surface details superseded inline) |
| `2026-06-15-ecosystem-roadmap-design.md` | [Ecosystem strategy](#ecosystem-strategy) | HISTORICAL (strategy stands; milestone table → MASTER-PLAN) |
| `2026-06-16-m2.5-phorj-build-design.md` | [phg build master design](#phg-build-master-design) | ADOPTED; P1–3a shipped, 3b deferred |
| `2026-06-16-m2.5-phase2-cross-os-design.md` | [Phase 2 cross-OS builds](#phase-2-cross-os-builds) | SHIPPED (v0.4.0) |
| `2026-06-17-m2.5-phase3a-stub-registry-design.md` | [Phase 3a stub registry](#phase-3a-stub-registry) | SHIPPED (2026-06-28) |
| `2026-06-19-core-html-design.md` | [Typed auto-escaping HTML](#typed-auto-escaping-html) | SHIPPED (all waves; names post-overhaul) |
| `2026-06-19-extension-policy-design.md` | [PHP extension tiers](#php-extension-tiers) | Rule in force; tier-3 mechanism designed-not-built |
| `2026-06-21-php-parity-and-beyond.md` | [PHP parity and beyond gap audit](#php-parity-and-beyond-gap-audit) | HISTORICAL; verdicts executed via MASTER-PLAN §12; row statuses stale in the original |
| `2026-06-27-dependency-policy.md` | [External dependency policy](#external-dependency-policy) | ADOPTED + 2026-07-03 amendment (rusqlite/rustls domains) |
| `2026-06-28-public-surface-file-rule-design.md` | [Public-surface file-naming rule](#public-surface-file-naming-rule) | SHIPPED |
| `2026-06-28-secret-type-design.md` | [Secret type](#secret-type) | SHIPPED |
| `2026-06-28-statics-research-design.md` | [Comprehensive statics](#comprehensive-statics) | A+B SHIPPED; LSB deferred non-feature (original header stale) |
| `2026-06-29-m4-stdlib-charter.md` | [Standard library charter](#standard-library-charter) | ADOPTED, governing |
| `2026-06-30-naming-overhaul-design.md` | [Naming overhaul](#naming-overhaul) | SHIPPED (naming SSOT; W2-9 re-verifies remainders) |
| `2026-07-01-import-roots-psr4-design.md` | [Import roots and PSR-4 mapping](#import-roots-and-psr-4-mapping) | DESIGNED; **pre-dates unified import — re-base before build (W2-7)** |
| `2026-07-01-nested-value-index-assign-design.md` | [Nested-value index-assignment](#nested-value-index-assignment) | SHIPPED |
| `2026-07-01-no-wind-namespace-and-language-surface-design.md` | [Nothing in the wind](#nothing-in-the-wind) | Principle in force; import mechanics superseded by 2026-07-03 model (function-import decision REVERSED); intrinsics/de-reservation pending (W2-6) |
| `2026-07-03-unified-import-and-injected-type-discipline.md` | [Unified import and injected-type discipline](#unified-import-and-injected-type-discipline) | ADOPTED — the CURRENT import model; S0–S2 SHIPPED |

**Supersession chains (explicit):**
- Import surface: M5 `import`/`import type` → *no-wind* deep-import design (2026-07-01) →
  **unified import + injected-type discipline (2026-07-03, CURRENT)**. `import type` no longer
  parses; functions are NOT bare-importable (reversing the no-wind corollary for functions).
- Roadmap: ecosystem-roadmap milestones (2026-06-15) → php-parity rollup (2026-06-21) →
  **`docs/plans/MASTER-PLAN.md` (CURRENT SSOT)**.
- Dependency posture: "zero external deps" (pre-2026-06-27, now false everywhere it survives) →
  **dependency policy (2026-06-27) + amendment (2026-07-03)**.
- Naming: founding names → **naming overhaul (2026-06-30, SSOT)**; `->` return/fn-type syntax →
  `: T` / `(A) => B` (W2-4 parser-reject pending; the planned rejection code `E-RETIRED-SYNTAX`
  does not exist yet).
