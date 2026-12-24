//! CLI surface text + argument shaping: version/help, source resolution.

/// The `--version` line: `phg <version>` (from `CARGO_PKG_VERSION`).
pub fn version_line() -> String {
    format!("phg {}", env!("CARGO_PKG_VERSION"))
}

/// The `--help` text: version banner + commands + source forms + options.
pub fn help_text() -> String {
    format!(
        "{version}\n\
         usage:\n  \
         phg <command> <source> [options]\n\n\
         commands:\n  \
         run        run the program on the bytecode VM (--tree-walker for the interpreter oracle)\n  \
         check      type-check only\n  \
         parse      print the AST\n  \
         tokenize   print the token stream\n  \
         transpile  emit PHP\n  \
         lift       PHP -> a Phorj draft (review required; inverse of transpile)\n  \
         disassemble print the compiled bytecode\n  \
         benchmark  benchmark the interpreter vs the VM (time + memory)\n  \
         build      compile to a standalone executable (-o <out>)\n  \
         serve      serve the program over HTTP (calls the registered web handler per request)\n  \
         lsp        run the language server over stdio (LSP; for editors)\n  \
         debug      run the program under the interactive debugger (dev; --dap for DAP)\n  \
         test       discover and run `test` blocks (under tests/, or a given file/dir)\n  \
         format     format source to canonical form (--check for CI; - for stdin)\n  \
         extensions list every extension: tier, cargo flag, and whether THIS build has it\n  \
         explain    explain a diagnostic code (e.g. phg explain E-UNKNOWN-IDENT)\n\n\
         source:\n  \
         <file>     read the program from a file\n  \
         -          read the program from stdin\n  \
         -e <code>  run an inline program (alias: --eval)\n  \
         --         treat the next argument as a file path (even if it starts with '-')\n\n\
         options:\n  \
         -h, --help     print this help and exit\n  \
         -v, --version  print the version and exit\n",
        version = version_line()
    )
}

