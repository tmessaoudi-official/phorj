# Standalone executables — `phg build`

`phg build` compiles a program into a **single native executable** that runs on the bytecode VM
with no Phorj install. The build loads the program the way `phg run` does and packs every file it
reaches into a CRC-guarded, versioned section of the output binary (`.phorj` on ELF); at startup the
binary detects that section and runs it on the VM — a third surface on the parity spine, so it must
match `phg run` byte-for-byte.

```bash
phg build app.phg                 # -> ./app for the host (x86_64-linux-gnu)
phg build app.phg -o dist/app     # choose the output path
./app                                # runs with no phorj on the machine
```

Building `app.phg` here (host build) and running the result prints exactly what
`phg run app.phg` prints:

```
phorj standalone build
fib(0) = 0
fib(1) = 1
fib(2) = 1
fib(3) = 2
fib(4) = 3
fib(5) = 5
fib(6) = 8
fib(7) = 13
fib(8) = 21
fib(9) = 34
```

- The output is a normal native executable (host: ELF64 `x86_64-linux-gnu`). It carries the VM plus
  the embedded program, so its size tracks the Phorj runtime, not the length of `app.phg`.
- `app.phg` is also in the byte-identity sweep — it runs on both backends
  (`phg run app.phg`, `phg run --tree-walker app.phg`) like every example here.
- `tests/build.rs` gates that a built binary's output equals the VM's, so the embedded-source path
  can never silently drift from the VM.

## A project of several files

A project builds the same way, from its entry. The build checks the program exactly as `phg run`
does (so a warning-as-error such as `E-UNUSED-IMPORT` stops it too), then packs the files the loader
read: the entry, the `src/` files it reaches, the `vendor/` packages it imports. A file the program
never reaches is left out. The binary needs none of those files at run time, and does not read a
project that happens to sit beside it:

```bash
cd examples/project/withdeps
phg build src/main.phg -o /tmp/withdeps   # packs src/main.phg and vendor/Acme/Strutil/text.phg
cd / && /tmp/withdeps                     # == Phorj deps == / vendored offline!
```

Inside the binary the files live under `app/`, so a fault's trace names `app/src/main.phg`, not
the folder the build ran in. A file the loader reaches through a symbolic link that leads outside
the application folder (the parent of `src/` or `vendor/`, else the entry's own folder) is refused
at build time: the binary would carry a file from somewhere else. `tests/build_project.rs` builds
every example project, deletes its folder, and checks the binary prints what `phg run` printed.

## A binary that serves — `--role`

What a built binary does when it starts is chosen when it is built, from the entries the program
declares:

| the program declares | `phg build` gives a binary that |
|---|---|
| only `#[Entry(kind: EntryKind.Cli)]` | runs it (the case above) |
| only `#[Entry(kind: EntryKind.Web)]` | serves it, as `phg serve` would |
| both | needs `--role web` or `--role cli`; without it the build is refused with `E-BUILD-ROLE-AMBIGUOUS` |

`service.phg` here declares both, so it says which:

```bash
phg build service.phg --role web -o service   # ./service serves on 127.0.0.1:8080
phg build service.phg --role cli -o service   # ./service prints "hello from /"
```

A served binary takes its address, timeout and workers from the program's `ServeConfig` (or the
`phg serve` defaults), and its build profile from the container (`--dev` gives the rich fault page,
as `phg serve --dev` does). Its command line belongs to the program (`Process.arguments()`), so
`./service --address …` is an argument for the program, not a serve flag. `--role` naming an entry
the program does not declare is refused with `E-BUILD-ROLE-ABSENT`, and a program that declares no
entry at all with `E-BUILD-NO-ENTRY` (a function named `main` with no `#[Entry]` is not an entry):
the build stops instead of writing a binary that would fail the moment it runs. `phg explain` covers
the three codes.

`tests/build_role.rs` builds each case and compares a served binary's response with `phg serve` on
the same file. The served binary has been run on Linux; on Windows it is still owed.

## Cross-compiling (other OSes)

```bash
phg build app.phg --target x86_64-unknown-linux-musl   # one target
phg build app.phg --all                                # every supported target
```

Cross builds need a stub (a `phg` for the target) and keep it in a per-target cache keyed on the
Phorj binary's own hash (rebuilding Phorj invalidates stale stubs). A stub is built from source with
**cargo-zigbuild** (the zig toolchain as the linker) only when the running `phg` was built in a phorj
checkout and you run it from that checkout's root; anywhere else it is downloaded from the release
registry and checked against the sha256 manifest baked into `phg`. Every cached stub is re-hashed
on reuse, and a changed one is replaced. Supported today:
Linux `x86_64-musl`, `aarch64-{gnu,musl}`, and `x86_64-pc-windows-gnu`. Each produced binary
self-reads its own object format (ELF / PE / Mach-O) via std-only, checked-arithmetic section
readers. The macOS reader ships and is fixture-tested, but producing a *signed* macOS stub is
deferred — see `ROADMAP.md` (M2.5 Phase 3: distribution & signing).

## Build profiles — `--dev` (M-DX S0)

A built artifact carries a **build profile** baked into its container: **Release by default**, or
**Dev** with `--dev`.

```bash
phg build app.phg            # Release artifact (the shipped default)
phg build app.phg --dev      # Dev artifact (debug-oriented)
```

The profile gates *side-channels only* — value inspection, richer fault detail, the debugger (as
those land). It is **secure by construction**: the profile lives in the artifact's `.phorj`
container, chosen at build time, so **no environment variable can flip a Release binary into Dev at
runtime**. And it is invisible to program behavior — a Dev and a Release build of the same program
print byte-for-byte the same output (the M-DX keystone: a profile never changes observable
behavior). `phg run` is Dev (the interactive tool); `phg serve` is Release unless `--dev`
(its rich HTML fault page leaks traces/source, so it is Dev-only).
