# First real application — readiness rows (north-star axis 15, MASTER-PLAN W6-1)

## Status

- State (2026-12-12): READINESS FIRST (DEC-707, narrowed the same day): Phorj delivers everything the port asked
  for, starting with R3, then R2a (DEC-708); the port itself waits until the application's Python version is
  finished; any defect the port meets is fixed at once; other defects wait until the port is done; DEC-644 unchanged. Then the TOML row R9
  (DEC-709), R5 (Linux, then Windows in weeks 6-7, DEC-710), R2b and `Html.parse`. The port lives in the
  application's own private repository, never here.
- State until 2026-12-12: ZIPPER (DEC-669, 2026-12-10): rows R2, R3, R5, R6, R7, R8 alternate with the defect queue by time (one
  row, then a run of defects), and an open P0 always goes next. R6, R7 and R8 are BUILT; the rest run in DEC-689's order
  (2026-12-10): R6 (built), R4, R3, R2, then R5, because R6, R4, R3 and R2 block the application's first slice and R5 does
  not. The two defects below go first. DEC-644 (the launch
  waits for every P0, P1 and JIT defect) is unchanged.
- Ruled: DEC-650 … DEC-657 (2026-12-09); DEC-658 (`Process.which`) and DEC-669 (the zipper) 2026-12-10.
- Source: a port of the developer's first real application, a private local trainer (a small HTTP app with JSON
  stores, a sandboxed process run and a one-writer lock). Its code, content and data never enter this repository:
  every example and test written for these rows is synthetic.

## Why

North-star axis 15 is OWED: no real application runs on Phorj with its own CI. This application is that
application (DEC-650). Its port listed ten gaps; this plan maps each to a defect, a ruling or a row.

## Gap → where it went