/// Per-command help: a one-line description, the source/flag forms, and 1–2 worked examples.
/// An unknown command falls back to the top-level [`help_text`].
pub fn help_for(cmd: &str) -> String {
    let body = match cmd {
        "run" => {
            "run — run the program on the bytecode VM (the runtime).\n\n\
                  usage:\n  phg run <file | - | -e code> [--tree-walker] [--no-jit] [-- <args…>]\n\n\
                  flags:\n  \
                  --tree-walker   run on the tree-walking interpreter instead (the correctness\n                  \
                  oracle — slow by design, byte-identical to the VM; for validation, not everyday use)\n  \
                  --no-jit        run on the pure VM without native codegen (JIT is on by default;\n                  \
                  byte-identical to the JIT — an escape hatch, no rebuild needed)\n\n\
                  A program whose only entry is `#[Entry(kind: EntryKind.Web)]` is served, not run:\n\
                  `phg run` reports E-NO-ENTRY-FOR-ROLE and, on a terminal, offers `phg serve <file>`.\n\n\
                  examples:\n  \
                  phg run hello.phg\n  \
                  phg run -e 'package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind; #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"hi\"); }'\n  \
                  echo 'package Main; import Core.Output; import Core.Runtime.Entry; import Core.Runtime.EntryKind; #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"hi\"); }' | phg run -\n"
        }
        "check" => {
            "check — type-check only; print OK or the type errors, run nothing.\n\n\
                    usage:\n  phg check [--json] <file | - | -e code>\n\n\
                    flags:\n  \
                    --json   emit diagnostics as a JSON array (stage/severity/message/line/col/\n           \
                    code/hint) to stdout for editors/LSP; exit 0 if clean, 1 if errors\n\n\
                    examples:\n  \
                    phg check src.phg\n  \
                    phg check --json src.phg\n"
        }
        "parse" => {
            "parse — print the parsed AST (no type-check).\n\n\
                    usage:\n  phg parse <file | - | -e code>\n\n\
                    examples:\n  \
                    phg parse src.phg\n"
        }
        "tokenize" => {
            "tokenize — print the token stream with positions.\n\n\
                  usage:\n  phg tokenize <file | - | -e code>\n\n\
                  examples:\n  \
                  phg tokenize -e 'var x = 1;'\n"
        }
        "transpile" => {
            "transpile — emit idiomatic PHP for the program.\n\n\
                        usage:\n  phg transpile <file | - | -e code>\n\n\
                        examples:\n  \
                        phg transpile src.phg\n"
        }
        "lift" => {
            "lift — read PHP, emit a Phorj **draft** (the inverse of transpile). Best-effort and\n       \
                   REVIEW-REQUIRED: the output is a scaffold a human checks, prefixed `// lifted\n       \
                   (verify)`. Anything outside the Tier-1 subset (e.g. an unannotated `array`, an enum with methods,\n       \
                   `yield`) is refused with a clear `lift …` error rather than guessed.\n\n\
                   usage:\n  phg lift <file.php | - | -e code>\n  \
                   phg lift <dir> -o <outdir> [--vendor=report|--vendor=stub]\n\n\
                   a DIRECTORY lift lifts the whole tree in ONE pass into a phorj\n       \
                   project, so cross-file imports and framework attributes resolve; composer\n       \
                   vendor is REPORTED (`VENDOR-REPORT.md`), and every file that could not be\n       \
                   lifted is named with its reason (`LIFT-REPORT.md`).\n\n\
                   examples:\n  \
                   phg lift legacy.php\n  \
                   phg lift legacy.php > draft.phg\n"
        }
        "disassemble" => {
            "disassemble — print the compiled bytecode the VM will execute.\n\n\
                     usage:\n  phg disassemble <file | - | -e code>\n\n\
                     examples:\n  \
                     phg disassemble -e 'package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; #[Entry(kind: EntryKind.Cli)] function main(): void { int x = 1 + 2; }'\n"
        }
        "benchmark" => {
            "benchmark — benchmark the interpreter vs the VM (median wall-clock + memory).\n\n\
                    usage:\n  phg benchmark [--vs-php] [--no-jit] <file | - | -e code>\n\n\
                    flags:\n  \
                    --vs-php   also transpile + median-time the PHP backend (3-way comparison;\n             \
                               times PHORJ_PHP, else `php` on PATH, and says which\n                               OPcache and JIT it ran with; output-identity-gated)\n  \
                    --no-jit   time the VM alone, without native code\n\n\
                    examples:\n  \
                    phg benchmark examples/benchmark/workload.phg\n  \
                    phg benchmark --vs-php examples/benchmark/workload.phg\n"
        }
        "build" => {
            "build — compile to a standalone executable (embeds the whole application).\n\n\
                    The entry is loaded like `phg run` loads it: every file it reaches in\n\
                    `src/` and `vendor/` is checked and packed into the binary, which then needs\n\
                    none of those files beside it. Paths in its messages start with `app/`.\n\n\
                    The artifact runs on the same VM+JIT as `phg run` (it inherits the building\n\
                    phg's extensions/features). `PHG_NO_JIT=1 ./app` is the byte-identical pure-VM\n\
                    escape hatch — an env var, since the artifact's argv belongs to your program.\n\n\
                    What the artifact does is chosen at build time: a program whose only\n\
                    entry is `#[Entry(kind: EntryKind.Web)]` builds an artifact that SERVES (address,\n\
                    timeout and workers from its `ServeConfig`); a Cli-only one, an artifact that runs.\n\
                    A program with both needs `--role web|cli` (E-BUILD-ROLE-AMBIGUOUS otherwise);\n\
                    one with neither is refused (E-BUILD-NO-ENTRY).\n\n\
                    `phg build <entry> --php` instead transpiles the project INTO a host\n\
                    PHP app: every class/enum/interface/trait lands in the `.php` SIBLING of its\n\
                    `.phg` (PSR-4 addressing unchanged — zero composer edits for classes) plus ONE\n\
                    shared `_phorj/runtime.php` (helpers + injected preludes + free functions;\n\
                    register it once under composer `\"files\"` — the diff is printed, phg never\n\
                    edits composer.json). Unchanged siblings are skipped, so rebuilds are no-ops.\n\
                    No `#[Entry]` bootstrap is emitted — the host app owns the request lifecycle.\n\n\
                    usage:\n  phg build <file> [-o out] [--target triple | --all] [--role web|cli] [--dev]\n  \
                    phg build <entry> --php\n\n\
                    examples:\n  \
                    phg build app.phg\n  \
                    phg build app.phg -o dist/app\n  \
                    phg build service.phg --role web\n  \
                    phg build app.phg --target x86_64-unknown-linux-musl\n  \
                    phg build src/main.phg --php\n"
        }
        "test" => {
            "test — discover and run `test \"name\" { … }` blocks on the interpreter.\n\n\
                   With no path, runs every `*.phg` under the current directory's `tests/`\n\
                   directory. With a path, runs that file, or every `*.phg` under that directory.\n\
                   Each test runs independently; a failing assertion (or any fault) is reported with\n\
                   its message and the test keeps going. Exit 0 iff every test passed, else 1.\n\n\
                   usage:\n  phg test [path…]\n\n\
                   examples:\n  \
                   phg test\n  \
                   phg test tests/math.phg\n  \
                   phg test tests/\n"
        }
        "format" => {
            "format — format Phorj source to canonical form (comment-preserving, meaning-preserving).\n\n\
                  Prints from the parsed AST, so formatting never changes what the program means\n\
                  (parse(fmt(x)) == parse(x)); it is idempotent, and an unparseable file is left\n\
                  untouched (its diagnostic is reported, exit 2). v1 is tidy + comment-safe (canonical\n\
                  indentation/spacing/blank-lines), no line-wrapping yet.\n\n\
                  usage:\n  phg format [--check] [path… | -]\n\n\
                  flags:\n  \
                  --check   report files that aren't already formatted and exit 1; write nothing (CI)\n\n\
                  paths:\n  \
                  <none>    format every *.phg under the current directory, recursively\n  \
                  <file>    format that file in place\n  \
                  <dir>     format every *.phg under that directory in place\n  \
                  -         read from stdin, write the formatted result to stdout\n\n\
                  examples:\n  \
                  phg format\n  \
                  phg format src/app.phg\n  \
                  phg format --check .\n  \
                  cat app.phg | phg format -\n"
        }
        "explain" => {
            "explain — print the explanation for a diagnostic code.\n\n\
                      usage:\n  phg explain <CODE>\n\n\
                      examples:\n  \
                      phg explain E-UNKNOWN-IDENT\n"
        }
        "add" => {
            "add — add a dependency to phorj.json and install it.\n\n\
                  usage: phg add <Publisher/Name>[@version] [--git <url> --ref <tag>] [--path <dir>]\n\n\
                  SOURCE (pick one):\n\
                    (default)      registry — `phg add Acme/Json` or `phg add Acme/Json@^1.2`\n\
                    --git + --ref  a git repo at a tag/branch/commit\n\
                    --path <dir>   a local directory (dev dependency)\n\n\
                  Writes vendor/<Publisher>/<Name>/ and phorj.lock. One of the only network\n\
                  commands — run/check/transpile never touch the network (Invariant 10).\n"
        }
        "install" => {
            "install — fetch + vendor every dependency in phorj.json, write phorj.lock.\n\n\
                      usage: phg install\n\n\
                      Resolves the require map (registry/git/path) transitively into\n\
                      vendor/<Publisher>/<Name>/ and pins each with a tree SHA-256 in phorj.lock.\n\
                      With an existing phorj.lock, git and registry dependencies are installed at\n\
                      their locked versions and must match the locked commit and hash: a moved tag\n\
                      or a version gone from the index is an error until `phg update`. A dependency\n\
                      whose spec changed in phorj.json re-resolves on its own.\n"
        }
        "update" => {
            "update — re-resolve dependencies to the newest satisfying versions.\n\n\
                     usage: phg update\n\n\
                     Re-runs resolution from phorj.json (ignoring the old lock) and rewrites\n\
                     phorj.lock + vendor/.\n"
        }
        "remove" => {
            "remove — drop a dependency from phorj.json and vendor/, then re-resolve.\n\n\
                     usage: phg remove <Publisher/Name>\n"
        }
        "serve" => {
            "serve — serve a program (or a site directory) over HTTP/1.1.\n\n\
                    SITE MODE: `phg serve <dir>` — <dir> is the app root; the docroot is\n\
                    <dir>/public (the ONLY web surface: static assets served with MIME + ETag/\n\
                    Last-Modified + traversal guards; `.phg` source is NEVER served) and the one\n\
                    web entry is <dir>/public/index.phg. Code lives OUTSIDE public/ (src/,\n\
                    vendor/) — structurally unreachable from the web.\n\n\
                    HANDLER MODE: `phg serve <file>` — no docroot, no statics (dev/demos).\n\n\
                    The program must have a WEB ENTRY that registers a handler:\n\
                    `#[Entry(kind: EntryKind.Web)] function web(): void` whose body calls\n\
                    `Http.serve(cfg, handler)` with a `(Request) => Response` closure. `serve`\n\
                    registers and returns; the runtime frames each incoming request, calls that\n\
                    handler, and writes the bytes back. HTTP/1.1 keep-alive serves up to 100\n\
                    requests per connection while a --timeout is set (with --timeout 0, one request\n\
                    per connection); the last response says `Connection: close`. An idle kept-alive\n\
                    connection gives its worker up to a connection waiting for one. A request fault\n\
                    degrades to a 500; a malformed request 400s. If\n\
                    nothing is registered, `phg serve` refuses at startup — see\n\
                    `phg explain E-SERVE-NO-HANDLER`, which also covers migrating an older\n\
                    `respond(bytes): bytes` or `handle(Request): Response` entry. A program whose only\n\
                    entry is `#[Entry(kind: EntryKind.Cli)]` is a different case — the verb, not the\n\
                    program, is wrong: `phg serve` reports E-NO-ENTRY-FOR-ROLE and, on a terminal,\n\
                    offers `phg run <file>` (never for a site directory, which `phg run` cannot take).\n\n\
                    Concurrency (--workers, M6 W3): each request is handled on its own worker thread\n\
                    with its own value heap (the Rc heap is never shared — values don't cross threads),\n\
                    so the server scales across CPU cores. Default = number of cores; --workers 1 is the\n\
                    single-threaded server. Bind 127.0.0.1 (the default) on untrusted networks, and use\n\
                    --timeout so a slow/idle client cannot wedge a worker (slowloris). A per-connection\n\
                    read/write error never ends the server — it is logged and the next connection is\n\
                    served.\n\n\
                    CONFIG vs FLAGS: the `ServeConfig` the program passes to\n\
                    `Http.serve` is the DEFAULT source for the address, worker count and timeout — so\n\
                    `Http.serve(new ServeConfig(port: 3000), h)` binds 3000 with no flags at all. A flag\n\
                    you actually pass, whose value differs, WINS — and prints one\n\
                    `W-SERVE-CONFIG-OVERRIDDEN` line naming the field, so an override is never silent.\n\
                    A field left at its class default reads as unset (a constructed object carries no\n\
                    provenance); see `phg explain W-SERVE-CONFIG-OVERRIDDEN`.\n\n\
                    HTTPS: there is NO --tls flag. TLS turns on because the ServeConfig\n\
                    sets BOTH `cert` and `key`, and for no other reason; `tlsMinVersion` (\"1.2\"\n\
                    default, or \"1.3\") is the floor. Requires a binary built with\n\
                    `--features http-server-tls` — TLS is not in the default build. Setting one of\n\
                    cert/key without the other is E-SERVE-TLS-INCOMPLETE: `phg serve` refuses to\n\
                    start rather than quietly serving plain HTTP on a port you believe is encrypted.\n\
                    See `phg explain E-SERVE-TLS-INCOMPLETE` and examples/web/README.md.\n\n\
                    Requests run on the bytecode VM by default (faster than the tree-walker —\n\
                    measured ~2.3x lower end-to-end latency on a representative handler, byte-identical\n\
                    output); --tree-walker selects the interpreter oracle instead.\n\n\
                    usage:\n  phg serve <file> [--address 127.0.0.1:8080] [--timeout SECONDS] [--workers N] [--tree-walker]\n\n\
                    options:\n  \
                    --address ADDR       host:port to bind (default: the ServeConfig, else 127.0.0.1:8080)\n  \
                    --timeout SECONDS  a request must arrive whole within it (else 408); also each write; 0 = none (default: the ServeConfig, else 30)\n  \
                    --workers N        request concurrency; 1 = single-threaded (default: the ServeConfig, else CPU cores)\n  \
                    --tree-walker      run requests on the interpreter oracle, not the (default) VM\n  \
                    --dev              rich HTML error page on an uncaught fault (DEV ONLY; prod = bare 500)\n\n\
                    examples:\n  \
                    phg serve examples/web/server/serve.phg\n  \
                    phg serve app.phg --address 0.0.0.0:3000 --timeout 15 --workers 8\n"
        }
        "lsp" => {
            "lsp — run the Phorj language server over stdio (LSP for editors).\n\n\
                   Speaks JSON-RPC on stdin/stdout; takes no source argument. Editors (VSCode,\n\
                   PhpStorm, or any LSP client) launch `phg lsp` as the server command; it serves\n\
                   diagnostics, hover, and completion backed by the checker.\n\n\
                   usage:\n  phg lsp\n"
        }
        "debug" => {
            "debug — run the program under the interactive debugger (dev-only, interpreter).\n\n\
                     Reads debugger commands on stdin and writes the UI to stderr; `--dap` speaks the\n\
                     Debug Adapter Protocol instead (for editor debug integration). Source load is\n\
                     project-aware (nearest ancestor with a src/ directory, else the current directory).\n\n\
                     usage:\n  phg debug [--dap] <file>\n\n\
                     examples:\n  \
                     phg debug app.phg\n"
        }
        _ => return help_text(),
    };
    format!("{}\n{body}", version_line())
}

