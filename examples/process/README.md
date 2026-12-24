# Process & environment (`Core.Process` / `Core.Environment`)

These are Phorj's first **ambient-environment** natives — their result depends on the *process*
(its command-line arguments and environment variables), not the program text.

```phorj
import Core.Process;
import Core.Environment;

Process.arguments() -> List<string> // program arguments (everything after `--`)
Process.which(name: string) -> string? // the absolute path a PATH lookup finds, or null
Environment.get(name: string) -> string? // one environment variable, or null if unset
Environment.all() -> Map<string, string> // every environment variable, sorted by key
```

A program that just needs its arguments can take them as `main`'s single `List<string>` parameter
instead of calling `Process.arguments()` — see [`main-args.phg`](main-args.phg), which also returns its
argument count as the process **exit code** (Batch-1 B). Both surfaces read the same argv:

```console
$ phg run examples/process/main-args.phg -- alpha beta
argc = 2
arg: alpha
arg: beta
matches Process.arguments() = true
$ echo $?
2
```

Arguments are read as UTF-8 text. One that is not (raw bytes such as `$'\xff'`) is refused before the
program starts, with one line on stderr naming its position and exit code 1, never a crash (R9-G-1); the same
holds for a binary built with `phg build`. An environment variable whose name or value is not UTF-8 is left out of
`Environment.all()`, and `Environment.get` answers `null` for it (R9-G-2).

Run [`args-env.phg`](args-env.phg) and pass arguments after the `--` terminator:

```console
$ PHORJ_DEMO=hi phg run examples/process/args-env.phg -- alpha beta
argc = 2
arg: alpha
arg: beta
HOME = /home/developer
PHORJ_DEMO = hi
env count = 987
```

## Why this is a walkthrough, not a gated example

Every other example in this repo is **byte-identity-gated**: the tree-walking interpreter, the bytecode
VM, and the transpiled PHP must print exactly the same bytes (`tests/differential.rs`). That can't hold
here — the PHP leg runs in a *separate* `php` process whose `$argv`/`getenv()` need not match the Rust
process, and the output isn't a fixed golden anyway (it depends on your machine).

So programs that import `Core.Process` / `Core.Environment` are **quarantined**: the differential skips them
(detected via the `pure: bool` marker on each native), and they are tested instead under a *controlled*
environment in [`tests/process.rs`](../../tests/process.rs), which sets the args/env it asserts on. The
the both-backends half still holds (both Rust backends share one process) — only the PHP oracle is opted out.

## Notes

- **`--` terminator.** `phg run file.phg -- a b c` passes `a b c` to `Process.arguments()`. Everything
  before `--` is phg's own source spec and flags; everything after is the program's argv, verbatim, even
  a word spelled like a phg flag (`phg run file.phg -- --json` hands the program `--json`). A script run
  by path (`phg file.phg --help`) gets every word after the path.
- **Standalone binaries.** `phg build`-produced executables read the real process `argv`, so
  `Process.arguments()` works exactly as in a normal program.
- **Read-only.** There is no `putenv` — environment mutation is out of scope (matching the read-only
  stance of reflection). `Environment.all()` is sorted by key for a stable result.
- **`Process.run` / `runWith` output is bounded** (DEC-654). Each captured stream is held up to
  `ProcessOptions.maxOutput` bytes, 64 MiB by default (`0` = no bound); a child that writes more is
  killed. The message names the stream and the cap ("… wrote more than N bytes to stdout and was
  killed"), the same on every leg. A negative `maxOutput` or `timeout` is a fault (DEC-878).
- **A kill ends the program, not what it started.** A child that itself started another process and ran out
  of time or output leaves that process running: phorj knows only the program it ran.
- **`ProcessOptions.stdin`** (DEC-759) is what the child reads on its standard input, as `bytes`, then
  end-of-file; `null`, the default, is an empty input. A child that stops reading early is not an error.
- **`runWith` throws, `run` faults** (DEC-758, DEC-767). `runWith` declares `throws ProcessError`: a
  `ProcessTimeoutError` when the time limit ran out, a `ProcessOutputLimitError` past the output limit,
  both with the `stdout` and `stderr` captured before the kill, and a plain `ProcessError` when the
  program cannot be started. The plain `run` takes no limit from its caller, so its default cap and a
  program that cannot be started stay faults: use `runWith` to handle them. These calls are
  quarantined from the differential like the rest of `Core.Process`, so their three legs are gated by
  [`tests/process_errors.rs`](../../tests/process_errors.rs) and
  [`tests/process_output_cap.rs`](../../tests/process_output_cap.rs) instead.
- **`Process.which(name)` looks a program up without running it** (DEC-658), as `run.phg` shows.
  PATH entries are tried in order; one that is not absolute (the empty entry and `.`, which a
  shell reads as the working directory) is skipped, so the answer is always an absolute path or
  `null`. A candidate counts when it is a regular file (a symlink is followed, and returned as found)
  with an execute bit for anyone: the mode bits, not your own access, so a file only another user
  may run is returned and `Process.run` then fails on it. The entry's trailing `/` is trimmed and
  nothing else is normalised. A name holding `/` is not a command name and gives `null`, as does
  an unset PATH (DEC-681 (1a)). Off unix each entry tries the exact name, then the name followed by
  each `PATHEXT` extension in its listed order, appended as written (so `cmd` can come back as
  `…/cmd.EXE`), and any regular file counts (DEC-681 (2a), built 2026-12-13; checked on Windows by
  CI's `fs-windows` job, never by the PHP leg there). An unset `PATHEXT` tries the exact name only,
  and a name holding `\` is still looked up off unix: both are open (DEC-741). The PHP leg walks `getenv('PATH')` with the
  same rules (`__phorj_proc_which`), and [`tests/process_which.rs`](../../tests/process_which.rs)
  holds the three legs to one answer under a PATH it builds.
- **Transpiled PHP.** `Process.arguments()` and `main`'s parameter → `array_slice($GLOBALS['argv'] ?? [], 1)` (a
  PHP function does not see `$argv`); `Environment.get` → `getenv` coerced to
  `null`; `Environment.all` → `getenv()` + `ksort`.