| Gap | What it is | Became | Grade / order |
|---|---|---|---|
| G1 | output cap on a process run | defect PROCESS-OUTPUT-UNBOUNDED (queue § C), fixed by DEC-654 | P1, CLOSED 2026-12-10 |
| G2 | local time with an offset, ISO-8601 parse | row R2: DEC-466 + DEC-290 + DEC-651 (`Zone.system()`), split by DEC-708 into R2a (offset only, now) and R2b (IANA table, queued). R2a BUILT; R2b is off the port's path (2026-12-13: the application reads only the machine's zone, whose rules `Zone.system()` already applies at any instant) | feature, second (DEC-707) |
| G3 | durable files, create-only-if-new, lstat, lifetime lock | row R3: DEC-652; Windows half built with it (DEC-710) | feature, first (DEC-707) |
| G4 | a slow request must not block the others | no row: documented pattern (R4) | docs |
| G5 | a built binary that serves | row R5: DEC-653 | BUILT (Linux) 2026-12-13; Windows OWED; DEC-746 RULED 2026-12-13 (1a whole-project build, 2a refuse an entry-less build, 3b no site mode): (2a) BUILT 2026-12-13 (`E-BUILD-NO-ENTRY`); (1a) BUILT 2026-12-13 (the whole project packed; picks RULED DEC-751, kept as built; a project binary on Windows OWED) |
| G6 | config file format (TOML) | row R9: TOML parse and render, moved ahead of XML (DEC-709); hand-written in Phorj (DEC-736) | feature; `Toml.parse` BUILT 2026-12-12 (R9b, the toml-test 1.0.0 list on three legs); fresh `Toml.render` BUILT 2026-12-12 (R9c, round-trips every valid case); `Toml.render(root, original:)` BUILT 2026-12-12 (R9d, keeps the text of every valid case and reads back after eight edits, LF and CRLF); example, completion test, FEATURES and CHANGELOG BUILT 2026-12-13 (R9e); bench OWED (Invariant 18). Done |
| G7 | HTTP edge: body cap, 411/413/415, port 0, IPv6 loopback | defect SERVE-MAX-BODY-SIZE-INERT (queue § C, CLOSED 2026-12-10); row R6: DEC-655 (port 0 + `req.localPort`, BUILT 2026-12-10); 411/415 need no row (below) | P1 proposed; R6 feature |
| G8 | HTML to visible text | DEC-469 (`Html.parse`, html5ever) RULED and queued; what `Html.text` returns RULED as DEC-747 (a) 2026-12-13 (the visible text, the HTML Standard's full block list), and the cloud runner needs `dom` for its PHP leg; DEC-749 RULED (a) 2026-12-13: the parsed tree is its own type, `HtmlDocument.parse(page).text()`, `node.attribute(name)`, `node.select(sel)`; building | feature, waits on DEC-749 |
| G9 | test seams, per-instance seeded random | row R7: DEC-656 (`new Rng(seed)`, BUILT 2026-12-10, constructor-only seeding ruled DEC-685 (a), a user type named like an injected one refused, DEC-686 (a), BUILT 2026-12-13; port note: expertise-lab's `class Result` (`lab/sandbox.py`) is renamed in the port wherever `Core.Result` is imported, directly or through another `Core` module, the only clash among its 354 class names and the 149 injected type names, scanned 2026-12-13); seams: DI `#[Injectable]` + interfaces, no new row | feature / pending |
| G10 | JSON output escaping; CLI parser; PATH lookup | row R8: DEC-657 (`Json.stringifyWith`, BUILT 2026-12-10, U+2028/2029 stay escaped, ruled DEC-682 (a)); PATH lookup `Process.which` (DEC-658, BUILT 2026-12-10, DEC-681 ruled (1a)+(2a), (2a) BUILT 2026-12-13: `PATHEXT` off unix, Windows leg green in CI's `fs-windows` on `8b2ab24e`; DEC-741 RULED (1a)+(2a)+(3a)); a CLI parser: no ruling asked, `Process.args` + `match` stays the pattern | feature / pending |
| G11 | disk-full kind; lexical path fold + working directory; realpath | re-scan 2026-12-13 (application head `0877f1e`, 375 commits since `5ac295f`): DEC-742 (a), DEC-743 (a), DEC-744 (a), all RULED 2026-12-13 (`FileSystemNoSpaceError`; `Path.normalize` + `Process.workingDirectory`; `FileSystem.realPath`) | BUILT 2026-12-13 (`75ba3348`, `6a0258b2`, `78b4f4b4`; three legs; DEC-748 RULED (a) 2026-12-13: `workingDirectory` faults when the folder cannot be named) |
| G12 | outbound HTTPS fetch: released binary, loopback refusal, https-only redirects | re-scan 2026-12-13: DEC-745 RULED (1a)+(2a)+(3a) 2026-12-13 (http-client in the release build, an opt-in loopback refusal, an option refusing a redirect that leaves https; present before the re-scan, missed earlier); Phorj's SSRF guard already blocks private RESOLVED addresses, stricter than the application's literal-only check; (1a) BUILT 2026-12-13 (`http-client` a default feature, default build 10 to 12 crates, release binary +2 MB); (2a)+(3a) BUILT 2026-12-13 (`HttpClient.allowLoopback(false)`, `HttpClient.allowInsecureRedirects(false)` + `InsecureRedirectError`, evidence `8652d480`; names and the http-to-http reading RULED as built, DEC-750) | feature, built |
| G13 | directory listing with entry types; lstat type; HTTP reason phrases 409/413/422/503/507 | re-scan 2026-12-13: covered: `FileSystem.listDir` (sorted names) + `linkInfo` (`isLink`, `isFile`, `size`) + `isDir`; the reason phrases are in `src/cli/http_prelude.rs` [Inferred: read, not probed end to end] | not a gap |
| G14 | a secret field never printed; one shared object compared by identity; keyword-only constructor fields | re-scan 2026-12-13 (application head `bbc812f`, 22 commits since `0877f1e`: the `App` split into `LabState`, `ServedIds`, `Feedback`, `presets`, plus page work): the API token is `field(repr=False)` with a test that `repr(state)` never holds it: `Core.Secret<T>` covers it (DEC-263), probed on the three legs: `Debug.dump` of an object holding one prints `Secret(<redacted>)`, interpolation is refused at compile time, `.expose()` into a sink warns `W-SECRET`. `@dataclass(eq=False)` (identity, hashable) is asserted only by its own test; no application code compares or hashes the state (grep of `lab/`), and a Phorj instance is a shared handle, so the port needs nothing (Phorj has no identity comparison; `==` on instances is by value). `KW_ONLY` maps to named arguments (DEC-297), which Phorj allows but cannot require. `Protocol` maps to an interface; the `StateField` descriptor (`__get__` with `@overload`/`Self`) is a Python idiom the port writes as plain fields. No new stdlib or third-party import. | not a gap |

## Rows (zipped with the defect queue, DEC-669; an open P0 goes first)

- **R2** Zones and ISO parse: DEC-466 (pinned IANA data, DEC-499's emitted table), DEC-290 (parse `YYYY-MM-DDTHH:MM:SS±HH:MM`,
  rejecting a value with no offset), DEC-651 (`Zone.system()`, impure, overridable for tests). Local calendar date
  of an instant in a zone, plus day arithmetic. Split by DEC-708: **R2a** (now) = the machine's current offset,
  write and parse the offset form, local calendar date of an instant at a given offset, day arithmetic, a clock
  tests can freeze; **R2b** (queued) = the pinned IANA table and named zones.
  R2a rulings 2026-12-12: DEC-721 (the system zone from the OS zone file, our own TZif reader, the PHP twin
  reading the same bytes), DEC-722 (the value is `OffsetDateTime`), DEC-723 (`Zone.system()` throws a typed
  `ZoneError` when it cannot name a zone), DEC-724 (a zero offset is written `+00:00`), DEC-725 (the parse reads
  what `isoformat(timespec="seconds")` writes: `±HH:MM`, `Z`, `±HH:MM:SS`), DEC-726 (`Zone.freezeSystem`,
  `unfreezeSystem`, `Zone.fixed`, `Zone.rule`).
  BUILT 2026-12-12: `src/native/time_zone.rs` (the `zoneSource`/`zoneFile` seam: glibc's TZ naming, regular files
  only, a 1 MiB cap), `src/native/time_zone_prelude.rs` (`Zone`, `ZoneError`, the TZif v1-v4 and POSIX-rule reader in
  pure Phorj), `src/native/time_offset_prelude.rs` (`OffsetDateTime`), PHP twin `src/transpile/time_zone_php.rs`;
  `tests/time_zone.rs` (9, three legs as child processes with `TZ`/`TZDIR` set; fixtures and the zoneinfo oracle in
  `tests/fixtures/tz/`), 26 sabotage mutants over two rounds (25 red, 1 equivalent: a bound two later checks also
  hold), run before the last fixes of the commit (fmt, the LSP test moved to `tests_preludes.rs`, the purity and
  differential-skip lists), so the count spans two source states; plus one on `8efa8b43` (the PHP twin's
  `/etc/localtime` branch, red); every zone file under `/usr/share/zoneinfo` (447) x 125
  instants agrees with Python's `zoneinfo` on the VM and PHP legs; example `examples/guide/offset-date-time.phg`.
  Evidence `6207ac8a`. DEC-727 RULED (b) and BUILT the same day (a bare `UTC`/`GMT`/`UCT` with no zone file is UTC). DEC-728 (how strict the reader is): RULED (a) 2026-12-12, all three kept as built.
  OWED (Invariant 18): no bench for `Zone`/`OffsetDateTime` yet. Lift: N/A (`phg lift` maps PHP to Phorj; PHP's
  `DateTime` family has no lift mapping yet, and R2a adds no PHP construct to map).
- **R3** `FileSystem.writeAtomic`, `createNew`, `linkInfo`, `lockForProcess` (DEC-652). Acceptance: a Phorj process
  and a PHP process `flock`-ing the same file exclude each other on Linux. Windows half (DEC-710): the platform
  lock and atomic replace are built with R3 and tested in CI.
  Edges ruled 2026-12-12 from the Python code (DEC-711..718): backups by copy through `createNew` (never partial)
  and `createNewBytes`, no mode-0 placeholder; `writeAtomic` keeps the old mode and never creates a folder; `FileSystemNotSyncedError` when only the folder fsync failed; a repeat `lockForProcess` returns
  true and `withLock` on its path throws; `appendDurable` (append + fsync, or cut back) joins the row; `lockForProcess` transpiles, the php-fpm process model disclosed.
  BUILT 2026-12-12: `src/native/fs_durable.rs` (+ `fs_durable_table.rs`), `src/transpile/fs_durable_php.rs`, `examples/fs/durable.phg`,
  `tests/fs_durable.rs` (9 tests, all three legs; a PHP `flock` holder and a second `phg` process exclude each other
  both ways), CI job `fs-windows` (DEC-710; its first run is on the push). Not executed on the PHP leg: the NotSynced
  and cut-back branches (unit-tested natively). Found on the way: PHP's `fopen(…, 'x')` follows a dangling symlink
  (fixed on the PHP leg); `FileSystem.copy` keeps the source mode natively but not in PHP (defect FS-COPY-MODE).
  6C round 2026-12-12 (`9ac4423c`): the PHP temp writer skips a linked name, `appendDurable` cuts back through a write
  handle (Windows). FS-COPY-MODE and FILE-COPY-FAILURE-SWALLOWED-PHP CLOSED 2026-12-12 (`tests/file_copy_parity.rs`).
- **R3b** `FileSystem.copyAtomic(from, to)` (replaces) and `FileSystem.copyNew(from, to)` (never overwrites): durable
  copies with the SOURCE's mode set on the temp before the rename (DEC-720, from expertise-lab's `_place`). Acceptance:
  a `0600` source gives a `0600` copy on every leg with no moment where the copy is readable; a crash leaves no partial
  copy; `copyNew` refuses an existing name or a link there. BUILT 2026-12-12 (`64329125`): `src/native/fs_durable_copy.rs`, PHP twin
  `__phorj_fs_copy_durable`; `tests/fs_copy_durable.rs` (bytes, refusals, source mode over a 0600 target, dangling
  link, a failing source read leaving nothing behind) on three legs, 8 sabotage mutants red, both legs strace-checked
  (private create, mode, bytes, rename); NotSynced unit-tested natively only. CI `fs-windows` runs it.
- **R9** TOML parse and render (DEC-709), ruled 2026-12-12: a hand-written parser (the dependency policy admits no
  format-parsing crate; ASSUMED, below); `Toml.parse` reads all of TOML 1.0 as Python's `tomllib` does and throws a
  typed `TomlError` with line and column (DEC-731); values are an own `Toml` enum with typed dates (DEC-730);
  `Toml.render(value)` writes fresh text, `Toml.render(value, original: text)` keeps the original's comments, order
  and spacing for every key that survives (DEC-729). Later the same day: DEC-733..736 (a date-time keeps its text; a removed
  key takes its comment block; a new key lands after its table's last key; one Phorj implementation, the enum is
  `TomlValue`). Design: `docs/specs/2026-12-12-toml.md`. Acceptance: every case of the toml-test suite's TOML 1.0.0 list
  (208 valid, 501 invalid; `tomllib` agrees with all 709) on all three legs; the application's `lab.toml` read, changed and written back with
  `original:` keeps its comments. BUILT 2026-12-12/13 (R9a..R9e): the suite list on three legs (`tests/toml/`), the
  lab-shaped file kept through edits (`tests/toml/patch_hand.rs`), example `examples/guide/toml.phg`, completion test
  `toml_statics_surface_in_member_completion`; editors unchanged (the grammar names no stdlib module). OWED
  (Invariant 18): no bench against PHP (PHP has no TOML in its core; the comparator would be a Composer library).
  Lift: N/A (PHP has no TOML construct to map).
- **R4** Document the share-nothing answer to G4 in the serve docs, with a synthetic example: each worker keeps its
  own handler, so shared state lives in files, re-read under `withLock` per request. Acceptance (from the port):
  during a 10 s `Process.runWith`, a second request answers in under 100 ms with `workers` ≥ 2, and both see the
  same store. Measure it before writing the claim. BUILT 2026-12-11: `examples/web/README.md` § "Share-nothing workers", `examples/web/shared-state/`, `tests/serve_share_nothing.rs`; measured 0.6 ms for the second request during a 10 s `Process.runWith` at `workers: 2` (9.5 s at one worker), both seeing the same store. A captured object lives with its worker: DEC-706 RULED (a) 2026-12-12.
- **R5** Built-binary role (DEC-653): Web-only serves, Cli-only runs, both need `phg build --role web|cli`.
  Linux first, then Windows. BUILT (Linux) 2026-12-13: the role is bit 1 of the container's flags byte, decided by
  `phg build` (`src/cli/build_role.rs`), a served binary starting as a bare `phg serve <file>`
  (`src/cli/embedded.rs`); `E-BUILD-ROLE-AMBIGUOUS` / `E-BUILD-ROLE-ABSENT`; `tests/build_role.rs` (10 tests),
  seven mutants red; example `examples/build/service.phg`. OWED: a served binary on Windows. Open: DEC-746
  (multi-file build, entry-less programs, a site mode).
- **R6** Port 0 + `req.localPort` (DEC-655, BUILT 2026-12-10: `ServeConfig(port: 0)` is legal, the banner names
  the port, every served `Request` carries it, on the single-threaded path and the pool; `tests/serve_local_port.rs`;
  off-socket `0`, DEC-690 ruled 2026-12-22). IPv6: `ServeConfig(host: "::1")` resolves to the IPv6 family; the
  cloud container has no IPv6 (`os error 97`), so the bind is OWED to a PC probe [Inferred, not run]. Perf of the
  added field, measured on the cloud push of `454acd0d` (a shared VM, so OWED to the PC, DEC-597): `queryparse`
  0.237 (an OWED loss carried; 0.226 on the push before), `webish` 2.716 (WIN, 2.261 before); no change beyond
  the VM's spread.
- **R7** `new Rng(seed)` (DEC-656, BUILT 2026-12-10: `import Core.Random.Rng;`, a Phorj class over the global's
  xorshift64; `tests/rng.rs` holds the four legs to the global stream of each seed and keeps the global stream
  unmoved; DEC-685 RULED (a) 2026-12-12). Perf OWED: the JIT declines every function with a bitwise operator (JIT-BITWISE-OPS), so
  `bench/micro/rngdraw` ran about 75 times slower than PHP's `Random\Randomizer` on the cloud VM (about 1 µs a draw).
- **R8** `Json.stringifyWith(value, JsonOptions)` (DEC-657, BUILT 2026-12-10: `tests/json_options.rs` holds the four legs
  to one answer per option pair; DEC-682 RULED (a) 2026-12-12) and `Process.which(name): string?` (DEC-658, BUILT
  2026-12-10: `tests/process_which.rs` holds the three legs to one answer; DEC-681 RULED (1a)+(2a) 2026-12-12). Then re-measure the byte difference on a synthetic
  JSON file (non-ASCII text, floats, nested objects). Re-measured 2026-12-10 on 40 synthetic records: 6,831 characters
  with both options off against Python's 6,833 (`ensure_ascii=False`); the 2 left are PHP's float form (`58.0` written
  `58`, no `JSON_PRESERVE_ZERO_FRACTION`), the same on every leg. No option for it was asked for.

## Not gaps (checked 2026-12-09)

- 411/415: a handler sees `req.headers` before it reads the body, so it can answer 411 (no `Content-Length`) and
  415 (wrong `Content-Type`) itself [Inferred: headers are parsed by the framing; not probed end to end]. 413 is
  the framing's, once the configured cap reaches it (SERVE-MAX-BODY-SIZE-INERT).
- JSON key order: objects keep insertion order (`src/ext/json/natives.rs`).

## Decisions Log
- [2026-12-09 12:13] AGREED: DEC-650: defects first, reframed; the port becomes axis 15's real app (developer, AskUserQuestion)
- [2026-12-09 12:13] AGREED: DEC-651..653: tz data + Zone.system(); writeAtomic/createNew/linkInfo/lockForProcess; build-time binary role (developer, AskUserQuestion)
- [2026-12-09 12:13] AGREED: DEC-654..657: default 64 MiB output cap that faults; port 0 + req.localPort; new Rng(seed); Json.stringifyWith options (developer, AskUserQuestion)
- [2026-12-10 10:07] AGREED: DEC-658 Process.which; DEC-669 zipper by time, P0 jumps (developer, AskUserQuestion)
- [2026-12-12 15:48] AGREED: DEC-707 port first, defects the port meets jump the line; DEC-708 R2a offset-only first, R2b IANA queued; DEC-709 TOML moved ahead of XML; DEC-710 Windows after the Linux binary, R3's Windows half with R3 (developer, AskUserQuestion)
- [2026-12-12 15:55] AGREED: the port waits until the application's Python version is finished (it is still gaining features); Phorj now delivers everything the port asked for; the application's issues and better practices are fixed during the port (developer, chat)
- [2026-12-12 16:01] AGREED: DEC-711 backups by copy (createNew, no mode-0 placeholder); DEC-712 FileSystemNotSyncedError; DEC-713 lockForProcess repeat = true, withLock on it throws; DEC-714 appendDurable in R3 (developer, AskUserQuestion)
- [2026-12-12 16:05] AGREED: DEC-711 corrected to the never-partial createNew the option promised; DEC-715 writeAtomic keeps the old mode; DEC-716 no folder creation (NotFound); DEC-717 createNewBytes; DEC-718 lockForProcess transpiles + php-fpm disclosure (developer, AskUserQuestion)
- [2026-12-12 17:05] AGREED: DEC-719 keep the PHP-leg is_link check and disclose; DEC-720 FileSystem.copyAtomic + copyNew, durable copies keeping the source's mode, built as R3b (developer, AskUserQuestion)
- [2026-12-12 18:36] AGREED: DEC-721 R2a's system zone from our own zone-file reader (TZ, else /etc/localtime; PHP twin reads the same bytes); DEC-722 the type is OffsetDateTime (developer, AskUserQuestion)
- [2026-12-12 18:39] AGREED: DEC-723 Zone.system() throws a typed ZoneError when it cannot name a zone; DEC-724 a zero offset is written +00:00; DEC-725 OffsetDateTime.parse reads what isoformat(timespec=seconds) writes, fractions rejected; DEC-726 Zone.freezeSystem/unfreezeSystem + Zone.fixed + Zone.rule (developer, AskUserQuestion)
- [2026-12-12 19:48] AGREED (ratified ASSUMED, the developer 2026-12-13): R9 TOML parser hand-written, no crate — because UNIFIED-SPEC § External dependency policy item 1 says format-parsing crates (JSON, TOML, YAML) do not qualify, done in std (objective test, confident pick). Alternatives: toml / toml_edit crate (needs a policy amendment).
- [2026-12-12 19:58] AGREED: DEC-727 (b): a bare TZ=UTC, GMT or UCT with no zone file reads as UTC; every other unreadable value still throws ZoneError (developer, AskUserQuestion)
- [2026-12-12 19:58] AGREED: DEC-729..731 for R9: Toml.parse + Toml.render, and Toml.render(value, original: text) that keeps the original's comments, order and spacing (DEC-729); an own Toml enum with typed dates (DEC-730); Toml.parse throws a typed TomlError with line and column (DEC-731) (developer, AskUserQuestion)
- [2026-12-12 20:21] AGREED: DEC-732 (a) Etc/UTC, Etc/GMT, Etc/UCT with no zone file read as UTC; DEC-733 (a) a TOML date-time keeps its original text; DEC-734 (a) a removed key takes the comment block directly above it; DEC-735 (a) a new key lands after its table's last key (developer, AskUserQuestion)
- [2026-12-12 20:25] AGREED: DEC-736 (a): R9 is one Phorj prelude; class Toml holds parse/render, the value enum is TomlValue (developer, AskUserQuestion)
- [2026-12-12 20:48] AGREED (ratified ASSUMED, the developer 2026-12-13): VARIANT-SHADOWS-CLASS: a bare new X means the class when the same-named variant is injected or the call site is inside a prelude; backends try the class first in their bare fallback — because a bare injected variant is never valid (E-INJECTED-VARIANT-BARE, nothing in the wind) and a prelude cannot mean a user name; advisor agreed (6C). Alternatives: an ambiguity error (would also break the Core.Time prelude), keep variant-first (the defect). The user-code case is PENDING DEC-737.
- [2026-12-13 00:34] AGREED (ratified ASSUMED, the developer 2026-12-13): DEC-686 build counts a type alias and a trait as clashing kinds, and a type brought in transitively (a user class Option beside import Core.FileSystemModule, which imports Core.Option) — because the ruling says 'whatever the kind' and the transitive case already broke the prelude (errors at prelude lines). Alternatives: classes/enums/interfaces only; only directly imported modules.
- [2026-12-13 01:08] AGREED (ratified ASSUMED, the developer 2026-12-13): DEC-737 build: reused the code E-VARIANT-AMBIGUOUS (the ruling names that style; no new code name to rule), scoped to one package by the declaration key's package prefix (a library class and its package's variant are refused too, where the class used to win), the error at the variant, and the bare construction given the checker's poison type (Ty::Error) so it does not cascade (first built as never, which cascaded on a field read; changed the same night). Basis: the ruling's text and advisor() 3C. Alternatives: a new code; Main only; an error at the later declaration. The cross-package imported-class case is DEC-740 PENDING.
- [2026-12-13 02:10] AGREED (ratified ASSUMED, by DEC-741 (3a) 2026-12-13): DEC-681 (2a) build: off unix every PATHEXT extension of one PATH entry is tried before the next entry (entry-major), and each extension is appended exactly as PATHEXT spells it, case kept and no dot added (so the answer can read cmd.EXE, and an entry `x` makes `toolx`); both legs do the same — because the ruling says only 'after the exact name' and appending as written is the narrowest reading. Which platform lookup each matches was not checked (Go's LookPath is recalled to lower-case and add a missing dot: [Unverified: no source read]). Alternatives: extension-major order; lower-casing; adding a missing dot. The case and the dot are put to the developer in DEC-741 (3); an unset PATHEXT and a backslash-holding name are DEC-741 (1) and (2).
- [2026-12-13 03:09] AGREED (ratified ASSUMED, the developer 2026-12-13): R5 (DEC-653 (a)) error codes: E-BUILD-ROLE-AMBIGUOUS for both entries without --role, and a second code E-BUILD-ROLE-ABSENT for --role naming an entry the program lacks — because one code per distinct fix keeps phg explain precise. Alternatives: one code for both; reuse E-NO-ENTRY-FOR-ROLE for the absent case.
- [2026-12-13 03:09] REJECTED (superseded by DEC-746 (2a), ruled 2026-12-13: an entry-less program is refused at build time): R5: a program with no entry at all builds as Cli and fails at start-up as before — because it keeps today's behaviour for a case the ruling did not name; the question is open as DEC-746. Alternatives: refuse the build.
- [2026-12-13 03:09] AGREED (ratified ASSUMED, the developer 2026-12-13): R5: a bad --role value or a dangling --role is a usage error (exit 2), like every other malformed phg build flag — because build_flags already reports malformed flags that way. Alternatives: exit 1 with a coded diagnostic.
- [2026-12-13 03:09] AGREED (ratified ASSUMED, the developer 2026-12-13): R5: the role is decided from the parsed program before type-checking, so a role error is reported ahead of type errors — because it needs only the entry attributes and costs no check. Alternatives: type-check first and report the role error only on a well-typed program.
- [2026-12-13 03:09] AGREED (ratified ASSUMED, the developer 2026-12-13): R5: a served binary prints the same 'phg serve: listening on http://HOST:PORT' banner as phg serve, so the user-visible wording names phg serve even in a built binary — because the binary stands in for that verb and tests read one banner. Alternatives: a banner naming the binary.
