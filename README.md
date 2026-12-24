# Phorj

[![CI](https://github.com/tmessaoudi-official/phorj/actions/workflows/ci.yml/badge.svg)](https://github.com/tmessaoudi-official/phorj/actions/workflows/ci.yml)
[![Playground](https://img.shields.io/badge/try_it-playground-blue)](https://tmessaoudi-official.github.io/phorj/)

> **Developer preview, not production-ready.** Phorj is a pre-1.0 project built by one developer.
> Things will change and some will break. Bug reports and honest feedback are very welcome.

**The approachability of PHP, with a compiler that catches your mistakes before production does.**

Phorj is a statically-typed language that keeps PHP's mental model: classes, string interpolation, a
short path from idea to running program. It adds what PHP checks too late or never: types checked
before the program runs, immutable bindings by default, null safety, and integer overflow that is an
error instead of a silent switch to float.

```phorj
package Main;

import Core.Output;
import Core.Map;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

function findUser(Map<string, string> users, string name): string? {
    return users.get(name);            // an absent key gives null, never a crash
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    var users = ["ann" => "Ann"];
    string? user = findUser(users, "bob");
    Output.printLine(user?.upperCase() ?? "no such user");
}
```

Forget the `?.` and the program does not compile:

```text
type error at 17:36: cannot call method `upperCase` of optional `string?`; use `?.` for null-safe access or unwrap with `!`
  [E-OPT-USE]
```

The same mistake in PHP 8.6 runs, prints an empty string and a deprecation notice, and exits 0.

## What Phorj stands for

- **A complete language, not a toy.** Phorj aims to be a fully featured, general-purpose language:
  web servers, databases, concurrency, native binaries and the tooling around them. It is not a PHP
  runtime and not a PHP dialect.
- **PHP is the starting point, not the ceiling.** What PHP gets right stays; what breaks sound design
  changes, syntax included. An experienced PHP developer should recognise the concepts on day one.
- **Built to help the PHP community.** `phg transpile` lets a team adopt Phorj one file at a time and
  keep deploying on the PHP they already run. `phg lift` brings existing PHP code onto a typed
  foundation. The bridge works in both directions, so nobody is stranded.
- **Better is measured, not claimed.** Speed, memory, safety and clarity each have a bar to beat PHP
  on. Where Phorj is not there yet, it is written down in [`KNOWN_ISSUES.md`](KNOWN_ISSUES.md), the
  [open-defect queue](docs/plans/SLICE-STATE.md#defect-queue-dec-578--the-one-list-grades-ratified-2026-11-17-seeded-2026-11-13) and the [roadmap](ROADMAP.md), not hidden.

The longer version is in [`VISION.md`](VISION.md).

## What makes it different

- **One program, three engines, one output.** A tree-walking interpreter (the reference), a bytecode
  VM with a Cranelift JIT, and the program transpiled to PHP must print the same bytes and fail the
  same way. Differential tests enforce it on every example.
- **A bridge to PHP in both directions.** `phg transpile` turns Phorj into plain PHP you can deploy
  anywhere PHP 8.5+ runs. `phg lift` turns existing PHP into a Phorj draft that you review and finish.
- **Native when you want it.** `phg build` produces a single executable with no runtime to install.
- **Tooling included.** A language server (VS Code and JetBrains), formatter, test runner, debugger,
  package manager and an HTTP server (`phg serve`).

## A quick tour

Six things PHP either cannot do or only checks at run time, each a few lines long. The full programs are in
[`examples/showcase/`](examples/showcase/) and in the [playground](https://tmessaoudi-official.github.io/phorj/),
and every one prints the same output on the VM, the tree-walker and the transpiled PHP. The
excerpts below are trimmed: imports, `main` and helper functions are left out.

**Enums that carry data, and a `match` the compiler checks.** PHP enum cases cannot hold data, and
an incomplete `match` only fails at run time, on the input nobody tested.

```phorj
enum Payment { Card(string last4), Transfer(string iban), Cash }

function label(Payment p): string {
    return match (p) {
        Card(last4) => "card ending {last4}",
        Transfer(iban) => "transfer from {iban}",
        Cash() => "cash"
    };
}
```

Delete the `Cash()` arm and `phg check` answers `non-exhaustive match: missing Cash`.

**Generics.** Type parameters are checked at compile time and inferred where they can be. PHP has
no generics (`class Box<T>` is a parse error); the transpiled PHP erases `T` once the checker is done.

```phorj
class Box<T> {
    constructor(private T value) {}

    function get(): T {
        return this.value;
    }
}

var price = new Box(42);       // inferred: Box<int>
string s = price.get();        // a mistake: "expected `string`, found `int`"
```

**Typed errors.** A function's signature says how it can fail, `?` passes a failure up, and the
caller has to handle every case. In PHP, failure modes live in docblocks and runtime exceptions.

```phorj
function nextYear(string s): Result<int, Problem> {
    var age = parseAge(s)?;    // a failure returns early, still typed
    return new Result.Success(age + 1);
}
```

Writing `int age = parseAge(s);` is refused: ``expected `int`, found `Result<int, Problem>` ``.

**Overloading.** Functions can share a name and differ by parameter types or count. PHP refuses
the second declaration, so the PHP habit is one function full of `is_int()` checks.

```phorj
function describe(int n): string { return "an int: {n}"; }
function describe(string s): string { return "a string: \"{s}\""; }
```

**Extension methods.** Any function in scope can be called with method syntax on its first
argument, even on an `int`. Helpers read left to right instead of inside out.

```phorj
"hello".shout()                // same as shout("hello")
5.doubled().doubled()          // 20
```

**Dependency injection checked at compile time.** `inject()` builds the object graph from the
`#[Injectable]` classes and compiles to plain `new` calls: no container at run time.

```phorj
#[Injectable]
class Greeter {
    constructor(private Clock clock) {}
}

function app(): Greeter {
    return inject();
}
```

Forget `#[Injectable]` on `Clock` and the build fails with `E-DI-MISSING`, where a PHP container
would fail at run time.

Also in the box: exact `decimal` arithmetic for money (`0.1d + 0.2d == 0.3d` is `true`; some bugs on
its PHP output are still open, see the [defect queue](docs/plans/SLICE-STATE.md#defect-queue-dec-578--the-one-list-grades-ratified-2026-11-17-seeded-2026-11-13)), checked integer overflow,
union and intersection types, traits, pipes (`|>`), typed configuration, an HTTP server, SQL, and
green-thread concurrency with `spawn` and channels (native engines only: it has no PHP translation,
and `phg transpile` says so with a clear error).

## Try it

- **In your browser:** the [playground](https://tmessaoudi-official.github.io/phorj/) runs Phorj and
  its PHP output side by side.
- **On your machine:** prebuilt binaries for Linux x86_64, macOS (Intel and Apple Silicon) and
  Windows x86_64 are on the [rolling `dev` release](https://github.com/tmessaoudi-official/phorj/releases/tag/dev).

```sh
tar xzf phg-linux-x86_64.tar.gz
./phg run hello.phg
```

## How is Phorj built?

By one developer, part-time since June 2026, with AI as a pair programmer, under a strict
discipline: every change must pass the differential tests across all engines against a real PHP,
lints run with warnings denied, and no new feature starts while a serious bug is open. The rules
the AI works under are public in [`CLAUDE.md`](CLAUDE.md).

It is written in Rust with a small, vetted dependency set (17 crates, 14 in the default build; see
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)).

---

## Status

| Milestone | What | State |
|---|---|---|
| **M1** | Tree-walking interpreter + Phorj→PHP transpiler | ✅ complete |
| **M2** | Bytecode compiler + stack VM (byte-identical to the interpreter) | ✅ complete |
| **M2.5** | `phg build` → standalone native executables | 🔨 in progress (Linux + Windows cross-builds; macOS readers shipped, signing/notarization (3b) deferred) |
| **M3+** | Language enrichment (M3 🔨 mostly shipped), packages (M5 ✅), web (M6 🔨 core complete), tooling (M7 ✅), rich types (M-RT ✅) | see [docs/MILESTONES.md](docs/MILESTONES.md) |

Pre-1.0 and single-developer; the version number tracks milestone progress, not a release cadence.
Full status lives in [`docs/MILESTONES.md`](docs/MILESTONES.md).

## How it works

```
source .phg
  │  lexer        (&str → tokens)
  │  parser       (recursive descent → AST)           depth-guarded
  │  checker      (type-check gate; validates, does not annotate)
  ▼
validated AST
  ├─▶ interpreter      tree-walker        → stdout   ┐ the reference semantics (the oracle)
  ├─▶ compiler → VM    bytecode stack VM  → stdout   │ byte-identical to the interpreter
  ├─▶ transpiler       AST → PHP source   → stdout   ┘ runs under real PHP, byte-identical
  └─▶ build            embed source in a native binary that self-runs on the VM
```

The interpreter is the **reference semantics**; the VM must match it **byte-for-byte**, enforced by a
differential test harness (`tests/differential.rs`) that runs every example through both backends. A
standalone built binary is a third surface on the same spine: it runs its embedded source on the VM
and must produce identical output. See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the module
map and [`docs/INVARIANTS.md`](docs/INVARIANTS.md) for the rules that keep all surfaces in lock-step.

## Install

### From source

```sh
scripts/dk cargo build --release        # produces target/release/phg
scripts/dk cargo test                   # full suite
scripts/dk cargo clippy --all-targets   # lints (warnings are denied)
```

`scripts/dk` runs each command in the toolchain image (`docker/Dockerfile`: the pinned Rust, PHP 8.6 for the
byte-identity oracle with an 8.5 image for the compatibility floor, and the rest), so the host needs only docker (with its compose plugin), bash, git and coreutils; see CONTRIBUTING.md. The same
`cargo` commands work outside it with the toolchain `rust-toolchain.toml` pins.

Toolchain: Rust (edition 2021). The core is std-first with **17 vetted, feature-gated
dependencies** (14 in the default build: `argon2`, `regex` + `fancy-regex`, `ctrlc` + `signal-hook`, `corosensei`, `cranelift`×3
for the JIT, `rusqlite`, `unicode-segmentation`, `rustls` + `webpki-roots` for the HTTPS client, `html5ever` for HTML; plus feature-gated
mail/Postgres/MySQL) —
cargo fetches them automatically; see
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and
`docs/specs/UNIFIED-SPEC.md#external-dependency-policy`.

### Prebuilt binary

Standalone binaries (no runtime to install) are published per release as archives —
`phg-linux-x86_64.tar.gz`, `phg-windows-x86_64.zip`, `phg-macos-x86_64.tar.gz`,
`phg-macos-aarch64.tar.gz` (each bundles the `phg` binary with the licenses + README). Extract
and run:

```sh
tar xzf phg-linux-x86_64.tar.gz
./phg run yourfile.phg
```

## Quick start

```sh
$ phg run examples/hello.phg
Hello, Phorj!

$ echo 'package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind;
  #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("{1 + 2}"); }' | phg run -
3

$ phg run -e 'package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind;
  #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("inline!"); }'
inline!
```

## CLI

```
phg <command> <source> [options]
```

**Commands** (each is a stage of the pipeline):

| Command | Does | On error |
|---|---|---|
| `run` | lex → parse → type-check → compile → stack VM (`--tree-walker` selects the tree-walking interpreter oracle) | exit 1 |
| `check` | type-check only, report success | exit 1 on type error |
| `parse` | dump the AST | exit 1 on parse error |
| `tokenize` | dump the token stream | exit 1 on lex error |
| `transpile` | type-check (gate) → emit PHP to stdout | exit 1 on type/transpile error |
| `lift` | PHP → a best-effort Phorj draft (inverse of `transpile`; review required) | exit 1 on parse/lift error |
| `disassemble` | type-check → compile → dump the bytecode (per-function listings + descriptor tables) | exit 1 on type error |
| `benchmark` | median-of-N timing of both backends + memory (peak/current RSS, Linux), output-identity gated | exit 1 if they fault or disagree |
| `build` | compile to a standalone native executable | exit 1 on type error / build failure |
| `add` / `install` / `update` / `remove` | package manager (DEC-316): manage `phorj.json` deps, fetch + pin into `vendor/`, writing `phorj.lock` — the only network-touching commands besides `build --target`'s verified stub download (`phg vendor` is retired and errors) | exit 1 on fetch/lock failure |
| `serve` | run an HTTP server that dispatches requests to a Phorj `handle(Request): Response` | exit 1 on bind/handler error |
| `test` | discover + run `test "name" { … }` blocks (under `tests/`, or a given file/dir) with `Core.Test` assertions | exit 1 if any test fails |
| `format` | format source to canonical form (`--check` for CI, `-` for stdin, in-place otherwise) | `--check`: exit 1 if any file would change; exit 2 on a parse error |
| `lsp` | run the Language Server over stdio | — |
| `debug` | interactive interpreter debugger (`--dap` for the Debug Adapter Protocol) | — |
| `extensions` | list compiled-in extensions (`--docs` emits the docs table) | — |
| `explain` | look up a diagnostic code (`phg explain E-UNKNOWN-IDENT`) | exit 1 on unknown code |

**Source** (for the run-family commands):

| Form | Reads the program from |
|---|---|
| `<file>` | a file path |
| `-` | standard input |
| `-e <code>` / `--eval <code>` | inline source text |
| `-- <file>` | a file path that may start with `-` |

**Global flags:** `-h` / `--help` (full usage; `phg <command> --help` gives per-command help with
worked examples) · `-v` / `--version`.

No arguments → usage on stderr, exit 2. Unreadable file → exit 1.

## Standalone executables (`phg build`)

`phg build foo.phg` produces a native executable that runs `foo.phg` on the VM with **no Phorj
install** required. The build loads the program the way `phg run` does and packs every file it
reaches (the project's `src/` and `vendor/` included) into a named object-file section (a versioned,
CRC-guarded container); at startup the binary detects and runs it, with no project folder beside it.

```sh
phg build foo.phg -o foo                     # host build
phg build foo.phg --target x86_64-unknown-linux-musl -o foo-musl
phg build foo.phg --all                      # host + all supported cross-targets → dist/
```

A program whose only entry is `#[Entry(kind: EntryKind.Web)]` builds a binary that **serves**, with
the address and settings from its own `ServeConfig`; a program with both a Cli and a Web entry is
built with `--role web` or `--role cli` (see [`examples/build/`](examples/build/README.md)).

Cross-compilation uses [`cargo-zigbuild`](https://github.com/rust-cross/cargo-zigbuild) (zig as the
linker) plus `llvm-objcopy`. Supported targets today: `x86_64-unknown-linux-musl`,
`aarch64-unknown-linux-{gnu,musl}`, `x86_64-pc-windows-gnu`. The Mach-O/macOS section reader ships and
is tested, but macOS *stub production* (signing) is deferred to a later phase — apple targets are
rejected with a clear message. A cross-build compiles its stub from source only when you run the
`phg` built in a phorj checkout, from that checkout's root; any other `phg` downloads a prebuilt stub
and checks its SHA-256 against the manifest baked into the binary (the host build needs neither). See [ROADMAP.md](ROADMAP.md) for Phase 2/3 details.

## Testing (`phg test`)

Write tests *in Phorj* and run them with one command:

```phorj
package Main;
import Core.Test;

function add(int a, int b): int { return a + b; }

test "addition" {
    Test.assertEquals(add(2, 3), 5);
    Test.assertTrue(1 < 2);
}
```

```console
$ phg test            # every *.phg under tests/ (or: phg test <file|dir>)
... :: addition ... ok
1 passed, 0 failed, 1 tests in 1 files
```

A `test "name" { … }` block is checked like a `: void` body and runs on the interpreter; a failing
assertion (or any other fault) is reported with its message, line, and stack trace, and the runner
continues. Exit code is `0` iff every test passes — so `phg test` drops straight into CI. The
`Core.Test` assertions are `assert`, `assertTrue`/`assertFalse`, `assertEquals`/`assertNotEquals`,
`assertNull`/`assertNotNull`, and `assertFaults(() => T)` (passes iff the closure faults). A runnable
showcase lives in [`selftest/`](selftest/README.md).

## Formatting (`phg format`)

`phg format` rewrites source to a canonical form (`gofmt`/`rustfmt` shaped):

```sh
phg format                 # format every *.phg under the current directory, in place
phg format src/app.phg     # one file
phg format --check .       # CI gate: exit 1 if anything isn't formatted, write nothing
cat app.phg | phg format - # stdin → stdout
```

It is **meaning-preserving by construction** — it prints from the parsed AST (not by re-spacing
tokens), so formatting can never change what a program means; it is idempotent, and an unparseable
file is left untouched (its diagnostic is reported, exit 2). Comments are preserved. v1 is *tidy +
comment-safe* (canonical indentation, spacing, blank-line collapse, `->`→`:` return syntax); line
wrapping/width-reflow is a later addition.

## Editor support (`phg lsp`)

`phg lsp` is a [Language Server](https://microsoft.github.io/language-server-protocol/) over stdio, so
any LSP-capable editor gets:

- **Diagnostics** as you type — the *same* checker `phg check` runs, so editor squiggles equal the CLI
  (highlighting the whole offending token).
- **Hover** — the declaration signature of the symbol under the cursor (top-level *or* a local/param).
- **Go-to-definition** — jump to a function / class / enum / interface / trait / type declaration, or to
  a local binding (parameter, `var`, `for` variable, `if`-let, `catch`, destructure) in scope.
- **Completion** — top-level names, in-scope locals/params, and keywords.
- **Document symbols** — a structured outline (classes/enums/interfaces/traits expand to their members).
- **Find references** and **document highlight** of the symbol under the cursor.
- **Rename** — workspace-safe rename of a declaration and its references.
- **Formatting** — the same canonical form `phg format` produces.

The LSP itself adds no dependencies (hand-rolled JSON-RPC in `std` — no `tower-lsp`/`serde`).

**VS Code**: a thin client lives in [`editors/vscode/`](editors/vscode/) — see its README to run it in an
Extension Development Host or package it. **Other editors** (Neovim, Helix, PhpStorm, …): register a
language server for `*.phg` that launches `phg lsp` with stdio transport. For example, Neovim:

```lua
vim.lsp.start({ name = 'phorj', cmd = { 'phg', 'lsp' }, root_dir = vim.fn.getcwd() })
```

## Language at a glance

- **Static types** — `int`, `float`, `bool`, `string`, generic `List<T>`.
- **Local type inference** — `var x = expr;` infers the binding type from its initializer (still
  fully static, still immutable).
- **Type aliases** — `type UserId = int;` names a type for readability; compile-time only, erased in
  the transpiled PHP.
- **Immutable by default** — a binding is not reassignable unless it is declared `mutable`
  (`mutable int x = 1; x = x + 1;`); otherwise introduce a fresh binding (`int y = x + 1;`).
- **Functions** — `function f(int n): int { ... }`; the entry point is the function marked
  `#[Entry(kind: EntryKind.Cli)]` (imported from `Core.Runtime`), not a magic name.
- **Classes** — with **constructor promotion** (`constructor(private int total) {}` declares and
  assigns the field in one place), fields, and instance methods (`this`).
- **Enums** — algebraic data types with payloads:
  `enum Shape { Circle(float radius), Rect(float w, float h) }`.
- **`match`** — exhaustiveness-checked pattern matching over enum variants.
- **String interpolation** — `"area = {area(s)}"`.
- **`for ... in`** over lists — `for (int s in [80, 30, 55]) { ... }`.
- **Indexing** — `xs[i]` reads a list element by position; an out-of-range read is a clean runtime
  fault, never a silent wrong value.
- **Integer ranges** — `0..n` (exclusive) and `0..=n` (inclusive), mainly for `for (int i in 0..n)`.
- **Expression `if`** — `if (c) { e } else { e }` yields a value: `var x = if (c) { 1 } else { 2 };`.
- **Checked arithmetic** — int overflow and division-by-zero are clean runtime errors, never panics.
- **Sharp diagnostics** — type errors underline the offending span with a caret, suggest the nearest
  in-scope name on a typo, and carry a stable code you can look up with `phg explain <CODE>`.

A full capability matrix (implemented vs. planned) lives in [FEATURES.md](FEATURES.md); current
limitations in [KNOWN_ISSUES.md](KNOWN_ISSUES.md); the frozen language design in
`docs/specs/UNIFIED-SPEC.md#founding-language-design`.

## Examples

Every program under [`examples/`](examples/README.md) runs byte-identically on both backends (gated by
`tests/differential.rs`, which globs the directory — a new example is auto-gated the moment it lands).
`examples/realworld/` holds four real programs (a ledger, a shop, an RPG, a small library);
`examples/guide/` holds focused tours of each feature.

> **Byte-identity caveats (disclosed):** three exceptions to `interpreter ≡ VM ≡ transpiled PHP`. (1) *Concurrency*
> (`spawn`/`Channel`/`Task`) is permanently outside the PHP oracle — both backends still agree, the PHP leg is a
> hard error (`E-CONCURRENCY-NO-PHP`). (2) *A wait under a signal* (`Time.sleep`: DEC-487/DEC-497; a read of
> stdin: DEC-798; a child process or a lock: DEC-863): the sleep itself transpiles to `usleep`, and a **frozen** clock makes it a no-op on every leg, so every program the oracle
> can express agrees byte-for-byte — but the native backends return early when the process is signalled and
> the PHP leg cannot, because polling for SIGINT needs the `pcntl` ini extension the transpile rules forbid.
> (3) *Resource limits* (DEC-842): memory, stack depth and PHP's own nesting limits differ, so a program that
> reaches one may stop on one leg and run on another.
> The list is the table in [`docs/INVARIANTS.md`](docs/INVARIANTS.md) (§ T-1); a test checks the ruling, the test and
> the limits each row names.
>
> *(A third caveat listed here until 2026-09-04 — fault line numbers inside `"{…}"` interpolation reporting
> line 1 on the VM — was fixed by `531225ee` and is removed rather than left standing: both backends now
> report the true line. [Verified: a `10 / z` fault inside an interpolation on line 9 reports `at 9` on the
> VM and the tree-walker alike.])*

## Phorj → PHP transpiler

`phg transpile <file>` emits PHP 8.x (type-checked first): enums → an abstract base class plus a
`final` subclass per variant; `match` → an `instanceof` chain; interpolation → concatenation;
`printLine` → `echo`. The round-trip is verified against a real `php` in `tests/cli.rs`. The inverse
direction ships too: `phg lift <file.php>` produces a best-effort PHP → Phorj draft for human review
(see [`examples/lift/`](examples/lift/)).

## Roadmap & vision

- **[ROADMAP.md](ROADMAP.md)** — milestone-by-milestone plan from here to a full ecosystem.
- **[VISION.md](VISION.md)** — what Phorj is *for*, and the long-term ambition.
- **[docs/MILESTONES.md](docs/MILESTONES.md)** — living status with commit references.

## Contributing

Contributions are welcome — see **[CONTRIBUTING.md](CONTRIBUTING.md)** for the dev setup, the quality
gate, the test-driven workflow, and the correctness invariants you must preserve. By participating you
agree to the **[Code of Conduct](CODE_OF_CONDUCT.md)**. To report a security issue, see
**[SECURITY.md](SECURITY.md)**. For help, see **[SUPPORT.md](SUPPORT.md)**.

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in Phorj by you, as defined in the Apache-2.0 license, shall be dual-licensed as above,
without any additional terms or conditions. Phorj's vetted third-party dependencies (14
feature-gated crates) and their licenses are listed in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