/// Where a command reads its program from, resolved from the args after the subcommand.
#[derive(Debug, PartialEq, Eq)]
pub enum SourceSpec {
    /// Read the program from this file path.
    File(String),
    /// Read the program from standard input.
    Stdin,
    /// Run this inline program text directly.
    Inline(String),
}

/// Resolve the program source from the args following the subcommand (`args[2..]`):
/// `<file>` | `-` (stdin) | `-e <code>` / `--eval <code>` | `-- <file>`. Returns `None` on a usage
/// error (missing source, dangling `-e`, an unknown leading-`-` arg, or extra positionals) — the
/// caller prints usage and exits 2.
pub fn resolve_source(rest: &[String]) -> Option<SourceSpec> {
    resolve_source_and_args(rest).map(|(spec, _)| spec)
}

/// Like [`resolve_source`], but also returns the program's arguments (`Core.Process.arguments()`), taken
/// from a `--` terminator (Q5 of the Process-I/O design). Grammar:
/// `<file> [-- arg…]` | `- [-- arg…]` | `-e <code> [-- arg…]` | `-- <file> [-- arg…]`.
/// The **leading** `--` is the existing literal-path escape (`-- <file>`, for a path beginning with
/// `-`); a *non-leading* `--` separates phg's source-spec from the program's argv. So
/// `phg run app.phg -- a b` → `File(app.phg)` + `["a","b"]`, while `phg run -- -weird.phg -- a` →
/// `File(-weird.phg)` + `["a"]`. Returns `None` on a usage error (the caller prints usage, exits 2).
pub fn resolve_source_and_args(rest: &[String]) -> Option<(SourceSpec, Vec<String>)> {
    // Leading `--`: literal-path escape. `-- <file>` (no argv) | `-- <file> -- <argv…>`.
    if rest.first().map(String::as_str) == Some("--") {
        return match &rest[1..] {
            [path] => Some((SourceSpec::File(path.clone()), Vec::new())),
            [path, sep, args @ ..] if sep == "--" => {
                Some((SourceSpec::File(path.clone()), args.to_vec()))
            }
            _ => None,
        };
    }
    // Otherwise split the source-spec (before the first `--`) from the program argv (after it).
    let (head, args) = match rest.iter().position(|a| a == "--") {
        Some(i) => (&rest[..i], rest[i + 1..].to_vec()),
        None => (rest, Vec::new()),
    };
    let spec = match head {
        [flag, code] if flag == "-e" || flag == "--eval" => SourceSpec::Inline(code.clone()),
        [one] if one == "-" => SourceSpec::Stdin,
        [one] if !one.starts_with('-') => SourceSpec::File(one.clone()),
        _ => return None,
    };
    Some((spec, args))
}

