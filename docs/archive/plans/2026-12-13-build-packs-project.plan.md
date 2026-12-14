> **Superseded by `docs/plans/MASTER-PLAN.md`** (archived 2026-12-14, DEC-753). Rows this plan left open are in `docs/plans/BACKLOG.md`.

# DEC-746 (1a)+(2a) — `phg build` packs the whole project; an entry-less program is refused

Ruled 2026-12-13 (rulings session): (1a) `phg build` packs the loader's whole unit (every reached file and
`vendor/`); (2a) an entry-less program is refused at build time; (3b) no site mode. Plan row: readiness plan
`docs/plans/2026-12-09-first-real-app-readiness.plan.md` (G5). Port need: build the application (several files)
into one binary.

## Status
| step | what | state |
|---|---|---|
| A | (2a) `E-BUILD-NO-ENTRY`: a program declaring no `#[Entry]` is refused by `phg build` (host, `--target`, `--all`) | done (`ba22aa3d`) |
| B | (1a) the build loads the entry through the loader (as `phg run` does) while a recorder notes every answer the disk gave it; the answers are embedded as an archive payload (container `payload_kind` 1) | done (`dcba4573`) |
| C | (1a) a built binary replays the archive: the loader's disk questions go through one seam (`loader::vfs`) that answers from the archive | done (`dcba4573`) |
| D | tests, example, docs, KNOWN_ISSUES entry removed, explain/help text | done (`dcba4573`; picks RULED as built, DEC-751; a kind-1 binary on Windows OWED) |

## Design
- Today: `cmd_build` embeds the entry file's bytes (`payload_kind` 0 = one UTF-8 source) and the binary runs it as
  a loose single file (`cmd_run_exit(source)`), so an `import` of a sibling package fails at build (`cmd_check(src)`
  is a loose check).
- **One seam.** Every disk question the unified loader asks (`read_file`, `is_dir`, `is_file`, a directory
  listing, `canonicalize`) goes through `src/loader/vfs.rs`. Three modes: disk (default, unchanged behaviour),
  record (the build: answer from disk and note each positive answer), replay (a built binary: answer only from
  the archive; anything not recorded is absent).
- **What is recorded** — every positive answer, so a replay gives the loader the same answers in the same order
  and the same unit results by construction: the bytes of each file read; each path that `is_dir`/`is_file`
  answered yes; each directory listing, filtered to the children the loader uses (directories and `.phg` files,
  so unrelated file names never enter the binary); each `canonicalize` result. A negative answer is not recorded:
  at replay anything absent is "no", as it was at build.
- **Paths.** The recorded paths are rewritten relative to the app root (the parent of a recorded `src/` or
  `vendor/`, else the entry's folder; a canonical answer leading outside it refuses the build), and the
  replay serves them under a fixed relative root `app/`, so the build machine's directories stay out of the
  binary and its traces. Lookups compare path components, so `/` and `\` agree (a Windows target).
- **Runtime.** `run_embedded` decodes kind 1, installs the replay, then runs what `phg run <entry>` /
  `phg serve <entry>` run: `loader::load("app/<entry>")`, then `run_program_exit(&unit)` or
  `serve_program(&unit.program, &unit.diag_src, …)`. Kind 0 stays readable: an artifact built before this still
  runs its source as before.
- **Build side.** `phg build` (host, `--target`, `--all`) records `loader::load(entry)`, checks the unit as
  `phg check` does (`check_program`), decides the role from the unit's program, and embeds the archive. Every
  new build is kind 1, a one-file program included, so a built binary always runs what `phg run <file>` runs
  (one semantics; a one-file program outside `package Main` now builds where `phg run` already ran it).
- `--target`/`--all` stubs come from this tree or this release's manifest (`build_stub`, `download_stub`), so a
  cross stub understands kind 1.

## Risks
- A loader disk access that bypasses the seam reads the RUNNING machine's disk: the test builds a project, deletes
  the project, and runs the binary from an empty folder; a grep test lists `std::fs` in `src/loader/` outside the
  seam and its tests.
- The record mode is process-global (`on_deep_stack` loads on a worker thread, so thread-local state would miss
  it). Only `phg build` records and only a built binary replays; the LSP and `phg run` never enter either mode.
- Stack-trace and diagnostic file names in a built binary change from the absolute build path to `app/…`
  (intended).
- Files the index only peeks at are NOT packed: index peeks go through `read_for_peek`, which is not recorded,
  and listings are pruned to the files kept. The replay stays exact because the loader reads only listed files
  it imports; `tests/build_project.rs` checks an unimported package file is absent from the binary.
- Static files a served program reads at run time (outside the loader) are not packed (DEC-746 (3b)).

## Decisions Log
- [2026-12-13 10:38] AGREED: DEC-746 (1a)/(2a)/(3b) — the developer, rulings session 2026-12-13.