/// Where the program's own argv starts in `rest` (the words after the subcommand): the index of the
/// `--` that ends the source spec, or `rest.len()`. phg reads its own flags only before it, so a
/// program argument spelled like a phg flag (`phg run app.phg -- --json`) reaches the program verbatim
/// and switches nothing (PHG-STRIPS-OWN-FLAGS-FROM-PROGRAM-ARGV). Same grammar as
/// [`resolve_source_and_args`]: a `--` before any source word is the literal-path escape and
/// `-e`/`--eval` takes the next word. Never more than `rest.len()`.
pub fn program_argv_start(rest: &[String]) -> usize {
    let mut i = 0;
    let mut source = false;
    while i < rest.len() {
        match rest[i].as_str() {
            "--" if source => return i,
            "--" | "-e" | "--eval" => {
                source = true;
                i += 2;
                continue;
            }
            a if a == "-" || !a.starts_with('-') => source = true,
            _ => {}
        }
        i += 1;
    }
    rest.len()
}

/// The words a run-family command resolves its source from: phg's own flags removed from `flags`
/// (the words before [`program_argv_start`]), then the program's `argv` (from its `--`) verbatim.
pub fn strip_phg_flags(flags: &[String], argv: &[String]) -> Vec<String> {
    const OWN: [&str; 5] = [
        "--vs-php",
        "--json",
        "--dump-on-fault",
        "--tree-walker",
        "--no-jit",
    ];
    flags
        .iter()
        .filter(|a| !OWN.contains(&a.as_str()))
        .chain(argv)
        .cloned()
        .collect()
}
