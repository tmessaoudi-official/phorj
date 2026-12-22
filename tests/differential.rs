//! Differential harness (M2 P3): the bytecode VM (`cmd_run`) must produce byte-identical
//! stdout to the tree-walking interpreter (`cmd_treewalk`) for every P1–P3-surface program. This is
//! the M2 correctness spine (mirrors the transpiler round-trip-against-real-PHP technique).
//!
//! Parity covers *both* success and failure (M2 P3.5 Wave 0): `agree` checks the `Ok` output,
//! `agree_err` checks that a failing program faults the *same way* on both backends. Faults are
//! compared by semantic [`FaultKind`] rather than raw error text — the two backends share fault
//! bodies (e.g. `"division by zero"`) but the CLI wraps them with stage-specific prefixes
//! (`"runtime error:"` vs `"compile error:"`), so a raw `assert_eq!` would spuriously fail.

use phorj::cli::{cmd_run, cmd_run_exit, cmd_treewalk, cmd_treewalk_exit};
use phorj::value::faults;
use phorj::{cli, loader};
use std::process::Command;

/// Type-check `src`; return the error diagnostics (empty = well-typed). Auto-prepends
/// `package Main;` if absent. Used to test checker rejections without running a backend.
fn check_errs(src: &str) -> Vec<phorj::diagnostic::Diagnostic> {
    let src = with_pkg(src);
    let tokens = phorj::tokenizer::lex(&src).expect("lex ok");
    let prog = phorj::parser::Parser::new(tokens)
        .parse_program()
        .expect("parse ok");
    match phorj::checker::check(&prog) {
        Ok(_warnings) => Vec::new(),
        Err(e) => e,
    }
}

/// Transpile `src` to PHP; panics if the program fails to type-check or transpile.
/// Auto-prepends `package Main;` if absent.
fn transpile_ok(src: &str) -> String {
    let src = with_pkg(src);
    cli::cmd_transpile(&src).expect("transpile ok")
}

/// Assert the two backends agree on success output. Compares `Result` values structurally
/// (never `.expect()`): in release builds an unchecked-arithmetic divergence surfaces as an
/// `Err` rather than a panic, and a structural compare reports it as a clean mismatch.
/// Prepend the reserved `package Main; import Core.Runtime.Entry;` (M5 S1: every file is packaged, never inferred) to a test
/// program that doesn't already declare one. Done on a single leading segment with no newline so
/// line numbers are preserved — fault diagnostics that assert a line stay valid.
fn with_pkg(src: &str) -> String {
    // DEC-191 addendum: #[Entry] is import-gated; inject its import for embedded programs.
    // A file may open with comments.
    let src = if src.lines().any(|l| l.trim_start().starts_with("package ")) {
        src.to_string()
    } else {
        format!("package Main; {src}")
    };
    // DEC-191 addendum: import-gated attribute — inject the import AFTER the package segment
    // (imports may not precede `package`); same-line, preserving line numbers.
    if src.contains("#[Entry") && !src.contains("Core.Runtime.Entry") {
        let i = src.find(';').expect("package decl ends with ;");
        format!(
            "{} import Core.Runtime.Entry; import Core.Runtime.EntryKind;{}",
            &src[..=i],
            &src[i + 1..]
        )
    } else {
        src
    }
}

/// Both engines RUN `src` and print the same. A program both refuse would compare equal and prove
/// nothing, so it fails here.
fn agree(src: &str) {
    let src = with_pkg(src);
    let tree = cmd_treewalk(&src);
    let vm = cmd_run(&src);
    assert_eq!(
        tree, vm,
        "backend mismatch for:\n{src}\n  run={tree:?}\n  vm={vm:?}"
    );
    assert!(vm.is_ok(), "both engines refuse:\n{src}\n  {vm:?}");
}

/// Semantic classification of a runtime fault, independent of the CLI's stage-specific prefix.
/// Compared instead of raw error strings so backends that fault for the *same reason* at
/// *different pipeline stages* still register as agreeing.
#[derive(Debug, PartialEq, Eq)]
enum FaultKind {
    IntOverflow,
    DivZero,
    ModZero,
    StackOverflow,
    Unsupported,
    /// Reading a field absent from an instance — a checker-valid, runtime-reachable fault when an
    /// explicit (uninitialized) `Field` member is read (construction only populates promoted ctor
    /// params). Classified by body substring so the VM's line prefix doesn't split it from the
    /// interpreter's prefix-less rendering (M2 P4b).
    NoField,
    /// A computed static read before its initializer ran (STATIC-INIT-INDIRECT-READ).
    StaticUnset,
    /// A list index outside `0..len` — a checker-valid, runtime-reachable fault (the checker proves
    /// the index is an `int`, never that it is in range). Classified by body substring so the VM's
    /// `runtime error at N:` line prefix doesn't split it from the interpreter's prefix-less render
    /// (M3 S1.1). Without this arm an OOB program would fall to `Other(full_string)` and the line
    /// prefix would spuriously fail `agree_err`.
    IndexOob,
    /// `opt!` force-unwrap of a `null` value — a checker-allowed, runtime-reachable fault (the
    /// checker permits `!` but warns; absence is only known at runtime). Classified by body
    /// substring so the VM's `Op::Fault(ForceUnwrapNull)` and the interpreter's `rt(..)` agree (M3
    /// S2.5).
    ForceUnwrap,
    /// A range literal wider than `value::MAX_RANGE_LEN` — a checker-valid, runtime-reachable fault
    /// (the checker proves the bounds are ints, never that the span fits in memory). Both backends
    /// fault `"range too large"` (P1-#9) instead of OOM-aborting (exit 101); classified by body
    /// substring so the VM's line prefix doesn't split it from the interpreter's prefix-less render.
    RangeTooLarge,
    /// An explicit programmer abort — `panic`/`todo`/`unreachable`/failed `assert` (M-faults 2a). All
    /// four share one kind: their bodies are single-sourced on `FaultMsg`, so both backends render
    /// byte-identically; classifying by body substring keeps the VM's line prefix from splitting them.
    Panic,
    /// Bare `decimal /` with a non-terminating quotient (`1d/3d`, 2026-06-27 exact-or-fault). Both
    /// backends fault `"decimal division is not exact"`; classified by body substring so the VM's
    /// line prefix doesn't split it from the interpreter's prefix-less render.
    DecimalInexact,
    /// A green-thread runtime fault (M6 W4): `recv` on an empty channel or `join` on an incomplete
    /// task — checker-valid, runtime-reachable (the checker proves the receiver is a `Channel`/`Task`,
    /// never that a value is available). Both backends fault identically; classified by body substring
    /// so the VM's `at N:` line prefix doesn't split it from the interpreter's prefix-less render.
    Concurrency,
    /// DEC-302 `Enum.from(x)` with no matching backing value — a checker-valid, runtime-reachable
    /// fault (the checker proves `x` is the backing type, never that a variant carries it). Both
    /// backends fault with the single-sourced `enum_from_miss` body; classified by body substring so
    /// the VM's `at N:` prefix doesn't split it from the interpreter's prefix-less render.
    EnumFromMiss,
    /// Non-exhaustive `match` fall-through. A checker-unreachable backstop, but it gets its OWN kind
    /// rather than folding into `Panic`: DEC-361 found this exact body already DRIFTED (the PHP leg
    /// threw a bare `\UnhandledMatchError`, whose message is the empty string), and a kind shared with
    /// `panic` would have let a future drift hide behind an unrelated arm.
    NonExhaustiveMatch,
    /// The remaining single-sourced arithmetic bodies, each its own kind now that the table derives
    /// from `value::faults` — previously they had no arm at all and fell through to `Other(..)`,
    /// which meant an overflow-vs-scale divergence read as "both faulted differently" rather than as
    /// the specific mismatch it is.
    DecimalOverflow,
    DecimalScale,
    NegativeShift,
    NegativeExponent,
    /// DEC-461: the backtracking engine's step budget (`fancy-regex` `backtrack_limit`; PHP's
    /// `PREG_BACKTRACK_LIMIT_ERROR` maps to the same body) — the VM's `at N:` prefix would otherwise
    /// split it from the interpreter's render.
    RegexStepBudget,
    /// A native asked for more memory than the machine has (DEC-778).
    OutOfMemory,
    /// Anything the corpus doesn't yet classify — carried verbatim so a mismatch stays legible.
    Other(String),
}

/// Map a rendered error message to its [`FaultKind`] by matching on the fault *body*
/// (substring), which ignores the `"runtime error:"` / `"compile error:"` / `"… at L:C:"`
/// prefix the CLI prepends per pipeline stage.
fn classify(err: &str) -> FaultKind {
    for (needle, kind) in FAULT_TABLE {
        if err.contains(needle) {
            return kind();
        }
    }
    // Not a canonical fault body. `unsupported` / `compile error` are CLI stage words, not fault
    // bodies, so they are deliberately outside the table.
    if err.contains("unsupported") || err.contains("compile error") {
        return FaultKind::Unsupported;
    }
    FaultKind::Other(err.to_string())
}

/// The classification table — **derived from `phorj::value::faults`, never re-typed** (DEC-361).
///
/// This is the whole point of the ruling. `classify` is the test that exists to catch fault-body drift
/// across the three legs; keying it on its own independent copies of the twelve bodies made a drift
/// *invisible* rather than merely untested, which is strictly worse than having no test. Every needle
/// here is now the same `&'static str` the backends raise, so a body edited in one place and not the
/// other cannot type-check its way past this file.
///
/// Order matters only where one body is a prefix of another; none currently is, and
/// `every_canonical_fault_body_classifies` proves each entry round-trips to its own kind.
#[allow(clippy::type_complexity)]
const FAULT_TABLE: &[(&str, fn() -> FaultKind)] = &[
    ("step budget exceeded", || FaultKind::RegexStepBudget),
    // Before FAULT_OUT_OF_MEMORY, which its text contains.
    (faults::FAULT_TASK_STACK, || FaultKind::Concurrency),
    (faults::FAULT_OUT_OF_MEMORY, || FaultKind::OutOfMemory),
    (faults::FAULT_INT_OVERFLOW, || FaultKind::IntOverflow),
    (faults::FAULT_DIV_ZERO, || FaultKind::DivZero),
    (faults::FAULT_MOD_ZERO, || FaultKind::ModZero),
    (faults::FAULT_STACK_OVERFLOW, || FaultKind::StackOverflow),
    (faults::FAULT_INDEX_OOB, || FaultKind::IndexOob),
    (faults::FAULT_FORCE_UNWRAP_NULL, || FaultKind::ForceUnwrap),
    (faults::FAULT_RANGE_TOO_LARGE, || FaultKind::RangeTooLarge),
    (faults::FAULT_DECIMAL_NONTERMINATING, || {
        FaultKind::DecimalInexact
    }),
    (faults::FAULT_DECIMAL_OVERFLOW, || {
        FaultKind::DecimalOverflow
    }),
    (faults::FAULT_DECIMAL_DIV_ZERO, || FaultKind::DivZero),
    (faults::FAULT_DECIMAL_MOD_ZERO, || FaultKind::ModZero),
    (faults::FAULT_DECIMAL_SCALE, || FaultKind::DecimalScale),
    (faults::FAULT_NEGATIVE_SHIFT, || FaultKind::NegativeShift),
    (faults::FAULT_NEGATIVE_EXPONENT, || {
        FaultKind::NegativeExponent
    }),
    (faults::FAULT_CHANNEL_EMPTY, || FaultKind::Concurrency),
    (faults::FAULT_JOIN_INCOMPLETE, || FaultKind::Concurrency),
    (faults::FAULT_NON_EXHAUSTIVE_MATCH, || {
        FaultKind::NonExhaustiveMatch
    }),
    (faults::FAULT_PANIC_PREFIX, || FaultKind::Panic),
    (faults::FAULT_TODO, || FaultKind::Panic),
    (faults::FAULT_UNREACHABLE, || FaultKind::Panic),
    // AFTER todo/unreachable: `assert_with("x")` starts with FAULT_ASSERT, and the bare
    // `FAULT_ASSERT` is its own prefix, so this single entry covers both assert forms.
    (faults::FAULT_ASSERT, || FaultKind::Panic),
    (faults::FAULT_NO_ENUM_CASE_PREFIX, || {
        FaultKind::EnumFromMiss
    }),
    (faults::FAULT_NO_FIELD_PREFIX, || FaultKind::NoField),
    (faults::FAULT_STATIC_UNSET, || FaultKind::StaticUnset),
];

/// DEC-361's ratchet, in two halves.
///
/// **Half 1 — every canonical body classifies.** A body that falls through to `Other(..)` would make
/// `agree_err` compare whole strings including the VM's `at L:C:` line prefix, so a real agreement
/// would read as a divergence. Asserted for the payload-carrying forms too, since their SHAPE is what
/// the prefix consts promise.
///
/// **Half 2 — no body escapes the table.** The table cannot be enumerated by reflection, so this scans
/// `src/value/faults.rs` for every `pub const FAULT_*` and asserts each name appears in this file.
/// Adding a fault body without teaching `classify` about it therefore fails here — which is precisely
/// the "make `classify` DERIVE from those same consts" half of the ruling, mechanised.
#[test]
fn every_canonical_fault_body_classifies() {
    for (needle, kind) in FAULT_TABLE {
        let got = classify(needle);
        assert_eq!(
            got,
            kind(),
            "the canonical body {needle:?} does not classify to its own kind"
        );
        assert!(
            !matches!(got, FaultKind::Other(_)),
            "{needle:?} fell through to Other"
        );
    }
    // The payload forms: their bodies must classify by the prefix const alone.
    assert_eq!(classify(&faults::panic_with("boom")), FaultKind::Panic);
    assert_eq!(classify(&faults::assert_with("")), FaultKind::Panic);
    assert_eq!(classify(&faults::assert_with("why")), FaultKind::Panic);
    assert_eq!(classify(&faults::no_field("n", "C")), FaultKind::NoField);
    assert_eq!(
        classify(&faults::static_unset("A", "x")),
        FaultKind::StaticUnset
    );
    assert_eq!(
        classify(&faults::no_enum_case("Color", "9")),
        FaultKind::EnumFromMiss
    );
}

#[test]
fn no_canonical_fault_body_escapes_the_classification_table() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/value/faults.rs"),
    )
    .expect("read src/value/faults.rs");
    let this = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/differential.rs"),
    )
    .expect("read tests/differential.rs");
    let mut found = 0usize;
    for line in src.lines() {
        // `pub const FAULT_X: &str = …` — the definitions. The `pub use super::arith::{…}` re-export
        // block is covered by scanning for the same names in its own lines below.
        let Some(rest) = line.trim().strip_prefix("pub const FAULT_") else {
            continue;
        };
        let Some(name) = rest.split(':').next() else {
            continue;
        };
        found += 1;
        assert!(
            this.contains(&format!("faults::FAULT_{name}")),
            "src/value/faults.rs defines FAULT_{name} but tests/differential.rs never classifies it \
             — add it to FAULT_TABLE (DEC-361: classify must DERIVE from the consts)"
        );
    }
    // The arith re-exports live in a `pub use` block, not `pub const` lines — check them by name.
    for name in [
        "FAULT_DIV_ZERO",
        "FAULT_MOD_ZERO",
        "FAULT_INT_OVERFLOW",
        "FAULT_NEGATIVE_SHIFT",
        "FAULT_DECIMAL_OVERFLOW",
        "FAULT_DECIMAL_DIV_ZERO",
        "FAULT_DECIMAL_SCALE",
        "FAULT_DECIMAL_MOD_ZERO",
        "FAULT_DECIMAL_NONTERMINATING",
        "FAULT_NEGATIVE_EXPONENT",
    ] {
        assert!(
            src.contains(name),
            "src/value/faults.rs no longer re-exports {name} — the one import surface broke"
        );
        assert!(
            this.contains(&format!("faults::{name}")),
            "{name} is re-exported but never classified — add it to FAULT_TABLE"
        );
        found += 1;
    }
    assert!(found >= 20, "the scan found only {found} bodies — it broke");
}

/// Assert both backends *fail*, and fail with the same [`FaultKind`]. A backend that returns
/// `Ok` classifies to `None`, so an `Ok`-vs-`Err` divergence is flagged too.
fn agree_err(src: &str) {
    let src = with_pkg(src);
    if let Err(e) = cli::cmd_check(&src) {
        panic!("a program the checker refuses never faults:\n{src}\n{e}");
    }
    let tree = cmd_treewalk(&src);
    let vm = cmd_run(&src);
    let tree_kind = tree.as_ref().err().map(|e| classify(e));
    let vm_kind = vm.as_ref().err().map(|e| classify(e));
    assert_eq!(
        tree_kind, vm_kind,
        "fault-kind mismatch for:\n{src}\n  run={tree:?}\n  vm={vm:?}"
    );
    assert!(
        tree_kind.is_some(),
        "expected a fault but both backends succeeded for:\n{src}\n  run={tree:?}"
    );
    // DEC-530: the stdout written before the fault is part of the failure behaviour, so both
    // backends must hand back the same bytes.
    assert_eq!(
        pre_fault_stdout(cmd_treewalk_exit(&src)),
        pre_fault_stdout(cmd_run_exit(&src)),
        "pre-fault stdout mismatch (interpreter vs VM) for:\n{src}"
    );
}

/// Both engines refuse `src` at check time, for the reason `why` (a code or a piece of the message).
fn refused(src: &str, why: &str) {
    let src = with_pkg(src);
    for r in [cmd_treewalk(&src), cmd_run(&src)] {
        let e = r.expect_err(&src);
        assert!(e.contains(why), "expected `{why}` for:\n{src}\n{e}");
    }
    let checked = cli::cmd_check(&src).expect_err(&src);
    assert!(checked.contains(why), "expected `{why}`:\n{checked}");
}

/// The stdout a faulting run wrote before its fault (DEC-530). Panics if the run succeeded — every
/// caller has already established that it fails.
fn pre_fault_stdout(r: Result<(String, i64), cli::RunFailure>) -> String {
    r.expect_err("a faulting program").stdout
}

/// Run faulting transpiled PHP with its error display sent to STDERR (the CLI SAPI prints a fatal
/// error on stdout by default, which would make every stdout comparison differ for the wrong
/// reason). Scoped to the fault oracle: success runs keep `php_n_args` as it is. Returns
/// `(stdout, exited_zero, stderr)`.
fn run_php_fault(php: &str, php_src: &str) -> (String, bool, String) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("phorj_faultoracle_{}_{n}.php", std::process::id()));
    std::fs::write(&path, php_src).expect("write temp php");
    let out = Command::new(php)
        .args(php_n_args(php))
        .args(["-d", "display_errors=stderr"])
        .arg(&path)
        .output()
        .expect("spawn php");
    let _ = std::fs::remove_file(&path);
    (
        String::from_utf8(out.stdout).expect("utf-8 php stdout"),
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// `php_bin`, resolved once per process (the raw fn probes `php --version` on every call; the
/// fault-parity leg below runs it for many programs, so cache it). `None` ⇒ php unavailable /
/// `PHORJ_SKIP_PHP=1`.
fn php_bin_cached() -> Option<&'static str> {
    static PHP: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PHP.get_or_init(php_bin).as_deref()
}

/// DEC-255 fault-parity leg. `agree_err` proves `interp ≡ VM` fault on a program; this ALSO drives
/// the transpiled PHP and asserts it faults too (non-zero exit) — closing the byte-identity break
/// where phorj faults at RUNTIME but the naive PHP erasure silently succeeds (exit 0).
///
/// Scope is deliberately the RUNTIME-fault classes DEC-255 closed with throwing helpers (index/key
/// OOB, checked-int overflow incl. the native + gcd/lcm cases). A program that faults at COMPILE
/// time won't transpile (nothing for PHP to run); a quarantined/native-only/concurrency program has
/// no PHP leg — both are skipped, matching the success oracle's gates. Stdout is NOT compared: a
/// fault's partial stdout can legitimately differ; the parity contract here is fault-vs-no-fault.
///
/// NOT yet gated (surfaced by this leg, tracked as PENDING fault-parity decisions — see
/// C-decisions.md / KNOWN_ISSUES): `NoField` (PHP returns null+Warning, exit 0), `DecimalInexact`
/// (BCMath may round silently), and the heavy `StackOverflow`/`RangeTooLarge` classes (running them
/// through PHP would exhaust memory). Those need their own rulings before enrolling here.
fn agree_err_php(src: &str) {
    agree_err(src);
    let src = with_pkg(src);
    if uses_impure_native(&src) {
        return;
    }
    let Some(php) = php_bin_cached() else {
        return; // pre-commit / no php — the interp ≡ VM leg above still gates
    };
    let php_src = cli::cmd_transpile(&src).unwrap_or_else(|e| panic!("no PHP leg:\n{src}\n{e}"));
    let (stdout, ok, stderr) = run_php_fault(php, &php_src);
    assert!(
        !ok,
        "fault-parity break: phorj faults but PHP exited 0 (silent success) for:\n{src}\n\
         --- transpiled php ---\n{php_src}\n--- php stderr ---\n{stderr}"
    );
    // DEC-530: and it printed the same thing before faulting.
    assert_eq!(
        stdout,
        pre_fault_stdout(cmd_run_exit(&src)),
        "pre-fault stdout mismatch (PHP vs VM) for:\n{src}\n--- transpiled php ---\n{php_src}"
    );
}

/// The line `N` from a rendered `… error at N[:col]:` fault header, or `None` if absent. Used by the
/// W0-5 fault-line skew gate below.
fn fault_line(err: &str) -> Option<usize> {
    let after = &err[err.find(" at ")? + 4..];
    after
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .ok()
}

/// W0-5 (H §5): faults raised INSIDE a `"{…}"` interpolation report the wrong line on the VM —
/// `run` gives the true line, the VM reports line 1 (stack-trace frames likewise skewed). Message,
/// FaultKind, and exit code agree (so `agree_err` and the CLI differential stay green); only the line
/// diverges. This is a real break in the byte-identity claim, disclosed in KNOWN_ISSUES + G-1.1.
///
/// The fix needs VM debug symbols (scope IP ranges, LI-C1) and is scheduled W5-13. This test is the
/// ready gate: it asserts the VM line MATCHES `run` for three interpolation-fault shapes (index OOB,
/// divide-by-zero, force-unwrap — the H `r1`/`r6`/`r11` shapes). It fails today (VM reports 1), so it
/// is `#[ignore]`d; **un-ignore it when W5-13 lands** and it must go green.
#[test]
fn interpolation_fault_line_matches_between_backends() {
    // (source, true line of the fault — the line the `printLine` call sits on). Each faults inside a
    // `"{…}"` on a line != 1. (The original expectations were one line short; corrected 2026-09-02.)
    let cases: &[(&str, usize)] = &[
        (
            "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n    var xs = [1];\n    Output.printLine(\"v = {xs[9]}\");\n}",
            6,
        ),
        (
            "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n    Output.printLine(\"v = {1 / 0}\");\n}",
            5,
        ),
        (
            "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n    int? n = null;\n    Output.printLine(\"v = {n!}\");\n}",
            6,
        ),
    ];
    for (src, want) in cases {
        let run = cmd_treewalk(src).expect_err("program must fault on run");
        let vm = cmd_run(src).expect_err("program must fault on the VM leg");
        assert_eq!(
            fault_line(&run),
            Some(*want),
            "run must report the true line for:\n{src}\n{run}"
        );
        assert_eq!(
            fault_line(&vm),
            fault_line(&run),
            "VM fault line must match run (interpolation skew) for:\n{src}\n run={run}\n vm={vm}"
        );
    }
}

/// Programs spanning the whole P2 surface. Each must run identically on both backends.
const P2_PROGRAMS: &[&str] = &[
    // literals + interpolation
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("hello"); }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{42}"); Output.printLine("{3.14}"); Output.printLine("{true}"); }"#,
    // int + float arithmetic (formatting parity: 12.0 -> "12")
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{1 + 2 * 3 - 4}"); }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{2.0 * 3.0}"); Output.printLine("{7.5 / 2.5}"); }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{7 % 3}"); Output.printLine("{7.5 % 2.0}"); }"#,
    // comparison + equality + logical short-circuit
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{1 < 2}"); Output.printLine("{2 <= 2}"); Output.printLine("{3 > 4}"); }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{1 == 1}"); Output.printLine("{1 != 2}"); }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{1 < 2 && 2 < 3}"); Output.printLine("{1 > 2 || 3 > 2}"); }"#,
    // unary
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{-5}"); Output.printLine("{!false}"); }"#,
    // locals (int + float + string + bool)
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { int x = 10; float y = 2.5; Output.printLine("{x}"); Output.printLine("{y}"); }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { string s = "hi"; bool b = true; Output.printLine("{s}"); Output.printLine("{b}"); }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { int a = 3; int b = 4; Output.printLine("{a * a + b * b}"); }"#,
    // if / else
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { if (1 < 2) { Output.printLine("a"); } else { Output.printLine("b"); } }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { int n = 5; if (n > 3) { Output.printLine("big"); } Output.printLine("end"); }"#,
    // for-in over list literals
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { List<int> xs = [1, 2, 3]; for (int x in xs) { Output.printLine("{x}"); } }"#,
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { for (float f in [1.5, 2.5]) { Output.printLine("{f * 2.0}"); } }"#,
    // nested blocks + for body locals
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { for (int x in [10, 20]) { int y = x + 1; Output.printLine("{y}"); } }"#,
    // NB: `println` is single-arg only (the checker enforces it) — no multi-arg case here.
];

#[test]
fn p2_programs_match_between_backends() {
    for src in P2_PROGRAMS {
        agree(src);
    }
}

/// Variant qualification slice A1 — qualified enum-variant construction `new Enum.Variant(args)` runs
/// byte-identically on both backends (it is erased to the bare `Variant(args)` construction before any
/// backend, so interp ≡ VM is structural). Covers a non-generic and a generic enum; constructed
/// qualified, matched bare (qualified match patterns are slice A2).
#[test]
fn qualified_variant_construction_is_byte_identical() {
    agree(
        r#"import Core.Output;
enum Shape { Circle(float r), Square(float s) }
function area(Shape s): float {
    return match s { Circle(r) => 3.0 * r * r, Square(x) => x * x };
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Shape c = new Shape.Circle(2.0);
    Shape q = new Shape.Square(3.0);
    Output.printLine("{area(c)}");
    Output.printLine("{area(q)}");
}"#,
    );
    agree(
        r#"import Core.Output;
enum Opt<T> { Some(T value), None }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Opt<int> a = new Opt.Some(7);
    int n = match a { Some(v) => v, None() => 0 };
    Output.printLine("{n}");
}"#,
    );
    // Slice A2: qualified MATCH patterns `Enum.Variant(binds) =>` (erased to bare before backends).
    agree(
        r#"import Core.Output;
enum Shape { Circle(float r), Square(float s) }
function area(Shape s): float {
    return match s { Shape.Circle(r) => 3.0 * r * r, Shape.Square(x) => x * x };
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("{area(new Shape.Circle(2.0))}");
    Output.printLine("{area(new Shape.Square(3.0))}");
}"#,
    );
}

/// DEC-297/DEC-236 — a QUALIFIED construction of an injected class (`new Http.Cookie(…)`) must fill
/// omitted constructor defaults and normalize named arguments, exactly as the bare form does.
///
/// THE BUG THIS PINS (found 2026-08-06 while building S3.2, reproduced on clean `903384f`): the two
/// qualified-construction branches in `checker/calls/core.rs` called `try_variant_or_class_call`
/// DIRECTLY and never called `record_pending_fill`. So `pending_named` / `pending_fill` were computed
/// and then silently dropped: the arg list was never rewritten, omitted defaults were never appended,
/// and an `Expr::NamedArg` survived into backends that assert it cannot exist. Observed:
///
/// * `new Http.Cookie("sid","abc")`      -> tree-walker "expects 6 args, got 2"; VM PANIC (`vm/exec.rs`)
/// * `new Http.Cookie(name:…, value:…)`  -> VM PANIC (`compiler/expr/core.rs`, the DEC-297 `unreachable!`)
///
/// Three invariants at once: EV-7 (a panic reached from valid user input), Invariant 1 (the
/// tree-walker faulted cleanly while the VM panicked — different failure behaviour IS a spine
/// divergence), and DEC-297's register claim of "BUILT FULL SCOPE … incl. static" with "8 rejects (all
/// unhandled paths)" — qualified prelude classes were a ninth path, and it panicked instead of
/// reaching the clean `E-NAMED-ARG-UNSUPPORTED` reject.
///
/// `Http.Cookie` is shipped stdlib, so this was live for every user, not just the unbuilt S3.2 surface.
#[test]
fn qualified_class_construction_fills_defaults_and_named_args() {
    // `agree_out_php`, NOT bare `agree` — this file's own helper doc says a CONSTRUCTION test needs
    // the stronger check, because a shared *failure* makes `agree` pass vacuously (both legs "agree"
    // on the rejection). The first version of this test used `agree` and was exactly that: had the
    // fix regressed into a checker rejection it would have stayed green. It also never transpiled, so
    // the THIRD panic site in the original reproducer (`src/transpile/expr.rs:254`, the transpiler's
    // own `unreachable!`) was unpinned. `agree_out_php` covers interp ≡ VM ≡ real php AND the exact
    // bytes. Found by the DEC-268 safety lens.

    // DEC-236 — omitted trailing defaults on a QUALIFIED injected class: 2 of 6 args given.
    agree_out_php(
        r#"import Core.Output;
import Core.Http;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Http.Cookie c = new Http.Cookie("sid", "abc");
    Output.printLine("{c.name}={c.value} path={c.cookiePath} secure={c.isSecure}");
}"#,
        "sid=abc path=/ secure=true\n",
        "dec452_qualified_ctor_fills_omitted_defaults",
    );
    // DEC-297 — named arguments on the same qualified class, deliberately OUT OF ORDER, so a
    // reorder bug cannot pass: swapping name/value would print `abc=sid`.
    agree_out_php(
        r#"import Core.Output;
import Core.Http;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Http.Cookie c = new Http.Cookie(value: "abc", name: "sid");
    Output.printLine("{c.name}={c.value} path={c.cookiePath}");
}"#,
        "sid=abc path=/\n",
        "dec452_qualified_ctor_normalizes_named_args",
    );
    // Both together, on the shape DEC-331 D4's ruled surface actually uses: named args selecting two
    // of ten fields, the other eight left UNSET. Since DEC-475 every field is nullable and defaults
    // to `null`, so this fixture pins the provenance property itself: a field nobody wrote reads as
    // absent on all three legs, and one that WAS written carries its value — the effective defaults
    // are applied where each value is consumed, not baked into the class.
    agree_out_php(
        r#"import Core.Output;
import Core.Http;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Http.ServeConfig d = new Http.ServeConfig();
    Http.ServeConfig s = new Http.ServeConfig(port: 8443, host: "0.0.0.0");
    Output.printLine("{d.host ?? "unset"}:{d.port ?? -1} workers={d.workers ?? -1} max={d.maxBodySize ?? -1} tls={d.tlsMinVersion ?? "unset"}");
    Output.printLine("{s.host ?? "unset"}:{s.port ?? -1} max={s.maxBodySize ?? -1}");
}"#,
        "unset:-1 workers=-1 max=-1 tls=unset\n0.0.0.0:8443 max=-1\n",
        "dec452_serveconfig_named_plus_defaults",
    );
}

/// SERVE-REASON-PHRASE: `Response.reason` names every code of the IANA HTTP status-code registry
/// (RFC 9110 section 15 names, e.g. `413 Content Too Large`, as `src/serve/framing.rs` writes it), and an
/// unregistered code (`(Unused)` 306 and 418, the expired temporary 104, anything outside 100..599) has an
/// EMPTY phrase, so the status line keeps its separating space (`HTTP/1.1 299 `, RFC 9112 section 4). It
/// was `Internal Server Error` for everything but 200, 400 and 404 (`HTTP/1.1 302 Internal Server Error`).
/// The expected text is generated from the registry's CSV, every registered code listed.
#[test]
fn response_reason_names_every_registered_status() {
    let codes = "100, 101, 102, 103, 200, 201, 202, 203, 204, 205, 206, 207, 208, 226, 300, 301, 302, 303, 304, 305, 307, 308, 400, 401, 402, 403, 404, 405, 406, 407, 408, 409, 410, 411, 412, 413, 414, 415, 416, 417, 421, 422, 423, 424, 425, 426, 428, 429, 431, 451, 500, 501, 502, 503, 504, 505, 506, 507, 508, 510, 511, 0, 99, 104, 199, 299, 306, 418, 427, 600, 1000, -1";
    let src = format!(
        r#"import Core.Output;
import Core.Http;
import Core.Http.Response;
import Core.Bytes;
import Core.String;
#[Entry(kind: EntryKind.Cli)] function main(): void {{
    List<int> codes = [{codes}];
    for (int c in codes) {{
        Output.printLine("{{c}} [{{Response.reason(c)}}]");
    }}
    string nl = Bytes.toString(b"\x0d\x0a") ?? "";
    for (int c in [302, 299]) {{
        string wire = Bytes.toString(Response.text(c, "x").serialize()) ?? "";
        string head = String.split(wire, nl)[0];
        Output.printLine("{{head}}|");
    }}
}}"#
    );
    agree_out_php(
        &src,
        "100 [Continue]\n101 [Switching Protocols]\n102 [Processing]\n103 [Early Hints]\n200 [OK]\n201 [Created]\n202 [Accepted]\n203 [Non-Authoritative Information]\n204 [No Content]\n205 [Reset Content]\n206 [Partial Content]\n207 [Multi-Status]\n208 [Already Reported]\n226 [IM Used]\n300 [Multiple Choices]\n301 [Moved Permanently]\n302 [Found]\n303 [See Other]\n304 [Not Modified]\n305 [Use Proxy]\n307 [Temporary Redirect]\n308 [Permanent Redirect]\n400 [Bad Request]\n401 [Unauthorized]\n402 [Payment Required]\n403 [Forbidden]\n404 [Not Found]\n405 [Method Not Allowed]\n406 [Not Acceptable]\n407 [Proxy Authentication Required]\n408 [Request Timeout]\n409 [Conflict]\n410 [Gone]\n411 [Length Required]\n412 [Precondition Failed]\n413 [Content Too Large]\n414 [URI Too Long]\n415 [Unsupported Media Type]\n416 [Range Not Satisfiable]\n417 [Expectation Failed]\n421 [Misdirected Request]\n422 [Unprocessable Content]\n423 [Locked]\n424 [Failed Dependency]\n425 [Too Early]\n426 [Upgrade Required]\n428 [Precondition Required]\n429 [Too Many Requests]\n431 [Request Header Fields Too Large]\n451 [Unavailable For Legal Reasons]\n500 [Internal Server Error]\n501 [Not Implemented]\n502 [Bad Gateway]\n503 [Service Unavailable]\n504 [Gateway Timeout]\n505 [HTTP Version Not Supported]\n506 [Variant Also Negotiates]\n507 [Insufficient Storage]\n508 [Loop Detected]\n510 [Not Extended]\n511 [Network Authentication Required]\n0 []\n99 []\n104 []\n199 []\n299 []\n306 []\n418 []\n427 []\n600 []\n1000 []\n-1 []\nHTTP/1.1 302 Found|\nHTTP/1.1 299 |\n",
        "serve_reason_phrase_every_registered_status",
    );
}

/// DEC-607: a status outside 100..599 makes a line clients reject, so it is a fault where the response is
/// built, and in `serialize` for one that never went through the constructor.
#[test]
fn a_response_status_no_client_accepts_is_a_fault_on_every_leg() {
    let program = |body: &str| {
        format!(
            r#"import Core.Output;
import Core.Http;
import Core.Http.Response;
import Core.Bytes;
#[Entry(kind: EntryKind.Cli)] function main(): void {{
    for (int c in [100, 599]) {{ Output.printLine("{{Response.text(c, "x").status}}"); }}
    Response ok = Response.html("x");
    {body}
    Output.printLine("went on");
}}"#
        )
    };
    for body in [
        r#"Response r = Response.text(1000, "x");"#,
        r#"Response r = Response.text(99, "x");"#,
        "Response r = ok.status(600);",
        r#"Response r = new Response(-5, b"x", new List<string>());"#,
        r#"Response r = ok with { status = 1000 }; Output.printLine("{Bytes.length(r.serialize())}");"#,
    ] {
        let src = program(body);
        agree_err_php(&src);
        let err = cmd_run(&with_pkg(&src)).expect_err(body);
        assert!(
            err.contains("an HTTP status is a number from 100 to 599"),
            "{body}: {err}"
        );
    }
}

/// NULL-SAFE-UNKNOWN-MEMBER: the checker types `x?.name` with an `x` it typed `null` as `null` and
/// accepts any `name` there (a literal `null`, `(null)`, `null?.a?.b`, an `if` of two nulls), so the
/// access is dead. The VM compiler looked the name up anyway and stopped with ``compile error: unknown
/// field `foo` `` where the tree-walker and PHP (`null?->foo`) give `null`, and `(null?.a ?? 7) + 1`
/// with ``cannot infer type of field `a` ``. It now compiles an undeclared name to the `unreachable`
/// fault behind the receiver's null check (never reached: `side()` never prints), and types a safe
/// member on an untyped receiver as untyped, so the `??` takes its right-hand side's type.
#[test]
fn a_null_safe_access_to_an_undeclared_member_is_null_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
class C { constructor(public int a) {} }
function side(): int { Output.printLine("never"); return 1; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    int? a = null?.foo;
    int? b = (null)?.foo;
    int? c = null?.foo?.bar;
    int? d = null?.foo(side(), 2);
    bool t = true;
    int? e = (if (t) { null } else { null })?.foo;
    int? f = null?.a;
    Output.printLine("{a ?? 1} {b ?? 2} {c ?? 3} {d ?? 4} {e ?? 5} {f ?? 6} {(null?.foo ?? 7) + 1}");
    // Invariant 8: two in one expression, the member form and the argument-popping call form.
    Output.printLine("{(null?.foo ?? 1) + (null?.bar(side()) ?? 2)}");
    Output.printLine("{(null?.a ?? 7) + 1}");
    int g = ((if (t) { null } else { null })?.foo ?? 7) + 1;
    Output.printLine("{((null)?.foo ?? 7) + 1} {(null?.foo?.bar ?? 7) + 1} {g}");
    Output.printLine("{(null?.bar(side()) ?? 2) + (null?.foo ?? 1) + (null?.a ?? 3)}");
    int? v = null?.value;
    Output.printLine("{v ?? 9}");
}"#,
        "1 2 3 4 5 6 8\n3\n8\n8 8 8\n6\n9\n",
        "null_safe_undeclared_member",
    );
}

/// MATCH-EXPR-SCRUTINEE-REEVALUATED: a `match` in expression position whose arms need a test (type,
/// variant, guard) lowers to PHP `match (true)`, which spliced the scrutinee into every arm's test and
/// binding, so a side-effecting scrutinee ran once per arm tried on the PHP leg only. It is now bound
/// once, in the `match` subject.
#[test]
fn an_expression_match_evaluates_its_scrutinee_once() {
    agree_out_php(
        r#"import Core.Output;
function noisy(string tag): int | string { Output.printLine(tag); return "z"; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(match (noisy("a")) { int i => "int {i}", string s => "string {s}" });
    string t = "x" + match (noisy("b")) { int i => "{i}", string s => s };
    Output.printLine(t);
    int | string v = 4;
    Output.printLine(match (v) { int i when i > 3 => "big", int i => "small", string s => s });
}"#,
        "a\nstring z\nb\nxz\nbig\n",
        "expr_match_scrutinee_once",
    );
}

/// TYPENAME-PRIMITIVE-UNION-NULL: `Reflection.typeName` of a union holding a primitive names the member the
/// value belongs to on every leg. It used to ask for the runtime class, which a primitive has not: a
/// `string`-typed call returned `null`, the native legs faulted on it and PHP printed an empty line.
/// A union of one string-erased member (`decimal`, `bytes`, `Html`) and no `string` names it precisely;
/// `decimal | string` and `bytes | string` cannot tell that member from a string on PHP (both are PHP
/// strings), so they give the coarse `kind` ("string") on every leg until DEC-687 is ruled. The argument
/// is evaluated once.
#[test]
fn type_name_of_a_union_names_the_member_the_value_belongs_to() {
    agree_out_php(
        r#"import Core.Output;
import Core.Reflection;
import Core.Bytes;
import Core.Html;
class Box { }
function a(bool b): int | string { if (b) { return 5; } return "s"; }
function c(bool b): Box | int { if (b) { return new Box(); } return 7; }
function d(bool b): decimal | int { if (b) { return 1.5d; } return 2; }
function e(bool b): decimal | string { if (b) { return 1.5d; } return "x"; }
function f(bool b): float | bool { if (b) { return 2.5; } return false; }
function g(int n): (int | string)? { if (n == 0) { return null; } if (n == 1) { return 1; } return "t"; }
function h(bool b): bytes | int { if (b) { return Bytes.fromString("ab"); } return 1; }
function i(bool b): Html | int { if (b) { return html"<b>x</b>"; } return 1; }
function j(bool b): bytes | string { if (b) { return Bytes.fromString("ab"); } return "s"; }
function noisy(): int | string { Output.printLine("once"); return 3; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("{Reflection.typeName(a(true))} {Reflection.typeName(a(false))}");
    Output.printLine("{Reflection.typeName(c(true))} {Reflection.typeName(c(false))}");
    Output.printLine("{Reflection.typeName(d(true))} {Reflection.typeName(d(false))}");
    Output.printLine("{Reflection.typeName(e(true))} {Reflection.typeName(e(false))}");
    Output.printLine("{Reflection.typeName(f(true))} {Reflection.typeName(f(false))}");
    Output.printLine("{Reflection.typeName(g(0))} {Reflection.typeName(g(1))} {Reflection.typeName(g(2))}");
    decimal p = 0.25d;
    Output.printLine("{Reflection.typeName(p)}");
    Output.printLine("{Reflection.typeName(h(true))} {Reflection.typeName(h(false))}");
    Output.printLine("{Reflection.typeName(i(true))} {Reflection.typeName(i(false))}");
    Output.printLine("{Reflection.typeName(j(true))} {Reflection.typeName(j(false))}");
    Output.printLine(Reflection.typeName(noisy()));
}"#,
        "int string\nBox int\ndecimal int\nstring string\nfloat bool\nnull int string\ndecimal\nbytes int\nHtml int\nstring string\nonce\nint\n",
        "type_name_union_member",
    );
}

/// UNION-WITH-EMPTY-PHP-FATAL: a union with an `empty` member emitted the PHP hint `mixed|int`, and
/// PHP refuses `mixed` inside a union at compile time, so the whole file failed on PHP while the Rust
/// legs ran. The member now emits as the class of the `empty` value (DEC-801); a return drops its hint,
/// as a plain `empty` return does.
#[test]
fn a_union_with_an_empty_member_transpiles_to_a_valid_php_hint() {
    agree_out_php(
        r#"import Core.Output;
function nothing(): empty { }
function f(bool c): empty | int { if (c) { return nothing(); } return 1; }
function g(bool c): empty | int { if (c) { return; } return 1; }
function h(empty | int x): string { if (x is int) { return "int"; } return "other"; }
class Box { constructor(public empty | int v) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("{h(f(true))} {h(f(false))} {h(new Box(f(false)).v)} {h(new Box(f(true)).v)}");
    Output.printLine("{h(g(true))} {h(g(false))}");
}"#,
        "other int int other\nother int\n",
        "union_with_empty_member",
    );
}

/// UNION-EMPTY-AND-NULL-PHP-FATAL (DEC-801): a union that can hold both `empty` and `null` keeps the
/// two apart on PHP, where `empty` is an object of its own.
#[test]
fn a_union_may_hold_empty_and_null() {
    agree_out_php(
        r#"import Core.Output;
function nothing(): empty { }
function g(int n): (empty | string)? { if (n == 0) { return null; } if (n == 1) { return nothing(); } return "s"; }
function k(bool c): empty | string | null { if (c) { return nothing(); } return null; }
function h((empty | string)? x): string { return match (x) { null => "null", string s => s, default => "empty" }; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("{g(0) is null} {g(1) is null} {g(2) is null} {k(true) is null} {k(false) is null}");
    Output.printLine("{h(g(0))} {h(g(1))} {h(g(2))}");
}"#,
        "true false false false true\nnull empty s\n",
        "union_with_empty_and_null",
    );
}

/// M-RT S6a — single inheritance: an inherited method, an overridden method (via a subclass ref),
/// and dynamic dispatch (via a superclass-typed ref holding the subclass) all resolve identically on
/// `run` and the VM. The interpreter walks the parent chain; the compiler pre-flattens the same
/// lookup into the VM's method table.
#[test]
fn s6_inheritance_dispatch_is_byte_identical() {
    agree(
        r#"import Core.Output;
open class Animal {
    function speak() -> string { return "..."; }
    open function kind() -> string { return "animal"; }
}
class Dog extends Animal {
    function kind() -> string { return "dog"; }
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Dog d = new Dog();
    Output.printLine(d.speak());
    Output.printLine(d.kind());
    Animal a = d;
    Output.printLine(a.kind());
}"#,
    );
}

/// M-RT S6b.1 — multi-parent composition. A method declared on the *second* parent must dispatch on
/// both backends (the latent trap: the interpreter walked only the first-parent chain while the
/// compiler BFS-flattened every parent — so `d.soar()` faulted on `run` but resolved on the VM). A
/// non-overridden method from the first parent and a diamond shared-base method (auto-merged because
/// both arms reach the *same* declaring method) must also resolve identically.
#[test]
fn s6b_multi_parent_dispatch_is_byte_identical() {
    agree(
        r#"import Core.Output;
open class Swimmer {
    open function move() -> string { return "swims"; }
    function wet() -> string { return "wet"; }
}
open class Flyer {
    open function soar() -> string { return "soars"; }
}
class Duck extends Swimmer, Flyer {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Duck d = new Duck();
    Output.printLine(d.move()); // first parent
    Output.printLine(d.soar()); // SECOND parent — the latent divergence
    Output.printLine(d.wet());  // inherited, non-overridden
}"#,
    );
}

/// M-RT S6b.1 — diamond shared base. `Mid` reaches `Base.tag()` through both `Left` and `Right`;
/// because both arms resolve to the *same* declaring method, it auto-merges (no conflict) and
/// dispatches identically on both backends. A subtype flows into any ancestor-typed binding.
#[test]
fn s6b_diamond_shared_base_is_byte_identical() {
    agree(
        r#"import Core.Output;
open class Base { open function tag() -> string { return "base"; } }
open class Left extends Base {}
open class Right extends Base {}
class Mid extends Left, Right {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Mid m = new Mid();
    Output.printLine(m.tag());
    Base b = m;
    Output.printLine(b.tag());
}"#,
    );
}

/// M-RT S6b.2 — a cross-parent method collision resolved with `use P.m` dispatches identically on
/// both backends. `Swimmer.move` and `Flyer.move` collide; `use Flyer.move` (the *second* parent —
/// the case BFS-first-wins would get wrong) picks Flyer's, so `d.move()` must run Flyer's body on
/// `run` and the VM alike.
#[test]
fn s6b_resolution_use_picks_the_named_parent() {
    agree(
        r#"import Core.Output;
open class Swimmer { open function move() -> string { return "swims"; } }
open class Flyer { open function move() -> string { return "flies"; } }
class Duck extends Swimmer, Flyer {
    use Flyer.move
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Duck d = new Duck();
    Output.printLine(d.move()); // Flyer's, per the resolution clause
}"#,
    );
}

/// A `rename` aliases its source even when a `use` or `exclude` clause written BEFORE it already
/// dropped that source for the original name, for an own trait and a parent alike: every leg prints `4 5` (the rename was dropped on
/// the VM and the tree-walker, so `tr2()` faulted there while PHP printed 5).
#[test]
fn a_trait_rename_after_a_use_clause_still_aliases_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
trait Tr1 { function tr(): int { return 4; } }
trait Tr2 { function tr(): int { return 5; } }
class Zd { use Tr1; use Tr2; use Tr1.tr; rename Tr2.tr as tr2; }
class Ze { use Tr1; use Tr2; exclude Tr2.tr; rename Tr2.tr as tr2; }
open class Swimmer { open function move(): string { return "swims"; } }
open class Flyer { open function move(): string { return "flies"; } }
class D extends Swimmer, Flyer { use Swimmer.move; rename Flyer.move as glide; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    D d = new D();
    Output.printLine("{new Zd().tr()} {new Zd().tr2()} {new Ze().tr()} {new Ze().tr2()} {d.move()} {d.glide()}");
}"#,
        "4 5 4 5 swims flies\n",
        "trait rename after use",
    );
}

/// A `rename` of a trait method the class overrides still aliases the trait's body: every leg prints
/// `ownA` (natively the override hid the source, so `x()` faulted while PHP ran it).
#[test]
fn a_rename_of_an_overridden_trait_method_aliases_the_trait_body() {
    agree_out_php(
        r#"import Core.Output;
trait A { function m(): string { return "A"; } }
class C { use A; rename A.m as x; function m(): string { return "own"; } }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    C c = new C();
    Output.printLine(c.m() + c.x());
}"#,
        "ownA\n",
        "rename of an overridden trait method",
    );
}

/// M-RT S6b.2 — `rename P.m as n` keeps both colliding methods: the renamed one under the new name,
/// the other under the original. `use Swimmer.move` picks `move`, and `rename Flyer.move as glide` binds
/// `glide` to Flyer's (a rename settles no collision by itself, DEC-823). Both calls dispatch identically.
#[test]
fn s6b_resolution_rename_keeps_both() {
    agree(
        r#"import Core.Output;
open class Swimmer { open function move() -> string { return "swims"; } }
open class Flyer { open function move() -> string { return "flies"; } }
class Duck extends Swimmer, Flyer {
    use Swimmer.move;
    rename Flyer.move as glide
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Duck d = new Duck();
    Output.printLine(d.move());  // Swimmer's, picked
    Output.printLine(d.glide()); // Flyer's, under the new name
}"#,
    );
}

/// M-RT S6b.3 — abstract classes. A concrete method on an `abstract class` (`describe`) calls an
/// `abstract` method (`area`); on a concrete subclass instance, dispatch resolves `area` to the
/// subclass's implementation (the template-method pattern). Both backends must agree, including
/// through a base-typed binding.
#[test]
fn s6b_abstract_template_method_is_byte_identical() {
    agree(
        r#"import Core.Output;
abstract class Shape {
    abstract function area() -> int;
    function describe() -> string { return "area={this.area()}"; }
}
class Square extends Shape {
    constructor(public int side) {}
    function area() -> int { return this.side * this.side; }
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Square s = new Square(3);
    Output.printLine("{s.area()}");
    Output.printLine(s.describe()); // describe() dispatches to Square.area()
    Shape sh = s;
    Output.printLine(sh.describe());
}"#,
    );
}

/// M-RT S6c.1 — field collision. A same-named instance field declared independently on two parents
/// (promoted ctor params here) has no PHP `insteadof` for properties, so it is `E-MI-FIELD-CONFLICT`
/// unless the child redeclares it. The checker must flag it (the previous silent first-parent-wins
/// merge masked the clash).
#[test]
fn s6c_field_conflict_rejected() {
    let errs = check_errs(
        r#"open class Swimmer { constructor(public int depth) {} }
open class Flyer { constructor(public int depth) {} }
class Duck extends Swimmer, Flyer {}"#,
    );
    assert!(
        errs.iter().any(|e| e.code == Some("E-MI-FIELD-CONFLICT")),
        "two parents declaring `depth` must be E-MI-FIELD-CONFLICT, got: {errs:?}"
    );
}

/// A property two parents declare, at least one with a hook, is refused where the parents meet: the
/// class would have two of it, and PHP cannot compose them. One declaration reached twice (a trait
/// both parents use, a shared base) is one property and is inherited.
#[test]
fn a_property_two_parents_declare_with_a_hook_is_refused() {
    let get = |n: i32| format!("int label {{ get => {n}; }}");
    let stored = "constructor(public int label) {}".to_string();
    let set =
        "constructor(public mutable int rb) {} int label { set(int v) { this.rb = v * 10; } }"
            .to_string();
    for (a, b, rest, label) in [
        (get(1), get(2), "", "hook + hook"),
        (get(1), stored.clone(), "", "hook + field"),
        (stored.clone(), get(1), "", "field + hook"),
        (get(1), set, "", "get + set"),
        (
            format!("use T; {}", get(1)),
            "use T;".into(),
            "trait T { int label { get => 7; } }",
            "own + trait",
        ),
    ] {
        let src = with_pkg(&format!(
            "{rest} open class A {{ {a} }} open class B {{ {b} }} open class C extends A, B {{}} \
             class D extends C {{}} #[Entry(kind: EntryKind.Cli)] function main(): void {{ }}"
        ));
        for out in [cmd_run(&src), cmd_treewalk(&src), cli::cmd_transpile(&src)] {
            let e = out.expect_err(label);
            assert_eq!(
                e.matches("[E-MI-FIELD-CONFLICT]").count(),
                1,
                "{label}: {e}"
            );
        }
    }
    agree_out_php(
        "import Core.Output; trait T { int label { get => 7; } } open class A { use T; } open class B { use T; } \
         class C extends A, B {} open class R { int size { get => 6; } } open class E extends R {} \
         open class F extends R {} class G extends E, F {} \
         #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(); A a = c; G g = new G(); R r = g; \
         Output.printLine(\"{c.label} {a.label} {g.size} {r.size}\"); }",
        "7 7 6 6\n",
        "hook_reached_twice",
    );
}

/// M-RT S6c.1 — a diamond-shared field auto-merges (no conflict): `id` reaches `Mid` through both
/// `Left` and `Right`, but both arms resolve to the *same* declaring origin (`Base`), so it dedups
/// exactly like a diamond-shared method. No `E-MI-FIELD-CONFLICT`.
#[test]
fn s6c_diamond_shared_field_is_not_a_conflict() {
    let errs = check_errs(
        r#"open class Base { constructor(public int id) {} }
open class Left extends Base {}
open class Right extends Base {}
class Mid extends Left, Right {}"#,
    );
    assert!(
        !errs.iter().any(|e| e.code == Some("E-MI-FIELD-CONFLICT")),
        "a diamond-shared field must auto-merge (no conflict), got: {errs:?}"
    );
}

/// Assert both backends AND real PHP all produce exactly `expected` for `src`. A construction test
/// needs this stronger check than `agree` — a shared *failure* (e.g. a checker rejection) makes a bare
/// `agree` pass vacuously (both backends "agree" on the error). Auto-prepends `package Main; import Core.Runtime.Entry;`.
fn agree_out_php(src: &str, expected: &str, label: &str) {
    let src = with_pkg(src);
    let tree = cmd_treewalk(&src);
    let vm = cmd_run(&src);
    assert_eq!(
        tree, vm,
        "interp vs VM for {label}:\n  run={tree:?}\n  vm={vm:?}"
    );
    let out = tree.unwrap_or_else(|e| panic!("{label}: program errored on `run`: {e}"));
    assert_eq!(out, expected, "interpreter output for {label}");
    if let Some(php) = php_or_gate(label) {
        let php_src = cli::cmd_transpile(&src).expect("transpile ok");
        let got = run_php(&php, &php_src, label);
        assert_eq!(
            got, expected,
            "PHP ≠ expected for {label}\n--- php ---\n{php_src}"
        );
    }
}

/// M-RT S6c.2a — single-parent constructor inheritance. A subclass with **no own constructor**
/// inherits its parent's: `Greeter("Ada")` runs the inherited ctor (promoting `name`) on a `Greeter`
/// instance. PHP inherits the ctor natively; the interpreter walks the parent chain and the compiler
/// uses the inherited ctor for the instance descriptor — all three must agree on the *output*.
#[test]
fn s6c_single_parent_ctor_inheritance_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
open class Named { constructor(public string name) {} }
class Greeter extends Named {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Greeter g = new Greeter("Ada");
    Output.printLine(g.name);
}"#,
        "Ada\n",
        "s6c_single_parent_ctor_inheritance",
    );
}

/// DEC-296 regression: `Regex.quoteMeta` is the first Core.Regex native taking a `string` (no `Regex`
/// value). A quoteMeta-ONLY program must still flip `uses_regex` so `__phorj_regex_quote_meta` is
/// emitted — else transpiled php fatals on an undefined function (run ≠ php). Pins the isolated path
/// the `guide/regex.phg` example can't (that example also calls `compile`, which sets the flag anyway).
#[test]
fn quote_meta_only_program_emits_its_php_helper() {
    agree_out_php(
        r#"import Core.Output;
import Core.Regex;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(Regex.quoteMeta("a.b+c"));
}"#,
        "a\\.b\\+c\n",
        "quote_meta_only",
    );
}

/// DEC-295: `Regex.replaceCallback` hands the closure a typed `RegexMatch` (`full()` = whole match,
/// `group(name)` = a named capture or null). Proves (1) a native-built `RegexMatch` instance's methods
/// dispatch identically on interp ≡ VM≡php, and (2) the API FIXES the optional-group divergence that
/// findGroups/findAllGroups still carry: a NON-PARTICIPATING named group (`(?<a>x)?` on "y") yields
/// `group("a") == null` on ALL three legs (the PHP twin's PREG_UNMATCHED_AS_NULL + null-filter) —
/// where findGroups diverges (Rust omits → null vs PCRE fills "").
#[test]
fn regex_replace_callback_typed_match_and_null_group() {
    agree_out_php(
        r#"import Core.Output;
import Core.Regex;
import Core.String;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    var re = Regex.compile("(?<k>\\w+)=(?<v>\\d+)");
    Output.printLine(Regex.replaceCallback(re, "a=1 b=22", function(RegexMatch m): string {
        return "{String.upperCase(m.group("k") ?? "?")}:{m.group("v") ?? "?"}";
    }));
    var opt = Regex.compile("(?<a>x)?(?<b>y)");
    Output.printLine(Regex.replaceCallback(opt, "y", function(RegexMatch m): string {
        return "a={m.group("a") ?? "NULL"} full={m.full()}";
    }));
}"#,
        "A:1 B:22\na=NULL full=y\n",
        "regex_replace_callback",
    );
}

/// `Core.Validation.isEmail` / `isUrl` — the byte-identity crux of the composite predicates. Each is
/// hand-rolled in Rust AND emitted as an anchored `preg_match(... /D)`; the two MUST accept/reject the
/// same strings. `agree_out_php` drives all three legs (interpreter ≡ VM ≡ real php) over one program
/// that reports every dev-approved case PLUS the byte-boundaries most likely to diverge (consecutive
/// dots, undotted domain, 1-char/non-letter TLD, double `@`, empty port, non-digit port, a trailing
/// `\n` that the `D` flag must reject on all three, `#frag` with no `/`-path). A Rust≠PCRE break shows
/// up here as a `run`/`php` mismatch — the exact failure this whole mechanism exists to prevent.
#[test]
fn validation_email_url_byte_identical_across_backends() {
    // (input, expected). Inputs are embedded verbatim into a Phorj string literal; the only escape any
    // of them needs is `\n` (represented as the 2-char `\n` escape so the lexer produces a real LF).
    let email: &[(&str, bool)] = &[
        ("a@b.co", true),
        ("user.name+tag@example.co.uk", true),
        ("x_y%z@sub.domain.io", true),
        ("1@a1.com", true),
        ("A@B.CO", true),
        ("plainaddress", false),
        ("a@localhost", false),
        ("a..b@c.com", false),
        ("a@b..com", false),
        ("a@b.c", false),
        ("a@b.c1", false),
        ("a b@c.com", false),
        ("a@@b.com", false),
        ("@b.com", false),
        ("a@.com", false),
        ("a@b_c.com", false),
        ("a@b.com\n", false),
    ];
    let url: &[(&str, bool)] = &[
        ("https://x.io/p", true),
        ("http://example.com", true),
        ("https://example.com/", true),
        ("http://a.b.c:8080/path/to?q=1&r=2#frag", true),
        ("https://host:42700", true),
        ("http://127.0.0.1/x", true),
        ("notaurl", false),
        ("ftp://x.io", false),
        ("http://", false),
        ("https://x.io/a b", false),
        ("http://x y.io", false),
        ("http://x.io:/p", false),
        ("http://x.io:80x/p", false),
        ("http://x.io#frag", false),
        ("HTTP://x.io", false),
        ("http://x.io/p\n", false),
    ];
    // A `r(bool)` helper keeps the reported expression out of the interpolation braces (no nested
    // string literals in `{…}`); a `bool` renders as `true`/`false`.
    let mut src = String::from(
        "import Core.Output;\nimport Core.Validation;\n\
         function r(bool ok) -> void { Output.printLine(\"{ok}\"); }\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {\n",
    );
    let mut expected = String::new();
    for (fun, cases) in [("isEmail", email), ("isUrl", url)] {
        for (input, want) in cases {
            let lit = input.replace('\n', "\\n"); // only escape any case needs
            src.push_str(&format!("    r(Validation.{fun}(\"{lit}\"));\n"));
            expected.push_str(if *want { "true\n" } else { "false\n" });
        }
    }
    src.push_str("}\n");
    agree_out_php(&src, &expected, "validation_email_url");
}

/// ISEMAIL-PCRE-JIT-STACK: the PHP leg's e-mail regex repeated a group per domain label, and PCRE's
/// JIT ran out of stack on a long domain (`preg_match` returned `false`, so the twin said `false` where
/// the native kernel said `true`). A domain of 20 000 labels and one of 200 000 hyphenated characters
/// are valid on every leg, and a long domain with a doubled dot stays invalid.
#[test]
fn is_email_on_a_long_domain_agrees_on_every_leg() {
    agree_out_php(
        "import Core.Output;\nimport Core.String;\nimport Core.Validation;\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {\n\
         \x20   string many = \"u@\" + String.repeat(\"a.\", 20000) + \"com\";\n\
         \x20   string wide = \"u@\" + String.repeat(\"a-\", 100000) + \"a.com\";\n\
         \x20   string bad = \"u@\" + String.repeat(\"a.\", 20000) + \".com\";\n\
         \x20   Output.printLine(\"{Validation.isEmail(many)} {Validation.isEmail(wide)} {Validation.isEmail(bad)}\");\n}",
        "true true false\n",
        "isEmail long domain",
    );
}

/// A parameter default naming a variant of an enum declared later, on a function and a method.
#[test]
fn variant_default_of_a_later_enum_agrees_on_every_leg() {
    agree_out_php(
        "import Core.Output;\n\
         function f(Color c = new Color.Red()) -> string { return match (c) { Red() => \"red\", Blue() => \"blue\" }; }\n\
         class K { public function g(Color c = new Color.Blue()) -> string { return f(c); } }\n\
         enum Color { Red, Blue }\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(f() + new K().g()); }",
        "redblue\n",
        "variant default, later enum",
    );
}

/// DEC-297: named arguments on a free function. The checker front-normalizes a mixed positional/named
/// call into positional order (filling omitted defaults) before any backend, so interp ≡ VM≡php: the
/// reordered `greet(greeting: "Hey", name: "Cy")` and the default-filled `greet(name: "Ada")` both
/// erase to plain positional calls (`greet("Cy", "Hey", false)` / `greet("Ada", "Hello", false)`): literal
/// arguments, so the written order is not kept (DEC-643 keeps it only for arguments with an effect).
#[test]
fn named_args_free_fn_reorder_and_defaults() {
    agree_out_php(
        r#"import Core.Output;
function greet(string name, string greeting = "Hello", bool loud = false) -> string { return "{greeting}, {name}"; }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(greet(name: "Ada"));
    Output.printLine(greet("Bob", greeting: "Hi"));
    Output.printLine(greet(greeting: "Hey", name: "Cy"));
}"#,
        "Hello, Ada\nHi, Bob\nHey, Cy\n",
        "named_args_free_fn",
    );
}

/// DEC-643 (NAMED-ARG-EVAL-ORDER): named arguments are evaluated in the order WRITTEN, each once, and passed in
/// declaration order, on every leg: free function, constructor, a method on a non-fixed receiver (the receiver
/// first), a default in the middle, and a named call as an arithmetic operand (Invariant 7).
#[test]
fn named_args_evaluate_in_written_order() {
    agree_out_php(
        r#"import Core.Output;
function t(string s, int v) -> int { Output.printLine(s); return v; }
function f(int a, int b) -> int { return a * 10 + b; }
function g(int a, int m = 5, int c = 0) -> int { return a * 100 + m * 10 + c; }
class P { constructor(public int x, public int y) {} }
class Q { function m(int a, int b) -> int { return a * 10 + b; }
          static function s(int a, int b) -> int { return a * 10 + b; } }
function mk() -> Q { Output.printLine("mk"); return new Q(); }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    int r = f(b: t("b", 2), a: t("a", 1));
    Output.printLine("r={r}");
    P p = new P(y: t("y", 4), x: t("x", 3));
    Output.printLine("p={p.x}{p.y}");
    int m = mk().m(b: t("mb", 6), a: t("ma", 5));
    Output.printLine("m={m}");
    int s = Q.s(b: t("sb", 8), a: t("sa", 7));
    Output.printLine("s={s}");
    int d = g(c: t("c", 9), a: t("ga", 1));
    Output.printLine("d={d}");
    int o = f(b: t("ob", 2), a: t("oa", 3)) + 1;
    Output.printLine("o={o}");
    int w = f(b: t("w1b", 4), a: t("w1a", 5)) + f(b: t("w2b", 6), a: t("w2a", 7));
    Output.printLine("w={w}");
    int n = f(b: f(b: t("ib", 1), a: t("ia", 2)), a: t("na", 3));
    Output.printLine("n={n}");
}"#,
        "b\na\nr=12\ny\nx\np=34\nmk\nmb\nma\nm=56\nsb\nsa\ns=78\nc\nga\nd=159\nob\noa\no=33\nw1b\nw1a\nw2b\nw2a\nw=130\nib\nia\nna\nn=51\n",
        "named_args_written_order",
    );
}

/// Wave-B: `String.capitalizeWords` (ucwords) + `String.translate` (strtr) — ASCII byte-identical
/// interp ≡ VM≡php (like the existing `capitalize`/`upperCase`; multibyte is the documented ASCII caveat).
#[test]
fn string_capitalize_words_and_translate_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.String;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(String.capitalizeWords("hello world  foo-bar baz"));
    Output.printLine(String.translate("hello", "el", "ip"));
    Output.printLine(String.translate("aabbcc", "abc", "xyz"));
}"#,
        "Hello World  Foo-bar Baz\nhippo\nxxyyzz\n",
        "string_ucwords_strtr",
    );
}

/// Wave-B: `List.difference`/`intersection` (FN-ARR long-tail) — typed-strict set ops on lists,
/// filter semantics (keep a's order + dups), byte-identical interp ≡ VM≡php via the strict
/// `__phorj_list_difference`/`_intersection` helpers (NOT PHP `array_diff`/`array_intersect`).
#[test]
fn list_difference_intersection_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
import Core.String;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    List<string> a = ["a", "b", "b", "c", "d"];
    List<string> b = ["b", "d", "e"];
    Output.printLine(String.join(List.difference(a, b), ","));
    Output.printLine(String.join(List.intersection(a, b), ","));
}"#,
        "a,c\nb,b,d\n",
        "list_diff_isect",
    );
}

/// Wave-B (DEC-303): `String.chunk` — split into pieces of N CODE POINTS (the string twin of
/// `List.chunk`), NOT PHP `str_split`'s bytes (a valid-UTF-8 `PhStr` cannot hold a mid-code-point
/// byte chunk). Byte-identical interp ≡ VM≡php via the gated `__phorj_str_chunk` (one 64 KB
/// block at a time); covers ASCII, a multibyte code point kept intact, empty→[], and n>len.
#[test]
fn string_chunk_codepoint_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.String;
import Core.List;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(String.join(String.chunk("abcde", 2), "|"));
    Output.printLine(String.join(String.chunk("café", 2), "|"));
    Output.printLine("empty={List.length(String.chunk("", 3))} big={String.join(String.chunk("ab", 5), "|")}");
}"#,
        "ab|cd|e\nca|fé\nempty=0 big=ab\n",
        "string_chunk_codepoint",
    );
}

/// Wave-B (DEC-306): `Set.isSuperset` — the symmetric partner of `isSubset` (`a.isSuperset(b)` ≡
/// `b.isSubset(a)`). Byte-identical interp ≡ VM≡php (erases to `count(array_diff(b, a)) === 0`).
#[test]
fn set_is_superset_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Set;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Set<int> big = Set.of([1, 2, 3, 4]);
    Set<int> small = Set.of([2, 3]);
    Output.printLine("{Set.isSuperset(big, small)}|{Set.isSuperset(small, big)}|{Set.isSuperset(big, big)}");
}"#,
        "true|false|true\n",
        "set_is_superset",
    );
}

/// FORK-D (int-hash `Set.contains` JIT vertical): the transpile/interp legs are UNCHANGED by the
/// perf work, so this pins the PHP oracle for the edge shapes the vertical's `{occupied, key}` table
/// must get right — needle 0 as a MEMBER and as ABSENT (the case a naive key-0-is-empty scheme would
/// break), a negative member, an absent probe that walks buckets, and duplicate-literal dedup. All
/// three legs (interp ≡ compiled ≡ php-8.5.8) must agree; the JIT≡VM≡interp leg is pinned by the
/// `jit_setcontains_zero_dedup_and_collision_edges_match_the_oracle` unit test (hot loop → hits>0).
#[test]
fn set_contains_int_hash_edges_are_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Set;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Set<int> s0 = Set.of([0, 0, 7, 2, 0 - 5, 100, 3, 9, 15, 42]);
    Set<int> s1 = Set.of([1, 3, 5]);
    Output.printLine("{Set.contains(s0, 0)}|{Set.contains(s1, 0)}|{Set.contains(s0, 0 - 5)}|{Set.contains(s0, 999)}|{Set.size(s0)}");
}"#,
        "true|false|true|false|9\n",
        "set_contains_int_hash_edges",
    );
}

/// Wave-B (DEC-308): `List.sortDescending` — the descending companion to `sort` (natural/byte order,
/// reversed). Sort-then-reverse (not a reversed comparator) → byte-identical to `array_reverse(__phorj_sort)`
/// including equal-element order. Covers ints (with a duplicate), strings (byte order), and empty.
#[test]
fn list_sort_descending_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
import Core.String;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    List<int> ns = List.sortDescending([3, 1, 4, 1, 5, 9, 2]);
    Output.printLine("{ns[0]},{ns[1]},{ns[6]}");
    Output.printLine(String.join(List.sortDescending(["banana", "apple", "cherry"]), ","));
    Output.printLine("{List.length(List.sortDescending(new List<int>()))}");
}"#,
        "9,5,1\ncherry,banana,apple\n0\n",
        "list_sort_descending",
    );
}

/// Wave-B (DEC-307): `List.none` — the third of the any/all/none trio (`none` ≡ `!any`): true iff no
/// element satisfies the predicate. Short-circuits at the first match (gated `__phorj_none`).
/// Byte-identical interp ≡ VM≡php; covers all-false (→true), a match (→false), and the empty list (→true).
#[test]
fn list_none_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    List<int> xs = [2, 4, 6];
    Output.printLine("{List.none(xs, function(int x) => x % 2 == 1)}|{List.none(xs, function(int x) => x > 5)}|{List.none(new List<int>(), function(int x) => true)}");
}"#,
        "true|false|true\n",
        "list_none",
    );
}

/// Wave-B (DEC-305): `List.product` — the multiplicative companion to `sum` (empty → 1, PHP
/// `array_product`). Checked overflow (faults, doesn't wrap — PHP promotes to float; examples stay in
/// range). Byte-identical interp ≡ VM≡php; covers a normal product, a zero factor, and the empty list.
#[test]
fn list_product_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine("{List.product([2, 3, 4])}|{List.product([5])}|{List.product([7, 0, 9])}|{List.product(new List<int>())}");
    // Invariant 7: the int result is a first-class arithmetic operand (CTy must type it).
    int r = List.product([2, 3]) + 1;
    Output.printLine("{r}");
}"#,
        "24|5|0|1\n7\n",
        "list_product",
    );
}

/// `List.minBy`/`List.maxBy` (higher-order): the ELEMENT whose selector key is min/max, FIRST-wins on
/// ties. This is THE parity-critical case — unlike `min`/`max` (tied scalars are the same value, so the
/// choice is invisible), DISTINCT elements can share a selector key, so which one is returned MUST be
/// byte-identical across interp/VM/php. `Bea` and `Cy` both have age 25 (the min); `Ada` and `Dov` both
/// have 41 (the max). First-wins ⇒ minBy→Bea, maxBy→Ada on ALL three legs (a `max_by`/last-wins fold, or
/// a PHP helper priming from element 0, would pick `Cy`/`Dov` and diverge). Also covers empty→null.
#[test]
fn list_min_by_max_by_tie_break_is_first_wins_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
class Person { constructor(public string name, public int age) {} }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    List<Person> ps = [new Person("Ada", 41), new Person("Bea", 25), new Person("Cy", 25), new Person("Dov", 41)];
    Output.printLine("min={List.minBy(ps, function(Person p) => p.age)?.name ?? "?"}");
    Output.printLine("max={List.maxBy(ps, function(Person p) => p.age)?.name ?? "?"}");
    List<Person> none = new List<Person>();
    Output.printLine("empty={List.minBy(none, function(Person p) => p.age)?.name ?? "<none>"}");
}"#,
        "min=Bea\nmax=Ada\nempty=<none>\n",
        "list_min_by_max_by_tie",
    );
}

/// Wave-B (DEC-304): `Map.containsValue` — value-side membership (the companion to `has`, which tests
/// keys). Structural `eq_val`, erases to strict `in_array(needle, map, true)` (scans values, ignores
/// keys) — byte-identical interp ≡ VM≡php for scalar values; covers present, absent, and an empty map.
#[test]
fn map_contains_value_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Map;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Map<string, int> m = ["a" => 1, "b" => 2, "c" => 3];
    Output.printLine("{Map.containsValue(m, 2)}|{Map.containsValue(m, 9)}");
    Map<string, string> e = new Map<string, string>();
    Output.printLine("{Map.containsValue(e, "x")}");
}"#,
        "true|false\nfalse\n",
        "map_contains_value",
    );
}

/// Wave-B collections (DEC-300): `Core.Deque<T>` — a pure-Phorj double-ended queue over `List<T>`.
/// Byte-identical interp ≡ VM≡php by construction (no native; the method bodies transpile to the same
/// array ops). Covers both ends (push/pop/peek), the empty→`null` optional return (not an
/// exception, the deliberate departure from PHP `SplDoublyLinkedList`), and a list-literal seed.
#[test]
fn deque_double_ended_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
import Core.Deque;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    var d = new Deque(new List<string>());
    d.pushBack("mid");
    d.pushFront("first");
    d.pushBack("last");
    Output.printLine("size={d.size()} empty={d.isEmpty()}");
    Output.printLine("{d.peekFront() ?? "?"}|{d.peekBack() ?? "?"}");
    Output.printLine("{d.popFront() ?? "?"}|{d.popBack() ?? "?"}|{d.size()}");
    Output.printLine("{d.popFront() ?? "?"}|{d.popFront() ?? "<none>"}|{d.isEmpty()}");
    var q = new Deque([10, 20, 30]);
    Output.printLine("{q.popFront() ?? -1}|{q.popBack() ?? -1}");
}"#,
        "size=3 empty=false\nfirst|last\nfirst|last|1\nmid|<none>|true\n10|30\n",
        "deque_double_ended",
    );
}

/// Wave-B collections (DEC-301): `Core.PriorityQueue<T>` — a pure-Phorj max-priority queue over two
/// index-aligned `List`s. Byte-identical interp ≡ VM≡php by construction. Covers priority ordering
/// (extractMax highest-first), the empty→`null` optional return, seed-at-priority-0 construction,
/// and DETERMINISTIC tie resolution (first inserted at the max priority wins — a semantic assertion,
/// not just backend agreement: an earlier `List.fill` arg-order bug was byte-identical yet WRONG).
#[test]
fn priority_queue_max_first_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
import Core.PriorityQueue;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    var pq = new PriorityQueue(new List<string>());
    pq.insert("email", 1);
    pq.insert("pager", 9);
    pq.insert("sms", 5);
    Output.printLine("size={pq.size()} peek={pq.peekMax() ?? "?"}");
    Output.printLine("{pq.extractMax() ?? "?"}|{pq.extractMax() ?? "?"}|{pq.extractMax() ?? "?"}|{pq.extractMax() ?? "<empty>"}");
    var ties = new PriorityQueue(new List<string>());
    ties.insert("a7", 7);
    ties.insert("b7", 7);
    Output.printLine("tie={ties.extractMax() ?? "?"} empty={ties.isEmpty()}");
}"#,
        "size=3 peek=pager\npager|sms|email|<empty>\ntie=a7 empty=false\n",
        "priority_queue_max_first",
    );
}

/// Wave-B: the Core.Math tail (inverse trig / hyperbolics / hypot / log2 / log1p / expm1 / angle
/// conversion) is byte-identical interp ≡ VM≡php — all delegate to the platform libm PHP also uses;
/// `log2` deliberately computes `ln(x)/ln(2)` to match PHP's `log(x, 2)` (not a direct `log2` libm call).
#[test]
fn math_tail_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Math;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine("{Math.hypot(3.0, 4.0)}");
    Output.printLine("{Math.log2(8.0)}");
    Output.printLine("{Math.asin(0.5)}");
    Output.printLine("{Math.atan2(1.0, 2.0)}");
    Output.printLine("{Math.sinh(1.0)}");
    Output.printLine("{Math.expm1(0.001)}");
    Output.printLine("{Math.degToRad(180.0)}");
}"#,
        "5\n3\n0.5235987755982989\n0.4636476090008061\n1.1752011936438014\n0.0010005001667083417\n3.141592653589793\n",
        "math_tail",
    );
}

/// Wave-B: the Math tail's NaN/inf/domain-error results are byte-identical too (phorj's `__phorj_float`
/// normalizes `NaN`/`-inf` to PHP's `NAN`/`-INF` display), not just the finite happy path.
#[test]
fn math_tail_nan_inf_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Math;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine("{Math.asin(2.0)}");
    Output.printLine("{Math.log2(0.0)}");
    Output.printLine("{Math.log1p(-1.0)}");
}"#,
        "NaN\n-inf\n-inf\n",
        "math_tail_nan_inf",
    );
}

/// DEC-643: `spawn` with named arguments written out of declaration order runs them as written on both native
/// legs (concurrency has no PHP leg, E-CONCURRENCY-NO-PHP). The VM's spawn path once bypassed the written-order
/// argument helper and panicked on this program.
/// SPAWN-TREEWALKER-STACK-OVERFLOW: recursion inside a spawned task reaches the call-depth limit on
/// the tree-walker as on the VM: a deep call returns, a deeper one faults "stack overflow", and neither
/// aborts the process (the task's coroutine stack once overflowed at a depth of about 300).
#[test]
fn recursion_inside_a_spawned_task_reaches_the_depth_limit_on_both_legs() {
    let prog = |n: u32| {
        with_pkg(&format!(
            "import Core.Output;\n\
             function d(int n): int {{ if (n == 0) {{ return 0; }} return 1 + d(n - 1); }}\n\
             #[Entry(kind: EntryKind.Cli)]\n\
             function main(): void {{\n\
               Task<int> t = spawn d({n});\n\
               Output.printLine(\"r={{t.join()}}\");\n\
             }}"
        ))
    };
    let deep = prog(4000);
    assert_eq!(cmd_run(&deep).expect("vm run"), "r=4000\n", "vm");
    assert_eq!(
        cmd_treewalk(&deep).expect("tree-walker run"),
        "r=4000\n",
        "tree-walker"
    );
    let over = prog(5000);
    let vm = cmd_run(&over).expect_err("vm faults");
    let tw = cmd_treewalk(&over).expect_err("tree-walker faults");
    assert!(
        vm.contains("stack overflow") && tw.contains("stack overflow"),
        "vm: {vm}\ntw: {tw}"
    );
    // `main` itself runs as a task once a program spawns: a heavier frame (a method, a `match`, a
    // string) 4000 deep there and in a task.
    let heavy = with_pkg(
        r#"package Main;
import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
class W {
    public function go(int n): int {
        if (n == 0) { return 0; }
        string s = "{n}-{n % 7}";
        return match (n % 3) { 0 => this.go(n - 1) + 1, 1 => 1 + this.go(n - 1), default => this.go(n - 1) + s.length() - s.length() + 1 };
    }
}
function deep(int n): int { return new W().go(n); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Task<int> t = spawn deep(4000);
    Output.printLine("main={deep(4000)} task={t.join()}");
}"#,
    );
    assert_eq!(
        cmd_run(&heavy).expect("vm run"),
        "main=4000 task=4000\n",
        "vm"
    );
    assert_eq!(
        cmd_treewalk(&heavy).expect("tree-walker run"),
        "main=4000 task=4000\n",
        "tree-walker"
    );
    // The VM recurses on the native stack too when a native calls back into it (`List.map`); a
    // shutdown handler runs as a task of its own.
    let callback = with_pkg(
        r#"import Core.Output;
import Core.List;
import Core.Runtime;
function down(int n): int { if (n == 0) { return 0; } return 1 + down(n - 1); }
function cb(int n): int { if (n == 0) { return 0; } List<int> r = List.map([n], function(int k): int => 1 + cb(k - 1)); return r[0]; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Task<int> t = spawn cb(1500);
    Output.printLine("task={t.join()}");
    Runtime.onShutdown(function() => Output.printLine("handler={down(4000)}"));
}"#,
    );
    let want = "task=1500\nhandler=4000\n";
    assert_eq!(cmd_run(&callback).expect("vm run"), want, "vm");
    assert_eq!(
        cmd_treewalk(&callback).expect("tree-walker run"),
        want,
        "tree-walker"
    );
}

#[test]
fn named_args_written_order_under_spawn() {
    let src = with_pkg(
        r#"import Core.Output;
function t(string s, int v): int { Output.printLine(s); return v; }
function f(int a, int b): int { return a * 10 + b; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Task<int> k = spawn f(b: t("b", 2), a: t("a", 1));
  Output.printLine("{k.join()}");
}"#,
    );
    let want = "b\na\n12\n";
    assert_eq!(cmd_run(&src).expect("vm run"), want, "vm");
    assert_eq!(
        cmd_treewalk(&src).expect("tree-walker run"),
        want,
        "tree-walker"
    );
}

/// DEC-643: a `declare`d (foreign) function and static method take reordered named arguments too; the
/// PHP leg runs them as written and passes them by slot. The foreign-static emit path once missed the
/// written-order helper and failed `phg transpile` with an internal error.
#[test]
fn named_args_written_order_on_foreign_calls() {
    let Some(php) = php_or_gate("named_args_written_order_on_foreign_calls") else {
        return;
    };
    let src = with_pkg(
        r#"import Core.Output;
declare function intdiv(int a, int b): int;
declare class DateTimeImmutable {
    static function createFromFormat(string fmt, string datetime): DateTimeImmutable;
    function format(string f): string;
}
function t(string s, int v): int { Output.printLine(s); return v; }
function ts(string s, string v): string { Output.printLine(s); return v; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Output.printLine("{intdiv(b: t("b", 2), a: t("a", 9))}");
  DateTimeImmutable d = DateTimeImmutable.createFromFormat(datetime: ts("dt", "2020-01-02"), fmt: ts("f", "Y-m-d"));
  Output.printLine(d.format("Y"));
}"#,
    );
    let php_src = cli::cmd_transpile(&src).expect("transpiles");
    assert_eq!(
        run_php(&php, &php_src, "named_args_foreign"),
        "b\na\n4\ndt\nf\n2020\n",
        "PHP leg for:\n{php_src}"
    );
}

/// DEC-297 part 2: named arguments on a CONSTRUCTOR (`new Point(y: 9, x: 2)`) — reordered + defaults
/// filled to positional before any backend, byte-identical interp ≡ VM≡php.
#[test]
fn named_args_constructor_reorder_and_defaults() {
    agree_out_php(
        r#"import Core.Output;
class Point { constructor(public int x, public int y = 0, public string label = "p") {}
             function show() -> string { return "{this.label}({this.x},{this.y})"; } }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(new Point(x: 1).show());
    Output.printLine(new Point(3, label: "q").show());
    Output.printLine(new Point(y: 9, x: 2, label: "r").show());
}"#,
        "p(1,0)\nq(3,0)\nr(2,9)\n",
        "named_args_ctor",
    );
}

/// DEC-297 part 3: named arguments on an instance + static METHOD — reordered + defaults filled,
/// byte-identical interp ≡ VM≡php.
#[test]
fn named_args_method_reorder_and_defaults() {
    agree_out_php(
        r#"import Core.Output;
class Calc { function add(int a, int b = 10, int c = 100) -> int { return a + b + c; }
             static function make(string tag = "d") -> string { return tag; } }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Calc k = new Calc();
    Output.printLine("{k.add(a: 1)}");
    Output.printLine("{k.add(c: 3, a: 1, b: 2)}");
    Output.printLine("{Calc.make(tag: \"z\")}");
}"#,
        "111\n6\nz\n",
        "named_args_method",
    );
}

/// DEC-298: a variadic free function `int ...nums` collects a call's trailing args into a `List<int>`.
/// Proves interp ≡ VM≡php: the checker rewrites the call `sum(1,2,3)` → `sum([1,2,3])` and the param
/// `int ...nums` → `List<int> nums` (PHP `array $nums`), so all three backends agree byte-for-byte,
/// including the empty case `sum()` → `sum([])`.
#[test]
fn variadic_free_fn_collects_trailing_args() {
    agree_out_php(
        r#"import Core.Output;
function sum(int ...nums) -> int { mutable int t = 0; for (int n in nums) { t = t + n; } return t; }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine("{sum(1, 2, 3)}");
    Output.printLine("{sum()}");
    Output.printLine("{sum(10, 20)}");
}"#,
        "6\n0\n30\n",
        "variadic_free_fn",
    );
}

/// M-RT S6c.2a — a parent constructor with a *body* (not just promotion) runs identically through the
/// child, and the inheritance chains through multiple no-own-ctor levels.
#[test]
fn s6c_inherited_ctor_body_and_chain_are_byte_identical() {
    // parent ctor body sets a non-promoted field; child inherits it
    agree_out_php(
        r#"import Core.Output;
open class Counter {
    mutable int n;
    constructor(int start) { this.n = start; }
    function value() -> int { return this.n; }
}
class Tally extends Counter {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Tally t = new Tally(7);
    Output.printLine("{t.value()}");
}"#,
        "7\n",
        "s6c_inherited_ctor_body",
    );
    // a two-level chain: Mid and Leaf both have no own ctor, inherit Root's
    agree_out_php(
        r#"import Core.Output;
open class Root { constructor(public int id) {} }
open class Mid extends Root {}
class Leaf extends Mid {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Leaf l = new Leaf(42);
    Output.printLine("{l.id}");
}"#,
        "42\n",
        "s6c_inherited_ctor_chain",
    );
}

/// M-RT S6c.2b — multi-parent orchestrating constructor. A class with ≥2 parents and **no own
/// constructor** inherits a synthesized constructor whose parameters are the parents' ctor params
/// concatenated in `extends` order; constructing it runs each parent's constructor (with its arg
/// slice) on the one instance, initializing every inherited field. Byte-identical interp ≡ VM≡real PHP.
#[test]
fn s6c_multi_parent_ctor_is_byte_identical() {
    // promotion-only parents: all inherited fields populated from the concatenated args
    agree_out_php(
        r#"import Core.Output;
open class Named { constructor(public string name) {} }
open class Aged { constructor(public int age) {} }
class Person extends Named, Aged {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Person p = new Person("Ada", 36);
    Output.printLine("{p.name} is {p.age}");
}"#,
        "Ada is 36\n",
        "s6c_multi_parent_ctor_promotion",
    );
    // a parent constructor with a *body* (derives a field) runs through the orchestration
    agree_out_php(
        r#"import Core.Output;
open class Named { constructor(public string name) {} }
open class Scored {
    mutable int doubled;
    constructor(int score) { this.doubled = score * 2; }
}
class Player extends Named, Scored {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Player p = new Player("Bo", 21);
    Output.printLine("{p.name} {p.doubled}");
}"#,
        "Bo 42\n",
        "s6c_multi_parent_ctor_body",
    );
}

/// M-RT S6c.3 — `instanceof`/subtyping across the full class lattice. The runtime `instanceof` oracle
/// previously consulted only interfaces (`class_implements`), so `d instanceof Animal` against a
/// *parent class* was wrongly `false` on both Rust backends — and a multi-parent class lowers to PHP
/// `implements I…`, so `instanceof Swimmer` (the concrete class) was wrong there too. The fix threads
/// the transitive parent-class set into the oracle (`ast::instanceof_table`) and emits the interface
/// form for a decomposed ancestor in PHP. Single-parent, multi-parent, and a parent-typed param must
/// all be byte-identical interp ≡ VM≡real PHP.
#[test]
fn s6c_instanceof_across_lattice_is_byte_identical() {
    // single-parent: `instanceof` against the parent class is true
    agree_out_php(
        r#"import Core.Output;
open class Animal {}
class Dog extends Animal {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Dog d = new Dog();
    Output.printLine("{d instanceof Animal} {d instanceof Dog}");
}"#,
        "true true\n",
        "s6c_instanceof_single_parent",
    );
    // multi-parent: `instanceof` against each parent + a parent-typed param accepts the subtype
    agree_out_php(
        r#"import Core.Output;
open class Swimmer { open function move() -> string { return "swims"; } }
open class Flyer { open function soar() -> string { return "soars"; } }
class Duck extends Swimmer, Flyer {}
function describe(Swimmer s) -> string { return s.move(); }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Duck d = new Duck();
    Output.printLine(describe(d));
    Output.printLine("{d instanceof Swimmer} {d instanceof Flyer}");
}"#,
        "swims\ntrue true\n",
        "s6c_instanceof_multi_parent",
    );
    // a non-subtype `instanceof` stays false across the lattice
    agree_out_php(
        r#"import Core.Output;
open class A {}
open class B {}
class C extends A {}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    C c = new C();
    Output.printLine("{c instanceof A} {c instanceof B}");
}"#,
        "true false\n",
        "s6c_instanceof_non_subtype",
    );
}

/// M3 S0.2 — `var` local type inference is a front-end-only feature (type erased after checking),
/// so both backends must run a `var` program byte-identically.
#[test]
fn s0_var_inference_is_byte_identical() {
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
            var x = 21;
            var s = "n=";
            Output.printLine("{s}{x + x}");
        }"#,
    );
}

/// `var` whose initializer is a call result and a `match` value — both must specialize arithmetic
/// identically (the compiler infers the local's `CTy` from the initializer, not an annotation).
#[test]
fn s0_var_inference_from_call_and_match_inits() {
    agree(
        r#"import Core.Output;
function dbl(int n) -> int { return n * 2; }
        #[Entry(kind: EntryKind.Cli)] function main() -> void {
            var a = dbl(10);
            var b = match a { 20 => 100, n => n };
            Output.printLine("{a + b}");
        }"#,
    );
}

/// M3 S0.3 — a `type` alias is compile-time-only (erased); resolving params/returns through it
/// must not change runtime behavior on either backend.
#[test]
fn s0_type_alias_is_byte_identical() {
    agree(
        r#"import Core.Output;
type Count = int;
        function tally(Count n) -> Count { return n + 1; }
        #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{tally(41)}"); }"#,
    );
}

/// ALIAS-SURVIVES-IN-EXPRESSIONS — a `type` alias written inside an expression (a lambda's
/// parameters, return and block body, in a binding, an assignment, a `return`, a call argument, a
/// static field initializer and a hook's `get`) is expanded before the backends. The alias pass used
/// to clone every expression, so the VM met `Num` in a lambda and refused `n * n` as "not numeric"
/// while the tree-walker and PHP ran it. Each result is used as `x + 1` (Invariant 7).
#[test]
fn a_type_alias_inside_a_lambda_is_expanded_for_every_backend() {
    agree_out_php(
        r#"import Core.Output;
type Num = int;
class Box {
    static (Num) -> Num twice = function(Num n): Num { return n * 2; };
    constructor(public int raw) {}
    (Num) -> Num bump {
        get => function(Num n): Num { return n + 1; };
    }
}
function maker(): (Num) -> Num {
    return function(Num n): Num { Num m = n * 3; return m; };
}
function apply((Num) -> Num f, Num v): Num { return f(v) + 1; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    (Num) -> Num sq = function(Num n): Num { return n * n; };
    mutable (Num) -> Num g = sq;
    g = function(Num n): Num { return n - 1; };
    (Num) -> Num m = maker();
    (Num) -> Num t = Box.twice;
    (Num) -> Num b = new Box(7).bump;
    Num a = apply(function(Num n): Num { return n + 10; }, 1);
    Output.printLine("{sq(5) + 1} {g(5) + 1} {m(2) + 1} {a}");
    Output.printLine("{t(4) + 1} {b(1) + 1}");
}"#,
        "26 5 7 12\n9 3\n",
        "alias in lambdas",
    );
    // The alias also hid the operand kind from the transpiler: a lambda over `Num` was emitted with
    // bare PHP operators, so `PHP_INT_MAX + 1` silently became a float there. Every leg now faults.
    let src = with_pkg(
        r#"import Core.Output;
type Num = int;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    (Num) -> Num inc = function(Num n): Num { return n + 1; };
    Output.printLine("{inc(9223372036854775807)}");
}"#,
    );
    for (leg, got) in [("tree-walker", cmd_treewalk(&src)), ("vm", cmd_run(&src))] {
        let err = got.expect_err("an overflowing lambda must fault");
        assert!(err.contains("integer overflow"), "{leg}: {err}");
    }
    if let Some(php) = php_or_gate("alias lambda overflow") {
        let php_src = cli::cmd_transpile(&src).expect("transpile ok");
        let (stdout, ok, stderr) = run_php_fault(&php, &php_src);
        assert!(
            !ok && stderr.contains("ArithmeticError"),
            "PHP must fault on the overflow, got stdout {stdout:?}\n{stderr}\n--- php ---\n{php_src}"
        );
    }
}

/// DATE-PARSE-ACCEPTS-IMPOSSIBLE-DATES — `Date.parse` and `Instant.parse` return null for a day the
/// month does not have. Both checked only `1..=31`, and `Date.of` rolls the excess into the next month,
/// so `2026-02-31` parsed as March 3 on every leg; real dates (a leap day, month ends) still parse.
#[test]
fn date_and_instant_parse_refuse_a_day_the_month_does_not_have() {
    agree_out_php(
        r#"import Core.Output;
import Core.Time.Date;
import Core.Time.Instant;
function parsedDay(string s): string {
    if (var d = Date.parse(s)) { return d.toString(); }
    return "null";
}
function parsedAt(string s): string {
    if (var i = Instant.parse(s)) { return i.toIso(); }
    return "null";
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    for (string s in ["2026-02-31", "2026-04-31", "2023-02-29", "2024-02-29", "2026-12-31", "2026-01-31"]) {
        Output.printLine("{s} {parsedDay(s)}");
    }
    for (string s in ["2026-02-30T10:00:00Z", "2026-06-31T00:00:00Z", "2024-02-29T23:59:59Z", "2026-03-31T01:02:03Z"]) {
        Output.printLine("{s} {parsedAt(s)}");
    }
}"#,
        "2026-02-31 null\n2026-04-31 null\n2023-02-29 null\n2024-02-29 2024-02-29\n2026-12-31 2026-12-31\n2026-01-31 2026-01-31\n\
         2026-02-30T10:00:00Z null\n2026-06-31T00:00:00Z null\n2024-02-29T23:59:59Z 2024-02-29T23:59:59Z\n2026-03-31T01:02:03Z 2026-03-31T01:02:03Z\n",
        "impossible dates",
    );
}

/// M3 S1.1 — list indexing `xs[i]`. The checker already typed it; the backends were un-rejected
/// this slice. Reads must be byte-identical, and an out-of-range read must *fault* identically
/// (the VM's bounds check + the interpreter's must agree — `FaultKind::IndexOob`).
#[test]
fn s1_indexing_is_byte_identical() {
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { List<int> xs = [10, 20, 30]; Output.printLine("{xs[0]} {xs[2]}"); }"#,
    );
    // an index expression on a list literal, with the index coming from a loop variable
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { for (int i in [0, 1, 2]) { Output.printLine("{[5, 6, 7][i]}"); } }"#,
    );
}

#[test]
fn s1_index_oob_faults_identically() {
    agree_err(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { List<int> xs = [1, 2]; Output.printLine("{xs[5]}"); }"#,
    );
}

/// An overload on `decimal`, `Task` or `Channel` is selected for a value of that type
/// (DECIMAL-OVERLOAD-NEVER-SELECTED). The runtime dispatch read those parameter types as class
/// names, which only an instance matches, so every such call faulted with "no overload matches" on
/// the native legs; the transpiled PHP tested `instanceof decimal` and faulted too, or, beside a
/// `string` overload, silently took the `string` one. The four interpreter routes are covered: a
/// free function, an instance method, `parent.m(…)` and a static.
#[test]
fn an_overload_on_decimal_is_selected_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
function kind(int x): string { return "int"; }
function kind(decimal x): string { return "decimal {x}"; }
function kind(float x): string { return "float"; }
open class Base {
  function m(int x): string { return "base-int"; }
  function m(decimal x): string { return "base-decimal"; }
}
class Child extends Base {
  function viaParent(decimal d): string { return parent.m(d); }
}
class Calc {
  static function s(int x): string { return "s-int"; }
  static function s(decimal x): string { return "s-decimal"; }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  decimal d = 1.50d;
  Output.printLine("{kind(1)} {kind(d)} {kind(2.5)} {kind(0.25d)}");
  Child c = new Child();
  Output.printLine("{c.m(3)} {c.m(d)} {c.viaParent(d)}");
  Output.printLine("{Calc.s(4)} {Calc.s(d)}");
}"#,
        "int decimal 1.50 float decimal 0.25\nbase-int base-decimal base-decimal\ns-int s-decimal\n",
        "decimal overloads",
    );
    // `Task` and `Channel` have no PHP leg (E-CONCURRENCY-NO-PHP): the two native legs agree.
    let src = with_pkg(
        r#"import Core.Output;
function sq(int n): int { return n * n; }
function what(Task<int> t): string { return "task {t.join()}"; }
function what(Channel<int> c): string { return "channel"; }
function what(int x): string { return "int"; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Task<int> t = spawn sq(3);
  Channel<int> c = Channel.create();
  Output.printLine("{what(t)} {what(c)} {what(1)}");
}"#,
    );
    let want = "task 9 channel int\n";
    assert_eq!(cmd_run(&src).expect("vm run"), want, "vm");
    assert_eq!(
        cmd_treewalk(&src).expect("tree-walker run"),
        want,
        "tree-walker"
    );
}

/// `Math.clamp(v, lo, hi)` with `lo > hi` is a caller bug: it faults identically on both backends
/// (UA-1.7), rather than silently picking `lo`. (The PHP leg's `__phorj_clamp` helper faults in
/// kind — but a fault is never a byte-identity example, so it is captured in `selftest/faults.phg`.)
/// The faulting call is kept OUT of a `"{…}"` interpolation on purpose: an unclassified native
/// fault classifies to `Other(<full message incl. line>)`, and the W0-5 VM interpolation-line skew
/// would otherwise make the `Other` strings differ (run "at 3" vs vm "at 1").
#[test]
fn math_clamp_min_gt_max_faults_identically() {
    agree_err(
        r#"import Core.Output;
import Core.Math;
#[Entry(kind: EntryKind.Cli)] function main(): void { int c = Math.clamp(5, 10, 0); Output.printLine("{c}"); }"#,
    );
}

/// An index *result* used as an arithmetic operand (`xs[0] + 1`). The compiler must know the list's
/// element type to pick `AddI`/`AddF` — so `CTy` tracks `List<elem>` and `ctype(Index)` unwraps it.
/// (Regression guard: un-rejecting indexing without this made the VM compile-reject `xs[0] + 1`
/// while the interpreter accepted it.)
#[test]
fn s1_index_result_in_arithmetic_is_byte_identical() {
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { List<int> xs = [10, 20]; Output.printLine("{xs[0] + 1}"); }"#,
    );
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { List<float> fs = [1.5, 2.5]; Output.printLine("{fs[0] + fs[1]}"); }"#,
    );
    // index result of a range-materialized list, used arithmetically
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { var xs = 0..5; Output.printLine("{xs[2] * 10}"); }"#,
    );
}

/// M3 S1.2 — integer ranges `a..b` (exclusive) / `a..=b` (inclusive), materialized to `List<int>`
/// via the one new `Op::MakeRange`. The compiler/interpreter must build the *same* list (same order,
/// same emptiness rule) so `for…in` over a range is byte-identical on both backends.
#[test]
fn s1_ranges_are_byte_identical() {
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { for (int i in 0..3) { Output.printLine("{i}"); } }"#,
    ); // 0,1,2
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { for (int i in 1..=3) { Output.printLine("{i}"); } }"#,
    ); // 1,2,3
       // empty range (start >= end): the body never runs on either backend
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { for (int i in 5..5) { Output.printLine("{i}"); } Output.printLine("done"); }"#,
    );
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { for (int i in 5..2) { Output.printLine("{i}"); } Output.printLine("empty"); }"#,
    );
    // a range bound to a `var` (typed `List<int>`), then iterated
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { var xs = 0..3; for (int i in xs) { Output.printLine("{i + 1}"); } }"#,
    );
    // range bounds from expressions
    agree(
        r#"import Core.Output;
function lo() -> int { return 2; } #[Entry(kind: EntryKind.Cli)] function main() -> void { for (int i in lo()..lo() + 3) { Output.printLine("{i}"); } }"#,
    );
}

/// M3 S1.3 — expression `if` (`if (c) { e } else { e }`) in value position. No new `Op` — it lowers
/// to the existing branch ops (like `&&`/`||`/`match`), so both backends leave the same single value
/// on the stack and must agree.
#[test]
fn s1_expression_if_is_byte_identical() {
    // value-position in a `var` initializer, then used arithmetically (specialization parity)
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { var x = if (1 < 2) { 10 } else { 20 }; Output.printLine("{x + x}"); }"#,
    );
    // in return position, both branches taken across two calls
    agree(
        r#"import Core.Output;
function pick(bool b) -> int { return if (b) { 1 } else { 2 }; }
           #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{pick(true)} {pick(false)}"); }"#,
    );
    // as a call argument (string-typed branches), inside a range loop
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { for (int i in 0..3) { Output.printLine(if (i == 1) { "one" } else { "x" }); } }"#,
    );
    // nested / float branches
    agree(
        r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { float r = if (true) { 1.5 } else { 2.5 }; Output.printLine("{r * 2.0}"); }"#,
    );
}

/// P3 surface: user function calls, recursion, mutual recursion, void functions, returns in
/// branches, nested calls, float-returning functions, and calls as statements. Each must run
/// identically on both backends.
const P3_PROGRAMS: &[&str] = &[
    // single call used in interpolation
    r#"import Core.Output;
function inc(int n) -> int { return n + 1; } #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{inc(41)}"); }"#,
    // multiple params + call inside arithmetic
    r#"import Core.Output;
function add(int a, int b) -> int { return a + b; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{add(2, 3) * 10}"); }"#,
    // recursion (classic fib)
    r#"import Core.Output;
function fib(int n) -> int {
           if (n < 2) { return n; }
           return fib(n - 1) + fib(n - 2);
       }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{fib(12)}"); }"#,
    // return in a branch vs fall-through
    r#"import Core.Output;
function sign(int n) -> int { if (n < 0) { return -1; } return 1; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{sign(-9)}"); Output.printLine("{sign(4)}"); }"#,
    // mutual recursion (forward reference: isEven calls isOdd declared later)
    r#"import Core.Output;
function isEven(int n) -> bool { if (n == 0) { return true; } return isOdd(n - 1); }
       function isOdd(int n) -> bool { if (n == 0) { return false; } return isEven(n - 1); }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{isEven(10)}"); Output.printLine("{isOdd(7)}"); }"#,
    // nested calls
    r#"import Core.Output;
function sq(int n) -> int { return n * n; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{sq(sq(2))}"); }"#,
    // float-returning function in float arithmetic
    r#"import Core.Output;
function half(float x) -> float { return x / 2.0; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{half(5.0) + 1.0}"); }"#,
    // void function (no return type) called for its side effect
    r#"import Core.Output;
function greet(string who) -> void { Output.printLine("hi, {who}"); }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { greet("Phorj"); greet("world"); }"#,
    // call used as a statement (return value discarded)
    r#"import Core.Output;
function noisy(int n) -> int { Output.printLine("got {n}"); return n; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { discard noisy(42); Output.printLine("done"); }"#,
];

#[test]
fn p3_programs_match_between_backends() {
    for src in P3_PROGRAMS {
        agree(src);
    }
}

/// P4a surface: single-payload enums + exhaustive `match`. Construction (`Variant(args)` and
/// bare `Variant`), `match` in both return and var-decl-init position, variant/literal/wildcard/
/// binding patterns, and payload destructuring. Each must run identically on both backends.
const P4A_PROGRAMS: &[&str] = &[
    // payload enum, variant patterns binding the payload, `match` in return position
    r#"import Core.Output;
enum Grade { Pass(int score), Fail(int score), }
       function describe(Grade g) -> string {
           return match g {
               Pass(s) => "PASS ({s})",
               Fail(s) => "FAIL ({s})",
           };
       }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(describe(new Grade.Pass(90))); Output.printLine(describe(new Grade.Fail(40))); }"#,
    // no-payload variants matched with `()` (DEC-209 — bare `Red` in a pattern is rejected), catch-all
    // `default` arm, `match` in var-decl-init position
    r#"import Core.Output;
enum Color { Red, Green, Blue, }
       #[Entry(kind: EntryKind.Cli)] function main() -> void {
           Color c = new Color.Green();
           string name = match c { Red() => "red", Green() => "green", default => "other", };
           Output.printLine(name);
       }"#,
    // literal int patterns + catch-all binding used in interpolation
    r#"import Core.Output;
function label(int n) -> string {
           return match n { 0 => "zero", 1 => "one", x => "many ({x})", };
       }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(label(0)); Output.printLine(label(1)); Output.printLine(label(7)); }"#,
    // bool literal patterns
    r#"import Core.Output;
function yn(bool b) -> string { return match b { true => "Y", default => "N", }; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(yn(true)); Output.printLine(yn(false)); }"#,
    // string literal patterns + wildcard
    r#"import Core.Output;
function kind(string s) -> string {
           return match s { "a" => "first", "b" => "second", default => "rest", };
       }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(kind("a")); Output.printLine(kind("b")); Output.printLine(kind("z")); }"#,
    // enum value flows through a local and equality (`==` on enums) before matching
    r#"import Core.Output;
enum Dir { N, S, }
       #[Entry(kind: EntryKind.Cli)] function main() -> void {
           Dir d = new Dir.N();
           Output.printLine("{d == new Dir.N()}");
           string t = match d { N() => "north", S() => "south", };
           Output.printLine(t);
       }"#,
    // `match` in a *transient* position: as the rhs of `+`, with the lhs already on the operand
    // stack (exercises the compiler's operand-height tracking for the scrutinee slot).
    r#"import Core.Output;
function g(int n) -> int { return 1 + match n { 0 => 10, default => 20 }; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{g(0)}"); Output.printLine("{g(5)}"); }"#,
    // nested `match` whose inner arm references the *outer* arm's binding (re-extraction across
    // two live scrutinees — the hardest binding/height case in P4a).
    r#"import Core.Output;
enum Pair { P(int a, int b), }
       function f(Pair p) -> string {
           return match p {
               P(a, b) => match a { 0 => "first=zero b={b}", default => "a={a} b={b}", },
           };
       }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(f(new Pair.P(0, 9))); Output.printLine(f(new Pair.P(5, 2))); }"#,
];

#[test]
fn p4a_programs_match_between_backends() {
    for src in P4A_PROGRAMS {
        agree(src);
    }
}

/// P4b: classes — construction (incl. constructor promotion + body side effects) and field reads.
/// Each must run identically on both backends.
const P4B_PROGRAMS: &[&str] = &[
    // promoted fields; field reads in interpolation
    r#"import Core.Output;
class Point { constructor(public int x, public int y) {} }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Point p = new Point(3, 4); Output.printLine("{p.x},{p.y}"); }"#,
    // field read flowing through a typed local, then used as an arithmetic operand
    r#"import Core.Output;
class Point { constructor(public int x, public int y) {} }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Point p = new Point(3, 4); int s = p.x; Output.printLine("{s + p.y}"); }"#,
    // constructor *body* runs for side effects (a `println` in the ctor), using a promoted param
    r#"import Core.Output;
class Greeter { constructor(public string name) { Output.printLine("made {name}"); } }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Greeter g = new Greeter("Ada"); Output.printLine("hello {g.name}"); }"#,
    // a no-constructor class builds an empty instance; structural instance equality
    r#"import Core.Output;
class Blank {}
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Blank a = new Blank(); Blank b = new Blank(); Output.printLine("{a == b}"); }"#,
    // instance equality is structural over fields (same class + equal fields)
    r#"import Core.Output;
class P { constructor(public int x) {} }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { P a = new P(1); P b = new P(1); P c = new P(2); Output.printLine("{a == b} {a == c}"); }"#,
    // only *promoted* params become fields (the bare `seed` param is not a field)
    r#"import Core.Output;
class Acc { constructor(public int total, int seed) {} }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Acc a = new Acc(10, 99); Output.printLine("{a.total}"); }"#,
    // a field read as a call argument
    r#"import Core.Output;
class Box { constructor(public int v) {} }
       function dbl(int n) -> int { return n * 2; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Box b = new Box(21); Output.printLine("{dbl(b.v)}"); }"#,
    // a bare `return;` in the ctor body is an early exit, but the promoted instance is *still*
    // returned (interpreter parity) — exercises the synthetic ctor's epilogue redirect.
    r#"import Core.Output;
class C { constructor(public int x) { if (x > 0) { return; } Output.printLine("nonpos"); } }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { C a = new C(5); Output.printLine("{a.x}"); C b = new C(0); Output.printLine("{b.x}"); }"#,
];

#[test]
fn p4b_programs_match_between_backends() {
    for src in P4B_PROGRAMS {
        agree(src);
    }
}

/// P4b error parity: reading an explicit (uninitialized) `Field` member type-checks — the checker
/// registers it as a field — but construction only populates *promoted* ctor params, so the read
/// faults `no field` identically on both backends at *runtime* (not at the check stage). This is
/// the field-read analogue of the runtime backstop; it is genuinely reachable (unlike P4a's
/// checker-enforced exhaustiveness), so it gets a real `agree_err` case.
#[test]
fn p4b_a_field_no_one_sets_is_refused() {
    refused(
        r#"import Core.Output;
class Box { public int tag; constructor(public int x) {} }
           #[Entry(kind: EntryKind.Cli)] function main() -> void { Box b = new Box(5); Output.printLine("{b.tag}"); }"#,
        "E-FIELD-UNINITIALIZED",
    );
}

/// Fault-parity pass 2026-07-05: `Conversion.truncate`/`round` on an out-of-i64-range float FAULT on
/// both Rust backends (previously the raw `(int)` cast silently diverged — Rust saturated to i64::MAX,
/// PHP wrapped). The transpiled PHP faults too (via the throwing `__phorj_trunc`/`__phorj_round`
/// helpers — asserted by `truncate_round_out_of_range_php_helper_throws`), so byte-identity holds. The
/// faulting call is kept OUT of `"{…}"` interpolation (W0-5 VM line-skew would break a string compare;
/// `agree_err` is FaultKind-based, but this keeps the classification clean).
#[test]
fn convert_truncate_round_out_of_range_faults_identically() {
    agree_err("import Core.Output; import Core.Conversion; #[Entry(kind: EntryKind.Cli)] function main() -> void { int n = Conversion.truncate(1.0e30); Output.printLine(\"{n}\"); }");
    agree_err("import Core.Output; import Core.Conversion; #[Entry(kind: EntryKind.Cli)] function main() -> void { int n = Conversion.round(-1.0e30); Output.printLine(\"{n}\"); }");
    // Boundary case (advisor-flagged): `2^63` is the exclusive upper bound — both legs use the same
    // `9.2233720368547758E18` cutoff, so `truncate(2^63)` faults identically (the in-range value one
    // ULP below, `9223372036854774784.0`, converts to the same int on all three backends — verified).
    agree_err("import Core.Output; import Core.Conversion; #[Entry(kind: EntryKind.Cli)] function main() -> void { int n = Conversion.truncate(9223372036854775808.0); Output.printLine(\"{n}\"); }");
}

/// Output-parity pass 2026-07-05: `String.split(s, "")` (empty separator) faults on both Rust backends
/// — Rust `str::split("")` would return per-char-with-empty-ends but PHP `explode("")` hard-throws, a
/// byte-identity break. Both now fault; `String.characters` is the code-point-safe way to split into
/// chars (byte-identity-gated via `examples/guide/text.phg`).
#[test]
fn split_empty_separator_faults_identically() {
    agree_err("import Core.Output; import Core.String; import Core.List; #[Entry(kind: EntryKind.Cli)] function main() -> void { var xs = String.split(\"abc\", \"\"); Output.printLine(\"{xs.length()}\"); }");
}

/// P4c: instance methods + `this`. Method dispatch is on the receiver's runtime class; a method
/// body reads fields by bare name (resolved against the current class) or via `this`. Each must run
/// identically on both backends. (No `agree_err` case: like P4a's exhaustiveness, method existence
/// is checker-enforced, so the VM's method-not-found fault is a checker-unreachable backstop.)
const P4C_PROGRAMS: &[&str] = &[
    // a method reads a field + a param
    r#"import Core.Output;
class Counter { constructor(private int total) {} function add(int n) -> int { return this.total + n; } }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Counter c = new Counter(100); Output.printLine("{c.add(23)}"); }"#,
    // a method calls another method via `this`, and reads a field via `this.`
    r#"import Core.Output;
class C { constructor(public int x) {}
           function dbl() -> int { return this.x + this.x; }
           function quad() -> int { int d = this.dbl(); return d + d; } }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { C c = new C(5); Output.printLine("{c.quad()}"); }"#,
    // two field reads in one expression
    r#"import Core.Output;
class P { constructor(public int x, public int y) {} function sum() -> int { return this.x + this.y; } }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { P p = new P(3, 4); Output.printLine("{p.sum()}"); }"#,
    // recursion *through* a method (`this.fact(n - 1)`)
    r#"import Core.Output;
class F { constructor(public int base) {}
           function fact(int n) -> int { if (n <= 1) { return 1; } return n * this.fact(n - 1); } }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { F f = new F(0); Output.printLine("{f.fact(5)}"); }"#,
    // a void (no-return) method invoked as a statement, twice (side effects + Unit result)
    r#"import Core.Output;
class Logger { constructor(public string tag) {} function log() -> void { Output.printLine("log {this.tag}"); } }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Logger l = new Logger("X"); l.log(); l.log(); }"#,
];

#[test]
fn p4c_programs_match_between_backends() {
    for src in P4C_PROGRAMS {
        agree(src);
    }
}

/// True if `src` imports an **impure** stdlib module — one whose natives read the ambient environment
/// (`Core.Process` / `Core.Environment`). Such a program is QUARANTINED from the byte-identity differential:
/// the PHP leg runs in a separate process whose argv/env need not match the Rust process, so the
/// output is not a fixed golden. These are tested separately under a controlled environment in
/// `tests/process.rs` (their `examples/process/` files are walkthroughs, not gated examples — Q2-A of
/// the process-I/O quarantine seam, folded into `docs/specs/UNIFIED-SPEC.md`; original deleted). The impure-module set is **derived
/// from the `NativeFn::pure` flag**, not hardcoded here, so a future impure module is covered with no
/// harness edit (the seam the `pure` marker exists for).
/// True iff the source imports a feature-gated Core module NOT compiled into this build (derived
/// from the cli's gated-module registry — a future gated module is covered with no harness edit).
fn uses_unavailable_gated_module(src: &str) -> bool {
    // Per-line whole-token match (2026-07-19), NOT `src.contains("import {m}")` — the same
    // substring-hole class as the P0 in `uses_impure_native` (e.g. `Core.Mail` ⊂ `Core.MailFoo`).
    // For a GATED module the WHOLE module is absent when its feature is off, so ANY import under it —
    // whole (`import Core.Database;`) OR member (`import Core.Database.Connection;`) — flags;
    // an unrelated module that merely shares a name prefix does not.
    let gated = phorj::cli::unavailable_gated_modules();
    src.lines().any(|line| {
        let rest = match line.trim().strip_prefix("import ") {
            Some(r) => r,
            None => return false,
        };
        let path = rest
            .split(" as ")
            .next()
            .unwrap_or(rest)
            .trim()
            .trim_end_matches(';')
            .trim();
        gated
            .iter()
            .any(|m| path == m.as_str() || path.starts_with(&format!("{m}.")))
    })
}

/// K4 (panel round 3, 2026-09-02): corpus-gate ACCOUNTING. A corpus gate that skips silently can be
/// green while running nothing — the DEC-191 substring hole in `uses_impure_native` skipped 201 of
/// 201 examples for weeks behind a passing suite. Every skip is now bucketed by reason and printed,
/// the RUN count is floored (that guards DISCOVERY — a `collect_phg` regression drops it, which the
/// skip set cannot see), and the skipped set must equal an explicit expected list in BOTH directions
/// (an unexpected skip = a gate quietly stopped covering a file; an expected file that now runs = a
/// stale list). EVERY bucket is matched, the feature-gated one included — a file that is feature-gated
/// in one build and impure in another (`http-client/fetch.phg` before DEC-745 made the client a default
/// feature) is simply listed once, and in a build where no module is gated (`--all-features`, the pre-push tier) `finish`
/// additionally requires the feature-gated bucket to be EMPTY. (A first version exempted that bucket
/// from the match; a 6C review showed that left a wrongly-gated running example four files of silent
/// headroom under the floor.)
struct CorpusTally {
    gate: &'static str,
    ran: Vec<String>,
    skipped: std::collections::BTreeMap<&'static str, Vec<String>>,
}

impl CorpusTally {
    fn new(gate: &'static str) -> Self {
        Self {
            gate,
            ran: Vec::new(),
            skipped: std::collections::BTreeMap::new(),
        }
    }
    fn ran(&mut self, path: &std::path::Path) {
        self.ran.push(path.display().to_string());
    }
    fn skip(&mut self, reason: &'static str, path: &std::path::Path) {
        eprintln!("{}: SKIP ({reason}) {}", self.gate, path.display());
        self.skipped
            .entry(reason)
            .or_default()
            .push(path.display().to_string());
    }
    fn finish(self, run_floor: usize, expected_skips: &[&str], feature_gated_reason: &str) {
        use std::collections::BTreeSet;
        let buckets: Vec<String> = self
            .skipped
            .iter()
            .map(|(r, v)| format!("{r}: {}", v.len()))
            .collect();
        let total_skipped: usize = self.skipped.values().map(Vec::len).sum();
        eprintln!(
            "{}: RUN {}, SKIP {total_skipped} ({})",
            self.gate,
            self.ran.len(),
            buckets.join(", ")
        );
        assert!(
            self.ran.len() >= run_floor,
            "{}: only {} examples RAN — the floor is {run_floor}. Discovery (`collect_phg`) or a \
             skip predicate regressed; if the corpus genuinely shrank, lower the floor deliberately.",
            self.gate,
            self.ran.len()
        );
        if phorj::cli::unavailable_gated_modules().is_empty() {
            let gated = self
                .skipped
                .get(feature_gated_reason)
                .cloned()
                .unwrap_or_default();
            assert!(
                gated.is_empty(),
                "{}: no module is gated in this build, yet these were skipped as feature-gated: {gated:?}",
                self.gate
            );
        }
        // Every skipped file, whatever the bucket, must be expected — and every expected file must
        // have been skipped for SOME reason (`http-client/fetch.phg` is impure — network — wherever
        // the client is built, and feature-gated in a build without it; one entry covers both).
        let all_skipped: BTreeSet<&str> = self
            .skipped
            .values()
            .flat_map(|v| v.iter().map(String::as_str))
            .collect();
        let expected: BTreeSet<&str> = expected_skips.iter().copied().collect();
        let unexpected: Vec<&str> = all_skipped.difference(&expected).copied().collect();
        let stale: Vec<&str> = expected.difference(&all_skipped).copied().collect();
        assert!(
            unexpected.is_empty() && stale.is_empty(),
            "{}: skip accounting drifted.\n  UNEXPECTED skips (the gate quietly stopped covering these — \
             a predicate widened, or a new example is impure and must be listed on purpose): {unexpected:?}\n  \
             EXPECTED-BUT-RAN (stale entries — remove them from the list): {stale:?}",
            self.gate
        );
    }
}

/// The interp ≡ VM gate's expected skips — every ambient-environment (impure) example, by exact path.
/// A new impure example is added here ON PURPOSE (the failure message says so); a file that stops
/// being impure is removed. Feature-gated skips are accounted separately (see `CorpusTally`).
const INTERP_VM_EXPECTED_SKIPS: &[&str] = &[
    "examples/benchmark/manual/stopwatch-and-memory.phg",
    "examples/cli/stdin-filter.phg",
    "examples/fs/durable-copy.phg",
    "examples/fs/durable.phg",
    "examples/fs/foreach-line.phg",
    "examples/fs/lines.phg",
    "examples/fs/lock.phg",
    // DEC-763 permission bits: `tests/fs_mode.rs` covers the three legs.
    "examples/fs/private-files.phg",
    // G11 `FileSystem.realPath` + `Process.workingDirectory`: impure (disk, working directory);
    // `tests/fs_real_path.rs` and `tests/process_working_directory.rs` cover the three legs.
    "examples/fs/real-path.phg",
    "examples/fs/walk.phg",
    "examples/guide/dates.phg",
    "examples/guide/datetimes.phg",
    "examples/guide/file.phg",
    "examples/guide/imports.phg",
    "examples/guide/logging-v2.phg",
    "examples/guide/logging.phg",
    // R2a `OffsetDateTime`/`Zone` (DEC-721..726). Quarantined by the rule every `Core.Time` example
    // meets (it imports `Instant`; `Zone.system()` reads `TZ` and the zone file). `tests/time_zone.rs`
    // replaces the corpus coverage: eight three-leg cases, the PHP oracle included.
    "examples/guide/offset-date-time.phg",
    // DEC-204/497/498 `Runtime.onShutdown` + `isShuttingDown`. Impure because `Core.Runtime`'s
    // natives are `pure: false`, so it is quarantined by the same rule as every Core.Time example —
    // NOT because it is untested. `shutdown_handlers_run_after_main_in_registration_order_on_every_leg`
    // and `is_shutting_down_is_false_in_an_unsignalled_run_on_every_leg` are the targeted cases that
    // replace the corpus coverage this skip removes, and both include the PHP oracle.
    "examples/guide/on-shutdown.phg",
    "examples/guide/time.phg",
    // DEC-487 `Time.sleep`. Impure for the same reason every other `Core.Time` example is (the
    // clock natives are `pure: false`), so it is quarantined by the same rule — NOT because sleep is
    // untested: `sleep_is_byte_identical_and_free_under_a_frozen_clock_on_every_leg` below
    // replaces the corpus coverage this skip removes.
    "examples/guide/sleep.phg",
    // Impure (network) wherever `http-client` is built (a default feature since DEC-745);
    // feature-gated in a build without it.
    "examples/http-client/fetch.phg",
    "examples/process/args-env.phg",
    "examples/process/main-args.phg",
    // DEC-472 `Process.run` — impure by construction (it spawns a process), quarantined like the
    // rest of `Core.Process`. The natives' own tests cover the security property; the three
    // legs, output cap (DEC-654) included, are gated by `tests/process_output_cap.rs`.
    "examples/process/run.phg",
    "examples/session/counter.phg",
    "examples/web/password-verify.phg",
];

/// The PHP-oracle gate's expected skips: the impure set above PLUS the ladder-quarantined examples
/// (`E-CONCURRENCY-NO-PHP`, `E-TRANSPILE-UNCHECKED`, native-only `E-TRANSPILE-*` modules).
const PHP_ORACLE_EXPECTED_SKIPS: &[&str] = &[
    "examples/benchmark/manual/stopwatch-and-memory.phg",
    "examples/cli/stdin-filter.phg",
    "examples/fs/durable-copy.phg",
    "examples/fs/durable.phg",
    "examples/fs/foreach-line.phg",
    "examples/fs/lines.phg",
    "examples/fs/lock.phg",
    "examples/fs/private-files.phg",
    "examples/fs/real-path.phg",
    "examples/fs/walk.phg",
    "examples/guide/dates.phg",
    "examples/guide/datetimes.phg",
    "examples/guide/file.phg",
    "examples/guide/imports.phg",
    "examples/guide/logging-v2.phg",
    "examples/guide/logging.phg",
    // R2a — see the note in `INTERP_VM_EXPECTED_SKIPS`.
    "examples/guide/offset-date-time.phg",
    // DEC-204/497/498 — see the note in `INTERP_VM_EXPECTED_SKIPS`.
    "examples/guide/on-shutdown.phg",
    "examples/guide/time.phg",
    // DEC-487 — see the note in `INTERP_VM_EXPECTED_SKIPS`.
    "examples/guide/sleep.phg",
    "examples/http-client/fetch.phg",
    "examples/process/args-env.phg",
    "examples/process/main-args.phg",
    // DEC-472 — see the note in `INTERP_VM_EXPECTED_SKIPS`.
    "examples/process/run.phg",
    "examples/session/counter.phg",
    "examples/web/password-verify.phg",
    // Invariant-14 ladder quarantines — disclosed, register-recorded, still interp ≡ VM gated.
    // DEC-653 (a): a built binary that serves; its `Http.serve` is `E-TRANSPILE-SERVE` (spec D7).
    "examples/build/service.phg",
    "examples/guide/concurrency.phg",
    "examples/guide/unchecked.phg",
    "examples/guide/unicode-native.phg",
];

/// Today's counts minus a small margin — the floor pins DISCOVERY, not skip accounting (the exact
/// expected-skip set does that). Lowering it is a deliberate act with a reason in the commit.
const INTERP_VM_RUN_FLOOR: usize = 195;
const PHP_ORACLE_RUN_FLOOR: usize = 190;
/// The project corpus as `collect_projects` discovers it: 25 projects on 2026-12-10, none skipped.
const PROJECTS_RUN_FLOOR: usize = 18;
const FEATURE_GATED: &str = "feature-gated module absent";

fn uses_impure_native(src: &str) -> bool {
    use std::collections::HashSet;
    // Per-MEMBER purity (P0 fix 2026-07-19): the old check used a SUBSTRING match
    // (`src.contains("import Core.Runtime")`), which — since the DEC-191 `#[Entry]` migration made
    // `import Core.Runtime.Entry` universal and `Core.Runtime` is impure — matched EVERY example and
    // quarantined the WHOLE corpus (201 SKIP / 0 RUN — the byte-identity glob was dead). The fix
    // parses each import line and distinguishes a WHOLE-module impure import (`import Core.Time;`)
    // and an impure-MEMBER import from a PURE-member import (`Core.Runtime.Entry`, `Core.Time.Duration`).
    let impure_modules: HashSet<&str> = phorj::native::registry()
        .iter()
        .filter(|n| !n.pure)
        .map(|n| n.module)
        .collect();
    // Impure NATIVE members — a member import `import Mod.name;` is impure iff (Mod, name) is impure.
    let impure_native_members: HashSet<(&str, &str)> = phorj::native::registry()
        .iter()
        .filter(|n| !n.pure)
        .map(|n| (n.module, n.name))
        .collect();
    // Impure PRELUDE members not represented as natives: transitively-impure CLASSES whose methods
    // call impure natives internally, so importing the class alone is impure. Corpus inventory:
    // ONLY `Core.Time.Instant` / `Core.Time.Date` read the clock, and `Core.Time.Zone` (R2a) reads
    // `TZ` and the zone file; `Core.Time.Duration` is PURE and must NOT flag. (Extend this list if a
    // new impure prelude class is member-imported by an example.)
    const IMPURE_PRELUDE_MEMBERS: &[(&str, &str)] = &[
        ("Core.Time", "Instant"),
        ("Core.Time", "Date"),
        ("Core.Time", "Zone"),
    ];
    // The `Core.Native.*` convention (DEC-277): impure natives live under `Core.Native.<X>`, but user
    // programs import the PRELUDE twin (`Core.Database`, not `Core.Native.Database`). ANY import
    // under an impure twin root (whole or member) is impure. Twin names diverge from the native leaf
    // (DEC-278 `Module` suffix; `Core.Mail` is not a namesake), so the map is explicit. Only impure
    // `Core.Native.*` modules contribute a root — e.g. `Core.Native.Uri` is PURE, so `Core.UriModule`
    // imports do NOT flag.
    let twin = |m: &str| -> Option<&'static str> {
        match m {
            "Core.Native.Database" => Some("Core.Database"),
            "Core.Native.Input" => Some("Core.Input"),
            "Core.Native.FileSystem" => Some("Core.FileSystemModule"),
            "Core.Native.Session" => Some("Core.SessionModule"),
            "Core.Native.HttpClient" => Some("Core.HttpClientModule"),
            "Core.Native.Uri" => Some("Core.UriModule"),
            "Core.Native.Debug" => Some("Core.DebugModule"),
            "Core.Native.Mail" => Some("Core.Mail"),
            _ => None,
        }
    };
    let impure_twin_roots: HashSet<&str> = impure_modules.iter().filter_map(|m| twin(m)).collect();

    src.lines().any(|line| {
        let rest = match line.trim().strip_prefix("import ") {
            Some(r) => r,
            None => return false,
        };
        // `import PATH [as ALIAS];` → PATH.
        let path = rest
            .split(" as ")
            .next()
            .unwrap_or(rest)
            .trim()
            .trim_end_matches(';')
            .trim();
        // Whole-module import of a module with impure natives (`import Core.Time;`). A module whose
        // natives are ALL impure is impure on import. A MIXED module is impure only when the program
        // names one of its impure members through the import's qualifier: `Core.Random`'s seeded draws
        // are pure (deterministic in the program text) and its two CSPRNG natives are not, and the
        // whole-module rule had quarantined every seeded-random example since the CSPRNG landed.
        if impure_modules.contains(path) {
            let mixed = phorj::native::registry()
                .iter()
                .any(|n| n.module == path && n.pure);
            if !mixed {
                return true;
            }
            let qualifier = match rest.split(" as ").nth(1) {
                Some(alias) => alias.trim().trim_end_matches(';').trim(),
                None => path.rsplit('.').next().unwrap_or(path),
            };
            let impure_names = impure_native_members
                .iter()
                .chain(IMPURE_PRELUDE_MEMBERS.iter())
                .filter(|(m, _)| *m == path)
                .map(|(_, name)| *name);
            for name in impure_names {
                let needle = format!("{qualifier}.{name}");
                let named = src.match_indices(&needle).any(|(at, _)| {
                    let before = src[..at].chars().next_back();
                    let after = src[at + needle.len()..].chars().next();
                    let ident =
                        |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
                    !ident(before) && !ident(after)
                });
                if named {
                    return true;
                }
            }
            return false;
        }
        // Anything under an impure prelude-twin root (`import Core.Database[.X];`).
        if impure_twin_roots
            .iter()
            .any(|root| path == *root || path.starts_with(&format!("{root}.")))
        {
            return true;
        }
        // Member import `Mod.member` — impure iff the member is an impure native or an impure prelude
        // class. Pure members (`Core.Runtime.Entry`, `Core.Time.Duration`) fall through to `false`.
        if let Some((module, member)) = path.rsplit_once('.') {
            if impure_native_members.contains(&(module, member))
                || IMPURE_PRELUDE_MEMBERS.contains(&(module, member))
            {
                return true;
            }
        }
        false
    })
}

/// A whole-module import of a MIXED module is impure only when the program names an impure member:
/// `Core.Random`'s seeded draws run on every leg, its CSPRNG natives quarantine the file, through
/// the module's own qualifier or an alias, and a longer name sharing the prefix does not count.
#[test]
fn a_mixed_module_import_is_impure_only_through_an_impure_member() {
    let head = "package Main;\nimport Core.Random;\n";
    assert!(!uses_impure_native(&format!(
        "{head}int x = Random.intBetween(1, 6);\n"
    )));
    assert!(uses_impure_native(&format!(
        "{head}int x = Random.secureInt(1, 6);\n"
    )));
    assert!(uses_impure_native(&format!(
        "{head}var b = Core.Random.secureBytes(4);\n"
    )));
    assert!(!uses_impure_native(&format!(
        "{head}int x = Random.secureIntish(1, 6);\n"
    )));
    assert!(uses_impure_native(
        "package Main;\nimport Core.Random as R;\nint x = R.secureInt(1, 6);\n"
    ));
    assert!(!uses_impure_native(
        "package Main;\nimport Core.Random as R;\nint x = R.intBetween(1, 6);\n"
    ));
    // A member import of an impure native stays impure, and a pure member import stays pure.
    assert!(uses_impure_native(
        "package Main;\nimport Core.Random.secureInt;\n"
    ));
    assert!(!uses_impure_native(
        "package Main;\nimport Core.Random.Rng;\n"
    ));
}

/// Recursively collect every single-file `*.phg` under `dir`, **skipping project roots**. A
/// directory containing a `src/` subdirectory is a multi-file app root (DEC-282 — `src/` IS the
/// marker): its files import each other and only run when assembled through `loader::load`, so
/// running them standalone here would fail. `all_example_projects_match_between_backends` gates
/// those instead. The exclusion is structural, so any project added under `examples/` later is
/// auto-excluded with no test edit.
fn collect_phg(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    if dir.join("src").is_dir() {
        return; // an app root — handled by the project-aware harness below
    }
    // M8.5: `examples/interop/` holds foreign-PHP (`declare`) walkthroughs that are PHP-target-only —
    // they cannot run on the Rust backends (`E-FOREIGN-RUNTIME`), so they are not byte-identity-gated
    // here. `tests/interop.rs` validates them via transpile → real PHP golden output instead.
    if dir.file_name().and_then(|n| n.to_str()) == Some("interop") {
        return;
    }
    // DEC-208: `examples/database/` needs `--features database` (Core.Database → bundled SQLite), which the default
    // differential gate does not build — with `database` off, `import Core.Database` is an unknown module. These
    // Core.Database examples are quarantined (impure DB I/O) and validated by `tests/database.rs` on both backends.
    if dir.file_name().and_then(|n| n.to_str()) == Some("database") {
        return;
    }
    // DEC-223: `examples/mail/` needs `--features mail`, and its file-transport example writes an
    // `outbox/` into the sweep's cwd (side effects have no place in the byte-identity glob). Impure
    // mail I/O is quarantined and validated by `tests/mail.rs` on both backends, like `tests/database.rs`.
    if dir.file_name().and_then(|n| n.to_str()) == Some("mail") {
        return;
    }
    for entry in std::fs::read_dir(dir).expect("read_dir examples/") {
        let path = entry.expect("examples dir entry").path();
        if path.is_dir() {
            collect_phg(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("phg") {
            out.push(path);
        }
    }
}

/// Recursively collect every app root (a directory holding a `src/` subdirectory — the DEC-282
/// manifest-less marker) under `dir`.
fn collect_projects(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    // M8.5: `examples/interop/` holds foreign-PHP (`declare`) walkthroughs — including `.d.phg`
    // declaration-file projects — that are PHP-target-only (`E-FOREIGN-RUNTIME`), so they cannot be
    // byte-identity-gated here. `tests/interop.rs` validates them via transpile → real PHP golden.
    if dir.file_name().and_then(|n| n.to_str()) == Some("interop") {
        return;
    }
    if dir.join("src").is_dir() {
        out.push(dir.to_path_buf());
        return; // projects don't nest in the example set — don't descend further
    }
    for entry in std::fs::read_dir(dir).expect("read_dir examples/") {
        let path = entry.expect("examples dir entry").path();
        if path.is_dir() {
            collect_projects(&path, out);
        }
    }
}

/// The `package Main` entry of a project: the (single) file named `main.phg` under the project root.
/// Examples follow the convention `src/main.phg`, but this walks so a project may place it anywhere.
fn find_main_phg(project_dir: &std::path::Path) -> std::path::PathBuf {
    fn walk(dir: &std::path::Path) -> Option<std::path::PathBuf> {
        let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for p in &entries {
            if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some("main.phg") {
                return Some(p.clone());
            }
        }
        for p in &entries {
            if p.is_dir() {
                if let Some(found) = walk(p) {
                    return Some(found);
                }
            }
        }
        None
    }
    walk(project_dir)
        .unwrap_or_else(|| panic!("project {} has no main.phg entry", project_dir.display()))
}

/// Every runnable example under `examples/` must produce byte-identical stdout on both backends.
/// Globbing (not an explicit list) means a newly-added example is gated with no test edit — the
/// "add examples as we go" contract (the examples-coverage design, folded into `docs/specs/UNIFIED-SPEC.md`; original deleted).
#[test]
fn all_examples_match_between_backends() {
    let mut files = Vec::new();
    collect_phg(std::path::Path::new("examples"), &mut files);
    files.sort();
    assert!(
        files.len() >= 3,
        "expected at least the seed examples, found {}",
        files.len()
    );
    let mut tally = CorpusTally::new("interp≡vm");
    for path in &files {
        let src = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        // Quarantined (ambient-environment) examples are tested in tests/process.rs, not here.
        if uses_impure_native(&src) {
            tally.skip("impure/quarantined", path);
            continue;
        }
        // Feature-gated examples (e.g. examples/mail/ without `--features mail`): the module's
        // natives are absent in THIS build, so running would fail E-EXTENSION-DISABLED — skip
        // loudly; the feature's own gate (`cargo test --features mail --test mail`) covers them.
        if uses_unavailable_gated_module(&src) {
            tally.skip(FEATURE_GATED, path);
            continue;
        }
        eprintln!("differential: {}", path.display()); // names the file if agree() panics
                                                       // Every example must *run* (produce identical Ok output) — not merely agree. `agree` alone
                                                       // is vacuously green when both backends fail identically (e.g. a broken import), which would
                                                       // hide a malformed example; assert success explicitly so a regression surfaces loudly.
        assert!(
            cmd_treewalk(&src).is_ok(),
            "example {} must run successfully, got {:?}",
            path.display(),
            cmd_treewalk(&src)
        );
        agree(&src);
        tally.ran(path);
    }
    tally.finish(INTERP_VM_RUN_FLOOR, INTERP_VM_EXPECTED_SKIPS, FEATURE_GATED);
}

/// M5 S2d — every multi-file **project** under `examples/` must also run byte-identically on both
/// backends. Unlike the single-file glob above, a project is assembled through `loader::load` (which
/// walks up to its `phorj.toml`, parses every file under the source root, validates folder=path, and
/// resolves cross-package qualified calls into one flat program). Because the loader produces concrete
/// bare names before any backend runs, run==vm is structural — but a malformed example (an import
/// that resolves to nothing, a folder=path violation) would surface as a *shared* failure, which the
/// explicit `Ok` assertion catches. Discovery is glob-based, so a project added later is auto-gated.
#[test]
fn all_example_projects_match_between_backends() {
    let mut projects = Vec::new();
    collect_projects(std::path::Path::new("examples"), &mut projects);
    projects.sort();
    assert!(
        !projects.is_empty(),
        "expected at least one example project (examples/project/*), found none"
    );
    let mut tally = CorpusTally::new("projects");
    for project in &projects {
        let entry = find_main_phg(project);
        eprintln!("project: {} (entry {})", project.display(), entry.display());
        let unit = loader::load(&entry)
            .unwrap_or_else(|e| panic!("project {} must load: {e}", project.display()));
        let run = cli::treewalk_program(&unit);
        let vm = cli::run_program(&unit);
        assert!(
            run.is_ok(),
            "project {} must run on the interpreter, got {run:?}",
            project.display()
        );
        assert_eq!(
            run,
            vm,
            "backend mismatch for project {}:\n  run={run:?}\n  vm={vm:?}",
            project.display()
        );
        tally.ran(project);
    }
    tally.finish(PROJECTS_RUN_FLOOR, &[], FEATURE_GATED);
}

/// The namespaced stdlib's first native: `Output.printLine` must lower + run byte-identically on both
/// backends after `import Core.Output;` (M3 Wave 1, the migrated former global `println`).
#[test]
fn namespaced_console_println_matches_between_backends() {
    agree(
        r#"import Core.Output;
             #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("hello"); Output.printLine("{2 + 2}"); }"#,
    );
}

/// M2 Wave 4: class-aware operand types. Each program type-checks and runs on the interpreter, but
/// the *coarse* pre-Wave-4 compiler rejected it at compile time — its `num_ty` could not see
/// through a field read on an arbitrary instance, a method-call result, a nested `a.b.c`, a
/// class-typed enum payload, or a free function returning an instance. The class-aware `ctype`
/// resolver closes all five. Verified red (interpreter `Ok`, VM `compile error: cannot infer
/// numeric type`) before the fix; both backends agree after it (measured 2026-06-16).
const WAVE4_PROGRAMS: &[&str] = &[
    // (A) field of an arbitrary instance local, used as an arithmetic operand
    r#"import Core.Output;
class Point { constructor(public int x, public int y) {} }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Point p = new Point(7, 4); Output.printLine("{p.x + 1}"); }"#,
    // (B) method-call result used arithmetically
    r#"import Core.Output;
class C { constructor(public int x) {} function get() -> int { return this.x; } }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { C c = new C(5); Output.printLine("{c.get() + 1}"); }"#,
    // (C) nested field read `a.inner.x` — a class-typed field's field
    r#"import Core.Output;
class Inner { constructor(public int x) {} }
       class Outer { constructor(public Inner inner) {} }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Outer a = new Outer(new Inner(10)); Output.printLine("{a.inner.x + 1}"); }"#,
    // (D) a class-typed enum payload, bound in `match` and read arithmetically
    r#"import Core.Output;
class Point { constructor(public int x) {} }
       enum Opt { Some(Point p), Zero(int z), }
       function f(Opt o) -> int { return match o { Some(p) => p.x + 1, Zero(z) => z, }; }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{f(new Some(new Point(41)))}"); Output.printLine("{f(new Zero(0))}"); }"#,
    // (E) a free function returning an instance, then a field of the result, used arithmetically
    r#"import Core.Output;
class Point { constructor(public int x) {} }
       function mk() -> Point { return new Point(3); }
       #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{mk().x + 1}"); }"#,
];

#[test]
fn wave4_programs_match_between_backends() {
    for src in WAVE4_PROGRAMS {
        agree(src);
    }
}

/// Error-parity corpus (M2 P3.5 Wave 0): programs that must *fail identically* on both backends.
/// `i64::MIN` is reached via `-9223372036854775807 - 1` because the bare literal `9223372036854775808`
/// overflows `i64` at lex time. Negating it (`-x`) is the `Op::Neg` overflow that previously panicked
/// the VM while the interpreter reported a clean error. Deep-recursion (`StackOverflow`) and
/// unsupported-construct cases join this corpus alongside their guards in Wave 0 Task 0.3.
const ERR_PROGRAMS: &[&str] = &[
    // integer overflow: negating i64::MIN
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { int x = -9223372036854775807 - 1; Output.printLine("{-x}"); }"#,
    // integer overflow: i64::MAX + 1
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{9223372036854775807 + 1}"); }"#,
    // division by zero
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { int z = 0; Output.printLine("{1 / z}"); }"#,
    // modulo by zero
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { int z = 0; Output.printLine("{1 % z}"); }"#,
    // float division by zero — faults like int /0 (no IEEE inf), byte-identical interp/VM
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { float z = 0.0; Output.printLine("{1.0 / z}"); }"#,
    // float modulo by zero — faults like int %0 (PHP fmod would give NAN; we throw)
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { float z = 0.0; Output.printLine("{1.0 % z}"); }"#,
    // decimal bare `/` non-terminating quotient — exact-or-fault faults on both backends
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { decimal z = 3d; Output.printLine("{1d / z}"); }"#,
    // decimal bare `/` by zero — faults on both backends
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { decimal z = 0d; Output.printLine("{1d / z}"); }"#,
    // decimal `%` by zero — faults on both backends
    r#"import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void { decimal z = 0d; Output.printLine("{1d % z}"); }"#,
    // unbounded recursion: trips the shared `MAX_CALL_DEPTH` guard on both backends.
    // Before Task 0.3 the interpreter recursed on the native stack and SIGABRTed (exit 134)
    // while the VM cleanly reported "stack overflow" — a parity divergence in the fault path.
    r#"import Core.Output;
function rec(int n) -> int { return rec(n) + 1; } #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{rec(0)}"); }"#,
];

#[test]
fn error_parity_between_backends() {
    for src in ERR_PROGRAMS {
        agree_err(src);
    }
}

/// DEC-255 (fault-parity, Tier-1): every runtime fault class closed with a throwing PHP helper must
/// ALSO fault on the transpiled PHP leg (non-zero exit). Before the helpers PHP silently succeeded
/// (index → null+Warning; int arithmetic / int-returning natives → float promotion), exiting 0 where
/// phorj faults — a byte-identity break in the fault direction (Invariant 1). `agree_err_php` drives
/// all three legs; a regression in any helper turns one of these red.
#[test]
fn dec255_runtime_faults_also_fault_on_php() {
    // slice A — list index out of range → `__phorj_index` throws (was: null + Warning, exit 0).
    agree_err_php(
        r#"import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { var xs = [1, 2, 3]; Output.printLine("{xs[5]}"); }"#,
    );
    // slice B-operators — int `+`/`*`/unary-neg overflow → `__phorj_checked_add/mul/neg` throw.
    agree_err_php(
        r#"import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{9223372036854775807 + 1}"); }"#,
    );
    agree_err_php(
        r#"import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{9223372036854775807 * 2}"); }"#,
    );
    agree_err_php(
        r#"import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { var min = -9223372036854775807 - 1; Output.printLine("{-min}"); }"#,
    );
    // slice B-natives — int-returning natives whose PHP builtin promotes on overflow → `__phorj_checked_int`.
    agree_err_php(
        r#"import Core.Output; import Core.Math; #[Entry(kind: EntryKind.Cli)] function main() -> void { var min = -9223372036854775807 - 1; Output.printLine("{Math.abs(min)}"); }"#,
    );
    agree_err_php(
        r#"import Core.Output; import Core.Math; #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{Math.integerPower(10, 100)}"); }"#,
    );
    agree_err_php(
        r#"import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{List.sum([9223372036854775807, 1])}"); }"#,
    );
    // slice B-natives — gcd/lcm overflow → `is_float` guards inside `__phorj_gcd`/`__phorj_lcm`.
    agree_err_php(
        r#"import Core.Output; import Core.Math; #[Entry(kind: EntryKind.Cli)] function main() -> void { var min = -9223372036854775807 - 1; Output.printLine("{Math.gcd(min, 0)}"); }"#,
    );
    agree_err_php(
        r#"import Core.Output; import Core.Math; #[Entry(kind: EntryKind.Cli)] function main() -> void { var min = -9223372036854775807 - 1; Output.printLine("{Math.lcm(min, 1)}"); }"#,
    );
}

/// DEC-331 slice 2 — the rich Request's fail-loud surfaces fault identically on all three legs:
/// CR/LF injected into a wither (the rebuild-then-reparse path must never smuggle a header), and
/// the rebuild-no-longer-parses panic. Oversize/malformed wire input is the NULL path (eager
/// parse → null, covered by `conformance/web/rich-request-bags.phg` + the example), never a fault.
#[test]
fn rich_request_wither_guards_fault_identically() {
    // LF in a header VALUE → the CR/LF guard panics before any rebuild.
    agree_err_php(
        r#"import Core.Output; import Core.Bytes; import Core.Http.Request; #[Entry(kind: EntryKind.Cli)] function main() -> void { string lf = Bytes.toString(b"\x0a") ?? ""; Request r = Request.fake("GET", "/x").withHeader("x-evil", "a{lf}injected: 1"); Output.printLine(r.method); }"#,
    );
    // CR in a header NAME → same guard.
    agree_err_php(
        r#"import Core.Output; import Core.Bytes; import Core.Http.Request; #[Entry(kind: EntryKind.Cli)] function main() -> void { string cr = Bytes.toString(b"\x0d") ?? ""; Request r = Request.fake("GET", "/x").withHeader("bad{cr}name", "v"); Output.printLine(r.method); }"#,
    );
    // CRLF in the fake TARGET → the request-line guard faults (6C: the rebuild path must not be an
    // injection primitive even via `fake`'s target).
    agree_err_php(
        r#"import Core.Output; import Core.Bytes; import Core.Http.Request; #[Entry(kind: EntryKind.Cli)] function main() -> void { string crlf = Bytes.toString(b"\x0d\x0a") ?? ""; Request r = Request.fake("GET", "/x{crlf}Evil: 1"); Output.printLine(r.method); }"#,
    );
}

/// DEC-331 slice 2 (6C hardening) — multipart parsing agrees on all three legs for the byte-level
/// edges the panel flagged: a well-formed ASCII body parses identically (exercises the PHP twin
/// `__phorj_http_parse_multipart` — previously untested on the PHP leg), and a part-head with a
/// non-UTF-8 byte is rejected identically (was a Rust-only reject → F1).
#[test]
fn rich_request_multipart_agrees_on_all_legs() {
    // Well-formed multipart (field + file): the field value + file name/size/type print the same
    // on interp, VM, and transpiled PHP — the first PHP-leg exercise of the multipart twin.
    let well_formed = concat!(
        "import Core.Output; import Core.Bytes; import Core.Http.Request; ",
        "#[Entry(kind: EntryKind.Cli)] function main() -> void { ",
        "string crlf = Bytes.toString(b\"\\x0d\\x0a\") ?? \"\"; ",
        "string mp = \"--Z{crlf}Content-Disposition: form-data; name=\\\"who\\\"{crlf}{crlf}ada{crlf}",
        "--Z{crlf}Content-Disposition: form-data; name=\\\"f\\\"; filename=\\\"a.bin\\\"{crlf}",
        "Content-Type: text/plain{crlf}{crlf}DATA{crlf}--Z--\"; ",
        "Request r = Request.fake(\"POST\", \"/u\").withHeader(\"content-type\", \"multipart/form-data; boundary=Z\").withBody(Bytes.fromString(mp)); ",
        "string up = \"-\"; ",
        "if (var f = r.files.get(\"f\")) { Output.printLine(\"who={r.form.get(\\\"who\\\") ?? \\\"-\\\"} f={f.name}/{f.size}/{f.contentType}\"); } ",
        "else { Output.printLine(\"no file\"); } }",
    );
    agree_out_php(
        well_formed,
        "who=ada f=a.bin/4/text/plain\n",
        "multipart-well-formed",
    );
    // A non-UTF-8 byte (0xFF) in the part head → rejected on ALL legs (F1): parse → null.
    let non_utf8 = concat!(
        "import Core.Output; import Core.Bytes; import Core.Http.Request; ",
        "#[Entry(kind: EntryKind.Cli)] function main() -> void { ",
        "string crlf = Bytes.toString(b\"\\x0d\\x0a\") ?? \"\"; ",
        "bytes head = Bytes.fromString(\"POST /u HTTP/1.1{crlf}content-type: multipart/form-data; boundary=Z{crlf}{crlf}--Z{crlf}Content-Disposition: form-data; name=\\\"f\\\"; filename=\"); ",
        "bytes body = Bytes.concat(head, Bytes.concat(b\"\\x22\\xff\\x22\", Bytes.fromString(\"{crlf}{crlf}x{crlf}--Z--\"))); ",
        "string label = \"parsed\"; ",
        "if (var r = Request.parse(body)) { Output.printLine(\"nonutf8=parsed\"); } else { Output.printLine(\"nonutf8=null\"); } }",
    );
    agree_out_php(non_utf8, "nonutf8=null\n", "multipart-nonutf8");
    // The SPILL round-trip on the PHP leg (6C round-2): a body above SPILL_THRESHOLD (262144)
    // takes the temp-file branch on BOTH legs; reading it back through `body.text()`
    // and printing its length is deterministic (the temp PATH never surfaces, Inv 10; the handle is
    // a sequential index). This is the first PHP-leg exercise of `__phorj_http_stash_body`/`read`.
    let spill = concat!(
        "import Core.Output; import Core.Bytes; import Core.Http.Request; ",
        "#[Entry(kind: EntryKind.Cli)] function main() -> void { ",
        "string big = String.repeat(\"ab\", 200000); ", // 400000 B > 262144 → spills
        "Request r = Request.fake(\"POST\", \"/u\").withBody(Bytes.fromString(big)); ",
        "Output.printLine(\"spilled-len={String.length(r.body.text())}\"); }",
    );
    agree_out_php(spill, "spilled-len=400000\n", "multipart-spill-roundtrip");
}

/// Pathological nesting must fault *identically* on both backends (M2 P3.5 Wave 0, Task 0.4).
/// The recursive-descent parser caps nesting depth, so deeply-nested parens / unary chains return
/// a clean parse `Diagnostic` instead of a native stack overflow (SIGABRT). Both backends share the same
/// parser, so the rendered fault is byte-identical. 5000 levels is well past the 512 limit. Built
/// programmatically rather than as a string literal to keep the corpus readable.
#[test]
fn deep_nesting_is_refused() {
    let parens = format!(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void {{ int x = {}1{}; Output.printLine(\"{{x}}\"); }}",
        "(".repeat(5000),
        ")".repeat(5000),
    );
    refused(&parens, "nests too deeply");
    let unary = format!(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void {{ bool b = {}true; Output.printLine(\"{{b}}\"); }}",
        "!".repeat(5000),
    );
    refused(&unary, "nests too deeply");
    // A long left-associative chain is built *iteratively*, so it escapes the parser's nesting
    // limit but produces a deeply left-leaning AST. The checker's depth guard (the gate both
    // backends share) must fault it identically rather than letting a walker overflow its stack.
    let chain = format!(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void {{ int x = 1{}; Output.printLine(\"{{x}}\"); }}",
        "+1".repeat(20_000),
    );
    refused(&chain, "nests too deeply");
}

#[test]
fn s2_null_and_optional_bind_and_run_on_both_backends() {
    // Task 1 foundation: `null` is a real runtime value and a non-null `T` widens to `T?`.
    // (Observing the null *value* needs the unwrap operators from later S2 tasks.) The exact-output
    // assertion is deliberate: `agree` alone passes vacuously if both backends share a rejection.
    let src = "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? x = null; int? y = 5; Output.printLine(\"optionals ok\"); }";
    assert_eq!(
        cmd_treewalk(&with_pkg(src)).as_deref(),
        Ok("optionals ok\n")
    );
    agree(src); // interp ≡ VM
}

#[test]
fn s2_coalesce_is_byte_identical() {
    // `??`: a null lhs falls through to the default; a present value is kept.
    let src = "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? x = null; Output.printLine(\"{x ?? 7}\"); int? y = 9; Output.printLine(\"{y ?? 0}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(src)).as_deref(), Ok("7\n9\n"));
    agree(src);
    // Short-circuit: the default (a printing call) must not run when the lhs is non-null.
    let sc = "import Core.Output; function side() -> int { Output.printLine(\"SIDE\"); return 0; } #[Entry(kind: EntryKind.Cli)] function main() -> void { int? y = 9; Output.printLine(\"{y ?? side()}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(sc)).as_deref(), Ok("9\n"));
    agree(sc);
}

#[test]
fn s2_safe_access_is_byte_identical() {
    // `?.` short-circuits to null on a null receiver (→ the `?? -1` default) and reads through when
    // the receiver is present. Field read and method call both go through `?.`.
    // `v` is `public` so the `?.v` field-read case below is a legal external access (Wave 1.1
    // visibility enforcement); the method cases read `v` internally regardless.
    let cls = "class Box { constructor(public int v) {} function vOf() -> int { return this.v; } function plus(int n) -> int { return this.v + n; } }";
    let field = cls.to_string()
        + "import Core.Output;  #[Entry(kind: EntryKind.Cli)] function main() -> void { Box? a = null; Output.printLine(\"{(a?.v) ?? -1}\"); Box? b = new Box(7); Output.printLine(\"{(b?.v) ?? -1}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(&field)).as_deref(), Ok("-1\n7\n"));
    agree(&field);
    let method = cls.to_string()
        + "import Core.Output;  #[Entry(kind: EntryKind.Cli)] function main() -> void { Box? a = null; Output.printLine(\"{(a?.vOf()) ?? -1}\"); Box? b = new Box(9); Output.printLine(\"{(b?.vOf()) ?? -1}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(&method)).as_deref(), Ok("-1\n9\n"));
    agree(&method);
    // short-circuit: a safe call on a null receiver must NOT evaluate its arguments (no "SIDE").
    let sc = cls.to_string()
        + "import Core.Output;  function side() -> int { Output.printLine(\"SIDE\"); return 0; } #[Entry(kind: EntryKind.Cli)] function main() -> void { Box? a = null; Output.printLine(\"{(a?.plus(side())) ?? -1}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(&sc)).as_deref(), Ok("-1\n"));
    agree(&sc);
}

#[test]
fn s2_if_let_is_byte_identical() {
    // `if (var x = opt)`: the then-branch runs (with `x` bound to the non-null inner) only when the
    // optional is present; otherwise the else-branch runs.
    let present =
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? o = 5; if (var x = o) { Output.printLine(\"got {x}\"); } else { Output.printLine(\"none\"); } }";
    assert_eq!(cmd_treewalk(&with_pkg(present)).as_deref(), Ok("got 5\n"));
    agree(present);
    let absent =
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? o = null; if (var x = o) { Output.printLine(\"got {x}\"); } else { Output.printLine(\"none\"); } }";
    assert_eq!(cmd_treewalk(&with_pkg(absent)).as_deref(), Ok("none\n"));
    agree(absent);
    // The smart-cast inner is a real arithmetic operand: `x + 1` must specialize identically on both
    // backends (guards the interp↔VM operand-type gap — see the cty-tracks-operand-types invariant).
    let arith =
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? o = 41; if (var x = o) { Output.printLine(\"{x + 1}\"); } else { Output.printLine(\"none\"); } }";
    assert_eq!(cmd_treewalk(&with_pkg(arith)).as_deref(), Ok("42\n"));
    agree(arith);
}

#[test]
fn s2_force_unwrap_is_byte_identical() {
    // `opt!` on a present optional yields the inner value, identically on both backends.
    let present =
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? o = 5; Output.printLine(\"{o!}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(present)).as_deref(), Ok("5\n"));
    agree(present);
    // The unwrapped value is a real arithmetic operand: `o! + 1` must specialize identically
    // (guards the interp↔VM operand-type gap — see the cty-tracks-operand-types invariant).
    let arith =
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? o = 41; Output.printLine(\"{o! + 1}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(arith)).as_deref(), Ok("42\n"));
    agree(arith);
}

#[test]
fn s2_force_unwrap_null_faults_identically() {
    // `opt!` on null is a clean fault with the SAME FaultKind on both backends (no crash, no UB).
    let src =
        "#[Entry(kind: EntryKind.Cli)] function main() -> void { int? o = null; int x = o!; }";
    agree_err(src); // FaultKind::ForceUnwrap on both
}

#[test]
fn s2_multiple_null_ops_in_one_expr_are_byte_identical() {
    // Regression: two `??`/`?.`/`!` in one expression. Each stashes its receiver in a scratch slot;
    // that slot is the receiver's frame position (`height-1`), so live transients from an earlier
    // segment must not shift it. The interpreter is the oracle; the VM must match (not fault).
    let two_coalesce =
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? a = 5; int? b = null; Output.printLine(\"{a ?? -1} {b ?? -1}\"); }";
    assert_eq!(
        cmd_treewalk(&with_pkg(two_coalesce)).as_deref(),
        Ok("5 -1\n")
    );
    agree(two_coalesce);

    let two_force = "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int? a = 1; int? b = 2; Output.printLine(\"{a!} {b!}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(two_force)).as_deref(), Ok("1 2\n"));
    agree(two_force);

    let cls =
        "class Box { constructor(private int v) {} function get() -> int { return this.v; } }";
    let two_safe = cls.to_string()
        + "import Core.Output;  #[Entry(kind: EntryKind.Cli)] function main() -> void { Box? a = new Box(7); Box? b = null; Output.printLine(\"{(a?.get()) ?? -1} {(b?.get()) ?? -1}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(&two_safe)).as_deref(), Ok("7 -1\n"));
    agree(&two_safe);

    // Mixed + nested: a coalesce whose default is itself a safe-access-coalesce, beside a force.
    let mixed = cls.to_string()
        + "import Core.Output;  #[Entry(kind: EntryKind.Cli)] function main() -> void { Box? a = null; int? b = 9; Output.printLine(\"{(a?.get()) ?? (b ?? 0)} {b!}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(&mixed)).as_deref(), Ok("9 9\n"));
    agree(&mixed);
}

#[test]
fn s2_match_over_optional_is_byte_identical() {
    // `match opt { null => …, v => … }`: the null arm fires on null, the binding arm narrows `v` to
    // the non-null inner `int` (used here as an arithmetic operand — guards the operand-type gap).
    let src = "import Core.Output; function f(int? o) -> int { return match o { null => -1, v => v + 1 }; } \
               #[Entry(kind: EntryKind.Cli)] function main() -> void { int? a = null; int? b = 7; Output.printLine(\"{f(a)}\"); Output.printLine(\"{f(b)}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(src)).as_deref(), Ok("-1\n8\n"));
    agree(src);
}

// ── M3 S3: lambdas ─────────────────────────────────────────────────────────────────────────────

#[test]
fn lambdas_agree() {
    // Basic lambda var call
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { var d = function(int x) => x*2; Output.printLine(\"{d(5)}\"); }");
    // Lambda capturing TWO enclosing vars (slot-ordering trigger — invariant #8)
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { var a=10; var b=100; var f=function(int x)=>x+a+b; Output.printLine(\"{f(1)}\"); }");
    // Higher-order user function (lambda passed as argument)
    agree("import Core.Output; function twice(int x,(int)->int f)->int{return f(f(x));} #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{twice(3, function(int n)=>n+1)}\"); }");
    // Lambda call inside string interpolation (height-sensitive — F13)
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var inc=function(int x)=>x+1; Output.printLine(\"{inc(1)} {inc(2)}\"); }");
    // Lambda call inside a match arm (height-sensitive — F13)
    agree("import Core.Output; enum E{A(),B()} function pick(E e,(int)->int f)->int{ return match e { A()=>f(1), B()=>f(2) }; } #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{pick(new A(), function(int x)=>x*10)}\"); }");
    // Zero-param lambda
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var greet=function()=>42; Output.printLine(\"{greet()}\"); }");
}

#[test]
fn lambda_call_errors_agree() {
    // Arity mismatch: lambda expects 1 arg, called with 2
    refused("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var f=function(int x)=>x; Output.printLine(\"{f(1,2)}\"); }", "argument");
}

#[test]
fn statement_body_lambda_agrees() {
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var base=100; var f = function(int x) -> int { var y = x*2; return y + base; }; Output.printLine(\"{f(3)}\"); }");
    // 106
}

#[test]
fn statement_body_lambda_needs_return_type() {
    let errs = check_errs(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; #[Entry(kind: EntryKind.Cli)] function main()-> void { var f = function(int x) { return x; }; }",
    );
    assert!(
        errs.iter().any(|e| e.message.contains("explicit `-> T`")),
        "{errs:?}"
    );
}

#[test]
fn transpiles_statement_lambda_with_use_clause() {
    let php = transpile_ok("package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var base=100; var f = function(int x) -> int { return x + base; }; Output.printLine(\"{f(3)}\"); }");
    // DEC-255: `x` (int param) + `base` (int local) → `__phorj_checked_add` (overflow faults).
    assert!(
        php.contains("function($x) use ($base)")
            && php.contains("return __phorj_checked_add($x, $base)"),
        "{php}"
    );
}

#[test]
fn pipe_agrees() {
    // `5 |> dbl |> inc` == inc(dbl(5)) == 11 (left-associative)
    agree("import Core.Output; function dbl(int x)->int{return x*2;} function inc(int x)->int{return x+1;} #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{5 |> dbl |> inc}\"); }");
    // inline lambda on the right: `3 |> function(int v) => v + 10` == 13
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var add=function(int a,int b)->int{return a+b;}; Output.printLine(\"{3 |> function(int v) => v + 10}\"); }");
    // precedence: `1 + 2 |> dbl` == dbl(1+2) == 6
    agree("import Core.Output; function dbl(int x)->int{return x*2;} #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{1 + 2 |> dbl}\"); }");
}

#[test]
fn mutation_reassign_agrees() {
    // M-mut.1: mutable locals + reassignment, byte-identical on both backends.
    // Plain reassignment.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int x = 1; x = 2; Output.printLine(\"{x}\"); }");
    // Reassign from the variable's own value.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int x = 1; x = x + 5; Output.printLine(\"{x}\"); }");
    // `mutable var` (inferred type) reassignment.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable var x = 10; x = x * 3; Output.printLine(\"{x}\"); }");
    // Two-binding SCALAR case (F13): a scalar copies, so reassigning `b` must not change `a`.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { int a = 10; mutable int b = a; b = 99; Output.printLine(\"{a} {b}\"); }");
    // Reassignment inside a loop body (accumulator).
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int sum = 0; for (int n in 1..=3) { sum = sum + n; } Output.printLine(\"{sum}\"); }");
}

/// DEC-643 (COMPOUND-ASSIGN-EVALUATES-PLACE-TWICE): `place op= value`, `place++` and `place--` evaluate every
/// sub-expression of the place once, as written, on every leg: an index call, a call as the place's root, `??=`,
/// and a C-style `for` step. Each call below bumps a counter.
/// HTML-OVERLOAD-NEVER-SELECTED: an overload taking `Html` or `Attr` is selected on every leg, by a
/// free call, a pipe, an instance call, a virtual call reaching a subclass's override and a static
/// call. (Constructors are not overloadable, named arguments on an overload set are
/// `E-NAMED-ARG-UNSUPPORTED`, UFCS does not reach an `Html` receiver; a `parent.m(…)` call into a set
/// is `a_parent_call_into_an_overload_set_selects_the_parents_member`.) At run time an `Html` is a string, and `E-OVERLOAD-ERASE`
/// refuses every set where a sibling could hold a raw string, so the dispatchers test it as a string.
#[test]
fn an_html_overload_is_selected_by_every_call_form() {
    agree_out_php(
        r#"import Core.Output;
import Core.Html;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function page(Html h): string { return "html:" + Html.render(h); }
function page(int n): string { return "int:{n}"; }
function f((int, string) t): string { return "tuple"; }
function f(Html? h): string { return "html-or-null"; }
function a(Attr x): string { return "attr:" + Html.render(Html.voidElement("img", [x])); }
function a(bool b): string { return "bool"; }
open class V {
    open function show(Html h): string { return "v-html"; }
    open function show(int n): string { return "v-int"; }
    static function st(Html h): string { return "s-html"; }
    static function st(int n): string { return "s-int"; }
}
class W extends V {
    function show(int n): string { return "w-int"; }
    function show(Html h): string { return "w-html"; }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Html x = html"<b>x</b>";
    V v = new W();
    Output.printLine(page(7));
    Output.printLine(page(x));
    Output.printLine(x |> page(%));
    Output.printLine(f((1, "t")));
    Output.printLine(f(null));
    Output.printLine(f(x));
    Output.printLine(v.show(x));
    Output.printLine(v.show(1));
    Output.printLine(new V().show(x));
    Output.printLine(V.st(x));
    Output.printLine(V.st(2));
    Output.printLine(a(Html.attribute("id", "k")));
    Output.printLine(a(true));
}"#,
        "int:7\nhtml:<b>x</b>\nhtml:<b>x</b>\ntuple\nhtml-or-null\nhtml-or-null\nw-html\nw-int\nv-html\ns-html\ns-int\nattr:<img id=\"k\"/>\nbool\n",
        "html_overload_every_form",
    );
}

/// OVERLOAD-MEMBER-ORDER: a subclass may redeclare its parent's overload set in another order, and a
/// union parameter with its members in another order. PHP named each member `__ovl_<i>` by position
/// and refused `W` (`W::show__ovl_0(int)` against `V::show__ovl_0(string)`); members are now named
/// by their parameter types.
#[test]
fn a_subclass_redeclares_an_overload_set_in_any_order() {
    agree_out_php(
        r#"import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
open class V {
    open function show(string s): string { return "v-str"; }
    open function show(int n): string { return "v-int"; }
    open function u(int | string x): string { return "v-u"; }
    open function u(bool b): string { return "v-b"; }
}
class W extends V {
    function u(bool b): string { return "w-b"; }
    function show(int n): string { return "w-int"; }
    function u(string | int x): string { return "w-u"; }
    function show(string s): string { return "w-str"; }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    V v = new W();
    Output.printLine(v.show("a"));
    Output.printLine(v.show(1));
    Output.printLine(v.u(3));
    Output.printLine(v.u(true));
}"#,
        "w-str\nw-int\nw-u\nw-b\n",
        "overload_member_order",
    );
}

/// PARENT-OVERLOAD-CALL: `parent.m(…)` into an overload set selects among the parent's own members by
/// the arguments, on every leg. The VM ran one fixed member of the set (`w+v-int` for a string) and
/// PHP recursed: `V`'s dispatcher called `$this->show__ovl_…`, which `W` overrides.
#[test]
fn a_parent_call_into_an_overload_set_selects_the_parents_member() {
    agree_out_php(
        r#"import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
open class V {
    open function show(string s): string { return "v-str"; }
    open function show(int n): string { return "v-int"; }
}
open class W extends V {
    open function show(string s): string { return "w+" + parent.show(s); }
    open function show(int n): string { return "w+" + parent(V).show(n); }
}
class X extends W { }
class Z extends W {
    function show(string s): string { return "z+" + parent(V).show(s); }
    function show(int n): string { return "z-int"; }
}
open class V2 extends V { }
class Y extends V2 {
    function show(string s): string { return "y+" + parent.show(s); }
    function show(int n): string { return "y+" + parent.show(n); }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(new Z().show("d"));
    Output.printLine(new Y().show("c"));
    Output.printLine(new Y().show(3));
    Output.printLine(new W().show("a"));
    Output.printLine(new W().show(1));
    V v = new X();
    Output.printLine(v.show("b"));
    Output.printLine(v.show(2));
}"#,
        "z+v-str\ny+v-str\ny+v-int\nw+v-str\nw+v-int\nw+v-str\nw+v-int\n",
        "parent_overload_call",
    );
}

/// PARENT-OVERLOAD-CALL under multiple inheritance: `parent(B).m(x)` reaches the second parent's set,
/// which PHP emulates with a trait alias (`TB::m as __super_B_m`). The trait's dispatcher must call
/// `B`'s own members, so each member's PHP name carries its declaring class. An abstract set keeps
/// working through the subclass's dispatcher.
#[test]
fn a_named_parent_call_reaches_a_second_parents_overload_set() {
    agree_out_php(
        r#"import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
open class A { open function m(string s): string { return "a-str"; } open function m(int n): string { return "a-int"; } }
open class B { open function m(string s): string { return "b-str"; } open function m(int n): string { return "b-int"; } }
class C extends A, B {
    function m(string s): string { return "c+" + parent(B).m(s) + "/" + parent(A).m(s); }
    function m(int n): string { return "c+" + parent(B).m(n) + "/" + parent(A).m(n); }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void { C c = new C(); Output.printLine(c.m("x")); Output.printLine(c.m(1)); }"#,
        "c+b-str/a-str\nc+b-int/a-int\n",
        "parent_overload_call_multi",
    );
    agree_out_php(
        r#"import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
abstract class S {
    abstract function m(string s): string;
    abstract function m(int n): string;
    function both(): string { return this.m("a") + "/" + this.m(1); }
}
class T extends S {
    function m(string s): string { return "t-str"; }
    function m(int n): string { return "t-int"; }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    S s = new T();
    Output.printLine(s.both());
    Output.printLine(s.m("x"));
}"#,
        "t-str/t-int\nt-str\n",
        "abstract_overload_set",
    );
}

/// A parent call that two of the parent's overloads fit with neither more specific is refused
/// (DEC-824; it faulted at run time, and before that the VM ran `f(Dog, Animal)`).
#[test]
fn an_ambiguous_parent_call_into_an_overload_set_is_refused() {
    let src = r#"import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
open class Animal { }
class Dog extends Animal { }
open class V {
    open function f(Animal a, Dog d): string { return "ad"; }
    open function f(Dog d, Animal a): string { return "da"; }
}
class W extends V {
    function f(Animal a, Dog d): string { return parent.f(new Dog(), new Dog()); }
    function f(Dog d, Animal a): string { return "w"; }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void { Animal a = new Animal(); Output.printLine(new W().f(a, new Dog())); }"#;
    let err = cli::cmd_check(&with_pkg(src)).expect_err("two overloads fit");
    assert!(err.contains("E-OVERLOAD-AMBIGUOUS"), "{err}");
}

/// DEC-667 (a): a generic member read through a narrowing that cannot recover the type arguments is of
/// unknown type; the uses still allowed (binding it with `var`, comparing two unknown values) agree on
/// every leg whatever the payload holds.
#[test]
fn an_unknown_generic_member_compares_alike_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
interface Shape {}
open class Bag<T> implements Shape { constructor(public T v) {} }
class P { }
function show(Shape s): void { if (s instanceof Bag) { var w = s.v; bool same = w == s.v; Output.printLine("same={same}"); } }
#[Entry(kind: EntryKind.Cli)]
function main(): void { show(new Bag(7)); show(new Bag([1, 2])); show(new Bag(new P())); show(new Bag("s")); }"#,
        "same=true\nsame=true\nsame=true\nsame=true\n",
        "unknown_generic_member",
    );
}

/// VM-BOUND-CALL-NO-IMPLEMENTOR: a call of an interface (or trait) method whose name no class declares
/// failed the VM's compile step (`unknown field `name``) though the call is never reached; the name
/// pool held only names classes declare. Every leg now prints `start`.
#[test]
fn an_interface_method_nobody_implements_still_compiles() {
    let head = "import Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n\
                interface Named { function name(): string; }\n";
    let main =
        "#[Entry(kind: EntryKind.Cli)]\nfunction main(): void { Output.printLine(\"start\"); }";
    for (body, tag) in [
        (
            "class Box<T: Named> { constructor(public T v) {} function label(): string { return this.v.name(); } }\n",
            "bound_call_no_implementor",
        ),
        (
            "function show(Named n): string { return n.name(); }\n",
            "interface_call_no_implementor",
        ),
        (
            "trait Greets { abstract function hello(): string; function twice(): string { return this.hello() + this.hello(); } }\n",
            "trait_call_no_user",
        ),
    ] {
        agree_out_php(&format!("{head}{body}{main}"), "start\n", tag);
    }
}

#[test]
fn a_compound_assignment_evaluates_its_place_once() {
    agree_out_php(
        r#"import Core.Output;
class Counter { mutable int n = 0; constructor() {} }
class Box { mutable int count = 0; mutable int? opt = null; constructor() {} }
function k(Counter c): int { c.n = c.n + 1; return 0; }
function h(Counter c, Box b): Box { c.n = c.n + 1; return b; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Counter c = new Counter();
    mutable List<int> a = [10, 20];
    a[k(c)] += 5;
    Output.printLine("calls={c.n} a0={a[0]}");
    a[k(c)]++;
    Output.printLine("calls={c.n} a0={a[0]}");
    Box b = new Box();
    h(c, b).count += 5;
    Output.printLine("calls={c.n} count={b.count}");
    h(c, b).opt ??= 7;
    Output.printLine("calls={c.n} opt={b.opt ?? -1}");
    for (mutable int i = 0; i < 2; a[k(c)]++) { i = i + 1; }
    Output.printLine("calls={c.n} a0={a[0]}");
}"#,
        "calls=1 a0=15\ncalls=2 a0=16\ncalls=3 count=5\ncalls=4 opt=7\ncalls=6 a0=18\n",
        "compound_place_once",
    );
}

#[test]
fn a_compound_place_binds_nested_and_mixed_parts_once() {
    // DEC-643: nested indexes, an index under a field, an effectful right-hand side (the place's
    // parts run before it), a `continue` in a loop whose step is lowered, and a lambda body.
    agree_out_php(
        r#"import Core.Output;
class Counter { mutable int n = 0; mutable string log = ""; constructor() {} }
class Box { mutable int count = 0; constructor() {} }
function k(Counter c): int { c.n = c.n + 1; c.log = c.log + "k"; return 0; }
function j(Counter c): int { c.n = c.n + 1; c.log = c.log + "j"; return 1; }
function t(Counter c): int { c.log = c.log + "t"; return 100; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Counter c = new Counter();
    mutable List<List<int>> g = [[1, 2], [3, 4]];
    g[k(c)][j(c)] += 10;
    Output.printLine("calls={c.n} g01={g[0][1]} log={c.log}");
    List<Box> bs = [new Box()];
    bs[k(c)].count += 3;
    Output.printLine("calls={c.n} count={bs[0].count}");
    mutable List<int> a = [0];
    a[k(c)] += t(c);
    Output.printLine("calls={c.n} a0={a[0]} log={c.log}");
    for (mutable int i = 0; i < 4; a[k(c)]++) {
        i = i + 1;
        if (i == 2) { continue; }
    }
    Output.printLine("calls={c.n} a0={a[0]}");
    var f = function(int x): int { mutable List<int> l = [0]; l[k(c)] += x; return l[0]; };
    Output.printLine("f={f(9)} calls={c.n}");
}"#,
        "calls=2 g01=12 log=kj\ncalls=3 count=3\ncalls=4 a0=100 log=kjkkt\ncalls=8 a0=104\nf=9 calls=9\n",
        "compound_place_nested",
    );
}

#[test]
fn a_compound_place_runs_a_field_get_hook_once() {
    // COMPOUND-HOOK-STEP-TWICE (DEC-643): a field step whose value is a class instance is bound once,
    // so its get hook runs once per compound statement, as PHP's own hooks do (`hits=3 subHits=1`;
    // every leg gave 6 and 2 before). A bound step carries the hooks inside it along (`inner.sub`).
    agree_out_php(
        r#"import Core.Output;
class Leaf { mutable int n = 0; constructor() {} }
class Acct {
    mutable decimal amount = 0.00d;
    mutable int n = 0;
    mutable int subHits = 0;
    mutable string? label = null;
    Leaf leaf = new Leaf();
    Leaf sub { get => this.touch(); }
    constructor() {}
    function touch(): Leaf { this.subHits = this.subHits + 1; return this.leaf; }
}
class Wallet {
    mutable int hits = 0;
    Acct store = new Acct();
    Acct inner { get => this.bump(); }
    constructor() {}
    function bump(): Acct { this.hits = this.hits + 1; return this.store; }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Wallet w = new Wallet();
    w.inner.amount += 1.50d;
    w.inner.n++;
    w.inner.sub.n += 5;
    w.inner.label ??= "set";
    int h = w.hits;
    Output.printLine("hits={h} subHits={w.store.subHits} amount={w.store.amount} n={w.store.n} leaf={w.store.leaf.n} label={w.store.label ?? "-"}");
}"#,
        "hits=4 subHits=1 amount=1.50 n=1 leaf=5 label=set\n",
        "compound_field_hook_once",
    );
}

#[test]
fn a_compound_place_binds_a_class_valued_element_once() {
    // COMPOUND-HOOK-STEP-TWICE: `w.items[0].n += 1` binds the element `w.items[0]` (a class
    // instance), never the list, so the `items` get hook runs once per statement: `hits=2012`
    // (1 + 1 + 1000 + 10 + 1000); every leg gave 2014 before. A local list's element binds too.
    agree_out_php(
        r#"import Core.Output;
interface Tally { function bump(): void; }
class Acct implements Tally { mutable int n = 0; constructor() {} function bump(): void { this.n = this.n + 1; } }
class Box { mutable Tally t = new Acct(); constructor() {} }
class W {
    mutable int hits = 0;
    List<Acct> store = [new Acct()];
    List<Acct> items { get => this.grab(); }
    Box box = new Box();
    Box hooked { get => this.grabBox(); }
    mutable List<int> nums = [1, 2];
    constructor() {}
    function grab(): List<Acct> { this.hits = this.hits + 1; return this.store; }
    function grabBox(): Box { this.hits = this.hits + 10; return this.box; }
}
function k(W w): int { w.hits = w.hits + 1000; return 0; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    W w = new W();
    w.items[0].n += 1;
    w.items[k(w)].n++;
    w.hooked.t.bump();
    List<Acct> local = [new Acct()];
    local[k(w)].n *= 3;
    Output.printLine("hits={w.hits} n={w.store[0].n} local={local[0].n}");
}"#,
        "hits=2012 n=2 local=0\n",
        "compound_element_hook_once",
    );
}

#[test]
fn a_path_holding_a_nul_byte_answers_alike_on_every_leg() {
    // FS-NUL-PATH-PHP-FATAL: every `FileSystem` verb given a path with a NUL byte. The native legs'
    // `std::fs` refuses it as `InvalidInput` (`FileSystemIoError`; `appendDurable` checks existence
    // first, so `NotFound`; the three predicates answer `false`); PHP's path builtins threw an uncaught
    // `ValueError` instead (exit 255), so every `__phorj_fs_*` helper now checks first.
    agree_out_php(
        r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Bytes;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.FileSystemModule.FileSystemNotFoundError;
import Core.FileSystemModule.FileSystemPermissionDeniedError;
import Core.FileSystemModule.FileSystemAlreadyExistsError;
import Core.FileSystemModule.FileSystemNotADirectoryError;
import Core.FileSystemModule.FileSystemIsADirectoryError;
import Core.FileSystemModule.FileSystemDirNotEmptyError;
import Core.FileSystemModule.FileSystemNoSpaceError;
import Core.FileSystemModule.FileSystemIoError;
import Core.FileSystemModule.FileSystemNotSyncedError;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  try {
    string t = FileSystem.tempDir() + "/phorj-nul-path-diff";
    FileSystem.createDir(t);
    FileSystem.writeText(t + "/f", "x");
    FileSystem.writeText(t + "/f2", "x");
    try { discard FileSystem.readText(t + "/a\u{0}b"); Output.printLine("readText: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("readText: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("readText: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("readText: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("readText: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("readText: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("readText: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("readText: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("readText: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("readText: NotSynced"); } catch (FileSystemError e) { Output.printLine("readText: base"); }
    try { discard FileSystem.readBytes(t + "/a\u{0}b"); Output.printLine("readBytes: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("readBytes: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("readBytes: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("readBytes: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("readBytes: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("readBytes: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("readBytes: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("readBytes: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("readBytes: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("readBytes: NotSynced"); } catch (FileSystemError e) { Output.printLine("readBytes: base"); }
    try { FileSystem.writeText(t + "/a\u{0}b", "x"); Output.printLine("writeText: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeText: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeText: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeText: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeText: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeText: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeText: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeText: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeText: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeText: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeText: base"); }
    try { FileSystem.writeBytes(t + "/a\u{0}b", Bytes.fromString("x")); Output.printLine("writeBytes: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeBytes: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeBytes: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeBytes: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeBytes: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeBytes: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeBytes: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeBytes: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeBytes: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeBytes: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeBytes: base"); }
    try { FileSystem.appendText(t + "/a\u{0}b", "x"); Output.printLine("appendText: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("appendText: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("appendText: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("appendText: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("appendText: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("appendText: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("appendText: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("appendText: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("appendText: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("appendText: NotSynced"); } catch (FileSystemError e) { Output.printLine("appendText: base"); }
    try { FileSystem.copy(t + "/a\u{0}b", t + "/out"); Output.printLine("copyA: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyA: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyA: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyA: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyA: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyA: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyA: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyA: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyA: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyA: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyA: base"); }
    try { FileSystem.copy(t + "/f", t + "/a\u{0}b"); Output.printLine("copyB: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyB: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyB: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyB: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyB: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyB: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyB: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyB: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyB: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyB: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyB: base"); }
    try { FileSystem.move(t + "/a\u{0}b", t + "/out"); Output.printLine("moveA: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("moveA: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("moveA: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("moveA: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("moveA: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("moveA: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("moveA: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("moveA: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("moveA: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("moveA: NotSynced"); } catch (FileSystemError e) { Output.printLine("moveA: base"); }
    try { FileSystem.move(t + "/f2", t + "/a\u{0}b"); Output.printLine("moveB: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("moveB: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("moveB: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("moveB: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("moveB: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("moveB: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("moveB: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("moveB: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("moveB: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("moveB: NotSynced"); } catch (FileSystemError e) { Output.printLine("moveB: base"); }
    try { FileSystem.delete(t + "/a\u{0}b"); Output.printLine("delete: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("delete: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("delete: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("delete: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("delete: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("delete: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("delete: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("delete: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("delete: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("delete: NotSynced"); } catch (FileSystemError e) { Output.printLine("delete: base"); }
    try { discard FileSystem.size(t + "/a\u{0}b"); Output.printLine("size: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("size: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("size: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("size: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("size: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("size: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("size: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("size: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("size: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("size: NotSynced"); } catch (FileSystemError e) { Output.printLine("size: base"); }
    try { Output.printLine("  v={FileSystem.exists(t + "/a\u{0}b")}"); Output.printLine("exists: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("exists: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("exists: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("exists: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("exists: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("exists: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("exists: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("exists: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("exists: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("exists: NotSynced"); } catch (FileSystemError e) { Output.printLine("exists: base"); }
    try { Output.printLine("  v={FileSystem.isFile(t + "/a\u{0}b")}"); Output.printLine("isFile: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("isFile: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("isFile: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("isFile: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("isFile: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("isFile: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("isFile: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("isFile: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("isFile: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("isFile: NotSynced"); } catch (FileSystemError e) { Output.printLine("isFile: base"); }
    try { Output.printLine("  v={FileSystem.isDir(t + "/a\u{0}b")}"); Output.printLine("isDir: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("isDir: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("isDir: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("isDir: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("isDir: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("isDir: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("isDir: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("isDir: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("isDir: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("isDir: NotSynced"); } catch (FileSystemError e) { Output.printLine("isDir: base"); }
    try { FileSystem.createDir(t + "/a\u{0}b"); Output.printLine("createDir: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createDir: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createDir: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createDir: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createDir: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createDir: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createDir: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createDir: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createDir: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createDir: NotSynced"); } catch (FileSystemError e) { Output.printLine("createDir: base"); }
    try { FileSystem.removeDir(t + "/a\u{0}b"); Output.printLine("removeDir: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("removeDir: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("removeDir: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("removeDir: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("removeDir: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("removeDir: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("removeDir: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("removeDir: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("removeDir: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("removeDir: NotSynced"); } catch (FileSystemError e) { Output.printLine("removeDir: base"); }
    try { FileSystem.removeDirAll(t + "/a\u{0}b"); Output.printLine("removeDirAll: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("removeDirAll: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("removeDirAll: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("removeDirAll: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("removeDirAll: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("removeDirAll: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("removeDirAll: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("removeDirAll: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("removeDirAll: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("removeDirAll: NotSynced"); } catch (FileSystemError e) { Output.printLine("removeDirAll: base"); }
    try { discard FileSystem.listDir(t + "/a\u{0}b"); Output.printLine("listDir: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("listDir: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("listDir: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("listDir: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("listDir: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("listDir: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("listDir: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("listDir: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("listDir: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("listDir: NotSynced"); } catch (FileSystemError e) { Output.printLine("listDir: base"); }
    try { discard FileSystem.walk(t + "/a\u{0}b"); Output.printLine("walk: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("walk: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("walk: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("walk: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("walk: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("walk: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("walk: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("walk: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("walk: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("walk: NotSynced"); } catch (FileSystemError e) { Output.printLine("walk: base"); }
    try { for (string l in FileSystem.lines(t + "/a\u{0}b")) { Output.printLine(l); } Output.printLine("lines: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("lines: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("lines: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("lines: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("lines: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("lines: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("lines: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("lines: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("lines: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("lines: NotSynced"); } catch (FileSystemError e) { Output.printLine("lines: base"); }
    try { FileSystem.forEachLine(t + "/a\u{0}b", function(string l): void { Output.printLine(l); }); Output.printLine("forEachLine: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("forEachLine: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("forEachLine: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("forEachLine: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("forEachLine: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("forEachLine: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("forEachLine: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("forEachLine: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("forEachLine: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("forEachLine: NotSynced"); } catch (FileSystemError e) { Output.printLine("forEachLine: base"); }
    try { discard FileSystem.withLock(t + "/a\u{0}b", function(): int { return 1; }); Output.printLine("withLock: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("withLock: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("withLock: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("withLock: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("withLock: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("withLock: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("withLock: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("withLock: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("withLock: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("withLock: NotSynced"); } catch (FileSystemError e) { Output.printLine("withLock: base"); }
    try { discard FileSystem.tryWithLock(t + "/a\u{0}b", function(): int { return 1; }); Output.printLine("tryWithLock: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("tryWithLock: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("tryWithLock: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("tryWithLock: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("tryWithLock: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("tryWithLock: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("tryWithLock: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("tryWithLock: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("tryWithLock: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("tryWithLock: NotSynced"); } catch (FileSystemError e) { Output.printLine("tryWithLock: base"); }
    try { FileSystem.writeAtomic(t + "/a\u{0}b", "x"); Output.printLine("writeAtomic: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeAtomic: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeAtomic: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeAtomic: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeAtomic: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeAtomic: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeAtomic: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeAtomic: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeAtomic: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeAtomic: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeAtomic: base"); }
    try { FileSystem.createNew(t + "/a\u{0}b", "x"); Output.printLine("createNew: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createNew: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createNew: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createNew: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createNew: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createNew: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createNew: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createNew: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createNew: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createNew: NotSynced"); } catch (FileSystemError e) { Output.printLine("createNew: base"); }
    try { FileSystem.createNewBytes(t + "/a\u{0}b", Bytes.fromString("x")); Output.printLine("createNewBytes: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createNewBytes: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createNewBytes: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createNewBytes: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createNewBytes: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createNewBytes: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createNewBytes: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createNewBytes: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createNewBytes: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createNewBytes: NotSynced"); } catch (FileSystemError e) { Output.printLine("createNewBytes: base"); }
    try { FileSystem.appendDurable(t + "/a\u{0}b", "x"); Output.printLine("appendDurable: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("appendDurable: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("appendDurable: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("appendDurable: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("appendDurable: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("appendDurable: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("appendDurable: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("appendDurable: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("appendDurable: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("appendDurable: NotSynced"); } catch (FileSystemError e) { Output.printLine("appendDurable: base"); }
    try { FileSystem.copyAtomic(t + "/a\u{0}b", t + "/out"); Output.printLine("copyAtomicA: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyAtomicA: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyAtomicA: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyAtomicA: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyAtomicA: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyAtomicA: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyAtomicA: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyAtomicA: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyAtomicA: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyAtomicA: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyAtomicA: base"); }
    try { FileSystem.copyAtomic(t + "/f", t + "/a\u{0}b"); Output.printLine("copyAtomicB: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyAtomicB: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyAtomicB: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyAtomicB: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyAtomicB: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyAtomicB: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyAtomicB: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyAtomicB: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyAtomicB: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyAtomicB: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyAtomicB: base"); }
    try { FileSystem.copyNew(t + "/a\u{0}b", t + "/out"); Output.printLine("copyNewA: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyNewA: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyNewA: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyNewA: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyNewA: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyNewA: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyNewA: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyNewA: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyNewA: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyNewA: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyNewA: base"); }
    try { FileSystem.copyNew(t + "/f", t + "/a\u{0}b"); Output.printLine("copyNewB: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyNewB: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyNewB: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyNewB: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyNewB: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyNewB: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyNewB: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyNewB: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyNewB: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyNewB: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyNewB: base"); }
    try { discard FileSystem.realPath(t + "/a\u{0}b"); Output.printLine("realPath: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("realPath: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("realPath: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("realPath: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("realPath: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("realPath: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("realPath: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("realPath: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("realPath: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("realPath: NotSynced"); } catch (FileSystemError e) { Output.printLine("realPath: base"); }
    try { discard FileSystem.linkInfo(t + "/a\u{0}b"); Output.printLine("linkInfo: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("linkInfo: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("linkInfo: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("linkInfo: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("linkInfo: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("linkInfo: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("linkInfo: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("linkInfo: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("linkInfo: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("linkInfo: NotSynced"); } catch (FileSystemError e) { Output.printLine("linkInfo: base"); }
    try { discard FileSystem.lockForProcess(t + "/a\u{0}b"); Output.printLine("lockForProcess: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("lockForProcess: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("lockForProcess: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("lockForProcess: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("lockForProcess: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("lockForProcess: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("lockForProcess: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("lockForProcess: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("lockForProcess: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("lockForProcess: NotSynced"); } catch (FileSystemError e) { Output.printLine("lockForProcess: base"); }
    FileSystem.removeDirAll(t);
  } catch (FileSystemError e) { Output.printLine("setup: {e.message}"); }
}"#,
        "readText: Io\nreadBytes: Io\nwriteText: Io\nwriteBytes: Io\nappendText: Io\ncopyA: Io\ncopyB: Io\nmoveA: Io\nmoveB: Io\ndelete: Io\nsize: Io\n  v=false\nexists: ok\n  v=false\nisFile: ok\n  v=false\nisDir: ok\ncreateDir: Io\nremoveDir: Io\nremoveDirAll: Io\nlistDir: Io\nwalk: Io\nlines: Io\nforEachLine: Io\nwithLock: Io\ntryWithLock: Io\nwriteAtomic: Io\ncreateNew: Io\ncreateNewBytes: Io\nappendDurable: NotFound\ncopyAtomicA: Io\ncopyAtomicB: Io\ncopyNewA: Io\ncopyNewB: Io\nrealPath: Io\nlinkInfo: Io\nlockForProcess: Io\n",
        "fs_nul_path",
    );
}

#[test]
fn a_nul_path_answers_after_the_checks_the_native_legs_run_first() {
    // FS-NUL-PATH-PHP-FATAL: a NUL only matters once a path reaches a syscall, so the native legs'
    // earlier checks answer first: a missing source (`copy`, the durable copies) or a missing folder,
    // which a folder named with a NUL is (`writeAtomic`, `createNew`, the durable copy targets).
    agree_out_php(
        r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind;
import Core.Output;
import Core.Bytes;
import Core.FileSystemModule;
import Core.FileSystemModule.FileSystem;
import Core.FileSystemModule.FileSystemError;
import Core.FileSystemModule.FileSystemNotFoundError;
import Core.FileSystemModule.FileSystemPermissionDeniedError;
import Core.FileSystemModule.FileSystemAlreadyExistsError;
import Core.FileSystemModule.FileSystemNotADirectoryError;
import Core.FileSystemModule.FileSystemIsADirectoryError;
import Core.FileSystemModule.FileSystemDirNotEmptyError;
import Core.FileSystemModule.FileSystemNoSpaceError;
import Core.FileSystemModule.FileSystemIoError;
import Core.FileSystemModule.FileSystemNotSyncedError;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  try {
    string t = FileSystem.tempDir() + "/phorj-nul-path-order-diff";
    FileSystem.createDir(t);
    FileSystem.writeText(t + "/f", "x");
    try { FileSystem.writeText(t + "/a\u{0}b/x", "x"); Output.printLine("writeText/dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeText/dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeText/dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeText/dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeText/dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeText/dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeText/dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeText/dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeText/dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeText/dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeText/dirnul: base"); }
    try { FileSystem.writeText(t + "/missing/a\u{0}b", "x"); Output.printLine("writeText/missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeText/missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeText/missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeText/missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeText/missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeText/missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeText/missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeText/missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeText/missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeText/missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeText/missnul: base"); }
    try { FileSystem.writeAtomic(t + "/a\u{0}b/x", "x"); Output.printLine("writeAtomic/dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeAtomic/dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeAtomic/dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeAtomic/dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeAtomic/dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeAtomic/dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeAtomic/dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeAtomic/dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeAtomic/dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeAtomic/dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeAtomic/dirnul: base"); }
    try { FileSystem.writeAtomic(t + "/missing/a\u{0}b", "x"); Output.printLine("writeAtomic/missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeAtomic/missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeAtomic/missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeAtomic/missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeAtomic/missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeAtomic/missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeAtomic/missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeAtomic/missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeAtomic/missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeAtomic/missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeAtomic/missnul: base"); }
    try { FileSystem.createNew(t + "/a\u{0}b/x", "x"); Output.printLine("createNew/dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createNew/dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createNew/dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createNew/dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createNew/dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createNew/dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createNew/dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createNew/dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createNew/dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createNew/dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("createNew/dirnul: base"); }
    try { FileSystem.createNew(t + "/missing/a\u{0}b", "x"); Output.printLine("createNew/missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createNew/missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createNew/missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createNew/missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createNew/missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createNew/missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createNew/missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createNew/missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createNew/missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createNew/missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("createNew/missnul: base"); }
    try { FileSystem.createNewBytes(t + "/a\u{0}b/x", Bytes.fromString("x")); Output.printLine("createNewBytes/dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createNewBytes/dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createNewBytes/dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createNewBytes/dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createNewBytes/dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createNewBytes/dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createNewBytes/dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createNewBytes/dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createNewBytes/dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createNewBytes/dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("createNewBytes/dirnul: base"); }
    try { FileSystem.createNewBytes(t + "/missing/a\u{0}b", Bytes.fromString("x")); Output.printLine("createNewBytes/missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createNewBytes/missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createNewBytes/missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createNewBytes/missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createNewBytes/missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createNewBytes/missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createNewBytes/missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createNewBytes/missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createNewBytes/missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createNewBytes/missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("createNewBytes/missnul: base"); }
    try { FileSystem.appendText(t + "/a\u{0}b/x", "x"); Output.printLine("appendText/dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("appendText/dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("appendText/dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("appendText/dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("appendText/dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("appendText/dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("appendText/dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("appendText/dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("appendText/dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("appendText/dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("appendText/dirnul: base"); }
    try { FileSystem.appendText(t + "/missing/a\u{0}b", "x"); Output.printLine("appendText/missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("appendText/missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("appendText/missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("appendText/missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("appendText/missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("appendText/missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("appendText/missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("appendText/missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("appendText/missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("appendText/missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("appendText/missnul: base"); }
    try { FileSystem.appendDurable(t + "/a\u{0}b/x", "x"); Output.printLine("appendDurable/dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("appendDurable/dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("appendDurable/dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("appendDurable/dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("appendDurable/dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("appendDurable/dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("appendDurable/dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("appendDurable/dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("appendDurable/dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("appendDurable/dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("appendDurable/dirnul: base"); }
    try { FileSystem.appendDurable(t + "/missing/a\u{0}b", "x"); Output.printLine("appendDurable/missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("appendDurable/missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("appendDurable/missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("appendDurable/missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("appendDurable/missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("appendDurable/missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("appendDurable/missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("appendDurable/missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("appendDurable/missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("appendDurable/missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("appendDurable/missnul: base"); }
    try { FileSystem.writeBytes(t + "/a\u{0}b/x", Bytes.fromString("x")); Output.printLine("writeBytes/dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeBytes/dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeBytes/dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeBytes/dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeBytes/dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeBytes/dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeBytes/dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeBytes/dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeBytes/dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeBytes/dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeBytes/dirnul: base"); }
    try { FileSystem.writeBytes(t + "/missing/a\u{0}b", Bytes.fromString("x")); Output.printLine("writeBytes/missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("writeBytes/missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("writeBytes/missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("writeBytes/missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("writeBytes/missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("writeBytes/missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("writeBytes/missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("writeBytes/missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("writeBytes/missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("writeBytes/missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("writeBytes/missnul: base"); }
    try { FileSystem.createDir(t + "/a\u{0}b/x"); Output.printLine("createDir/dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createDir/dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createDir/dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createDir/dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createDir/dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createDir/dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createDir/dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createDir/dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createDir/dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createDir/dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("createDir/dirnul: base"); }
    try { FileSystem.createDir(t + "/missing/a\u{0}b"); Output.printLine("createDir/missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("createDir/missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("createDir/missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("createDir/missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("createDir/missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("createDir/missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("createDir/missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("createDir/missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("createDir/missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("createDir/missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("createDir/missnul: base"); }
    try { FileSystem.copy(t + "/f", t + "/a\u{0}b/x"); Output.printLine("copy/tgt-dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copy/tgt-dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copy/tgt-dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copy/tgt-dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copy/tgt-dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copy/tgt-dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copy/tgt-dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copy/tgt-dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copy/tgt-dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copy/tgt-dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("copy/tgt-dirnul: base"); }
    try { FileSystem.copy(t + "/f", t + "/missing/a\u{0}b"); Output.printLine("copy/tgt-missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copy/tgt-missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copy/tgt-missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copy/tgt-missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copy/tgt-missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copy/tgt-missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copy/tgt-missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copy/tgt-missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copy/tgt-missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copy/tgt-missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("copy/tgt-missnul: base"); }
    try { FileSystem.copy(t + "/nofile", t + "/a\u{0}b"); Output.printLine("copy/missingsrc-nultgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copy/missingsrc-nultgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copy/missingsrc-nultgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copy/missingsrc-nultgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copy/missingsrc-nultgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copy/missingsrc-nultgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copy/missingsrc-nultgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copy/missingsrc-nultgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copy/missingsrc-nultgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copy/missingsrc-nultgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copy/missingsrc-nultgt: base"); }
    try { FileSystem.copy(t, t + "/a\u{0}b"); Output.printLine("copy/dirsrc-nultgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copy/dirsrc-nultgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copy/dirsrc-nultgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copy/dirsrc-nultgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copy/dirsrc-nultgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copy/dirsrc-nultgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copy/dirsrc-nultgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copy/dirsrc-nultgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copy/dirsrc-nultgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copy/dirsrc-nultgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copy/dirsrc-nultgt: base"); }
    try { FileSystem.copy(t + "/a\u{0}b", t + "/missing/out"); Output.printLine("copy/nulsrc-misstgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copy/nulsrc-misstgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copy/nulsrc-misstgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copy/nulsrc-misstgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copy/nulsrc-misstgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copy/nulsrc-misstgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copy/nulsrc-misstgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copy/nulsrc-misstgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copy/nulsrc-misstgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copy/nulsrc-misstgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copy/nulsrc-misstgt: base"); }
    try { FileSystem.move(t + "/f", t + "/a\u{0}b/x"); Output.printLine("move/tgt-dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("move/tgt-dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("move/tgt-dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("move/tgt-dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("move/tgt-dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("move/tgt-dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("move/tgt-dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("move/tgt-dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("move/tgt-dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("move/tgt-dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("move/tgt-dirnul: base"); }
    try { FileSystem.move(t + "/f", t + "/missing/a\u{0}b"); Output.printLine("move/tgt-missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("move/tgt-missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("move/tgt-missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("move/tgt-missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("move/tgt-missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("move/tgt-missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("move/tgt-missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("move/tgt-missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("move/tgt-missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("move/tgt-missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("move/tgt-missnul: base"); }
    try { FileSystem.move(t + "/nofile", t + "/a\u{0}b"); Output.printLine("move/missingsrc-nultgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("move/missingsrc-nultgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("move/missingsrc-nultgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("move/missingsrc-nultgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("move/missingsrc-nultgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("move/missingsrc-nultgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("move/missingsrc-nultgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("move/missingsrc-nultgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("move/missingsrc-nultgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("move/missingsrc-nultgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("move/missingsrc-nultgt: base"); }
    try { FileSystem.move(t, t + "/a\u{0}b"); Output.printLine("move/dirsrc-nultgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("move/dirsrc-nultgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("move/dirsrc-nultgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("move/dirsrc-nultgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("move/dirsrc-nultgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("move/dirsrc-nultgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("move/dirsrc-nultgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("move/dirsrc-nultgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("move/dirsrc-nultgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("move/dirsrc-nultgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("move/dirsrc-nultgt: base"); }
    try { FileSystem.move(t + "/a\u{0}b", t + "/missing/out"); Output.printLine("move/nulsrc-misstgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("move/nulsrc-misstgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("move/nulsrc-misstgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("move/nulsrc-misstgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("move/nulsrc-misstgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("move/nulsrc-misstgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("move/nulsrc-misstgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("move/nulsrc-misstgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("move/nulsrc-misstgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("move/nulsrc-misstgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("move/nulsrc-misstgt: base"); }
    try { FileSystem.copyAtomic(t + "/f", t + "/a\u{0}b/x"); Output.printLine("copyAtomic/tgt-dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyAtomic/tgt-dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyAtomic/tgt-dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyAtomic/tgt-dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyAtomic/tgt-dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyAtomic/tgt-dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyAtomic/tgt-dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyAtomic/tgt-dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyAtomic/tgt-dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyAtomic/tgt-dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyAtomic/tgt-dirnul: base"); }
    try { FileSystem.copyAtomic(t + "/f", t + "/missing/a\u{0}b"); Output.printLine("copyAtomic/tgt-missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyAtomic/tgt-missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyAtomic/tgt-missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyAtomic/tgt-missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyAtomic/tgt-missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyAtomic/tgt-missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyAtomic/tgt-missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyAtomic/tgt-missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyAtomic/tgt-missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyAtomic/tgt-missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyAtomic/tgt-missnul: base"); }
    try { FileSystem.copyAtomic(t + "/nofile", t + "/a\u{0}b"); Output.printLine("copyAtomic/missingsrc-nultgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyAtomic/missingsrc-nultgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyAtomic/missingsrc-nultgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyAtomic/missingsrc-nultgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyAtomic/missingsrc-nultgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyAtomic/missingsrc-nultgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyAtomic/missingsrc-nultgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyAtomic/missingsrc-nultgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyAtomic/missingsrc-nultgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyAtomic/missingsrc-nultgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyAtomic/missingsrc-nultgt: base"); }
    try { FileSystem.copyAtomic(t, t + "/a\u{0}b"); Output.printLine("copyAtomic/dirsrc-nultgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyAtomic/dirsrc-nultgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyAtomic/dirsrc-nultgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyAtomic/dirsrc-nultgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyAtomic/dirsrc-nultgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyAtomic/dirsrc-nultgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyAtomic/dirsrc-nultgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyAtomic/dirsrc-nultgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyAtomic/dirsrc-nultgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyAtomic/dirsrc-nultgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyAtomic/dirsrc-nultgt: base"); }
    try { FileSystem.copyAtomic(t + "/a\u{0}b", t + "/missing/out"); Output.printLine("copyAtomic/nulsrc-misstgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyAtomic/nulsrc-misstgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyAtomic/nulsrc-misstgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyAtomic/nulsrc-misstgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyAtomic/nulsrc-misstgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyAtomic/nulsrc-misstgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyAtomic/nulsrc-misstgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyAtomic/nulsrc-misstgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyAtomic/nulsrc-misstgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyAtomic/nulsrc-misstgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyAtomic/nulsrc-misstgt: base"); }
    try { FileSystem.copyNew(t + "/f", t + "/a\u{0}b/x"); Output.printLine("copyNew/tgt-dirnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyNew/tgt-dirnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyNew/tgt-dirnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyNew/tgt-dirnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyNew/tgt-dirnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyNew/tgt-dirnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyNew/tgt-dirnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyNew/tgt-dirnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyNew/tgt-dirnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyNew/tgt-dirnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyNew/tgt-dirnul: base"); }
    try { FileSystem.copyNew(t + "/f", t + "/missing/a\u{0}b"); Output.printLine("copyNew/tgt-missnul: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyNew/tgt-missnul: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyNew/tgt-missnul: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyNew/tgt-missnul: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyNew/tgt-missnul: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyNew/tgt-missnul: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyNew/tgt-missnul: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyNew/tgt-missnul: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyNew/tgt-missnul: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyNew/tgt-missnul: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyNew/tgt-missnul: base"); }
    try { FileSystem.copyNew(t + "/nofile", t + "/a\u{0}b"); Output.printLine("copyNew/missingsrc-nultgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyNew/missingsrc-nultgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyNew/missingsrc-nultgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyNew/missingsrc-nultgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyNew/missingsrc-nultgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyNew/missingsrc-nultgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyNew/missingsrc-nultgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyNew/missingsrc-nultgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyNew/missingsrc-nultgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyNew/missingsrc-nultgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyNew/missingsrc-nultgt: base"); }
    try { FileSystem.copyNew(t, t + "/a\u{0}b"); Output.printLine("copyNew/dirsrc-nultgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyNew/dirsrc-nultgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyNew/dirsrc-nultgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyNew/dirsrc-nultgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyNew/dirsrc-nultgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyNew/dirsrc-nultgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyNew/dirsrc-nultgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyNew/dirsrc-nultgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyNew/dirsrc-nultgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyNew/dirsrc-nultgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyNew/dirsrc-nultgt: base"); }
    try { FileSystem.copyNew(t + "/a\u{0}b", t + "/missing/out"); Output.printLine("copyNew/nulsrc-misstgt: ok"); } catch (FileSystemNotFoundError e) { Output.printLine("copyNew/nulsrc-misstgt: NotFound"); } catch (FileSystemPermissionDeniedError e) { Output.printLine("copyNew/nulsrc-misstgt: PermissionDenied"); } catch (FileSystemAlreadyExistsError e) { Output.printLine("copyNew/nulsrc-misstgt: AlreadyExists"); } catch (FileSystemNotADirectoryError e) { Output.printLine("copyNew/nulsrc-misstgt: NotADirectory"); } catch (FileSystemIsADirectoryError e) { Output.printLine("copyNew/nulsrc-misstgt: IsADirectory"); } catch (FileSystemDirNotEmptyError e) { Output.printLine("copyNew/nulsrc-misstgt: DirNotEmpty"); } catch (FileSystemNoSpaceError e) { Output.printLine("copyNew/nulsrc-misstgt: NoSpace"); } catch (FileSystemIoError e) { Output.printLine("copyNew/nulsrc-misstgt: Io"); } catch (FileSystemNotSyncedError e) { Output.printLine("copyNew/nulsrc-misstgt: NotSynced"); } catch (FileSystemError e) { Output.printLine("copyNew/nulsrc-misstgt: base"); }
    FileSystem.removeDirAll(t);
  } catch (FileSystemError e) { Output.printLine("setup: {e.message}"); }
}"#,
        "writeText/dirnul: Io\nwriteText/missnul: Io\nwriteAtomic/dirnul: NotFound\nwriteAtomic/missnul: NotFound\ncreateNew/dirnul: NotFound\ncreateNew/missnul: NotFound\ncreateNewBytes/dirnul: NotFound\ncreateNewBytes/missnul: NotFound\nappendText/dirnul: Io\nappendText/missnul: Io\nappendDurable/dirnul: NotFound\nappendDurable/missnul: NotFound\nwriteBytes/dirnul: Io\nwriteBytes/missnul: Io\ncreateDir/dirnul: Io\ncreateDir/missnul: Io\ncopy/tgt-dirnul: Io\ncopy/tgt-missnul: Io\ncopy/missingsrc-nultgt: NotFound\ncopy/dirsrc-nultgt: Io\ncopy/nulsrc-misstgt: Io\nmove/tgt-dirnul: Io\nmove/tgt-missnul: Io\nmove/missingsrc-nultgt: Io\nmove/dirsrc-nultgt: Io\nmove/nulsrc-misstgt: Io\ncopyAtomic/tgt-dirnul: NotFound\ncopyAtomic/tgt-missnul: NotFound\ncopyAtomic/missingsrc-nultgt: NotFound\ncopyAtomic/dirsrc-nultgt: IsADirectory\ncopyAtomic/nulsrc-misstgt: Io\ncopyNew/tgt-dirnul: NotFound\ncopyNew/tgt-missnul: NotFound\ncopyNew/missingsrc-nultgt: NotFound\ncopyNew/dirsrc-nultgt: IsADirectory\ncopyNew/nulsrc-misstgt: Io\n",
        "fs_nul_path_order",
    );
}

#[test]
fn core_file_answers_a_nul_path_alike_on_every_leg() {
    // FILE-NUL-PATH-PHP-FATAL: `Core.File` given a path with a NUL byte. The native legs answer
    // `false`/`null` or fault ("unexpected NUL byte"); the PHP twins died with an uncaught `ValueError`.
    agree_out_php(
        r#"import Core.Output; import Core.File; #[Entry(kind: EntryKind.Cli)] function main(): void { string p = "/tmp/phorj-nul\u{0}x";  Output.printLine("exists {File.exists(p)} read {File.read(p) ?? "null"} size {File.size(p) ?? -1}"); }"#,
        "exists false read null size -1\n",
        "file_nul_answers",
    );
    // A fault on every leg; `agree_err_php` skips an impure module's PHP leg, so it is run here.
    for (i, stmt) in [
        r#"File.write(p, "x");"#,
        r#"File.append(p, "x");"#,
        "File.delete(p);",
        r#"File.rename(p, "/tmp/phorj-nul-zz");"#,
        r#"File.rename("/tmp/phorj-nul-zz", p);"#,
        r#"discard File.copy(p, "/tmp/phorj-nul-zz");"#,
        r#"discard File.copy("/tmp/phorj-nul-zz", p);"#,
    ]
    .iter()
    .enumerate()
    {
        let src = format!(
            "{}{stmt} Output.printLine(\"unreachable\"); }}",
            r#"import Core.Output; import Core.File; #[Entry(kind: EntryKind.Cli)] function main(): void { string p = "/tmp/phorj-nul\u{0}x";  "#
        );
        agree_err(&src);
        let label = format!("file_nul_fault_{i}");
        if let Some(php) = php_or_gate(&label) {
            let php_src = cli::cmd_transpile(&with_pkg(&src)).expect("transpile ok");
            let (_, ok, stderr) = run_php_fault(php.as_ref(), &php_src);
            assert!(
                !ok && stderr.contains("Uncaught Error: File.") && !stderr.contains("ValueError"),
                "{label}: {stderr}"
            );
        }
    }
}

#[test]
fn a_log_file_a_zone_file_or_a_process_holding_a_nul_byte_answers_alike() {
    // ENV-NUL-NAME-PHP-FATAL: an environment variable name holding a NUL byte names no variable.
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Environment;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("e={Environment.get("PA\u{0}TH") ?? "none"}");
}"#,
        "e=none\n",
        "env_nul_name",
    );
    // A zone file path holding a NUL byte reads as no file on every leg.
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Native.Time;
import Core.List;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    List<int> b = Time.zoneFile("/etc/a\u{0}b");
    Output.printLine("z={b.length()}");
}"#,
        "z=0\n",
        "zone_file_nul_path",
    );
    // FILE-NUL-PATH-PHP-FATAL: a log file path with a NUL byte is dropped on every leg, as an
    // unwritable one is (PHP's `is_dir` threw `ValueError`).
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Log;
import Core.Log.Level;
import Core.Log.LineFormatter;
import Core.Log.FileHandler;
import Core.Log.ChannelConfig;
import Core.Log.LogConfig;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Log.configure(new LogConfig([new ChannelConfig("default", [new FileHandler("/tmp/phorj-nul-difflog\u{0}x/a.log", new Level.Debug(), new LineFormatter())])]));
    Log.error("kept");
    Output.printLine("after");
}"#,
        "after\n",
        "log_nul_path",
    );
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Log;
import Core.Log.Level;
import Core.Log.LineFormatter;
import Core.Log.RotatingFileHandler;
import Core.Log.ChannelConfig;
import Core.Log.LogConfig;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Log.configure(new LogConfig([new ChannelConfig("default", [new RotatingFileHandler("/tmp/phorj-nul-difflogr\u{0}x/a.log", 10, 2, new Level.Debug(), new LineFormatter())])]));
    Log.error("kept");
    Output.printLine("after");
}"#,
        "after\n",
        "log_nul_rotating_path",
    );
    // A process whose program, argument, folder or environment holds a NUL byte cannot start on any leg; PHP
    // throws the twin's own start failure, not `proc_open`'s `ValueError`.
    for (i, call) in [
        r#"Process.runWith("echo", ["hi"], new ProcessOptions(cwd: "/tmp/a\u{0}b"))"#,
        r#"Process.runWith("ec\u{0}ho", ["hi"], new ProcessOptions(timeout: 5))"#,
        r#"Process.runWith("echo", ["h\u{0}i"], new ProcessOptions(timeout: 5))"#,
        r#"Process.runWith("echo", ["hi"], new ProcessOptions(env: ["A" => "x\u{0}y"]))"#,
        r#"Process.runWith("echo", ["hi"], new ProcessOptions(env: ["A\u{0}B" => "x"]))"#,
    ]
    .iter()
    .enumerate()
    {
        let src = format!(
            "import Core.Output; import Core.Process; import Core.Process.ProcessResult; \
             import Core.Process.ProcessOptions; import Core.Process.ProcessError; import Core.String; \
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ \
             try {{ ProcessResult r = {call}; Output.printLine(\"code={{r.exitCode}}\"); }} \
             catch (ProcessError e) {{ Output.printLine(\"{{String.startsWith(e.message, \\\"Process.runWith: cannot start `\\\")}}\"); }} }}"
        );
        agree_out_php(&src, "true\n", &format!("process_nul_{i}"));
    }
}

#[test]
fn mutation_compound_assign_agrees() {
    // M-mut.2: compound-assign + ++/-- + ??= desugar to `Stmt::Assign`, byte-identical on both.
    // The five op= forms as accumulators.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int x = 10; x += 5; x -= 3; x *= 2; Output.printLine(\"{x}\"); }"); // 24
                                                                                                                                                                  // Integer `/=` routes through the intdiv kernel (F7): 24 / 5 = 4 (truncating), NOT float 4.8.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int x = 24; x /= 5; Output.printLine(\"{x}\"); }"); // 4
                                                                                                                                                  // `%=` with a NEGATIVE dividend — PHP's sign-follows-dividend (spec §8 #3): -7 % 3 = -1.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int x = 0 - 7; x %= 3; Output.printLine(\"{x}\"); }"); // -1
                                                                                                                                                     // `%=` positive dividend, negative divisor: 7 % -3 = 1 (sign follows dividend).
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int x = 7; x %= 0 - 3; Output.printLine(\"{x}\"); }"); // 1
                                                                                                                                                     // `??=` on an optional: assigns only when null.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int? a = null; a ??= 7; mutable int? b = 3; b ??= 9; Output.printLine(\"{a ?? -1} {b ?? -1}\"); }"); // 7 3
                                                                                                                                                                                                   // Statement `++`/`--` counter.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int n = 0; n++; n++; n++; n--; Output.printLine(\"{n}\"); }"); // 2
                                                                                                                                                             // Two-binding SCALAR observe (F13): a compound op on `b` must not touch `a` (value-copy).
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { int a = 5; mutable int b = a; b += 100; Output.printLine(\"{a} {b}\"); }"); // 5 105
                                                                                                                                                                  // Compound-assign inside a loop accumulator.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int sum = 0; for (int i in 1..=5) { sum += i; } Output.printLine(\"{sum}\"); }");
    // 15
}

#[test]
fn mutation_element_set_agrees() {
    // M-mut.5: value-type element set xs[i]=e / m[k]=e — byte-identical on both backends.
    // List element set.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable List<int> xs = [1, 2, 3]; xs[1] = 20; Output.printLine(\"{xs[0]} {xs[1]} {xs[2]}\"); }"); // 1 20 3
                                                                                                                                                                                        // Compound element set rides the M-mut.2 desugar.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable List<int> xs = [1, 2, 3]; xs[0] += 100; xs[2] *= 5; Output.printLine(\"{xs[0]} {xs[2]}\"); }"); // 101 15
                                                                                                                                                                                              // COPY-ON-WRITE value semantics (the P0 catcher, F13): mutating `ys` must not touch `xs`.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable List<int> xs = [1, 2]; mutable List<int> ys = xs; ys[0] = 999; Output.printLine(\"{xs[0]} {ys[0]}\"); }"); // 1 999
                                                                                                                                                                                                         // Map update (existing key) + insert (new key), insertion-ordered.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable Map<string, int> m = [\"a\" => 1]; m[\"a\"] = 10; m[\"b\"] = 20; Output.printLine(\"{m[\"a\"]} {m[\"b\"]}\"); }"); // 10 20
                                                                                                                                                                                                                 // Map COW: a copy is independent.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable Map<string, int> m = [\"a\" => 1]; mutable Map<string, int> n = m; n[\"a\"] = 99; Output.printLine(\"{m[\"a\"]} {n[\"a\"]}\"); }"); // 1 99
                                                                                                                                                                                                                                  // Set element in a loop (accumulate into a list).
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable List<int> xs = [0, 0, 0]; for (mutable int i = 0; i < 3; i++) { xs[i] = i * i; } Output.printLine(\"{xs[0]} {xs[1]} {xs[2]}\"); }");
    // 0 1 4
}

#[test]
fn b1_for_in_over_set_agrees() {
    // B1 iteration protocol: `for (x in set)` walks a Set's insertion-ordered, deduped elements via
    // the shared `value::iter_elements` kernel (`Op::IterElems` on the VM) — byte-identical interp ≡ VM.
    agree(
        "import Core.Output; import Core.Set; \
         #[Entry(kind: EntryKind.Cli)] function main() -> void { \
             Set<int> s = Set.of([3, 1, 3, 2, 1]); \
             mutable int total = 0; \
             for (int x in s) { total = total + x; } \
             Output.printLine(\"{total}\"); \
         }",
    );
    // A list still iterates identically through the same normalized path.
    agree(
        "import Core.Output; \
         #[Entry(kind: EntryKind.Cli)] function main() -> void { mutable int t = 0; for (int x in [10, 20, 30]) { t = t + x; } Output.printLine(\"{t}\"); }",
    );
}

#[test]
fn mutation_element_set_oob_faults_agree() {
    // M-mut.5: an out-of-range list element SET faults identically on both Rust backends
    // (FaultKind::IndexOob). NOT PHP-gated — PHP would *extend* the array instead (KNOWN_ISSUES).
    agree_err("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable List<int> xs = [1, 2]; xs[5] = 9; Output.printLine(\"unreached\"); }");
}

#[test]
fn mutation_instance_field_set_agrees() {
    // M-mut.6: shared-mutable instance field set `o.f = e` — handle semantics, byte-identical on
    // interp/VM + real PHP (`agree` is the 3-way oracle).
    // Basic field set + read-back.
    agree("import Core.Output; class P { constructor(public mutable int x) {} } #[Entry(kind: EntryKind.Cli)] function main()-> void { P p = new P(1); p.x = 42; Output.printLine(\"{p.x}\"); }"); // 42
                                                                                                                                                                                                   // HANDLE semantics (the P0 catcher, F13): mutate via one binding, observe via the alias — BOTH
                                                                                                                                                                                                   // see it (the opposite of value-type COW). This is the value/handle slip a 2-binding test catches.
    agree("import Core.Output; class P { constructor(public mutable int x) {} } #[Entry(kind: EntryKind.Cli)] function main()-> void { P p = new P(1); P q = p; p.x = 99; Output.printLine(\"{p.x} {q.x}\"); }"); // 99 99
                                                                                                                                                                                                                  // `this.f = e` inside a method, visible through the original binding across calls.
    agree("import Core.Output; class C { constructor(public mutable int n) {} function bump() -> int { this.n = this.n + 1; return this.n; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { C c = new C(10); discard c.bump(); discard c.bump(); Output.printLine(\"{c.n}\"); }"); // 12
                                                                                                                                                                                                                                                                                             // A declared (non-promoted) `mutable` field initialized in the ctor body via `this.f = e`.
    agree("import Core.Output; class B { mutable int v; constructor(int seed) { this.v = seed * 2; } function get() -> int { return this.v; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { B b = new B(5); b.v = b.v + 1; Output.printLine(\"{b.get()}\"); }"); // 11
                                                                                                                                                                                                                                                                            // Field set on an instance reached through another field (`a.b.c = e`) — handle semantics all the way.
    agree("import Core.Output; class Inner { constructor(public mutable int v) {} } class Outer { constructor(public Inner inner) {} } #[Entry(kind: EntryKind.Cli)] function main()-> void { Outer o = new Outer(new Inner(1)); o.inner.v = 7; Output.printLine(\"{o.inner.v}\"); }");
    // 7
}

#[test]
fn mutation_static_field_agrees() {
    // M-mut.7: program-lifetime `static mutable` class fields, read/written as `ClassName.field` —
    // byte-identical interp/VM + real PHP. A static is shared across all instances (one program-level
    // slot), so a counter incremented in the constructor accumulates across constructions.
    agree("import Core.Output; class Counter { static mutable int total = 0; constructor() { Counter.total = Counter.total + 1; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { discard new Counter(); discard new Counter(); discard new Counter(); Output.printLine(\"{Counter.total}\"); }"); // 3
                                                                                                                                                                                                                                                                                                            // Direct read/write from a free function; an immutable static string too.
    agree("import Core.Output; class Cfg { static mutable int n = 10; static string name = \"cfg\"; } #[Entry(kind: EntryKind.Cli)] function main()-> void { Cfg.n = Cfg.n + 5; Output.printLine(\"{Cfg.name}={Cfg.n}\"); }"); // cfg=15
                                                                                                                                                                                                                               // A static read used as an arithmetic operand inside a method (the CTy-operand path).
    agree("import Core.Output; class C { static mutable int k = 1; function step() -> int { C.k = C.k * 2; return C.k + 1; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { C c = new C(); Output.printLine(\"{c.step()} {c.step()}\"); }");
    // 3 5
}

#[test]
fn mutation_property_hooks_agrees() {
    // M-mut.7b: property hooks `T name { get => …; set(T v) { … } }` — a get computes on read, a
    // set intercepts a write (typically mutating a backing `mutable` field). Byte-identical on
    // interp/VM + real PHP (the synthetic-method VM lowering ≡ the PHP 8.4 property hook).
    // A read-only computed hook reads a backing field.
    agree("import Core.Output; class C { constructor(public mutable int raw) {} int doubled { get => this.raw * 2; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { C c = new C(21); Output.printLine(\"{c.doubled}\"); }"); // 42
                                                                                                                                                                                                                                       // A get used as an arithmetic operand — the CTy-operand path (`o.hook + 1` must specialize on the VM).
    agree("import Core.Output; class C { constructor(public mutable int raw) {} int doubled { get => this.raw * 2; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { C c = new C(21); Output.printLine(\"{c.doubled + 1}\"); }"); // 43
                                                                                                                                                                                                                                           // A set writes a backing field; observe through both the hook (get) and the raw field.
    agree("import Core.Output; class C { constructor(public mutable int raw) {} int half { get => this.raw; set(int v) { this.raw = v / 2; } } } #[Entry(kind: EntryKind.Cli)] function main()-> void { C c = new C(0); c.half = 10; Output.printLine(\"{c.raw} {c.half}\"); }"); // 5 5
                                                                                                                                                                                                                                                                                  // HANDLE semantics through a hook: set via one binding, observe via the alias.
    agree("import Core.Output; class C { constructor(public mutable int raw) {} int v { get => this.raw; set(int n) { this.raw = n; } } } #[Entry(kind: EntryKind.Cli)] function main()-> void { C c = new C(1); C d = c; c.v = 99; Output.printLine(\"{d.v}\"); }"); // 99
                                                                                                                                                                                                                                                                      // A float computed property with exactly-representable values (Celsius↔Fahrenheit round-trip).
    agree("import Core.Output; class Temp { constructor(public mutable float celsius) {} float fahrenheit { get => this.celsius * 9.0 / 5.0 + 32.0; set(float f) { this.celsius = (f - 32.0) * 5.0 / 9.0; } } } #[Entry(kind: EntryKind.Cli)] function main()-> void { Temp t = new Temp(100.0); Output.printLine(\"{t.fahrenheit}\"); t.fahrenheit = 32.0; Output.printLine(\"{t.celsius}\"); }");
    // 212 then 0
}

#[test]
fn mutation_clone_with_agrees() {
    // M-mut.4a: `obj with { f = e }` — fresh instance, source unchanged, byte-identical on both.
    agree("import Core.Output; class P { constructor(public int x, public int y) {} } #[Entry(kind: EntryKind.Cli)] function main()-> void { P p = new P(1, 2); P q = p with { x = 9 }; Output.printLine(\"{p.x} {p.y} {q.x} {q.y}\"); }"); // 1 2 9 2
    agree("import Core.Output; class P { constructor(public int x, public int y) {} } #[Entry(kind: EntryKind.Cli)] function main()-> void { P p = new P(1, 2); P q = p with { x = 7, y = 8 }; Output.printLine(\"{q.x} {q.y}\"); }"); // 7 8
                                                                                                                                                                                                                                       // A method works on the cloned instance (the clone is a real instance; the ctor was not re-run).
    agree("import Core.Output; class P { constructor(public int x, public int y) {} function sum() -> int { return this.x + this.y; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { P p = new P(1, 2); P q = p with { x = 10 }; Output.printLine(\"{q.sum()}\"); }"); // 12
                                                                                                                                                                                                                                                                                 // The override value may reference the source's own fields.
    agree("import Core.Output; class P { constructor(public int x, public int y) {} } #[Entry(kind: EntryKind.Cli)] function main()-> void { P p = new P(3, 4); P q = p with { x = p.x + p.y }; Output.printLine(\"{q.x} {q.y}\"); }");
    // 7 4
}

#[test]
fn mutation_condition_loops_agree() {
    // M-mut.3: while / do-while / C-for / while-let / break / continue, byte-identical on both.
    // Plain while accumulator.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int i = 0; mutable int s = 0; while (i < 4) { s += i; i += 1; } Output.printLine(\"{s}\"); }"); // 6
                                                                                                                                                                                              // do-while runs the body once even when the condition is false up front.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int n = 10; do { Output.printLine(\"once\"); n += 1; } while (n < 5); }");
    // continue skips, break stops.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int i = 0; mutable int hit = 0; while (true) { i += 1; if (i == 2) { continue; } if (i >= 5) { break; } hit += 1; } Output.printLine(\"{hit}\"); }"); // i=1,3,4 → 3
                                                                                                                                                                                                                                                    // C-style for with continue + break.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int sum = 0; for (mutable int k = 0; k < 6; k++) { if (k == 1) { continue; } if (k == 5) { break; } sum += k; } Output.printLine(\"{sum}\"); }"); // 0+2+3+4=9
                                                                                                                                                                                                                                                // Nested C-for: an inner break exits only the inner loop.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int t = 0; for (mutable int a = 0; a < 3; a += 1) { for (mutable int b = 0; b < 9; b += 1) { if (b == 2) { break; } t += 1; } } Output.printLine(\"{t}\"); }"); // 3*2=6
                                                                                                                                                                                                                                                              // while-let drains an optional.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int? o = 7; while (var v = o) { Output.printLine(\"{v}\"); o = null; } Output.printLine(\"done\"); }");
    // break inside a for-in (the existing range loop) exits it.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int last = 0; for (int x in 1..=10) { if (x == 4) { break; } last = x; } Output.printLine(\"{last}\"); }"); // 3
                                                                                                                                                                                                          // continue inside a for-in skips one iteration.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int s = 0; for (int x in 1..=5) { if (x == 3) { continue; } s += x; } Output.printLine(\"{s}\"); }"); // 1+2+4+5=12
                                                                                                                                                                                                    // for(;;) terminated by break.
    agree("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { mutable int c = 0; for (;;) { c += 1; if (c == 3) { break; } } Output.printLine(\"{c}\"); }");
    // 3
}

#[test]
fn named_fn_ref_as_value_agrees() {
    // named fn defined BEFORE use
    agree("import Core.Output; function dbl(int x)->int{return x*2;} function twice(int x,(int)->int f)->int{return f(f(x));} #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{twice(2, dbl)}\"); }"); // 8
                                                                                                                                                                                                                                 // named fn defined AFTER use (forward reference)
    agree("import Core.Output; function apply(int x,(int)->int f)->int{return f(x);} function callsLater(int n)->int{ return apply(n, bump); } function bump(int x)->int{return x+5;} #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{callsLater(10)}\"); }");
    // 15
    // A bare named function bound to a `var`, then called THROUGH the local. The compiler infers
    // the local's `CTy::Fn` from the named-fn reference so the call dispatches via `CallValue`
    // (without the inference the VM rejected `f(5)` as "not a function").
    agree("import Core.Output; function dbl(int x)->int{return x*2;} #[Entry(kind: EntryKind.Cli)] function main()-> void { var f=dbl; Output.printLine(\"{f(5)}\"); }");
    // 10
}

#[test]
fn transpiles_lambda_literal_call_target() {
    let php = transpile_ok("package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{3 |> function(int v) => v + 100}\"); }");
    // DEC-255: `v` (int param) + `100` (int literal) → `__phorj_checked_add` (overflow faults).
    assert!(
        php.contains("(fn($v) => __phorj_checked_add($v, 100))(3)"),
        "{php}"
    );
}

#[test]
fn call_of_general_expression_callee_agrees_and_transpiles() {
    // Calling the result of a call — `adder()(41)` — a function-valued callee that is neither an
    // identifier, member, nor lambda literal. The checker accepts it and the interpreter ran it;
    // this guards the VM compiler + transpiler, which previously rejected it ("unsupported call
    // target") — a three-backend inconsistency on the byte-identity spine (Wave 1.4 audit).
    let src =
        "import Core.Output; function adder() -> (int) -> int { return function(int x) => x + 1; } \
               #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{adder()(41)}\"); }";
    agree(src); // interp ≡ VM  → 42
    let php = transpile_ok(&with_pkg(src));
    assert!(php.contains("(adder())(41)"), "{php}");
}

#[test]
fn higher_order_natives_agree() {
    // map / filter / reduce with inline lambdas (results shown via List.sum — PHP can't echo arrays).
    agree("import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main()-> void { var d=List.map([1,2,3], function(int x)=>x*2); Output.printLine(\"{List.sum(d)}\"); }"); // 12
    agree("import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main()-> void { var e=List.filter([1,2,3,4], function(int x)=>x%2==0); Output.printLine(\"{List.sum(e)}\"); }"); // 6
    agree("import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{List.reduce([1,2,3,4], 1, function(int a,int x)=>a*x)}\"); }"); // 24
                                                                                                                                                                                            // A lambda capturing an enclosing local, passed to a native (capture window parity, invariant #8).
    agree("import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main()-> void { var k=10; var s=List.map([1,2,3], function(int x)=>x*k); Output.printLine(\"{List.sum(s)}\"); }"); // 60
                                                                                                                                                                                                           // A bare NAMED function reference (zero-capture closure) passed straight to a native.
    agree("import Core.Output; import Core.List; function dbl(int x)->int{return x*2;} #[Entry(kind: EntryKind.Cli)] function main()-> void { var d=List.map([1,2,3], dbl); Output.printLine(\"{List.sum(d)}\"); }"); // 12
                                                                                                                                                                                                                      // RE-ENTRANCY: a native called from inside another native's closure (map nested in reduce's fn).
    agree("import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{List.reduce([1,2,3], 0, function(int a,int x)=>a + List.sum(List.map([x], function(int y)=>y*y)))}\"); }");
    // 14
}

#[test]
fn higher_order_native_closure_fault_agrees() {
    // A fault raised *inside* a closure run by a native must propagate byte-identically on both
    // backends (interpreter `call_closure` ⇄ VM re-entrant `call_closure_value`). Can't be a runnable
    // example (every example must produce identical Ok output) — lives here as a fault-parity case.
    agree_err("import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main()-> void { var d=List.map([1,2,3], function(int x)=>x/0); Output.printLine(\"{List.sum(d)}\"); }");
    // DivZero on both
}

#[test]
fn transpiles_higher_order_natives() {
    let php = transpile_ok("package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main()-> void { var d=List.map([1,2,3], function(int x)=>x*2); var e=List.filter(d, function(int x)=>x>2); Output.printLine(\"{List.reduce(e, 0, function(int a,int x)=>a+x)}\"); }");
    // DEC-255: `x*2` (int) → `__phorj_checked_mul`; `a+x` in reduce → `__phorj_checked_add`.
    assert!(
        php.contains("array_map(fn($x) => __phorj_checked_mul($x, 2),"),
        "{php}"
    );
    assert!(php.contains("array_values(array_filter("), "{php}");
    assert!(php.contains("array_reduce("), "{php}");
}

#[test]
fn generic_methods_agree() {
    // A generic method (`<T>` on a method of a non-generic class) inferred from arguments must run
    // byte-identically on both backends — the type variable is erased before either backend, like a
    // generic free function (M-RT generics-all). `identity` reused at three concrete types.
    agree("import Core.Output; class U { function id<T>(T x)->T { return x; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { var u=new U(); Output.printLine(\"{u.id(7)} {u.id(\\\"hi\\\")} {u.id(true)}\"); }"); // 7 hi true
                                                                                                                                                                                                                            // `T` inferred from a `List<T>` argument; the fallback shares it.
    agree("import Core.Output; class U { function firstOr<T>(List<T> xs, T d)->T { for (T x in xs) { return x; } return d; } } #[Entry(kind: EntryKind.Cli)] function main()-> void { var u=new U(); Output.printLine(\"{u.firstOr([10,20], -1)} {u.firstOr(new List<int>(), 99)}\"); }"); // 10 99
                                                                                                                                                                                                                                                                                           // A type parameter inside a function-typed parameter, and the closure invoked in the method body
                                                                                                                                                                                                                                                                                           // (exercises the VM's re-entrant closure path from inside a generic method).
    agree("import Core.Output; class U { function applyTwice<T>(T x, (T)->T f)->T { return f(f(x)); } } #[Entry(kind: EntryKind.Cli)] function main()-> void { var u=new U(); Output.printLine(\"{u.applyTwice(5, function(int v)=>v+1)}\"); }");
    // 7
}

#[test]
fn overloaded_free_functions_agree() {
    // M-RT overloading (dynamic multiple dispatch): the runtime argument types select the overload,
    // identically on both backends. Primitive overloads (disjoint by construction).
    agree("import Core.Output; \
           function d(int n)->string { return \"int:{n}\"; } \
           function d(string s)->string { return \"str:{s}\"; } \
           function d(bool b)->string { return \"bool:{b}\"; } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(d(42)); Output.printLine(d(\"hi\")); Output.printLine(d(true)); }");
    // Arity overloads.
    agree(
        "import Core.Output; \
           function add(int a)->int { return a; } \
           function add(int a, int b)->int { return a+b; } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{add(5)} {add(5,6)}\"); }",
    );
    // Class + interface overloads with most-specific dispatch: a `Circle` value picks `area(Circle)`,
    // a `Square` (only a `Shape`) picks the `area(Shape)` fallback — same choice on both backends.
    agree("import Core.Output; \
           interface Shape {} \
           class Circle implements Shape { constructor(public int r) {} } \
           class Square implements Shape { constructor(public int s) {} } \
           function area(Circle c)->int { return c.r*c.r*3; } \
           function area(Shape s)->int { return 0; } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { Circle c=new Circle(2); Square q=new Square(4); Output.printLine(\"{area(c)} {area(q)}\"); }");
}

#[test]
fn overloaded_methods_agree() {
    // M-RT overloading on class methods: the receiver's runtime argument types select the overload,
    // identically on both backends (the `this` receiver is excluded from the dispatch).
    agree("import Core.Output; \
           interface Shape {} \
           class Circle implements Shape { constructor(public int r) {} } \
           class Printer { \
             constructor(public string tag) {} \
             function show(int n)->string { return \"{this.tag}/int:{n}\"; } \
             function show(string s)->string { return \"{this.tag}/str:{s}\"; } \
             function show(Circle c)->string { return \"{this.tag}/circle:{c.r}\"; } \
           } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { Printer p=new Printer(\"P\"); \
             Output.printLine(p.show(7)); Output.printLine(p.show(\"hi\")); Output.printLine(p.show(new Circle(3))); }");
}

#[test]
fn overloaded_methods_return_type_agree() {
    // M-RT S2.2: method return-type overloading — a method may overload on return type alone
    // (identical params, distinct returns), resolved at compile time by a `<Type>` selector and
    // mangled per return type before any backend (no new Op/Value). Byte-identical on both backends
    // AND real PHP — and the program actually RUNS (output asserted, not merely backend agreement).
    agree_out_php(
        "import Core.Output; \
           class Config { \
             constructor(public string tag) {} \
             function read(string k)->int { return 42; } \
             function read(string k)->bool { return true; } \
             function read(string k)->string { return \"{this.tag}:{k}\"; } \
           } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { Config c=new Config(\"C\"); \
             int i = <int>c.read(\"a\"); bool b = <bool>c.read(\"b\"); string s = <string>c.read(\"c\"); \
             Output.printLine(\"{i} {b} {s}\"); }",
        "42 true C:c\n",
        "method_return_overload_basic",
    );
    // The selector also works directly in an interpolation (no surrounding typed sink) and on a
    // `this`-receiver from inside another method — both resolve to distinct mangled methods.
    agree_out_php(
        "import Core.Output; \
           class Box { \
             constructor(public int v) {} \
             function get()->int { return this.v; } \
             function get()->string { return \"v={this.v}\"; } \
             function describe()->string { return <string>this.get(); } \
           } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { Box b=new Box(9); \
             Output.printLine(\"{<int>b.get()} / {b.describe()}\"); }",
        "9 / v=9\n",
        "method_return_overload_this_and_interp",
    );
}

#[test]
fn an_ambiguous_overloaded_call_is_refused_by_the_check() {
    // `Both` satisfies A and B, so `pick(b, b)` fits both overloads and neither is more specific: the
    // call is chosen when the program is checked, so it is refused there.
    let src = with_pkg(
        "import Core.Output; \
               interface A {} interface B {} \
               class Both implements A, B { constructor(public int v) {} } \
               function pick(A x, B y)->int { return 1; } \
               function pick(B x, A y)->int { return 2; } \
               #[Entry(kind: EntryKind.Cli)] function main()-> void { Both b=new Both(0); Output.printLine(\"{pick(b, b)}\"); }",
    );
    let err = cli::cmd_check(&src).expect_err("two overloads fit");
    assert!(err.contains("E-OVERLOAD-AMBIGUOUS"), "{err}");
}

#[test]
fn generic_method_result_echoing_param_is_vm_operand() {
    // S2.1 (methods): a generic method whose result is exactly one of its own params
    // (`pick<T>(T a, T b) -> T`) erases to `mixed`/`Other`, but its call result is a specialized
    // arithmetic operand on the VM — recovered from the echoed argument — so `u.pick(7, 8) + 1` runs
    // byte-identically. Without the fix the VM rejected (`cannot infer numeric type`) what the
    // interpreter accepts — a interp↔VM parity break (the documented CTy-operand trap).
    agree_out_php(
        "import Core.Output; \
           class U { constructor() {} function pick<T>(T a, T b)->T { return a; } } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { U u=new U(); int n = u.pick(7, 8) + 1; Output.printLine(\"{n}\"); }",
        "8\n",
        "generic_method_echo_first_arg",
    );
    // The echoed argument may be the SECOND param, and the operand may be a float — both recover.
    agree_out_php(
        "import Core.Output; \
           class U { constructor() {} function snd<T>(T a, T b)->T { return b; } } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { U u=new U(); float f = u.snd(1.0, 2.5) * 2.0; Output.printLine(\"{f}\"); }",
        "5\n",
        "generic_method_echo_second_arg_float",
    );
}

#[test]
fn generic_class_member_results_are_vm_operands() {
    // S2.1-broad: a generic method returning the CLASS type parameter via a field (`box.get()`), and a
    // generic FIELD read (`box.value`), both erase to `mixed` statically — yet their results are
    // specialized arithmetic operands on the VM, recovered from the checker's reified-operand
    // side-table. Without it the VM rejected (`cannot infer numeric type`) what the interpreter
    // accepts — a interp↔VM parity break (the documented CTy-operand trap).
    agree_out_php(
        "import Core.Output; \
           class Box<T> { constructor(public T value) {} function get()->T { return this.value; } } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { Box<int> b=new Box(10); \
             int viaMethod = b.get() + 1; int viaField = b.value + 2; \
             Output.printLine(\"{viaMethod} {viaField}\"); }",
        "11 12\n",
        "generic_class_member_operands",
    );
    // A generic method returning a `List<T>` (element read through it) and a float field — the operand
    // recovery descends container and float types alike.
    agree_out_php(
        "import Core.Output; import Core.List; \
           class Bag<T> { constructor(public List<T> items) {} function all()->List<T> { return this.items; } } \
           #[Entry(kind: EntryKind.Cli)] function main()-> void { Bag<int> g=new Bag([4, 5, 6]); \
             int s = List.sum(g.all()) + 1; Output.printLine(\"{s}\"); }",
        "16\n",
        "generic_method_list_return_operand",
    );
}

#[test]
fn transpiles_generic_method_to_mixed() {
    // A generic method erases to `mixed`-typed PHP (params and return), exactly as a generic free
    // function does; `List<T>` → `array`, `(T)->T` → `\Closure`. No type variable reaches the output.
    let php = transpile_ok("package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; class U { function id<T>(T x)->T { return x; } function applyTwice<T>(T x, (T)->T f)->T { return f(f(x)); } } #[Entry(kind: EntryKind.Cli)] function main()-> void { var u=new U(); var n = u.id(1); var m = u.applyTwice(2, function(int v)=>v+1); }");
    assert!(php.contains("function id(mixed $x): mixed"), "{php}");
    assert!(
        php.contains("function applyTwice(mixed $x, \\Closure $f): mixed"),
        "{php}"
    );
}

#[test]
fn escaping_and_nested_lambdas_agree() {
    // A closure that ESCAPES its defining frame: a named function returns a lambda capturing its
    // param, then it is called after the function has returned. Captures live in the closure's Rc,
    // so both backends must agree. (Guards the trailing-lambda-block layout: a lambda defined in a
    // function *before* `main` must not shift `main`'s entry index.)
    agree("import Core.Output; function mk(int a)->(int)->int{ return function(int b)=>a+b; } #[Entry(kind: EntryKind.Cli)] function main()-> void { var f=mk(10); Output.printLine(\"{f(5)}\"); }"); // 15
                                                                                                                                                                                                      // Escaping closure capturing a `var` local of the enclosing function (not a param).
    agree("import Core.Output; function mk(int z)->(int)->int{ var a=z*2; return function(int b)=>a+b; } #[Entry(kind: EntryKind.Cli)] function main()-> void { var f=mk(10); Output.printLine(\"{f(5)}\"); }"); // 25
                                                                                                                                                                                                                 // Lexically NESTED lambda: a lambda whose body defines and returns another capturing lambda.
    agree("import Core.Output; function mk(int a)->(int)->int{ var outer=function(int b)->(int)->int{ return function(int c)=>a+b+c; }; return outer(a); } #[Entry(kind: EntryKind.Cli)] function main()-> void { var f=mk(100); Output.printLine(\"{f(11)}\"); }"); // 100+100+11 = 211
                                                                                                                                                                                                                                                                     // Two functions defined before `main`, the first bearing a lambda — exercises the entry-index
                                                                                                                                                                                                                                                                     // and Op::Call stability under the trailing-lambda block (a regression would call the wrong fn).
    agree("import Core.Output; function a(int x)->int{ var inc=function(int n)=>n+1; return inc(x); } function b(int x)->int{ return x*10; } #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{a(4)} {b(4)}\"); }");
    // 5 40
    // A lambda inside a METHOD body (capturing a method param) — the constructor/method compile
    // loops number their lambdas from the same trailing block, so this guards that path too.
    agree("import Core.Output; class Box { constructor(public int v) {} function scaledBy(int k)->int{ var f=function(int x)->int{ return x*k; }; return f(this.v); } } #[Entry(kind: EntryKind.Cli)] function main()-> void { var b=new Box(7); Output.printLine(\"{b.scaledBy(3)}\"); }");
    // 21
}

#[test]
fn html_literal_sugar_agrees() {
    // Core.Html Wave 3 — `html"…"` desugars to html.raw/html.text/html.concat, all of which are
    // already byte-identical across backends, so the sugar inherits parity. (interp ≡ VM here; the
    // glob test below adds run ≡ php on examples/guide/html.phg.)
    // A string hole auto-escapes; literal chunks pass through.
    agree(
        r#"import Core.Output; import Core.Html; #[Entry(kind: EntryKind.Cli)] function main()-> void { var n="a&<b>"; Output.printLine(Html.render(html"<h1>{n}</h1>")); }"#,
    ); // <h1>a&amp;&lt;b&gt;</h1>
       // A primitive hole stringifies then escapes.
    agree(
        r#"import Core.Output; import Core.Html; #[Entry(kind: EntryKind.Cli)] function main()-> void { var n=42; Output.printLine(Html.render(html"<p>{n}</p>")); }"#,
    ); // <p>42</p>
       // An Html hole embeds verbatim (no double-escape).
    agree(
        r#"import Core.Output; import Core.Html; #[Entry(kind: EntryKind.Cli)] function main()-> void { var inner=Html.text("a&b"); Output.printLine(Html.render(html"<div>{inner}</div>")); }"#,
    ); // <div>a&amp;b</div>
       // A nested html"…" as an Html hole — recursion through resolve_html.
    agree(
        r#"import Core.Output; import Core.Html; #[Entry(kind: EntryKind.Cli)] function main()-> void { var n="x"; var inner=html"<b>{n}</b>"; Output.printLine(Html.render(html"<p>{inner}</p>")); }"#,
    ); // <p><b>x</b></p>
       // Multi-line literal (spans lines for free, like a plain string).
    agree("import Core.Output; import Core.Html; #[Entry(kind: EntryKind.Cli)] function main()-> void { var n=\"z\"; Output.printLine(Html.render(html\"<ul>\n  <li>{n}</li>\n</ul>\")); }");
    // A literal with no holes is still Html.
    agree(
        r#"import Core.Output; import Core.Html; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(Html.render(html"<hr/>")); }"#,
    ); // <hr/>
}

#[test]
fn html_literal_bad_hole_rejected_by_both() {
    // A non-renderable hole type (an enum value) is `E-HTML-HOLE` — rejected on both backends.
    refused(
        r#"import Core.Html; enum E { A() } #[Entry(kind: EntryKind.Cli)] function main()-> void { var p = html"<h1>{new A()}</h1>"; }"#,
        "E-HTML-HOLE",
    );
    // `html"…"` without `import Core.Html;` is `E-HTML-IMPORT` — rejected on both backends.
    refused(
        r#"#[Entry(kind: EntryKind.Cli)] function main()-> void { var p = html"<h1>x</h1>"; }"#,
        "E-HTML-IMPORT",
    );
}

#[test]
fn transpiles_html_literal_to_kernel_calls() {
    // The desugaring targets only Wave-1/2 natives, so the PHP is the kernel emission: literal
    // chunks as strings, a string hole through htmlspecialchars(ENT_QUOTES), all joined by implode.
    let php = transpile_ok(
        r#"package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Html; #[Entry(kind: EntryKind.Cli)] function main()-> void { var n="x"; Output.printLine(Html.render(html"<h1>{n}</h1>")); }"#,
    );
    assert!(php.contains("implode('', ["), "{php}");
    assert!(
        php.contains("htmlspecialchars($n, ENT_QUOTES, 'UTF-8')"),
        "{php}"
    );
}

#[test]
fn named_tag_helpers_agree() {
    // Core.Html Option 1 — `html.<tag>(attrs, children)` bakes the tag, byte-identical to el/void_el,
    // so it inherits parity. (interp ≡ VM here; the glob test adds run ≡ php on the guide example.)
    // Content element: attribute value escaped, text child escaped.
    agree(
        r#"import Core.Output; import Core.Html; import Core.Html.Attr; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(Html.render(Html.a([Html.attribute("href","/?x=1&y=2")],[Html.text("A & B")]))); }"#,
    ); // <a href="/?x=1&amp;y=2">A &amp; B</a>
       // Empty attr list built with `new List<Attr>()` (DEC-214); tags nest.
    agree(
        r#"import Core.Output; import Core.Html; import Core.Html.Attr; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(Html.render(Html.ul(new List<Attr>(),[Html.li(new List<Attr>(),[Html.text("x")])]))); }"#,
    ); // <ul><li>x</li></ul>
       // A void (self-closing) element.
    agree(
        r#"import Core.Output; import Core.Html; import Core.Html.Attr; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(Html.render(Html.hr(new List<Attr>()))); }"#,
    ); // <hr/>
       // A tag helper and the equivalent el() call produce identical bytes.
    agree(
        r#"import Core.Output; import Core.Html; import Core.Html.Attr; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(Html.render(Html.p(new List<Attr>(),[Html.text("hi")]))); Output.printLine(Html.render(Html.element("p",new List<Attr>(),[Html.text("hi")]))); }"#,
    ); // <p>hi</p>\n<p>hi</p>
}

#[test]
fn transpiles_named_tag_to_baked_php() {
    // A named tag erases to the same baked closure the kernel uses, with the tag compiled in (no $t).
    let php = transpile_ok(
        r#"package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Html; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(Html.render(Html.div(new List<Attr>(),[Html.text("x")]))); }"#,
    );
    assert!(php.contains("'<div'"), "{php}");
    assert!(php.contains("'</div>'"), "{php}");
}

// ── M7: the PHP oracle — the third correctness leg ───────────────────────────────────────────────
// `interp ≡ VM` is gated by every test above. This gates `run ≡ php` (⇒ all three byte-identical):
// the transpiled PHP, executed by a real `php`, must print exactly what the interpreter prints.
// Gating contract (closes P0-ROOT — no more self-skip-to-PASS):
//   PHORJ_REQUIRE_PHP=1 → a missing php FAILS the test (CI / enforced mode).
//   unset/empty          → a missing php skips LOUDLY (dev convenience), never a silent green.
// Optional PHORJ_PHP=<path> overrides the php binary (non-PATH installs).
// Scope: stdout-parity over runnable (`Ok`) examples + projects. Fault classes (overflow, OOB,
// range-too-large) stay `interp ≡ VM` `agree_err` above — they are not runnable examples.

/// Resolve the php binary: `PHORJ_PHP` override, else `php` on PATH if `--version` succeeds.
fn php_bin() -> Option<String> {
    // `PHORJ_SKIP_PHP=1` forces the deterministic Rust-only gate (run == vm, no oracle)
    // regardless of what `php` is on PATH — set by the pre-commit hook. The full PHP-oracle spine
    // check moves to pre-push (`PHORJ_REQUIRE_PHP=1` against the 8.6 oracle; CI's `gate-php85` the 8.5 floor).
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = Command::new(&cand)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    ok.then_some(cand)
}

/// The fails-not-skips gate. `Some(php)` ⇒ run; `None` ⇒ caller returns (loud skip). Under
/// `PHORJ_REQUIRE_PHP=1` a missing php panics instead of skipping.
fn php_or_gate(test: &str) -> Option<String> {
    if let Some(p) = php_bin() {
        return Some(p);
    }
    assert!(
        std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
        "{test}: php required (PHORJ_REQUIRE_PHP=1) but not found on PATH or $PHORJ_PHP"
    );
    eprintln!("SKIP {test}: php not found — set PHORJ_REQUIRE_PHP=1 to make this a failure");
    None
}

/// The `php` flags for a hermetic oracle run. `-n` ignores php.ini (so a machine's ini can't perturb
/// output), but `-n` *also* disables ini-loaded **shared** extensions — and decimal transpile emits
/// BCMath (`bcadd`/`bcmul`/…), which is a shared extension on most builds (notably CI's `setup-php`,
/// where it lives in `conf.d/` that `-n` skips). `-n` still honors `-d` directives, so we load bcmath
/// explicitly. Probe once: if bcmath is already present under bare `-n` (compiled-in, as on phpbrew
/// builds) no `-d` is needed; otherwise add `-d extension=bcmath`, which loads the shared `.so` from
/// the compiled-default extension_dir. This is the one deliberate exception to the "`-n` =
/// extension-free" contract — decimal money math fundamentally needs arbitrary-precision integers, and
/// BCMath is PHP's standard provider. (Fixes the CI oracle failure on `php -n` without bcmath.)
/// `dom` is the second (DEC-469, the HTML parse surface transpiles to `Dom\HTMLDocument`): compiled in
/// by the official images, shared on Debian/Ubuntu builds (`php8.x-xml`), so it is probed the same way.
fn php_n_args(php: &str) -> &'static [&'static str] {
    static ARGS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    ARGS.get_or_init(|| hermetic_php_args(php)).as_slice()
}

/// The extensions the oracle needs beyond `php -n`'s compiled-in set: each one already present under
/// bare `-n` needs nothing, each one absent is named with `-d extension=`. `display_errors=stderr` keeps
/// stdout clean even if a `.so` can't be found on some build — a startup warning then goes to stderr
/// (and an actually-missing extension still fatals loudly), never polluting the stdout the oracle compares.
fn hermetic_php_args(php: &str) -> Vec<&'static str> {
    let builtin = |ext: &str| {
        Command::new(php)
            .args([
                "-n",
                "-r",
                &format!("exit(extension_loaded('{ext}') ? 0 : 1);"),
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    let missing: Vec<&'static str> = [("bcmath", "extension=bcmath"), ("dom", "extension=dom")]
        .into_iter()
        .filter(|(ext, _)| !builtin(ext))
        .map(|(_, d)| d)
        .collect();
    let mut args = vec!["-n"];
    if !missing.is_empty() {
        args.extend(["-d", "display_errors=stderr"]);
        for d in missing {
            args.extend(["-d", d]);
        }
    }
    args
}

/// The oracle's hermetic `php -n` must carry `dom` (DEC-469: the HTML parse surface transpiles to
/// `Dom\HTMLDocument`), whether the build compiles it in (the official images) or ships it shared
/// (Debian/Ubuntu `php8.x-xml`, CI's setup-php), exactly as it carries bcmath for `decimal`.
#[test]
fn the_hermetic_oracle_carries_bcmath_and_dom() {
    let Some(php) = php_or_gate("the_hermetic_oracle_carries_bcmath_and_dom") else {
        return;
    };
    let out = Command::new(&php)
        .args(php_n_args(&php))
        .args([
            "-r",
            "echo function_exists('bcadd') ? 'bc' : '-', class_exists('Dom\\HTMLDocument') ? 'dom' : '-';",
        ])
        .output()
        .expect("spawn php");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "bcdom",
        "php -n with {:?}; stderr: {}",
        php_n_args(&php),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Write `php_src` to a per-label temp file (no collision under parallel `cargo test`), run it with
/// `php -n` (ignore php.ini → hermetic; notices go to stderr, we read stdout), return its stdout.
fn run_php(php: &str, php_src: &str, label: &str) -> String {
    let safe: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let path = std::env::temp_dir().join(format!("phorj_oracle_{}_{safe}.php", std::process::id()));
    std::fs::write(&path, php_src).expect("write temp php");
    let out = Command::new(php)
        .args(php_n_args(php))
        .arg(&path)
        .output()
        .expect("spawn php");
    let _ = std::fs::remove_file(&path);
    assert!(
        out.status.success(),
        "php exited non-zero for {label}:\n{}\n--- transpiled php ---\n{php_src}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 php stdout")
}

/// Batch-1 B: `main`'s `int` return is the process exit code on ALL three legs — `run`, the VM, and
/// the transpiled PHP — with byte-identical stdout. `run_php` asserts a zero exit, so this drives php
/// directly to read the non-zero status.
#[test]
fn main_exit_code_is_byte_identical_across_backends() {
    let src = "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n\
               #[Entry(kind: EntryKind.Cli)] function main(): int {\n    Output.printLine(\"x\");\n    return 7;\n}";
    let run = cmd_treewalk_exit(src).expect("run ok");
    let vm = cmd_run_exit(src).expect("vm ok");
    assert_eq!(run, vm, "interp vs VM (stdout, exit)");
    assert_eq!(run, ("x\n".to_string(), 7));
    if let Some(php) = php_or_gate("main_exit_code") {
        let php_src = cli::cmd_transpile(src).expect("transpile ok");
        let path = std::env::temp_dir().join("phorj_exitcode_oracle.php");
        std::fs::write(&path, &php_src).expect("write php");
        let out = Command::new(&php)
            .args(php_n_args(&php))
            .arg(&path)
            .output()
            .expect("spawn php");
        let _ = std::fs::remove_file(&path);
        assert_eq!(out.status.code(), Some(7), "php exit code\n{php_src}");
        assert_eq!(
            String::from_utf8(out.stdout).expect("utf-8"),
            "x\n",
            "php stdout\n{php_src}"
        );
    }
}

/// Batch-1 D: a class-`static` `main(): int` entry is byte-identical across all three legs, and its
/// `int` return is the process exit code. The transpiled PHP bootstraps `App::main()` (not
/// `\Main\main()`); `run_php` asserts exit-0, so php is driven directly to read the non-zero status.
#[test]
fn class_static_main_exit_code_is_byte_identical_across_backends() {
    let src = "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n\
               class App {\n  #[Entry(kind: EntryKind.Cli)] static function main(): int {\n    Output.printLine(\"x\");\n    return 7;\n  }\n}";
    let run = cmd_treewalk_exit(src).expect("run ok");
    let vm = cmd_run_exit(src).expect("vm ok");
    assert_eq!(run, vm, "interp vs VM (stdout, exit)");
    assert_eq!(run, ("x\n".to_string(), 7));
    if let Some(php) = php_or_gate("class_static_main_exit_code") {
        let php_src = cli::cmd_transpile(src).expect("transpile ok");
        let path = std::env::temp_dir().join("phorj_classmain_oracle.php");
        std::fs::write(&path, &php_src).expect("write php");
        let out = Command::new(&php)
            .args(php_n_args(&php))
            .arg(&path)
            .output()
            .expect("spawn php");
        let _ = std::fs::remove_file(&path);
        assert_eq!(out.status.code(), Some(7), "php exit code\n{php_src}");
        assert_eq!(
            String::from_utf8(out.stdout).expect("utf-8"),
            "x\n",
            "php stdout\n{php_src}"
        );
    }
}

/// M-RT S6b.4 — the `rename` resolution clause lowers to PHP `T::m insteadof …; T::m as n;`. The
/// guide example exercises `use`; this gates the `rename` path (the trickier emission — `as` alone
/// does not remove the original method, so an `insteadof` for the remaining winner is also required)
/// end-to-end through real PHP, asserting the transpiled output equals the interpreter's.
#[test]
fn s6b_rename_decomposition_matches_php() {
    let Some(php) = php_or_gate("s6b_rename_decomposition_matches_php") else {
        return;
    };
    let src = with_pkg(
        r#"import Core.Output;
open class Swimmer { open function move() -> string { return "swims"; } }
open class Flyer { open function move() -> string { return "flies"; } }
class Duck extends Swimmer, Flyer {
    use Swimmer.move;
    rename Flyer.move as glide
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Duck d = new Duck();
    Output.printLine(d.move());
    Output.printLine(d.glide());
}"#,
    );
    let expected = cmd_treewalk(&src).expect("interpreter runs");
    let php_src = cli::cmd_transpile(&src).expect("transpiles");
    assert!(
        php_src.contains("insteadof") && php_src.contains("as public glide"),
        "expected insteadof + as in:\n{php_src}"
    );
    assert_eq!(
        run_php(&php, &php_src, "s6b_rename"),
        expected,
        "PHP ≠ interpreter for the rename decomposition"
    );
}

/// Every runnable single-file example: transpiled PHP run by `php` prints exactly what `cmd_treewalk`
/// (the interpreter) prints. Globbed like `all_examples_match_between_backends`, so a new example is
/// auto-gated. A non-`Ok` example is skipped here (it's gated by the interp ≡ VM glob); the oracle is
/// stdout-parity on success only.
#[test]
fn all_examples_transpile_and_match_php() {
    let Some(php) = php_or_gate("all_examples_transpile_and_match_php") else {
        return;
    };
    let mut files = Vec::new();
    collect_phg(std::path::Path::new("examples"), &mut files);
    files.sort();
    assert!(files.len() >= 3, "expected examples, found {}", files.len());
    let mut tally = CorpusTally::new("php-oracle");
    for path in &files {
        let label = path.display().to_string();
        let src = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {label}: {e}"));
        // Quarantined (ambient-environment) example — not byte-identity-gated against PHP (see
        // `uses_impure_native`); covered by tests/process.rs under a controlled environment.
        if uses_impure_native(&src) {
            tally.skip("impure/quarantined", path);
            continue;
        }
        // Same feature-gate skip as the interp ≡ VM gate. Before K4 this gate had none, so under the
        // default features of the time `http-client/fetch.phg` failed `E-EXTENSION-DISABLED` here and
        // vanished into a silent "non-runnable" `continue` — the one file that arm ever caught.
        if uses_unavailable_gated_module(&src) {
            tally.skip(FEATURE_GATED, path);
            continue;
        }
        let expected = match cmd_treewalk(&src) {
            Ok(o) => o,
            // Unreachable at HEAD: the interp ≡ VM gate asserts every non-impure, non-gated example
            // RUNS. A file reaching here means the two gates discover or classify differently — a
            // finding, never a skip bucket.
            Err(e) => panic!(
                "{label} does not run on the interpreter, yet the interp ≡ VM gate did not catch it \
                 (the gates' discovery or skip predicates drifted): {e}"
            ),
        };
        let php_src = match cli::cmd_transpile(&src) {
            Ok(php) => php,
            // Green-thread concurrency (M6 W4) has NO PHP target (`E-CONCURRENCY-NO-PHP`) — PHP has no
            // green threads and a synchronous lowering would diverge from the VM, so a `spawn`/channel
            // example is QUARANTINED from the oracle exactly like the ambient-environment impure
            // modules. The interp ≡ VM glob still gates it byte-identically.
            Err(e) if e.contains("E-CONCURRENCY-NO-PHP") => {
                tally.skip("concurrency/quarantined", path);
                continue;
            }
            // `#[UncheckedOverflow]` (Core.Runtime.Integer.UncheckedOverflow) wrapping int arithmetic has NO PHP target
            // (`E-TRANSPILE-UNCHECKED`, §14 LADDER) — PHP overflows int→float, which would diverge from
            // the VM's two's-complement wrap. Quarantined from the oracle like `spawn`; interp ≡ VM still
            // gates it byte-identically.
            Err(e) if e.contains("E-TRANSPILE-UNCHECKED") => {
                tally.skip("unchecked/quarantined", path);
                continue;
            }
            // NATIVE-ONLY ladder modules (§14 case 2 — `E-TRANSPILE-DB`, `E-TRANSPILE-MAIL`, …):
            // transpile refuses BY DESIGN (disclosed, register-recorded exclusions), so their
            // examples are oracle-quarantined here exactly like concurrency; the interp ≡ VM glob (or
            // the module's own fixture suite) still gates them byte-identically. The `E-TRANSPILE-`
            // prefix is reserved for deliberate ladder artifacts, so this arm can never hide an
            // accidental transpiler regression (those surface as other codes → the panic below).
            Err(e) if e.contains("E-TRANSPILE-") => {
                tally.skip("native-only ladder module", path);
                continue;
            }
            // A transpiler feature the backend explicitly defers (e.g. literal `match` patterns,
            // expr-position `match`, `is` — all scheduled for M11). This is NOT a silent skip: it's
            // logged + counted, and a genuine transpile regression (any other error) still panics.
            // As M11 implements each construct, the deferral error disappears and the example
            // auto-enrolls in the oracle with no test edit.
            Err(e) if e.contains("not yet supported") => {
                eprintln!("DEFER {label}: {e} (M11 transpiler gap — oracle-skipped)");
                tally.skip("deferred (M11 transpiler gap)", path);
                continue;
            }
            Err(e) => panic!("transpile {label}: {e}"),
        };
        let got = run_php(&php, &php_src, &label);
        assert_eq!(got, expected, "PHP ≠ interpreter for example {label}");
        tally.ran(path);
    }
    // The old summary printed `files.len() - deferred` as "examples gated" — it counted every silent
    // skip (impure, non-runnable, quarantined) as gated, over-reporting by 20+ [K4, 2026-09-02].
    tally.finish(
        PHP_ORACLE_RUN_FLOOR,
        PHP_ORACLE_EXPECTED_SKIPS,
        FEATURE_GATED,
    );
}

/// Every multi-file example project: the namespaced transpile (`namespace …{}` + `\Main\main()`
/// bootstrap — a distinct emit path from the flat single-file one) run by `php` must match the
/// interpreter's output. Assembled through `loader::load`, mirroring `all_example_projects_match…`.
#[test]
fn all_example_projects_transpile_and_match_php() {
    let Some(php) = php_or_gate("all_example_projects_transpile_and_match_php") else {
        return;
    };
    let mut projects = Vec::new();
    collect_projects(std::path::Path::new("examples"), &mut projects);
    projects.sort();
    assert!(
        !projects.is_empty(),
        "expected an example project, found none"
    );
    for project in &projects {
        let entry = find_main_phg(project);
        let label = project.display().to_string();
        let unit = loader::load(&entry).unwrap_or_else(|e| panic!("load {label}: {e}"));
        let expected = cli::treewalk_program(&unit).unwrap_or_else(|e| panic!("run {label}: {e}"));
        let php_src = cli::transpile_program(&unit.program, &unit.diag_src)
            .unwrap_or_else(|e| panic!("transpile {label}: {e}"));
        let got = run_php(&php, &php_src, &label);
        assert_eq!(got, expected, "PHP ≠ interpreter for project {label}");
    }
}

/// The tier-1 PHP function surface the transpiler is PERMITTED to emit: PHP core + standard + PCRE
/// (`preg_*`, non-removable since 7.3) + JSON (core since 8.0) + the ONE sanctioned shared extension
/// **BCMath** (`bc*`, loaded via `-d extension=bcmath` in `php_n_args`/ci.yml). This is the allowlist
/// the emission-layer guard enforces DEFAULT-DENY: anything not here (and not locally defined / a PHP
/// construct) fails the gate. Add a name ONLY when the transpiler legitimately emits it AND it is
/// core/PCRE/JSON/BCMath; a NEW shared extension beyond BCMath ALSO needs ci.yml `extensions:` +
/// `php_n_args` (see the transpile hermetic-extension policy).
const TIER1_PHP: &[&str] = &[
    // filesystem + stream (ext/standard, always compiled — DEC-313 `__phorj_fs_*`, DEC-317
    // `__phorj_log_*`, DEC-658 `__phorj_proc_which`; hermetic under `php -n`)
    "clearstatcache",
    "fileperms",
    "fwrite",
    "is_dir",
    "is_file",
    "is_link",
    "is_writable",
    // G11 (DEC-743, DEC-744): `Process.workingDirectory` and the `__phorj_fs_real_path` walk
    "getcwd",
    "is_executable",
    "readlink",
    "mkdir",
    "rmdir",
    "scandir",
    "sys_get_temp_dir",
    // string (ext/standard) — the DEC-317 `__phorj_log_ord` variant-class basename extraction.
    "strrchr",
    // process (ext/standard) — the DEC-329.4 processor tail (`pid=` on opted-in log lines).
    "getmypid",
    // arrays / iterables
    "array_chunk",
    // core since 8.1 (transpile floor is 8.5); used by the DEC-238 __phorj_debug_render twin.
    "array_is_list",
    "array_column",
    "array_diff",
    "array_diff_key",
    "array_fill",
    "array_filter",
    "array_flip",
    "array_intersect",
    "array_intersect_key",
    "array_key_exists",
    "array_key_last",
    "array_keys",
    "array_map",
    "array_merge",
    "array_pop",
    "array_push",
    "array_reduce",
    // `Map.merge` (row 5p): keeps int keys where `array_merge` renumbers them. ext/standard,
    // present under `php -n` [Verified 2026-09-25: `function_exists` + ReflectionFunction → standard].
    "array_replace",
    "array_reverse",
    "array_search",
    "array_shift",
    "array_product",
    "array_slice",
    "array_sum",
    "array_unique",
    "array_unshift",
    "array_values",
    "count",
    "end",
    "in_array",
    "ksort",
    "sort",
    "uasort",
    "usort",
    // math / numeric
    "abs",
    "acos",
    "acosh",
    "asin",
    "asinh",
    "atan",
    "atan2",
    "atanh",
    "ceil",
    "cos",
    "cosh",
    "deg2rad",
    "exp",
    "expm1",
    "fdiv",
    "floor",
    "fmod",
    "hypot",
    "intdiv",
    "log",
    "log10",
    "log1p",
    "max",
    "min",
    "pow",
    "rad2deg",
    "range",
    "rewind",
    "round",
    "sin",
    "sinh",
    "sqrt",
    "tanh",
    "tan",
    // bcmath (sanctioned, -d-loaded)
    "bcadd",
    "bccomp",
    "bcdiv",
    "bcmod",
    "bcmul",
    "bcpow",
    "bcsub",
    // strings (core/standard)
    "chr",
    "explode",
    "htmlspecialchars",
    "implode",
    "lcfirst",
    "ltrim",
    "number_format",
    "ord",
    "rtrim",
    // SPL is always compiled in (it cannot be disabled since PHP 5.3) and answers under `php -n`;
    // `__phorj_eq` keys its cycle guard on it so an instance-chain compare stays linear (DEC-557).
    "spl_object_id",
    "sprintf",
    "str_contains",
    "str_ends_with",
    "str_getcsv",
    "str_pad",
    "str_repeat",
    // DEC-243: PHP-parity string-distance builtins (both PHP ≥4, always present).
    "levenshtein",
    "similar_text",
    // DEC-256: `String.codepoints`' pure-PHP UTF-8 byte decode (core, no extension).
    "unpack",
    // R9-K3: `__phorj_float` reads a double's bits (`pack("E", …)`) to spot a power of two (core).
    "pack",
    // DEC-281 `Core.Input`: the stdin legs — all core/standard, no ini extension
    // (`stream_isatty` is core since PHP 7.2; STDIN is the CLI SAPI constant).
    "defined",
    "fgets",
    "function_exists",
    "stream_get_contents",
    "stream_isatty",
    "addcslashes",
    "str_replace",
    "str_split",
    "str_starts_with",
    "strcasecmp",
    "strcmp",
    "stripos",
    "strlen",
    "strpbrk",
    "strpos",
    "strrpos",
    "strtolower",
    // core standard; the DEC-238 debug-quote escape table.
    // FN-STR `String.soundex`. ext/standard/soundex.c, always compiled in — not an ini extension.
    "soundex",
    // Four FN-STR rows (developer-named 2026-09-04). All ext/standard/string.c, always compiled
    // in; str_increment/str_decrement are PHP 8.3+, and the transpile floor is 8.5.
    "strspn",
    // The JSON NUL-key retry's byte scan (`__phorj_json_prefix_keys`): ext/standard, always compiled in.
    "strcspn",
    "str_increment",
    "str_decrement",
    // DEC-472 `__phorj_proc_run`. All ext/standard, always compiled in — no ini extension.
    "proc_open",
    "proc_get_status",
    "proc_terminate",
    "proc_close",
    "stream_select",
    "stream_set_blocking",
    "strtr",
    // DEC-487 `__phorj_sleep`. ext/standard, always compiled in — NOT an ini extension.
    "usleep",
    // DEC-204 `Runtime.onShutdown`. ext/standard (basic_functions), always compiled in — it is how
    // PHP itself registers shutdown callbacks and needs no extension. It covers the normal-exit half
    // of DEC-497; the signal half would need `pcntl`, which stays forbidden and is disclosed instead.
    "register_shutdown_function",
    "strtoupper",
    "substr",
    // core standard (ext/standard, no shared extension): the DEC-331 s2 `__phorj_http_*` helpers —
    // hexdec for %XX decode, tmpfile for the body spill store.
    "hexdec",
    "tempnam",
    "sys_get_temp_dir",
    "tmpfile",
    "substr_count",
    "trim",
    "ucfirst",
    "ucwords",
    // encoding / URL (core standard)
    "base64_decode",
    "base64_encode",
    "bin2hex",
    "hex2bin",
    "rawurldecode",
    "rawurlencode",
    "urldecode",
    "urlencode",
    // filesystem / path / env (core; used by impure Core.File/Core.Env examples, not oracle-gated)
    "basename",
    "copy",
    "dirname",
    "file_exists",
    "file_get_contents",
    // DEC-348 advisory locking — all four are core (no extension), same tier as the file_* family.
    "fopen",
    "feof",
    "fclose",
    "flock",
    "is_readable",
    // DEC-347 streaming line reads — core, same tier.
    "fread",
    "fseek",
    "fgets",
    // R3 durable writes and the process lock — all ext/standard (checked under `php -n`).
    "chmod",
    "fflush",
    // the copy twins, in `std::fs::copy`'s order (open private, set the mode, then write)
    "stream_copy_to_stream",
    "umask",
    "fstat",
    "fsync",
    "ftruncate",
    "lstat",
    "realpath",
    "file_put_contents",
    "filesize",
    "getenv",
    "pathinfo",
    "rename",
    "unlink",
    // hash (core, non-disableable since 7.4) + password (core)
    "hash",
    "hash_equals",
    "hash_hkdf",
    "hash_hmac",
    "hash_pbkdf2",
    "md5",
    "password_verify",
    "sha1",
    // PCRE (always compiled)
    "preg_match",
    "preg_match_all",
    "preg_quote",
    "preg_replace",
    "preg_replace_callback",
    "preg_split",
    // DEC-461: the regex helpers surface every PCRE error as a fault (`__phorj_regex_check`) — core
    // PCRE, not an extension (present under `php -n`), like the `preg_*` calls above.
    "preg_last_error",
    "preg_last_error_msg",
    // JSON (core since 8.0)
    "json_decode",
    "json_encode",
    "json_last_error",
    // type predicates / reflection (core)
    "get_class",
    "get_object_vars",
    "gettype",
    "is_array",
    "is_bool",
    "is_callable",
    "is_finite",
    "is_float",
    "is_infinite",
    "is_int",
    "is_nan",
    "is_null",
    "is_object",
    "is_string",
    "boolval",
    "floatval",
    "intval",
    "strval",
    // runtime clock/memory (Core.Runtime → hrtime/memory_*, all Zend core)
    "hrtime",
    "memory_get_peak_usage",
    "memory_get_usage",
    "memory_reset_peak_usage",
    "microtime",
    "time",
    // structured logging (Core.Log → error_log, Zend core) — DEC-220
    "error_log",
    // a full disk read from the failed write's warning (FileSystemNoSpaceError, Zend core) — DEC-742
    "error_clear_last",
    "error_get_last",
    "set_error_handler",
    "restore_error_handler",
    // output buffering (Core.Output.capture → __phorj_capture, Zend core) — DEC-220-S3
    "ob_get_clean",
    "ob_start",
];

/// PHP language constructs that appear as bareword-before-`(` but are NOT extension functions.
const PHP_CONSTRUCTS: &[&str] = &[
    "if",
    "elseif",
    // DEC-401: every emitted file opens `declare(strict_types=1);`. `declare` is a language construct,
    // NOT an extension function, so it belongs here rather than in `TIER1_PHP` — adding it there would
    // wrongly assert a function of that name exists under the hermetic `php -n` oracle.
    "declare",
    // DEC-241 asymmetric visibility: `public private(set) int $x;` — the `(set)` group makes the
    // visibility keyword LOOK like a bareword call to this scanner; they are declaration syntax.
    "private",
    "protected",
    "while",
    "for",
    "foreach",
    "switch",
    "match",
    "catch",
    "function",
    "fn",
    "return",
    "echo",
    "print",
    "isset",
    "empty",
    "unset",
    "exit",
    "die",
    "list",
    "array",
    "new",
    "clone",
    "instanceof",
    "throw",
    "and",
    "or",
    "xor",
    "global",
    "static",
    "use",
    "else",
    "do",
    "try",
    "finally",
    "yield",
    "include",
    "require",
    // PHP 8.4 property-hook accessors — `set(Type $v) { … }` / `get`, contextual keywords, not calls.
    "set",
    "get",
];

/// Every locally-defined NAME in emitted PHP: functions/methods (`function NAME`, incl. the injected
/// `__phorj_*` helpers) AND type names (`class`/`interface`/`trait`/`enum NAME`, so a `new ClassName(`
/// instantiation is not mistaken for a builtin call). Keyed so a bareword call/`new` to one is skipped.
fn locally_defined_fns(php: &str) -> std::collections::HashSet<String> {
    let b = php.as_bytes();
    let mut out = std::collections::HashSet::new();
    for kw in ["function ", "class ", "interface ", "trait ", "enum "] {
        let mut i = 0;
        while let Some(rel) = php[i..].find(kw) {
            let mut j = i + rel + kw.len();
            while j < b.len() && (b[j] == b' ' || b[j] == b'&') {
                j += 1;
            }
            let start = j;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            if j > start {
                out.insert(php[start..j].to_string());
            }
            i = i + rel + kw.len();
        }
    }
    out
}

/// Every **bareword** function call in emitted PHP — an identifier immediately followed by `(`, NOT
/// preceded by `->` / `::` / `$` (method / static-method / variable-function calls resolve elsewhere)
/// nor part of a longer identifier. **Skips string-literal content** (`'…'` and `"…"`, honoring `\`
/// escapes) so a `word(` inside a string — e.g. `"chain(1000) = "` — is not mistaken for a call.
/// These are builtins or top-level (locally-defined) calls.
fn bareword_calls(php: &str) -> Vec<String> {
    let b = php.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        // Skip COMMENTS before anything else. Prose is not code, and a comment containing `word (` was
        // reported as a call: `terminators (so the caller's …)` in the DEC-347 helper's own comment
        // tripped this guard, and `lock (` had done the same earlier. It matters more since DEC-419 —
        // a user's `/** … */` doc comment is now EMITTED into the PHP, so a doc that mentions
        // `someFunction(x)` in prose would fail this gate on the user's behalf.
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(b.len());
            continue;
        }
        match b[i] {
            b'\'' | b'"' => {
                // Skip the string body up to the matching unescaped quote.
                let quote = b[i];
                i += 1;
                while i < b.len() && b[i] != quote {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1; // past the closing quote
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                let mut j = i;
                while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
                    j += 1;
                }
                if j < b.len() && b[j] == b'(' {
                    let prev = if start == 0 { 0 } else { b[start - 1] };
                    let is_member = prev == b'>' || prev == b':'; // ->name / ::name
                    let is_var = prev == b'$';
                    let is_ident = prev.is_ascii_alphanumeric() || prev == b'_';
                    // A `\`-qualified reference is an explicitly-global core symbol (the transpiler
                    // uses it for core classes like `\RuntimeException`/`\UnhandledMatchError`), never
                    // a bare extension call like the `ctype_digit` bug — out of the guard's scope.
                    let is_qualified = prev == b'\\';
                    // A constructor `new X(...)` is not a bareword function call — the guard targets
                    // extension *functions*. Look back past whitespace for the `new` keyword.
                    let mut k = start;
                    while k > 0 && (b[k - 1] == b' ' || b[k - 1] == b'\t' || b[k - 1] == b'\n') {
                        k -= 1;
                    }
                    let word_end = k;
                    while k > 0 && (b[k - 1].is_ascii_alphanumeric() || b[k - 1] == b'_') {
                        k -= 1;
                    }
                    let is_new = &php[k..word_end] == "new";
                    if !is_member && !is_var && !is_ident && !is_new && !is_qualified {
                        out.push(php[start..i].to_string());
                    }
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// Hermetic-`php -n` emission guard — **php-INDEPENDENT** (runs with no `php` on PATH). The gate the
/// byte-identity oracle CANNOT enforce locally: it only fails on a non-tier-1 function when the *local*
/// php lacks that extension, but a dev php (phpbrew) compiles `ctype`/etc. IN statically, so `php -n`
/// still has them → a hermetic break passes locally and only fails in CI (setup-php ships them shared).
/// That false-green shipped `ctype_digit` in String.format's `__phorj_format`. This is DEFAULT-DENY:
/// every bareword call in every example's transpiled PHP must be a locally-defined function, a PHP
/// construct, or in [`TIER1_PHP`] — so a NEW shared extension (openssl_/mb_/gmp_/…) cannot slip in
/// unnoticed, not just the eight a denylist would name. (Coverage is still the transpiled emit of the
/// example corpus; a helper no example triggers is not emitted here — the residual example-coverage gap
/// the guard shares with the oracle, closed only by triggering every helper.)
#[test]
fn transpiled_examples_use_only_tier1_php_functions() {
    let mut offenders: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    let mut scan = |label: &str, php: &str| {
        let local = locally_defined_fns(php);
        for call in bareword_calls(php) {
            if call.starts_with("__phorj_")
                || local.contains(&call)
                || PHP_CONSTRUCTS.contains(&call.as_str())
                || TIER1_PHP.contains(&call.as_str())
            {
                continue;
            }
            offenders.entry(call).or_insert_with(|| label.to_string());
        }
    };

    let mut scanned = 0usize;
    // Single-file examples (skip the non-transpilable ones: concurrency / M11-deferred constructs).
    let mut files = Vec::new();
    collect_phg(std::path::Path::new("examples"), &mut files);
    files.sort();
    for path in &files {
        let label = path.display().to_string();
        let src = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {label}: {e}"));
        if let Ok(php) = cli::cmd_transpile(&src) {
            scan(&label, &php);
            scanned += 1;
        }
    }
    // Multi-file projects (assembled through the loader).
    let mut projects = Vec::new();
    collect_projects(std::path::Path::new("examples"), &mut projects);
    projects.sort();
    for project in &projects {
        let label = project.display().to_string();
        if let Ok(unit) = loader::load(&find_main_phg(project)) {
            if let Ok(php) = cli::transpile_program(&unit.program, &unit.diag_src) {
                scan(&label, &php);
                scanned += 1;
            }
        }
    }
    assert!(
        scanned >= 3,
        "expected transpilable examples to scan, found {scanned}"
    );
    assert!(
        offenders.is_empty(),
        "transpiled PHP calls non-tier-1 bareword functions (unavailable under the hermetic `php -n` \
         oracle → CI fatal, like `ctype_digit` did). Each must be added to TIER1_PHP if it is truly \
         core/standard/PCRE/JSON/BCMath, or replaced; a shared extension also needs ci.yml + \
         php_n_args:\n{}",
        offenders
            .iter()
            .map(|(f, ex)| format!("  {f}()  (first seen in {ex})"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

// ── M7: divergence-class regression guards ───────────────────────────────────────────────────────

/// P0-1/P0-2/P0-4/QW-13: the emitter handles `/`, `%`, interpolation, compound operands, and ranges
/// without diverging from the Rust backends. Since T6, statically-typed operands emit the *native*
/// PHP construct (the divergence-safe choice — `intdiv`/`fmod`/inline-ternary), with the runtime
/// helper kept only as the fallback for operands of unknown kind. This pins the *emitted PHP shape*
/// (the oracle above pins the *runtime behavior* over the examples); together they make a P0
/// regression impossible to ship silently. `interp ≡ VM` for these was always correct — php-leg-only.
#[test]
fn m7_emitter_uses_correctness_helpers() {
    // P0-1 (int `/` ⇒ `intdiv`, never bare `/`) + P0-4 (int `%` ⇒ native `%`) — both literal-int.
    let div = transpile_ok(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{7 / 2}\"); Output.printLine(\"{5 % 2}\"); }",
    );
    assert!(div.contains("intdiv(7, 2)"), "{div}");
    assert!(div.contains("5 % 2"), "{div}");
    assert!(
        !div.contains("__phorj_div") && !div.contains("__phorj_rem"),
        "{div}"
    );
    // P0-4 float path: float `%` ⇒ `fmod` (PHP's `%` int-casts — the divergence); float `/` ⇒ native.
    let fl = transpile_ok(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { float a=5.5; float b=2.0; Output.printLine(\"{a % b}\"); Output.printLine(\"{a / b}\"); }",
    );
    assert!(fl.contains("fmod($a, $b)"), "{fl}");
    assert!(fl.contains("$a / $b"), "{fl}");
    // An erased generic call's result has no annotated kind, but the checker proves `head([7])` is
    // an `int` (GENERIC-NARROW-PHP-CHECKED-ARITH), so it divides as a literal `int` does.
    let gen = transpile_ok(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; function head<T>(List<T> xs) -> T { return xs[0]; } #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{head([7]) / head([2])}\"); }",
    );
    assert!(gen.contains("intdiv(head([7]), head([2]))"), "{gen}");
    // Helper fallback: when an operand's kind is still unresolved (an `as` cast is neither annotated
    // nor a recorded call, member or index), the div helper is emitted and used, never a bare `/`.
    // The helper branches on operand types at PHP run time, so it stays correct. This guards that
    // the safe fallback survives all the T6 specialization layers.
    let fb = transpile_ok(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; function q(int a, int b) -> float { return (a as float) / (b as float); } #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{q(7, 2)}\"); }",
    );
    assert!(
        fb.contains("__phorj_div(((float)($a)), ((float)($b)))")
            && fb.contains("function __phorj_div")
            && fb.contains("intdiv"),
        "{fb}"
    );
    // P0-3: a bool interpolation hole renders `"true"/"false"` inline (PHP's `(string)bool` ⇒ `1`/``).
    let b = transpile_ok(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{1 < 2}\"); }",
    );
    assert!(b.contains("\"true\" : \"false\""), "{b}");
    // P0-2: a compound operand keeps its grouping (no PHP re-association). DEC-255: int `-` is
    // `__phorj_checked_sub`, so `a - (b - c)` nests the calls — the nesting preserves grouping
    // inherently (no operator precedence to re-associate). The boolean `!(a < b)` is unchanged.
    let p = transpile_ok(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { int a=1; int b=2; int c=3; Output.printLine(\"{a - (b - c)}\"); Output.printLine(\"{!(a < b)}\"); }",
    );
    assert!(
        p.contains("__phorj_checked_sub($a, __phorj_checked_sub($b, $c))"),
        "{p}"
    );
    assert!(p.contains("!($a < $b)"), "{p}");
    // QW-13: a range value goes through the empty/reversed-safe helper (PHP range() descends; Phorj ⇒ []).
    let r = transpile_ok(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var xs = 5..2; for (int i in xs) { Output.printLine(\"{i}\"); } }",
    );
    assert!(r.contains("__phorj_range(5, 2, false)"), "{r}");
}

/// P0-1: integer division truncates toward zero on both backends, with negative operands. (The php
/// leg is gated by the oracle over the division-bearing examples.)
#[test]
fn m7_int_division_truncates_toward_zero() {
    let src = "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { Output.printLine(\"{7 / 2} {-7 / 2} {7 / -2} {-7 / -2}\"); }";
    assert_eq!(cmd_treewalk(&with_pkg(src)).as_deref(), Ok("3 -3 -3 3\n"));
    agree(src);
}

/// P1-#9: a range too wide to materialize faults cleanly on BOTH backends (`RangeTooLarge`) instead
/// of OOM-aborting (exit 101). Exclusive and inclusive forms both guard; the cap check precedes any
/// allocation, so the test is fast.
#[test]
fn m7_large_range_faults_identically() {
    agree_err(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var xs = 0..2000000000; Output.printLine(\"{xs[0]}\"); }",
    );
    agree_err("import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var xs = 0..=2000000000; Output.printLine(\"{xs[0]}\"); }");
    // The exactly-at-cap boundary is also a fault (span >= MAX_RANGE_LEN), while a small range is fine.
    agree(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { var xs = 0..1000; Output.printLine(\"{xs[999]}\"); }",
    );
}

/// Divergence-class edge: `i64::MIN / -1` overflows i64 — both backends fault (via the checked
/// `int_div` kernel) rather than panicking (EV-7). PHP's `intdiv(PHP_INT_MIN, -1)` likewise throws,
/// so the helper matches; it's a fault case, not a runnable example, so it lives here, not the oracle.
#[test]
fn m7_int_min_div_neg_one_faults_identically() {
    agree_err(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main()-> void { int x = -9223372036854775807 - 1; Output.printLine(\"{x / -1}\"); }",
    );
}

/// M-faults 2a: the fault intrinsics crash byte-identically on both backends (single-sourced
/// `FaultMsg` body → same `FaultKind::Panic`). `assert(true)` is a no-op, so the program completes.
#[test]
fn faults_panic_intrinsics_agree() {
    agree_err(
        r#"import Core.Abort; #[Entry(kind: EntryKind.Cli)] function main()-> void { Abort.panic("boom"); }"#,
    );
    agree_err(
        "import Core.Abort; #[Entry(kind: EntryKind.Cli)] function main()-> void { Abort.todo(); }",
    );
    agree_err("import Core.Abort; #[Entry(kind: EntryKind.Cli)] function main()-> void { Abort.unreachable(); }");
    agree_err(
        r#"import Core.Assert; #[Entry(kind: EntryKind.Cli)] function main()-> void { Assert.assert(2 < 1, "nope"); }"#,
    );
    agree_err("import Core.Assert; #[Entry(kind: EntryKind.Cli)] function main()-> void { Assert.assert(false); }");
    agree(
        r#"import Core.Output; import Core.Assert; #[Entry(kind: EntryKind.Cli)] function main()-> void { Assert.assert(1 < 2, "ok"); Output.printLine("done"); }"#,
    );
}

/// M-faults 2a: a `never`-typed `panic` at the tail of a value-returning function satisfies
/// return-on-all-paths (the totality engine treats it as diverging), and faults identically.
#[test]
fn never_intrinsic_satisfies_return_totality() {
    agree_err(
        r#"import Core.Abort; function bad() -> int { Abort.panic("never returns"); } #[Entry(kind: EntryKind.Cli)] function main()-> void { var x = bad(); }"#,
    );
}

/// M-faults 2b.2: the built-in `Error` marker interface is reserved (user code can't redefine it)
/// and implementable (a class may `implements Error`; `instanceof Error` works).
#[test]
fn error_base_type_reserved_and_implementable() {
    assert!(
        !check_errs("class Error {}").is_empty(),
        "`class Error` must be rejected (reserved)"
    );
    assert!(
        !check_errs("interface Error {}").is_empty(),
        "`interface Error` must be rejected (reserved)"
    );
    assert!(
        !check_errs("type Error = int;").is_empty(),
        "`type Error` must be rejected (reserved)"
    );
    assert!(
        check_errs("class PError implements Error { constructor(public string message) {} }")
            .is_empty(),
        "a class may implement Error"
    );
    assert!(
        check_errs(
            r#"class PError implements Error { constructor(public string message) {} }
#[Entry(kind: EntryKind.Cli)] function main() -> void { PError p = new PError("x"); if (p instanceof Error) { } }"#
        )
        .is_empty(),
        "instanceof Error must type-check"
    );
}

/// M-faults 2b.2: a class `implements Error` is a usable value type — construct it and read its
/// `message` field — byte-identical on interp/VM AND real PHP. In PHP it transpiles to
/// `class ParseError extends \Exception` with the promoted `message` emitted UNTYPED (a typed
/// redeclaration of \Exception's inherited `$message` is a PHP fatal) + `parent::__construct`, so
/// `e.message` (a plain field read) returns the value on every backend.
#[test]
fn error_subtype_value_is_byte_identical() {
    // NB: avoid PHP built-in error names (`Error`/`TypeError`/`ParseError`/…) — they collide with
    // PHP's reserved classes on transpile. `BadInputError` is safe.
    let src = with_pkg(
        r#"import Core.Output;
class BadInputError implements Error { constructor(public string message) {} }
#[Entry(kind: EntryKind.Cli)] function main() -> void { BadInputError e = new BadInputError("bad input"); Output.printLine(e.message); }"#,
    );
    let tree = cmd_treewalk(&src);
    let vm = cmd_run(&src);
    assert_eq!(tree, vm, "interp vs VM:\n  run={tree:?}\n  vm={vm:?}");
    if let Some(php) = php_or_gate("error_subtype_value_is_byte_identical") {
        let php_src = cli::cmd_transpile(&src).expect("transpile ok");
        let got = run_php(&php, &php_src, "error_subtype_value");
        let expected = tree.expect("run ok");
        assert_eq!(got, expected, "PHP ≠ interpreter\n--- php ---\n{php_src}");
    }
}

/// M-faults 2b.5: native unwinding on the VM (`Op::Throw`/`PushHandler`/`PopHandler`) is
/// byte-identical to the interpreter. These are `interp ≡ VM` only — the PHP transpile of
/// `throw`/`try`/`catch`/`finally` lands in 2b.6, after which an `examples/guide/errors.phg` adds the
/// three-way (`interp ≡ VM ≡ php`) gate (2b.7). The shared header defines two `Error` subtypes.
#[cfg(test)]
const ERR_HDR: &str = "import Core.Output; \
    class OneError implements Error { constructor(public string message) {} } \
    class TwoError implements Error { constructor(public string message) {} }";

/// `agree` for the M-faults 2b cases: both backends must also SUCCEED. Until 2026-11-17 these cases
/// named their errors `E1`/`E2`, which `E-ERROR-NAME` rejects, so both legs failed the checker
/// alike and a bare `agree` passed without running anything (found while fixing R9-K2).
#[cfg(test)]
fn agree_ran(src: &str) {
    agree(src);
    let out = cmd_treewalk(&with_pkg(src));
    assert!(out.is_ok(), "expected the program to run, got {out:?}");
}

#[test]
fn throw_caught_and_finally_runs_on_both_backends() {
    // Normal path runs `a = parse(5)`; the throw path is caught; `finally` runs on every exit edge.
    agree_ran(&format!(
        "{ERR_HDR} \
         function parse(int n) -> int throws OneError {{ if (n < 0) {{ throw new OneError(\"neg\"); }} return n + 1; }} \
         #[Entry(kind: EntryKind.Cli)] function main() -> void {{ \
           try {{ \
             var a = parse(5); Output.printLine(\"a={{a}}\"); \
             var b = parse(0 - 3); Output.printLine(\"unreached\"); \
           }} catch (OneError e) {{ Output.printLine(\"caught {{e.message}}\"); }} \
           finally {{ Output.printLine(\"cleanup\"); }} \
         }}"
    ));
}

#[test]
fn return_through_finally_and_nested_rethrow_agree() {
    // `pick` returns through its `finally` on the ok path and re-throws (finally still runs) on the
    // throw path; the outer `try` catches the re-thrown exception.
    agree_ran(&format!(
        "{ERR_HDR} \
         function pick(int n) -> int throws OneError {{ \
           try {{ if (n < 0) {{ throw new OneError(\"inner\"); }} return n; }} \
           finally {{ Output.printLine(\"fin {{n}}\"); }} \
         }} \
         #[Entry(kind: EntryKind.Cli)] function main() -> void {{ \
           try {{ var a = pick(2); Output.printLine(\"a={{a}}\"); var b = pick(0 - 1); }} \
           catch (OneError e) {{ Output.printLine(\"outer {{e.message}}\"); }} \
         }}"
    ));
}

#[test]
fn multiple_and_union_catch_dispatch_agree() {
    // Multiple sequential `catch` clauses dispatch by type; a union `throws OneError | TwoError` is the set
    // {OneError, TwoError}, each discharged by its own clause.
    agree_ran(&format!(
        "{ERR_HDR} \
         function risky(int n) -> int throws OneError | TwoError {{ \
           if (n == 1) {{ throw new OneError(\"one\"); }} if (n == 2) {{ throw new TwoError(\"two\"); }} return n; \
         }} \
         #[Entry(kind: EntryKind.Cli)] function main() -> void {{ for (int i in [1, 2, 3]) {{ \
           try {{ var r = risky(i); Output.printLine(\"ok {{r}}\"); }} \
           catch (OneError e) {{ Output.printLine(\"OneError {{e.message}}\"); }} \
           catch (TwoError e) {{ Output.printLine(\"TwoError {{e.message}}\"); }} \
         }} }}"
    ));
}

#[test]
fn break_and_continue_through_finally_agree() {
    // A `break`/`continue` out of a `try` inside a loop still runs the `finally` (and drops the
    // handler) before transferring — byte-identical on both backends.
    agree_ran(&format!(
        "{ERR_HDR} \
         #[Entry(kind: EntryKind.Cli)] function main() -> void {{ for (int i in [1, 2, 3, 4]) {{ \
           try {{ \
             if (i == 3) {{ break; }} if (i == 2) {{ continue; }} Output.printLine(\"body {{i}}\"); \
           }} finally {{ Output.printLine(\"fin {{i}}\"); }} \
         }} Output.printLine(\"done\"); }}"
    ));
}

#[test]
fn propagate_throws_with_question_mark_agrees() {
    // `f()?` on a throwing call propagates to the enclosing `throws`; the outer `try` catches it.
    agree_ran(&format!(
        "{ERR_HDR} \
         function f() -> int throws OneError {{ throw new OneError(\"x\"); }} \
         function g() -> int throws OneError {{ return f()?; }} \
         #[Entry(kind: EntryKind.Cli)] function main() -> void {{ try {{ var n = g(); }} catch (OneError e) {{ Output.printLine(\"g threw {{e.message}}\"); }} }}"
    ));
}

#[test]
fn panic_bypasses_catch_on_both_backends() {
    // A `Runtime` fault (division by zero) is NOT a catchable `throw`: it passes straight through an
    // enclosing `catch` and aborts identically on both backends (panics are uncatchable by design).
    agree_err(&format!(
        "{ERR_HDR} \
         #[Entry(kind: EntryKind.Cli)] function main() -> void {{ var xs = [1, 0, 2]; \
           try {{ for (int x in xs) {{ var q = 10 / x; Output.printLine(\"q {{q}}\"); }} }} \
           catch (OneError e) {{ Output.printLine(\"nope\"); }} }}"
    ));
}

/// R9-K2 (defect queue, P0): a `finally` runs when the `catch` body itself throws — directly, through a
/// callee, or by re-throwing the bound value — on every leg. `two` throws from its SECOND clause and `miss` matches
/// no clause, so the per-clause landing pad sits between clauses on a live path. `leak` throws again in
/// the SAME function after a catch body fell through, so a clause handler left installed would catch
/// it (a function return drops its handlers, which hides the leak from the caller-side throws). The VM used to compile a catch body with no
/// handler, so the throw left the frame before the clause's `finally`. Each way out of a catch body
/// (fall-through, `return`, `break`, `continue`) is followed by a caught throw from the caller, so a
/// handler left installed would misroute it; `hot` and `brk` have loops and one thrown class, so the JIT
/// compiles them (`PHORJ_JIT_EXPLAIN=1` is silent for both), and `hot` returns a value its skipped
/// `finally` would change (3435, not 3405). Faults are not involved (K6 is a separate, pending question).
#[test]
fn finally_runs_when_the_catch_body_throws() {
    agree_out_php(
        r##"import Core.Output;

class AError implements Error { constructor(public string message) {} }
class BError implements Error { constructor(public string message) {} }

function boom(string m): void throws BError { throw new BError(m); }

function a(): void throws BError {
  try { throw new AError("a"); }
  catch (AError e) { string tag = "a-" + e.message; Output.printLine("catch {tag}"); throw new BError(tag); }
  finally { string f = "a-fin"; Output.printLine(f); }
}

function b(): void throws BError {
  try { throw new AError("b"); } catch (AError e) { boom("b2")?; } finally { Output.printLine("b-fin"); }
}

function c(): void throws AError {
  try { throw new AError("c"); } catch (AError e) { throw e; } finally { Output.printLine("c-fin"); }
}

function two(): void throws AError {
  try { throw new BError("two"); }
  catch (AError e) { Output.printLine("two-wrong"); }
  catch (BError e) { string t = "two-" + e.message; throw new AError(t); }
  finally { string f = "two-fin"; Output.printLine(f); }
}

function miss(): void throws AError | BError {
  try { throw new BError("miss"); } catch (AError e) { throw new AError("unreached"); } finally { Output.printLine("miss-fin"); }
}

function leak(): int {
  mutable int n = 0;
  try {
    try { throw new AError("x"); } catch (AError e) { n = n + 1; } finally { n = n + 10; }
    raiseA(0);
  } catch (AError e2) { n = n + 100; }
  return n;
}

function d(): void throws BError {
  try {
    try { throw new AError("d-in"); } catch (AError e) { throw new BError("d-mid"); } finally { Output.printLine("d-inner-fin"); }
  } catch (BError e) { Output.printLine("d-caught {e.message}"); throw new BError("d-out"); } finally { Output.printLine("d-outer-fin"); }
}

function fall(): int {
  try { throw new AError("x"); } catch (AError e) { Output.printLine("fall-catch"); } finally { Output.printLine("fall-fin"); }
  return 1;
}

function ret(): int {
  try { throw new AError("x"); } catch (AError e) { return 2; } finally { Output.printLine("ret-fin"); }
}

function brk(): int {
  mutable int n = 0;
  mutable int i = 0;
  while (i < 3) {
    i = i + 1;
    try { raiseA(i); } catch (AError e) { if (i == 2) { break; } continue; } finally { n = n + 1; }
  }
  return n;
}

function raiseA(int i): void throws AError { throw new AError("h"); }

function hot(int k): int {
  mutable int s = 0;
  mutable int i = 0;
  while (i < 3) {
    i = i + 1;
    try {
      try { if (i == 2) { raiseA(i); } s = s + i; }
      catch (AError e) { if (k % 2 == 0) { return s + 100; } raiseA(k); }
      finally { s = s + 10; }
    } catch (AError e2) { s = s + 1000; }
  }
  return s;
}

function report(string label, int v): void throws BError {
  Output.printLine("{label} {v}");
  boom("after-" + label)?;
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
  try { a(); } catch (BError e) { Output.printLine("got {e.message}"); }
  try { b(); } catch (BError e) { Output.printLine("got {e.message}"); }
  try { c(); } catch (AError e) { Output.printLine("got {e.message}"); }
  try { two(); } catch (AError e) { Output.printLine("got {e.message}"); }
  try { miss(); } catch (BError e) { Output.printLine("got miss-B"); } catch (AError e) { Output.printLine("got miss-A"); }
  Output.printLine("leak {leak()}");
  try { d(); } catch (BError e) { Output.printLine("got {e.message}"); }
  try { report("fall", fall()); } catch (BError e) { Output.printLine("got {e.message}"); }
  try { report("ret", ret()); } catch (BError e) { Output.printLine("got {e.message}"); }
  try { report("brk", brk()); } catch (BError e) { Output.printLine("got {e.message}"); }
  mutable int total = 0;
  for (int k in [0, 1, 2, 3, 4, 5]) {
    total = total + hot(k);
  }
  Output.printLine("hot {total}");
}
"##,
        "catch a-a\na-fin\ngot a-a\nb-fin\ngot b2\nc-fin\ngot c\ntwo-fin\ngot two-two\nmiss-fin\ngot miss-B\nleak 111\nd-inner-fin\nd-caught d-mid\nd-outer-fin\ngot d-out\nfall-catch\nfall-fin\nfall 1\ngot after-fall\nret-fin\nret 2\ngot after-ret\nbrk 2\ngot after-brk\nhot 3435\n",
        "R9-K2 finally after a throwing catch",
    );
}

/// R9-K1 (defect queue, P0): a `match` whose deciding arm body names a pattern binding is an arithmetic
/// operand on every leg. The compiler's `ctype` typed that arm body without the arm's bindings, so the VM
/// rejected `match (e) { A(v) => v, … } + 1` with `undefined variable` and `var x = match …; x + 1` with
/// `` `x` is not numeric `` while `phg check`, the tree-walker and PHP ran them (Invariant 7). Covered:
/// two binding arms, a function return, a `when` guard, a float payload, a `var`, the binding on the
/// right, two matches in one expression (Invariant 8), a throwing first arm (DEC-532), a nested match
/// naming the outer binding, a struct pattern, a class payload's field, a bare binding arm, a type
/// pattern, a `hot` loop, and a later `float v` local in the same function (a binding left in the overlay
/// would type it `int`). `cls` and `with`: arms of two classes (`Kid`, `Par`) type as `Other`, never the
/// first arm's class — the VM used to build a `Kid` for `hy with { x = 9 }` on a `Par` (found while fixing);
/// `field` keeps a field of such a value an operand (`Other` must not lose `.x`).
#[test]
fn match_binding_is_an_arithmetic_operand() {
    agree_out_php(
        r##"import Core.Output;
class OneError implements Error { constructor(public string message) {} }
enum E { A(int v), B(int v, int w) }
enum Sh { Circle(float r), Sq(int s), Tri(int a, int b) }
class Pt { constructor(public int x, public int y) {} }
enum Wr { Wrap(Pt p), Other(int k) }
open class Par { constructor(public int x) {} public open function who(): string { return "par"; } }
class Kid extends Par { constructor(public int x) {} public function who(): string { return "kid"; } }
enum H { HK(Kid kd), HP(Par pr) }
function g(E e): int { return match (e) { A(v) => v, B(v, w) => v * w } * 2; }
function pick(E e): int throws OneError {
  return match (e) { A(v) => throw new OneError("a"), B(v, w) => w } + 10;
}
function hot(E e): int {
  mutable int s = 0;
  for (int i in [1, 2, 3]) { s = s + match (e) { A(v) => v, B(v, w) => w } + i; }
  return s;
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  E e = new B(2, 3);
  E a = new A(7);
  int z = match (e) { A(v) => v, B(v, w) => v * w } + 1;
  Output.printLine("c1 {z}");
  Output.printLine("ret {g(e)} {g(a)}");
  var x = match (e) { A(v) => v, B(v, w) => w };
  int y = x + 1;
  Output.printLine("var {y}");
  Sh s = new Sq(4);
  int gd = match (s) { Sq(n) when n > 3 => n, default => 0 } * 2;
  Output.printLine("guard {gd}");
  Sh c = new Circle(1.25);
  float f = match (c) { Circle(r) => r, Sq(n) => 1.0, Tri(p, q) => 2.0 } + 0.5;
  Output.printLine("float {f}");
  int one = 1 + match (a) { A(v) => v, B(v, w) => w };
  Output.printLine("one {one}");
  int two = match (e) { A(v) => v, B(v, w) => v } + match (a) { A(v) => v, B(v, w) => w };
  Output.printLine("two {two}");
  try { Output.printLine("throw {pick(e)}"); } catch (OneError err) { Output.printLine("no"); }
  int nest = match (e) { B(v, w) => match (a) { A(u) => u + v, B(u, t) => t + v }, A(v) => v } + 1;
  Output.printLine("nest {nest}");
  Pt pt = new Pt(3, 4);
  int sx = match (pt) { Pt { x: px } => px, default => 0 } + 1;
  Output.printLine("struct {sx}");
  Wr wr = new Wrap(new Pt(5, 6));
  int wx = match (wr) { Wrap(p) => p.x, Other(k) => k } + 1;
  Output.printLine("wrap {wx}");
  int k5 = 5;
  int bare = match (k5) { 0 => 0, n => n } + 1;
  Output.printLine("bare {bare}");
  Par pp = new Par(4);
  int tp = match (pp) { Kid kk => kk.x, Par q => q.x, default => 0 } + 1;
  Output.printLine("type {tp}");
  H h = new HP(new Par(4));
  var hx = match (h) { HK(kd) => kd, HP(pr) => pr };
  Output.printLine("cls {hx.who()} {hx.x}");
  var hy = match (h) { HK(kd) => new Kid(1), HP(pr) => new Par(2) };
  var hw = hy with { x = 9 };
  Output.printLine("with {hw.who()} {hw.x}");
  int fq = hy.x + match (h) { HK(kd) => kd, HP(pr) => pr }.x;
  Output.printLine("field {fq}");
  mutable int total = 0;
  for (int k in [0, 1, 2, 3, 4, 5]) { total = total + hot(e); }
  Output.printLine("hot {total}");
  float v = 2.25;
  float lv = v + 0.5;
  Output.printLine("leak {lv}");
}
"##,
        "c1 7\nret 12 14\nvar 4\nguard 8\nfloat 1.75\none 8\ntwo 9\nthrow 13\nnest 10\nstruct 4\nwrap 6\n\
         bare 6\ntype 5\ncls par 4\nwith par 9\nfield 6\nhot 90\nleak 2.75\n",
        "R9-K1 match binding as an arithmetic operand",
    );
}

/// IF-CLASS-ARM-TYPE (defect queue, P0): an `if` expression whose branches are of two classes types as
/// `Other` on the VM, never as the then-branch's class. Before the fix `ctype` took the then-branch alone,
/// so `if (c) { new Kid(1) } else { new Par(2) }` typed as the exact class `Kid` and `y with { x = 9 }` built
/// a `Kid` from a `Par` on `phg run` only (`with kid 9` where the tree-walker and PHP print `with par 9`).
/// The R9-K1 `match` twin is `match_binding_is_an_arithmetic_operand`. Pinned alongside: the then-branch
/// being `Par` (`pk`), a field of such a value staying an operand (`field`), a throwing branch deferring to
/// the other (`thr`), a numeric `if` staying specialized (`num`), two `if`s in one expression (`two`), and
/// the true condition (`kid`), an erased generic call as the other branch (`gen`), and a class arm beside an erased `Option` payload
/// binding, which types as `Other` (`om` in a `match`, `oi` in an `if`): a class beside an unknown gives `Other`. `amb`: a field of such an `Other` value stays an operand while an
/// unrelated class declares a `float x` and a same-named method of another type.
#[test]
fn if_expression_of_two_classes_types_as_other() {
    agree_out_php(
        r##"import Core.Output;
import Core.Option;
class OneError implements Error { constructor(public string message) {} }
open class Par { constructor(public int x) {} public open function who(): string { return "par"; } }
class Kid extends Par { constructor(public int x) {} public function who(): string { return "kid"; } }
class Pt { constructor(public float x) {} public function n(): float { return this.x * 0.5; } public function who(): int { return 0; } }
function flag(int n): bool { return n > 0; }
function id<T>(T v): T { return v; }
function pick(int n): Par throws OneError {
  var p = if (flag(n)) { throw new OneError("neg") } else { new Kid(n) };
  return p with { x = 7 };
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  bool c = flag(0);
  var y = if (c) { new Kid(1) } else { new Par(2) };
  var w = y with { x = 9 };
  Output.printLine("with {w.who()} {w.x} {w instanceof Kid} {y.who()}");
  var g = if (c) { new Kid(1) } else { id(new Par(2)) };
  var gw = g with { x = 6 };
  Output.printLine("gen {gw.who()} {gw.x}");
  Option<Par> op = new Option.Some(new Par(2));
  var om = match (op) { Option.None() => new Kid(0), Option.Some(v) => v };
  var omw = om with { x = 4 };
  Output.printLine("om {omw.who()} {omw.x}");
  var oi = if (c) { new Kid(1) } else { match (op) { Option.Some(v) => v, Option.None() => new Par(0) } };
  var oiw = oi with { x = 5 };
  Output.printLine("oi {oiw.who()} {oiw.x}");
  int amb = y.x * 3 + om.x + 1;
  Output.printLine("amb {amb} {new Pt(3.0).x + 0.5} {new Pt(2.0).n() + 1.0}");
  var pk = if (flag(1)) { new Par(3) } else { new Kid(4) };
  var pw = pk with { x = 8 };
  Output.printLine("pk {pw.who()} {pw.x}");
  var yk = if (flag(1)) { new Kid(1) } else { new Par(2) };
  var wk = yk with { x = 5 };
  Output.printLine("kid {wk.who()} {wk.x}");
  int field = y.x + 1;
  Output.printLine("field {field}");
  try { Output.printLine("thr {pick(0).who()} {pick(0).x}"); } catch (OneError e) { Output.printLine("no"); }
  var n = if (c) { 1 } else { 2 };
  int num = n + 1;
  Output.printLine("num {num}");
  int two = if (c) { new Kid(1) } else { new Par(2) }.x + if (flag(1)) { new Kid(10) } else { new Par(20) }.x;
  Output.printLine("two {two}");
}
"##,
        "with par 9 false par\ngen par 6\nom par 4\noi par 5\namb 9 3.5 2\npk par 8\nkid kid 5\nfield 3\nthr kid 7\nnum 3\ntwo 12\n",
        "IF-CLASS-ARM-TYPE if expression of two classes",
    );
}

/// GENERIC-PAYLOAD-OPERAND (P0): a binding of an ERASED generic payload is an arithmetic operand on the
/// VM. The compiler typed a variant field from the enum's `field_tags`, where `T` is erased to unknown,
/// so `Option.Some(v) => v * 2` failed `` `v` is not numeric `` on `phg run` alone; the checker's
/// substituted payload type is now handed to the compiler. Shapes: int, float, string, a user generic
/// enum, nested, `Result`, a class payload, a guard using the binding, a call argument, and the binding as the whole
/// arm (`match … + 1`). A lambda capturing a match binding is pinned by
/// `a_lambda_captures_a_match_arm_binding` (LAMBDA-CAPTURE-MATCH-BINDING).
#[test]
fn a_generic_class_narrowed_from_its_static_type_is_a_vm_operand() {
    // GENERIC-NARROW-ERASED-ARGS-UNCHECKED: a type pattern, `instanceof` and `as` naming `Box` take
    // `Box<int>` from `Box<int> | Other`, so `b.v + 1` is an `int` operand. The narrowed member
    // used to read as erased: the checker accepted it and the VM refused it at compile time
    // (`cannot infer type of field `v``) while the tree-walker and PHP printed the sum.
    agree_out_php(
        "import Core.Output; \
           class Box<T> { constructor(public T v) {} } \
           class Other { constructor(public int n) {} } \
           function viaPattern(Box<int> | Other x) -> int { return match (x) { Box b => b.v + 1, Other o => o.n, }; } \
           function viaInstanceof(Box<int> | Other x) -> int { if (x instanceof Box) { int r = x.v * 2; return r; } return 0; } \
           function viaAs(Box<int> | Other x) -> int { var b = x as Box; int r = b!.v + 3; return r; } \
           #[Entry(kind: EntryKind.Cli)] function main() -> void { \
             Output.printLine(\"{viaPattern(new Box(7))} {viaInstanceof(new Box(7))} {viaAs(new Box(7))} {viaPattern(new Other(5))}\"); }",
        "8 14 10 5\n",
        "generic_narrow_operands",
    );
}

#[test]
fn a_narrowed_generic_member_overflows_on_every_leg() {
    // GENERIC-NARROW-PHP-CHECKED-ARITH: `b.v` read through a narrowing is an `int` operand for the
    // checker and the VM, but the transpiler typed it from annotations alone, so PHP took its bare
    // `*` and printed `16000000000000000000` where both native legs fault `integer overflow`. The
    // product is PRINTED, never returned through a typed slot (a PHP `TypeError` there would pass
    // for a fault).
    let decls = "import Core.Output; \
                 class Box<T> { constructor(public T v) {} } \
                 class Other { constructor(public int n) {} } ";
    for body in [
        "function f(Box<int> | Other x) -> void { match (x) { Box b => Output.printLine(\"{b.v * b.v}\"), Other o => Output.printLine(\"o\"), }; }",
        "function f(Box<int> | Other x) -> void { if (x instanceof Box) { Output.printLine(\"{x.v * x.v}\"); } }",
        "function f(Box<int> | Other x) -> void { var b = x as Box; Output.printLine(\"{b!.v * b!.v}\"); }",
    ] {
        agree_err_php(&format!(
            "{decls} {body} #[Entry(kind: EntryKind.Cli)] function main() -> void {{ Output.printLine(\"start\"); f(new Box(4000000000)); }}"
        ));
    }
}

#[test]
fn narrowed_generic_members_of_every_shape_agree() {
    // GENERIC-NARROW-ERASED-ARGS-UNCHECKED probes, pinned: each payload shape read through a type
    // pattern or `instanceof` runs to the same output on every leg.
    agree_out_php(
        "import Core.Output; \
           class Box<T> { constructor(public T v) {} } \
           class Other { constructor(public int n) {} } \
           function cat(Box<string> | Other x) -> string { return match (x) { Box b => b.v + \"!\", Other o => \"o\", }; } \
           function flt(Box<float> | Other x) -> float { return match (x) { Box b => b.v * 2.0, Other o => 0.0, }; } \
           function quo(Box<int> | Other x) -> int { return match (x) { Box b => b.v / 2 + b.v % 3, Other o => o.n, }; } \
           function obj(Box<Other> | int x) -> int { return match (x) { Box b => b.v.n + 1, int i => i, }; } \
           function lst(Box<List<int>> | Other x) -> int { mutable int t = 0; if (x instanceof Box) { t = x.v[0]; foreach (x.v as int e) { t = t + e; } } return t; } \
           #[Entry(kind: EntryKind.Cli)] function main() -> void { \
             Output.printLine(\"{cat(new Box(\"hi\"))} {flt(new Box(1.25))} {flt(new Box(2.0))} {quo(new Box(7))} {obj(new Box(new Other(4)))} {lst(new Box([5, 6]))}\"); }",
        "hi! 2.5 4 4 5 16\n",
        "generic_narrow_shapes",
    );
}

#[test]
fn generic_payload_binding_is_an_arithmetic_operand() {
    agree_out_php(
        r##"import Core.Output;
import Core.Option;
import Core.Result;
enum Box<T> { Holds(T value), Empty }
class Pt { constructor(public int x) {} }
class OneError implements Error { constructor(public string message) {} }
function twice(int n): int { return n * 2; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Option<int> o = new Option.Some(5);
  int a = match (o) { Option.Some(v) => v * 2, Option.None() => 0 };
  int b = match (o) { Option.Some(v) => v, Option.None() => 0 } + 1;
  Output.printLine("opt {a} {b}");
  Option<float> of = new Option.Some(1.5);
  float f = match (of) { Option.Some(v) => v * 2.0, Option.None() => 0.0 };
  Output.printLine("flt {f}");
  Option<string> os = new Option.Some("hi");
  string s = match (os) { Option.Some(v) => v + "!", Option.None() => "" };
  Output.printLine("str {s}");
  Box<int> bx = new Box.Holds(7);
  int c = match (bx) { Box.Holds(x) => x + 1, Box.Empty() => 0 };
  Output.printLine("box {c}");
  Option<Option<int>> oo = new Option.Some(new Option.Some(9));
  int d = match (oo) { Option.Some(Option.Some(v)) => v - 1, default => 0 };
  Output.printLine("nest {d}");
  Option<Pt> op = new Option.Some(new Pt(3));
  int e = match (op) { Option.Some(p) => p.x * 4, Option.None() => 0 };
  Output.printLine("cls {e}");
  Result<int, OneError> r = new Result.Success(11);
  int g = match (r) { Result.Success(v) => v + 1, Result.Failure(err) => 0 };
  Output.printLine("res {g}");
  int h = match (o) { Option.Some(v) when v + 1 > 5 => v * 10, Option.Some(v) => v, Option.None() => 0 };
  Output.printLine("guard {h}");
  int k = match (o) { Option.Some(v) => twice(v + 1) - v, Option.None() => 0 };
  Output.printLine("call {k}");
}
"##,
        "opt 10 6\nflt 3\nstr hi!\nbox 8\nnest 8\ncls 12\nres 12\nguard 50\ncall 7\n",
        "GENERIC-PAYLOAD-OPERAND erased generic payload binding",
    );
}

/// TRY-UNWRAP-OPERAND (P0): a `var` bound to a Result-mode `?` is an arithmetic operand on the VM. The
/// compiler typed `expr?` as unknown (`cty.rs`), so `var h = half(n)?; int y = h + 1;` failed `` `h` is not
/// numeric `` on `phg run` alone; the checker's unwrapped `Success` type is now handed over at the `?`'s span.
/// Shapes: int, float, string, two `?` in one function, a non-call operand (a parameter), a class and a list
/// payload, a method body, a lambda body, and the forms that already worked (a typed local, throws mode).
#[test]
fn try_unwrapped_var_is_an_arithmetic_operand() {
    agree_out_php(
        r##"import Core.Output;
import Core.Result;
class Pt { constructor(public int x) {} }
class OddError implements Error { constructor(public string message) {} }
function half(int n): Result<int, string> {
  if (n % 2 == 0) { return new Result.Success(n / 2); }
  return new Result.Failure("odd");
}
function calc(int n): Result<int, string> {
  var h = half(n)?;
  int y = h + 1;
  return new Result.Success(y * 2);
}
function fl(int n): Result<float, string> {
  if (n > 0) { return new Result.Success(2.5); }
  return new Result.Failure("neg");
}
function ratio(int n): Result<float, string> {
  var f = fl(n)?;
  return new Result.Success(f * 2.0);
}
function nm(int n): Result<string, string> {
  if (n > 0) { return new Result.Success("n{n}"); }
  return new Result.Failure("zero");
}
function label(int n): Result<string, string> {
  var s = nm(n)?;
  return new Result.Success(s + "!");
}
function both(int n): Result<int, string> {
  var a = half(n)?;
  var b = half(n + 2)?;
  return new Result.Success(a + b * 3);
}
function param(Result<int, string> r): Result<int, string> {
  var v = r?;
  return new Result.Success(v - 1);
}
function pt(int n): Result<Pt, string> { return new Result.Success(new Pt(n)); }
function usePt(int n): Result<int, string> {
  var p = pt(n)?;
  return new Result.Success(p.x + 1);
}
function xs(int n): Result<List<int>, string> { return new Result.Success([n, n + 1]); }
function useXs(int n): Result<int, string> {
  var l = xs(n)?;
  return new Result.Success(l[1] * 10);
}
class Calc {
  constructor(public int base) {}
  public function add(int n): Result<int, string> {
    var h = half(n)?;
    return new Result.Success(h + this.base);
  }
}
function typed(int n): Result<int, string> {
  int t = half(n)?;
  return new Result.Success(t + 100);
}
function check(int n): int throws OddError {
  if (n % 2 == 1) { throw new OddError("odd"); }
  return n;
}
function thrown(int n): int throws OddError {
  var v = check(n)?;
  return v * 2;
}
function safe(int n): string {
  try {
    int v = thrown(n);
    return "{v}";
  } catch (OddError e) {
    return e.message;
  }
}
function showI(Result<int, string> r): string {
  return match (r) { Result.Success(v) => "ok {v}", Result.Failure(e) => e };
}
function showF(Result<float, string> r): string {
  return match (r) { Result.Success(v) => "ok {v}", Result.Failure(e) => e };
}
function showS(Result<string, string> r): string {
  return match (r) { Result.Success(v) => "ok {v}", Result.Failure(e) => e };
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Output.printLine("int " + showI(calc(104)) + " " + showI(calc(7)));
  Output.printLine("flt " + showF(ratio(6)) + " str " + showS(label(3)));
  Output.printLine("two " + showI(both(4)) + " " + showI(both(5)));
  Output.printLine("par " + showI(param(new Result.Success(8))));
  Output.printLine("cls " + showI(usePt(4)) + " lst " + showI(useXs(4)));
  Output.printLine("mth " + showI(new Calc(5).add(6)));
  var lam = function(int n): Result<int, string> {
    var h = half(n)?;
    return new Result.Success(h * 3);
  };
  Output.printLine("lam " + showI(lam(8)) + " " + showI(lam(9)));
  Output.printLine("typ " + showI(typed(10)));
  Output.printLine("thr " + safe(6));
}
"##,
        "int ok 106 odd\nflt ok 5 str ok n3!\ntwo ok 11 odd\npar ok 7\ncls ok 5 lst ok 50\nmth ok 8\nlam ok 12 odd\ntyp ok 105\nthr 12\n",
        "TRY-UNWRAP-OPERAND `?`-unwrapped var",
    );
}

/// R9-AE-4: a number with a trailing `\n` is not a number on any leg. The PHP helpers' anchors were `$` without
/// `D`, which also matches before a final newline: `parseFloat("1.5\n")` was 1.5 there and `Decimal.of("1.5\n")`
/// died in `bccomp`, where the native legs answer `null`. `parseInt` agreed only because its overflow re-check
/// compares digits; it is pinned too.
#[test]
fn a_number_with_a_trailing_newline_is_not_a_number_on_any_leg() {
    agree_out_php(
        r#"import Core.Output;
import Core.String;
import Core.Decimal;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("int {String.parseInt("12\n") ?? -1}");
    Output.printLine("float {String.parseFloat("1.5\n") ?? -1.0}");
    Output.printLine("lax {String.parseFloat("1.5\n", true) ?? -1.0}");
    decimal d = Decimal.of("1.5\n") ?? 0d;
    Output.printLine("dec {d}");
    Output.printLine("ok {String.parseInt("12") ?? -1} {String.parseFloat("1.5") ?? -1.0} {Decimal.of("1.5") ?? 0d}");
}
"#,
        "int -1\nfloat -1\nlax -1\ndec 0\nok 12 1.5 1.5\n",
        "a_number_with_a_trailing_newline_is_not_a_number_on_any_leg",
    );
}

/// DECIMAL-NONCANONICAL-ON-PHP: `Decimal.of` renders the parsed value in its canonical form on
/// every leg. The PHP helper returned its input with only a `+` dropped, so `-0`, `.5`, `007`,
/// `-0.00` and `00.010` printed as written there while the native legs print `0`, `0.5`, `7`,
/// `0.00` and `0.010`. The scale (trailing zeros) is part of the value and stays.
#[test]
fn decimal_of_renders_the_canonical_form_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
import Core.Decimal;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    for (string s in ["-0", ".5", "-.5", "007", "-007.250", "+0.00", "-0.00", "00.010", "+12", "0", "-0.5", "+.5"]) {
        decimal d = Decimal.of(s) ?? 1d;
        Output.printLine("{s} {d} {d + 0d}");
    }
}
"#,
        "-0 0 0\n.5 0.5 0.5\n-.5 -0.5 -0.5\n007 7 7\n-007.250 -7.250 -7.250\n+0.00 0.00 0.00\n-0.00 0.00 0.00\n00.010 0.010 0.010\n+12 12 12\n0 0 0\n-0.5 -0.5 -0.5\n+.5 0.5 0.5\n",
        "decimal_of_renders_the_canonical_form_on_every_leg",
    );
}

/// STRING-DECREMENT-LEADING-ZERO: `String.decrement` follows PHP's `str_decrement`, which refuses a
/// string longer than one character that starts with `0` ("out of decrement range"). The native
/// legs accepted `"01"` and returned `"0"`, where PHP faults.
#[test]
fn string_decrement_refuses_a_leading_zero_on_every_leg() {
    for s in ["01", "0a", "00", "09z"] {
        agree_err_php(&format!(
            r#"import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {{
    Output.printLine("before");
    Output.printLine(String.decrement("{s}"));
}}
"#
        ));
    }
    agree_out_php(
        r#"import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    for (string s in ["a0", "100", "10", "b", "Ba", "z0"]) {
        Output.printLine("{s} {String.decrement(s)}");
    }
}
"#,
        "a0 9\n100 99\n10 9\nb a\nBa Az\nz0 y9\n",
        "string_decrement_refuses_a_leading_zero_on_every_leg",
    );
}

/// GROUPBY-FLOAT-KEY-PHP: a `List.groupBy` selector that returns a float faults on the native legs
/// (a float is not a map key); the PHP helper used it as an array key, which PHP truncates to an
/// int, so the program ran on with merged groups.
#[test]
fn group_by_with_a_float_key_is_refused() {
    refused(
        r#"import Core.Output;
import Core.List;
import Core.Map;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("before");
    var g = List.groupBy([1.5, 1.7, 2.5], function(float x): float => x);
    Output.printLine("{g.size()}");
}
"#,
        "E-MAP-KEY",
    );
}

/// TRANSPILE-CLASS-CONSTANT-NAMED-CLASS: PHP reserves `class` as a constant name in any case
/// (`Foo::class`), so a Phorj `const int CLASS` made the whole PHP file fatal. The transpiler renames
/// it; a neighbouring `CLASS_` constant must keep its own value.
#[test]
fn a_class_constant_named_class_runs_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

open class K {
    public const int CLASS = 3;
    public const int CLASS_ = 4;
    public function get(): int { return K.CLASS; }
}

class Sub extends K {}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("{K.CLASS} {K.CLASS_} {new K().get()} {Sub.CLASS}");
}
"#,
        "3 4 3 3\n",
        "a_class_constant_named_class_runs_on_every_leg",
    );
}

/// FORMAT-LEFT-JUSTIFY-ZERO: `String.format` follows PHP `sprintf` when `-` and `0` are both given:
/// PHP left-justifies and pads on the RIGHT with `0` for every conversion but `%d`, which pads with
/// spaces. The native legs always padded with spaces (`%-07.2f` of 3.14159: `3.14   ` against
/// PHP's `3.14000`). Expected text captured from PHP 8.6 and 8.5, which agree.
#[test]
fn format_left_justify_with_zero_pads_as_php_does() {
    agree_out_php(
        r#"import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(String.format("[%-08d][%-08d][%-0+8d][%-08x][%-08X][%-08o][%-08b]", [42, -42, 42, 42, 42, 42, 5]));
    Output.printLine(String.format("[%-012.2f][%-012.2f][%-014e][%-012g][%-012G][%-08s][%-07.2f]", [3.5, -3.5, 3.5, 3.5, -3.5, "ab", 3.14159]));
    Output.printLine(String.format("[%08d][%-8d][%-8s][%08.2f]", [-42, 42, "ab", -3.5]));
}
"#,
        "[42      ][-42     ][+42     ][2a000000][2A000000][52000000][10100000]\n[3.5000000000][-3.500000000][3.500000e+0000][3.5000000000][-3.500000000][ab000000][3.14000]\n[-0000042][42      ][ab      ][-0003.50]\n",
        "format_left_justify_with_zero_pads_as_php_does",
    );
}

/// FORMAT-WIDTH-WRAP: a width or precision too large for PHP's `sprintf` (above 2147483646) is a
/// fault on every leg. The native parser multiplied without a check, so a huge width wrapped
/// silently (`%18446744073709551618d` padded to 2) where PHP throws a ValueError.
#[test]
fn format_refuses_a_width_too_large_on_every_leg() {
    for spec in [
        "%18446744073709551618d",
        "%2147483648d",
        "%.18446744073709551618f",
        "%.99999999999f",
    ] {
        agree_err_php(&format!(
            r#"import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {{
    Output.printLine("before");
    string spec = "[" + "{spec}" + "]";
    Output.printLine(String.format(spec, [1]));
}}
"#
        ));
    }
}

/// R9-CJ-1 PARSEINT-INT-MIN: the PHP helper checked for a clamped `(int)` by negating the cast
/// value and comparing it to the input's digits, and `-PHP_INT_MIN` overflows to a float, so the
/// most negative `int` (with or without leading zeros) parsed as null on the PHP leg only. One past
/// either end still clamps in PHP and must stay null everywhere; `-0` is `0`.
#[test]
fn parse_int_accepts_the_most_negative_int_on_every_leg() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("min {String.parseInt("-9223372036854775808") ?? 0}");
    Output.printLine("lead {String.parseInt("-0009223372036854775808") ?? 0}");
    Output.printLine("max {String.parseInt("+9223372036854775807") ?? 0}");
    Output.printLine("over {String.parseInt("9223372036854775808") ?? 0}");
    Output.printLine("under {String.parseInt("-9223372036854775809") ?? 0}");
    Output.printLine("negzero {String.parseInt("-000") ?? 7}");
}
"#,
        "min -9223372036854775808\nlead -9223372036854775808\nmax 9223372036854775807\nover 0\nunder 0\nnegzero 0\n",
        "parse_int_accepts_the_most_negative_int_on_every_leg",
    );
}

/// R9-K4 MATH-LOG2: the native `Math.log2` computed `ln(x) / ln(2)` on the claim that PHP's
/// `log($x, 2)` does the same, but PHP calls C `log2()` for base 2: natively `Math.log2` of 2^29
/// printed `29.000000000000004` where PHP prints `29`, and 111 of 400 random inputs differed in the
/// last digit. Exact powers of two pin it on any platform (C `log2` is exact there); `3.0` is the
/// glibc digit string, and the edges must agree too.
#[test]
fn math_log2_matches_php_log_base_two_on_every_leg() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Math;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("{Math.log2(536870912.0)} {Math.log2(2147483648.0)}");
    Output.printLine("{Math.log2(140737488355328.0)} {Math.log2(4611686018427387904.0)}");
    Output.printLine("{Math.log2(0.5)} {Math.log2(1.0)} {Math.log2(3.0)}");
    Output.printLine("{Math.log2(0.0)} {Math.log2(-1.0)} {Math.log2(5e-324)}");
}
"#,
        "29 31\n47 62\n-1 0 1.584962500721156\n-inf NaN -1074\n",
        "math_log2_matches_php_log_base_two_on_every_leg",
    );
}

/// R9-K5 MATH-ATANH and its siblings found by a class sweep of every `Core.Math` float native (400
/// random inputs each against the PHP leg): `f64::atanh` is a Rust formula, not C `atanh`, and
/// `to_radians`/`to_degrees` multiply by a folded constant where PHP's `deg2rad`/`rad2deg` divide
/// first. The `degToRad`/`radToDeg` lines and the `atanh` edges (0, -0, ±1, out of domain, tiny) pin
/// on any platform; the other `atanh` lines are glibc's digits (host 2.39, image 2.41), so a red here
/// after an image bump means the libm changed its `atanh` (DEC-602).
#[test]
fn math_atanh_and_angle_conversions_match_php_on_every_leg() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Math;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("{Math.atanh(-0.180804621)} {Math.atanh(-0.95893539)} {Math.atanh(-0.981221824)}");
    Output.printLine("{Math.atanh(0.0)} {Math.atanh(-0.0)} {Math.atanh(1.0)} {Math.atanh(-1.0)}");
    Output.printLine("{Math.atanh(2.0)} {Math.atanh(0.000000001)}");
    Output.printLine("{Math.degToRad(530.870025138)} {Math.degToRad(-171.919689161)}");
    Output.printLine("{Math.degToRad(-452.407670737)} {Math.degToRad(180.0)}");
    Output.printLine("{Math.radToDeg(56.862795323)} {Math.radToDeg(-7.418313138)}");
    Output.printLine("{Math.radToDeg(32.032951804)} {Math.radToDeg(Math.pi())}");
}
"#,
        "-0.18281437694343353 -1.932504878139733 -2.329386835868484\n0 -0 inf -inf\nNaN 0.000000001\n9.265429838803165 -3.0005646248646576\n-7.896003415639051 3.141592653589793\n3257.9981833241372 -425.0380339138498\n1835.3529437151765 180\n",
        "math_atanh_and_angle_conversions_match_php_on_every_leg",
    );
}

/// R9-K3 FLOAT-TIE-PRINT: the PHP leg's float printer must pick Rust's shortest digits. Line 1: exact
/// decimal ties (`sprintf` rounds half-even, Rust up). Line 2: powers of two (2^172, 2^-24, -2^305),
/// whose narrow lower interval makes Rust print the candidate a unit above the nearest one. Line 3:
/// `614964354238347600.0` has a 5 after its shortest digits but is not an exact tie, so it stays
/// down, and three ordinary values keep their digits.
#[test]
fn float_ties_and_powers_of_two_print_rust_digits_on_every_leg() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("{2776729345073.15625} {1023143830883728.25} {-0.0 - 1.5} {0.0 - 2.5}");
    Output.printLine("{5.986310706507379e51} {5.960464477539063e-8} {0.0 - 6.518515124270356e91}");
    Output.printLine("{614964354238347600.0} {0.1 + 0.2} {1.0 / 3.0} {100.0}");
}
"#,
        "2776729345073.1563 1023143830883728.3 -1.5 -2.5\n\
         5986310706507379000000000000000000000000000000000000 0.00000005960464477539063 \
         -65185151242703560000000000000000000000000000000000000000000000000000000000000000000000000000\n\
         614964354238347600 0.30000000000000004 0.3333333333333333 100\n",
        "float_ties_and_powers_of_two_print_rust_digits_on_every_leg",
    );
}

/// R9-AE-12 MATCH-ARM-AFTER-CATCHALL: an arm after an unguarded catch-all never runs
/// (W-MATCH-UNREACHABLE), but the if-chain lowering kept emitting it as an `elseif` after the
/// catch-all's `else` (or its bare block when the catch-all is the first arm), which PHP rejects at
/// parse time. One line per position: assign, operand, return, statement, binding catch-all first;
/// the last line pins that a GUARDED binding is not a catch-all, so the arms after it survive.
#[test]
fn match_arm_after_a_catch_all_transpiles_on_every_leg() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

function pick(int n): string {
    return match (n) { 1 => "one", default => "other", 3 => "three" };
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int n = 3;
    string s = match (n) { 1 => "one", default => "other", 3 => "three" };
    Output.printLine(s);
    Output.printLine(match (n) { 1 => "one", default => "other", 3 => "three" } + "!");
    Output.printLine(pick(3));
    match (n) { default => Output.printLine("first"), 3 => Output.printLine("three") };
    string t = match (n) { k => "bound {k}", 3 => "three" };
    Output.printLine(t);
    string u = match (n) { k when k > 5 => "big {k}", 3 => "kept", default => "other" };
    Output.printLine(u);
}
"#,
        "other\nother!\nother\nfirst\nbound 3\nkept\n",
        "match_arm_after_a_catch_all_transpiles_on_every_leg",
    );
}

/// DEC-647 (NEG-POW-PRECEDENCE): `**` binds tighter than unary minus on every leg, as in PHP:
/// `-x ** 2` is `-(x ** 2)`. Includes the Invariant-7 operand shape `expr + 1`. `~` is not ruled
/// yet and keeps its old grouping (`~x ** 2` = 9).
#[test]
fn neg_pow_binds_like_php() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int x = 2;
    int a = -x ** 2;
    int b = -2 ** 2;
    int c = (-x) ** 2;
    int d = -x ** 2 + 1;
    int e = -x ** 3;
    float f = -2.0 ** 2.0;
    int g = -two() ** 2;
    int h = (-two()) ** 2;
    Output.printLine("{a} {b} {c} {d} {e} {f} {g} {h}");
}

function two(): int {
    return 2;
}
"#,
        "-4 -4 4 -3 -8 -4 -4 4\n",
        "neg_pow_binds_like_php",
    );
}

/// R9-AE-1 INT-POW: `int ** int` and `Math.integerPower` fault on a negative exponent and on
/// overflow (an exponent past `u32::MAX` included) on the native legs, while bare PHP `**`/`pow`
/// returned a float and exited 0. The first program pins the in-range values (PHP_INT_MIN, `0 ** 0`);
/// each fault program prints a line first, so the pre-fault stdout is compared too.
#[test]
fn int_power_faults_like_the_kernel_on_every_leg() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Math;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int b = 2;
    int z = 0;
    int m = -2;
    Output.printLine("{b ** 10} {b ** 62} {m ** 63} {m ** 3} {z ** z} {b ** z}");
    Output.printLine("{Math.integerPower(3, 4)} {Math.integerPower(m, 63)}");
}
"#,
        "1024 4611686018427387904 -9223372036854775808 -8 1 1\n81 -9223372036854775808\n",
        "int_power_faults_like_the_kernel_on_every_leg",
    );
    for expr in [
        "b ** e",
        "b ** 63",
        "one ** big",
        "z ** big",
        "Math.integerPower(b, e)",
        "Math.integerPower(b, 64)",
        "b.integerPower(e)",
        "Math.integerPower(one, big)",
        "(b ** 62) * 4",
        "b ** 62 + b ** 62",
    ] {
        // `Core.Math` only where it is used: an unused import is a check error, and a program that
        // fails its check "agrees" on every leg without running a single `**`.
        let math = if expr.contains("integerPower") {
            " import Core.Math;"
        } else {
            ""
        };
        let src = format!(
            r#"import Core.Output;{math} #[Entry(kind: EntryKind.Cli)] function main() -> void {{ int b = 2; int e = -1; int one = 1; int z = 0; int big = 5000000000; Output.printLine("before"); Output.printLine("{{{expr}}}"); }}"#
        );
        // Non-vacuous: the fault is a RUNTIME one, after the first line printed.
        let pkg = with_pkg(&src);
        assert_eq!(pre_fault_stdout(cmd_run_exit(&pkg)), "before\n", "{expr}");
        agree_err_php(&src);
    }
}

/// FLOAT-POW-ZERO-NEGATIVE: a float zero to a negative power is +-inf on every leg, but PHP 8.4+ also
/// printed "Deprecated: Power of base 0 and negative exponent" on stdout for bare `**` and `pow`. The
/// signs follow IEEE 754 `pow`: -inf only for -0.0 to a negative odd integer; -1.5 and -2.0 are not
/// odd integers, and -inf is not one (`is_finite`). Ordinary values pin that the helper's float path
/// still returns PHP's `**`. `php_n_args` sends notices to stderr where bcmath is loaded by `-d`, which
/// hides this one, so the PHP leg is run again with `display_errors=1` (stdout, as plain `php -n`).
#[test]
fn float_zero_to_a_negative_power_prints_no_php_notice() {
    let src = r#"package Main;
import Core.Output;
import Core.Math;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    float z = 0.0;
    float nz = -0.0;
    Output.printLine("{z ** -1.0} {nz ** -1.0} {z ** -2.0} {nz ** -2.0} {nz ** -1.5} {nz ** -3.0}");
    Output.printLine("{Math.pow(z, -1.0)} {Math.pow(nz, -3.0)} {Math.pow(nz, -4.0)} {nz ** -(z ** -1.0)}");
    Output.printLine("{2.0 ** 0.5} {2.0 ** 10.0} {z ** 0.0} {z ** 2.0} {nz ** 3.0} {Math.pow(9.0, 0.5)}");
}
"#;
    let expected =
        "inf -inf inf inf inf -inf\ninf -inf inf inf\n1.4142135623730951 1024 1 0 -0 3\n";
    let label = "float_zero_to_a_negative_power_prints_no_php_notice";
    agree_out_php(src, expected, label);
    let Some(php) = php_or_gate(label) else {
        return;
    };
    let path = std::env::temp_dir().join(format!("phorj_fpz_{}.php", std::process::id()));
    std::fs::write(
        &path,
        cli::cmd_transpile(&with_pkg(src)).expect("transpile ok"),
    )
    .unwrap();
    let out = Command::new(&php)
        .args(php_n_args(&php))
        .args(["-d", "display_errors=1", "-d", "display_startup_errors=0"])
        .arg(&path)
        .output()
        .expect("spawn php");
    let _ = std::fs::remove_file(&path);
    assert!(out.status.success(), "{label}: php exited non-zero");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        expected,
        "{label}: php stdout with notices on"
    );
}

/// UNTYPED-CHECKED-OPERAND: the transpiler picks a checked helper only for an operand it can type.
/// A local declared from a `match` or from `f()?` lost its declared type, and an `if`/`match` VALUE
/// had none, so `mv * 4` printed a float and exited 0 on PHP where every native leg faults. `**`
/// now also routes when only one operand is typed (the checker never mixes int and float there),
/// which covers a generic field. Each int case faults after `before`; the float cases print no PHP
/// deprecation notice with notices on stdout (see the FLOAT-POW-ZERO-NEGATIVE test).
#[test]
fn checked_ops_type_match_locals_if_values_and_one_sided_powers() {
    for expr in [
        "mv * 4",
        "pv * 4",
        "(if (c) { big } else { 1 }) * 4",
        "(if (c) { big } else { 1 }) + big",
        "(match (c) { true => big, default => 1 }) - (0 - big)",
        "h.v ** 63",
        "(if (c) { 2 } else { 3 }) ** 63",
        "mv ** 2",
        // `A(k) => k` binds `k`, which the transpiler cannot type; the `default` arm decides.
        "sv * 4",
    ] {
        let src = format!(
            r#"import Core.Output; import Core.Result.Success; enum Two {{ A(int n), B(int n) }} class Holder<T> {{ public T v; constructor(T v) {{ this.v = v; }} }} function wrap(int n): Result<int, string> {{ return new Success(n); }} function prop(int n): Result<int, string> {{ bool c = true; int big = n; int mv = match (c) {{ true => big, default => 1 }}; Holder<int> h = new Holder(2); int pv = wrap(n)?; Two t = new A(big); var sv = match (t) {{ A(k) => k, default => 0 }}; Output.printLine("before"); int r = {expr}; Output.printLine("{{r}}"); return new Success(pv); }} #[Entry(kind: EntryKind.Cli)] function main() -> void {{ discard prop(4611686018427387904); }}"#
        );
        let pkg = with_pkg(&src);
        assert_eq!(pre_fault_stdout(cmd_run_exit(&pkg)), "before\n", "{expr}");
        agree_err_php(&src);
    }
    // A constructor parameter, a property `set` parameter, a promoted-parameter constructor, the
    // explicit constructor of a multi-parent ancestor (`emit_synth_construct`) and a C-`for` init
    // local, each destructuring binder (tuple, typed tuple, list, struct) and an `if (var x = opt)`
    // bind are typed as well. Each prints the product: storing it in an `int` property would make
    // PHP throw a TypeError, a fault that hides the missing helper.
    for (body, printed) in [
        ("C c = new C(big); Output.printLine(\"{c.raw}\");", ""),
        // `new C(1)` prints its own `4` first.
        (
            "C c = new C(1); c.v = big; Output.printLine(\"{c.raw}\");",
            "4\n",
        ),
        ("D d = new D(big); Output.printLine(\"{d.n}\");", ""),
        ("P p = new P(big); Output.printLine(\"{p.r}\");", ""),
        (
            "for (mutable int i = big; i > 0; i = 0) { int r = i * 4; Output.printLine(\"{r}\"); }",
            "",
        ),
        (
            "for (mutable var i = big; i > 0; i = 0) { int r = i * 4; Output.printLine(\"{r}\"); }",
            "",
        ),
        ("var (a, b) = (big, 1); int r = a * 4; Output.printLine(\"{r}\");", ""),
        ("(int a, int b) = (big, 1); int r = a * 4; Output.printLine(\"{r}\");", ""),
        ("var (s, n) = pair(big); int r = n * 4; Output.printLine(\"{s}{r}\");", ""),
        ("var (s, n) = (\"x\", big); int r = n * 4; Output.printLine(\"{s}{r}\");", ""),
        ("List<int> xs = [big, 1]; var [a, b] = xs else { return; } int r = a * 4; Output.printLine(\"{r}\");", ""),
        ("Pt p = new Pt(big, 1); var Pt { x, y } = p; int r = x * 4; Output.printLine(\"{r}\");", ""),
        (
            "H<(int, int)> h = new H((big, 1)); (int a, int b) = h.v; int r = a * 4; Output.printLine(\"{r}\");",
            "",
        ),
        ("int? o = big; if (var x = o) { int r = x * 4; Output.printLine(\"{r}\"); }", ""),
    ] {
        let src = format!(
            r#"import Core.Output; class C {{ public mutable int raw; constructor(int n) {{ Output.printLine("{{n * 4}}"); this.raw = n; }} int v {{ get => this.raw; set(int n) {{ Output.printLine("{{n * 4}}"); this.raw = n; }} }} }} class D {{ constructor(public int n) {{ Output.printLine("{{n * 4}}"); }} }} open class P {{ public int r; constructor(int n) {{ Output.printLine("{{n * 4}}"); this.r = n; }} }} open class Q {{ }} class M extends P, Q {{ }} class Pt {{ constructor(public int x, public int y) {{}} }} class H<T> {{ public T v; constructor(T v) {{ this.v = v; }} }} function pair(int n): (string, int) {{ return ("s", n); }} #[Entry(kind: EntryKind.Cli)] function main() -> void {{ int big = 4611686018427387904; Output.printLine("before"); {body} }}"#
        );
        let pkg = with_pkg(&src);
        let pre = format!("before\n{printed}");
        assert_eq!(pre_fault_stdout(cmd_run_exit(&pkg)), pre, "{body}");
        agree_err_php(&src);
    }
    // A tuple literal is read position by position, never as its first element's kind.
    agree_out_php(
        r#"import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { var (f, n) = (1.5, 2); var (s, m) = ("ab", 2); string t = s + "c"; Output.printLine("{f * 2.0} {n * 3} {t} {m + 1}"); }"#,
        "3 6 abc 3\n",
        "destructured mixed tuple",
    );
    let src = r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;

class Holder<T> {
    public T v;
    constructor(T v) { this.v = v; }
}

#[Entry(kind: EntryKind.Cli)]
function main(): void {
    bool c = true;
    float mv = match (c) { true => 0.0, default => 1.0 };
    Holder<float> h = new Holder(0.0);
    float iv = (if (c) { 0.0 } else { 1.0 }) ** -1.0;
    Output.printLine("{mv ** -1.0} {h.v ** -1.0} {iv}");
}
"#;
    let expected = "inf inf inf\n";
    let label = "checked_ops_type_match_locals_if_values_and_one_sided_powers";
    agree_out_php(src, expected, label);
    let Some(php) = php_or_gate(label) else {
        return;
    };
    let path = std::env::temp_dir().join(format!("phorj_uco_{}.php", std::process::id()));
    std::fs::write(
        &path,
        cli::cmd_transpile(&with_pkg(src)).expect("transpile ok"),
    )
    .unwrap();
    let out = Command::new(&php)
        .args(php_n_args(&php))
        .args(["-d", "display_errors=1", "-d", "display_startup_errors=0"])
        .arg(&path)
        .output()
        .expect("spawn php");
    let _ = std::fs::remove_file(&path);
    assert!(out.status.success(), "{label}: php exited non-zero");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        expected,
        "{label}: php stdout with notices on"
    );
}

/// UNTYPED-CHECKED-OPERAND: a `match` value's kind never comes from an arm whose binder is read
/// untyped. `A(k) => k + 1` with an untyped `decimal` `k` reads as `Int` outside the arm (the
/// arithmetic kind trusts the one typed operand), which disagreed with the `decimal` default arm and
/// left `r` untyped: PHP printed `r * 2` as the float `4.5` where the native legs print `4.50`. Since
/// 2026-12-06 the arm is judged with `k` typed from the variant's payload (`decimal`), so it agrees
/// (`match_value_with_binding_arms_keeps_its_operator`); the name keeps the original rule's wording.
#[test]
fn match_value_kind_ignores_arms_that_bind_names() {
    agree_out_php(
        r#"import Core.Output; enum Dm { A(decimal n), B(decimal n) } #[Entry(kind: EntryKind.Cli)] function main() -> void { Dm m = new A(1.25d); var r = match (m) { A(k) => k + 1, default => 2.5d }; var z = r * 2; Output.printLine("{z}"); }"#,
        "4.50\n",
        "match_value_kind_ignores_arms_that_bind_names",
    );
}

/// UNTYPED-DECIMAL-OPERAND: a `var` the transpiler could not type took the PHP operator meant for an
/// untyped number. A match value whose arms all bind, and a `?`-unwrapped payload (core `Result` or a
/// program's own flipped one), lost their `decimal` kind: PHP printed `r * 2` as `4.5`, and read
/// `x + 1` as `Int` (its one typed operand) so `* 2` threw `OverflowException` from
/// `__phorj_checked_mul`. The checker now hands the backends the `var`'s inferred `int`/`decimal`.
/// The `int` all-binding match value faulted natively and printed a float, exit 0, on PHP.
#[test]
fn inferred_scalar_var_keeps_its_operator() {
    for (label, src) in [
        (
            "decimal all-binding match value",
            r#"import Core.Output; enum Dm { A(decimal n), B(decimal n) } #[Entry(kind: EntryKind.Cli)] function main() -> void { Dm m = new A(1.25d); var r = match (m) { A(k) => k + 1, B(k) => k + 2 }; var z = r * 2; Output.printLine("{z}"); }"#,
        ),
        (
            "decimal ?-local, core Result",
            r#"import Core.Output; import Core.Result.Success; function f(): Result<decimal, string> { return new Success(1.25d); } function g(): Result<decimal, string> { var x = f()?; var y = (x + 1) * 2; Output.printLine("{y}"); return new Success(y); } #[Entry(kind: EntryKind.Cli)] function main() -> void { discard g(); }"#,
        ),
        (
            "decimal ?-local, flipped user Result",
            r#"import Core.Output; enum Result<E, T> { Success(T value), Failure(E error) } function f(): Result<string, decimal> { return new Success(1.25d); } function g(): Result<string, decimal> { var x = f()?; var y = (x + 1) * 2; Output.printLine("{y}"); return new Success(y); } #[Entry(kind: EntryKind.Cli)] function main() -> void { discard g(); }"#,
        ),
    ] {
        agree_out_php(src, "4.50\n", label);
    }
    // The product is PRINTED, never stored through a typed slot (a PHP TypeError would pass as parity).
    // The `?` and generic-field shapes were listed under GENERIC-OPERAND-CHECKED-ARITH; a `var`
    // now carries the checker's `int`, so both route through `__phorj_checked_mul`.
    for (label, src) in [
        (
            "int all-binding match value",
            r#"import Core.Output; enum Im { A(int n), B(int n) } #[Entry(kind: EntryKind.Cli)] function main() -> void { Im m = new A(4611686018427387903); var r = match (m) { A(k) => k + 1, B(k) => k + 2 }; Output.printLine("before"); var z = r * 4; Output.printLine("{z}"); }"#,
        ),
        (
            "int ?-local, core Result",
            r#"import Core.Output; import Core.Result.Success; function f(): Result<int, string> { return new Success(4611686018427387903); } function g(): Result<int, string> { var x = f()?; Output.printLine("before"); var z = x * 4; Output.printLine("{z}"); return new Success(z); } #[Entry(kind: EntryKind.Cli)] function main() -> void { discard g(); }"#,
        ),
        (
            "int var from a generic field",
            r#"import Core.Output; class Holder<T> { public T v; constructor(T v) { this.v = v; } } #[Entry(kind: EntryKind.Cli)] function main() -> void { Holder<int> h = new Holder(4611686018427387903); var x = h.v; Output.printLine("before"); var z = x * 4; Output.printLine("{z}"); }"#,
        ),
    ] {
        assert_eq!(
            pre_fault_stdout(cmd_run_exit(&with_pkg(src))),
            "before\n",
            "{label}"
        );
        agree_err_php(src);
    }
}

/// UNTYPED-DECIMAL-OPERAND (the direct-operand remainder): a `match` VALUE whose arms all bind, used
/// directly as an operand, takes the kind its arms agree on once each arm's binders are typed the
/// way the arm's own emission types them (a variant payload, a struct field, a type pattern, a
/// catch-all binding the scrutinee). Before, every binding arm was ignored, the value was untyped and
/// the PHP leg took the bare operator: a `decimal` printed `4.5`, an `int` past `i64` a float.
#[test]
fn match_value_with_binding_arms_keeps_its_operator() {
    for (label, src) in [
        (
            "decimal variant payloads, parenthesized",
            r#"import Core.Output; enum Dm { A(decimal n), B(decimal n) } #[Entry(kind: EntryKind.Cli)] function main() -> void { Dm m = new A(1.25d); var z = (match (m) { A(k) => k + 1, B(k) => k + 2 }) * 2; Output.printLine("{z}"); }"#,
        ),
        (
            "decimal struct-pattern field",
            r#"import Core.Output; import Core.ErrorModule.LogicError; class Pt { constructor(public decimal x) {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { Pt p = new Pt(1.25d); try { var z = (match (p) { Pt { x } => x + 1, default => throw new LogicError("no") }) * 2; Output.printLine("{z}"); } catch (LogicError e) { Output.printLine("caught"); } }"#,
        ),
        (
            "decimal catch-all binding the scrutinee",
            r#"import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { decimal d = 1.25d; var z = (match (d) { x => x + 1 }) * 2; Output.printLine("{z}"); }"#,
        ),
        (
            "decimal nested variant payload (a `throw` arm is skipped)",
            r#"import Core.Output; import Core.ErrorModule.LogicError; enum In { V(decimal n) } enum Out { W(In i), U(In i) } #[Entry(kind: EntryKind.Cli)] function main() -> void { Out o = new W(new V(1.25d)); try { var z = (match (o) { W(V(k)) => k + 1, U(V(k)) => k + 2, default => throw new LogicError("no") }) * 2; Output.printLine("{z}"); } catch (LogicError e) { Output.printLine("caught"); } }"#,
        ),
    ] {
        agree_out_php(src, "4.50\n", label);
    }
    // The product is PRINTED, never stored through a typed slot (a PHP TypeError would pass as parity).
    for (label, src) in [
        (
            "int variant payloads past i64",
            r#"import Core.Output; enum Im { A(int n), B(int n) } #[Entry(kind: EntryKind.Cli)] function main() -> void { Im m = new A(4611686018427387903); Output.printLine("before"); var z = (match (m) { A(k) => k + 1, B(k) => k + 2 }) * 4; Output.printLine("{z}"); }"#,
        ),
        (
            "int type-pattern binding past i64",
            r#"import Core.Output; import Core.ErrorModule.LogicError; class Bx { constructor(public int v) {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { Bx b = new Bx(4611686018427387903); Output.printLine("before"); try { var z = (match (b) { Bx c => c.v + 1, default => throw new LogicError("no") }) * 4; Output.printLine("{z}"); } catch (LogicError e) { Output.printLine("caught"); } }"#,
        ),
    ] {
        assert_eq!(
            pre_fault_stdout(cmd_run_exit(&with_pkg(src))),
            "before\n",
            "{label}"
        );
        agree_err_php(src);
    }
    // A binder the transpiler cannot type (here: a catch-all over a read off an INFERRED generic
    // receiver, whose type arguments the transpiler never sees) must leave the value untyped, never
    // borrow the one typed operand of `x + 1` and become `Int`: that would route a `decimal` through
    // `__phorj_checked_mul` and throw (the wrong-kind trap). A generic payload over an ANNOTATED
    // receiver is typed since GENERIC-OPERAND-CHECKED-ARITH (`generic_member_read_takes_its_type_arguments_operator`).
    let php = transpile_ok(
        r#"import Core.Output; class Holder<T> { constructor(public T v) {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { var h = new Holder(1.25d); var z = (match (h.v) { x => x + 1 }) * 2; Output.printLine("{z}"); }"#,
    );
    assert!(
        !php.contains("__phorj_checked_mul"),
        "an untyped generic binder must not make the match value Int:\n{php}"
    );
}

/// GENERIC-OPERAND-CHECKED-ARITH: a read off a generic instantiation (`Holder<int> h; h.v * 4`), a
/// method returning the class parameter, a member typed with the parameter inside a container
/// (`List<T>`), a second parameter, and a generic enum's payload binder all take the TYPE ARGUMENT's
/// operator on the PHP leg. They were untyped there, so `+ - *` took PHP's bare operator: an int past
/// i64 printed a float where the native legs fault, and a `decimal` payload `k + 1` became a float that
/// a decimal helper then rejected (`strpos(): Argument #1 must be of type string`). The index of the
/// parameter is the DECLARING type's own (`enum R<E, T>` puts `T` second), never a guess.
#[test]
fn generic_member_read_takes_its_type_arguments_operator() {
    for (label, src) in [
        (
            "decimal generic payload beside a typed arm",
            r#"import Core.Output; enum Gx<T> { P(T v), N } #[Entry(kind: EntryKind.Cli)] function main() -> void { Gx<decimal> g = new P(1.25d); var z = (match (g) { P(k) => k + 1, N() => 0d }) * 2; Output.printLine("{z}"); }"#,
        ),
        (
            "decimal generic payloads in every arm",
            r#"import Core.Output; enum Gx<T> { P(T v), Q(T v) } #[Entry(kind: EntryKind.Cli)] function main() -> void { Gx<decimal> g = new P(1.25d); var z = (match (g) { P(k) => k + 1, Q(k) => k + 2 }) * 2; Output.printLine("{z}"); }"#,
        ),
    ] {
        agree_out_php(src, "4.50\n", label);
    }
    // The product is PRINTED, never stored through a typed slot (a PHP TypeError would pass as parity).
    for (label, src) in [
        (
            "int field read",
            r#"import Core.Output; class Holder<T> { constructor(public T v) {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { Holder<int> h = new Holder(4611686018427387904); Output.printLine("before"); Output.printLine("{h.v * 4}"); }"#,
        ),
        (
            "method returning the class parameter",
            r#"import Core.Output; class Holder<T> { constructor(public T v) {} function get() -> T { return this.v; } } #[Entry(kind: EntryKind.Cli)] function main() -> void { Holder<int> h = new Holder(4611686018427387904); Output.printLine("before"); Output.printLine("{h.get() * 4}"); }"#,
        ),
        (
            "second type parameter",
            r#"import Core.Output; class Pair<A, B> { constructor(public A a, public B b) {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { Pair<string, int> p = new Pair("x", 4611686018427387904); Output.printLine(p.a); Output.printLine("before"); Output.printLine("{p.b * 4}"); }"#,
        ),
        (
            "List<T> member",
            r#"import Core.Output; class Bag<T> { constructor(public List<T> xs) {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { Bag<int> b = new Bag([4611686018427387904]); Output.printLine("before"); Output.printLine("{b.xs[0] * 4}"); }"#,
        ),
        (
            "generic enum payload binder",
            r#"import Core.Output; enum Gx<T> { P(T v), Q(T v) } #[Entry(kind: EntryKind.Cli)] function main() -> void { Gx<int> g = new P(4611686018427387904); Output.printLine("before"); var z = match (g) { P(k) => k * 4, Q(k) => k * 4 }; Output.printLine("{z}"); }"#,
        ),
        (
            "flipped user enum, payload in the second position",
            r#"import Core.Output; enum R<E, T> { Bad(E e), Good(T t) } #[Entry(kind: EntryKind.Cli)] function main() -> void { R<string, int> r = new Good(4611686018427387904); Output.printLine("before"); var z = match (r) { Bad(e) => 0, Good(t) => t * 4 }; Output.printLine("{z}"); }"#,
        ),
    ] {
        assert_eq!(
            pre_fault_stdout(cmd_run_exit(&with_pkg(src))),
            if label == "second type parameter" {
                "x\nbefore\n"
            } else {
                "before\n"
            },
            "{label}"
        );
        agree_err_php(src);
    }
    // The flipped enum's FIRST argument must never type the `Good` payload: `string` would make `t * 4`
    // a concatenation-free string op, and a wrong kind is worse than none.
    agree_out_php(
        r#"import Core.Output; enum R<E, T> { Bad(E e), Good(T t) } #[Entry(kind: EntryKind.Cli)] function main() -> void { R<string, int> r = new Good(41); var z = match (r) { Bad(e) => 0, Good(t) => t + 1 }; Output.printLine("{z}"); }"#,
        "42\n",
        "flipped user enum, small int",
    );
    // A method's OWN type parameter has no position in the class: `pick<U>` on a `Holder<decimal>`
    // must not read `U` as the class's `decimal` (`3 * 2` is int arithmetic, never bcmath).
    agree_out_php(
        r#"import Core.Output; class Holder<T> { constructor(public T v) {} function pick<U>(U a) -> U { return a; } } #[Entry(kind: EntryKind.Cli)] function main() -> void { Holder<decimal> h = new Holder(1.25d); Output.printLine("{h.pick(3) * 2}"); }"#,
        "6\n",
        "method's own type parameter on a decimal instance",
    );
}

/// SORTWITH-PANIC (P0, 2026-12-06): `a <=> b` over floats is not a total order once a NaN is in the
/// list, and std's `sort_by` (Rust ≥ 1.81) may detect that and PANIC — this exact program aborted
/// both native legs with rc=101 (`user-provided comparison function does not correctly implement a
/// total order`). A user comparator, however wrong, must never abort `phg`: every leg runs, agrees on the
/// order (the PHP helper runs the native algorithm, DEC-603), and returns a permutation of the input.
#[test]
fn sort_with_a_non_total_comparator_never_aborts() {
    let vals: Vec<String> = (0..60)
        .map(|i| {
            if i % 7 == 0 {
                "n".to_string()
            } else {
                format!("{}.5", (i * 37) % 101)
            }
        })
        .collect();
    let src = format!(
        r#"import Core.Output; import Core.List; import Core.Math; #[Entry(kind: EntryKind.Cli)] function main() -> void {{ var n = Math.nan(); List<float> xs = [{}]; var s = List.sortWith(xs, function(float a, float b): int {{ return a <=> b; }}); foreach (s as x) {{ Output.printLine("{{x}}"); }} }}"#,
        vals.join(", ")
    );
    let out = cmd_treewalk(&with_pkg(&src)).expect("the sort runs");
    agree_out_php(&src, &out, "a comparator that is no total order");
    let out = cmd_treewalk(&with_pkg(&src)).expect("the sort runs");
    let mut got: Vec<&str> = out.lines().collect();
    let mut want: Vec<String> = vals
        .iter()
        .map(|v| {
            if v == "n" {
                "NaN".to_string()
            } else {
                v.clone()
            }
        })
        .collect();
    got.sort_unstable();
    want.sort_unstable();
    assert_eq!(got, want, "the sorted list is a permutation of its input");
}

/// A set is a class in the generated PHP (DEC-851). As the plain array it was, two sets of one content in
/// another order were unequal, `Debug.dump` printed a list, and `f(List<int>)` with `f(Set<int>)` was refused.
#[test]
fn a_set_is_no_list_on_any_leg() {
    agree_out_php(
        r#"import Core.Output; import Core.Set; import Core.List; import Core.Map; import Core.DebugModule.Debug; import Core.Reflection;
enum Bag { Of(Set<int> items) }
class Seen { static Set<int> all = Set.of([5, 6]); }
class Tags { constructor(public Set<string> names, public Set<int>? more) {} }
function kind(List<int> xs): string { return "list"; }
function kind(Set<int> xs): string { return "set"; }
function same<T>(T a, T b): bool { return a == b; }
function first(Set<string>? s): string { if (s is null) { return "none"; } for (string x in s) { return x; } return "empty"; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Set<int> a = Set.of([1, 2, 3]); Set<int> b = Set.of([3, 1, 2, 3]);
    Output.printLine("{a == b} {a != b} {a == Set.of([1, 2])} {same(a, b)}");
    Output.printLine("{List.contains([a], b)} {[a] == [b]} {["k" => a] == ["k" => b]} {new Bag.Of(a) == new Bag.Of(b)}");
    Output.printLine("{new Tags(Set.of(["x", "y"]), a) == new Tags(Set.of(["y", "x"]), b)}");
    Output.printLine("{kind([1])} {kind(a)} {Reflection.kind(a)} {Reflection.className(a) ?? "none"} {Reflection.typeName(a)}");
    Set<string> s = Set.of(["10", "9", "010", "10", ""]);
    Output.printLine("{s.size()} {s.contains("10")} {s.contains("1")} {s.contains("")} {first(s)} {first(null)}");
    for (string x in s.add("9").add("é").remove("10")) { Output.print("[{x}]"); }
    Set<bool> t = Set.of([false, true, false]);
    Output.printLine(" {t.size()} {t.contains(false)} {t.remove(false).contains(false)}");
    Set<int> u = b.union(Set.of([9, 1])); Set<int> none = Set.of(new List<int>());
    for (int x in u) { Output.print("{x} "); }
    for (int x in u.intersection(Set.of([9, 2, 3]))) { Output.print("i{x} "); }
    for (int x in u.difference(a)) { Output.print("d{x} "); }
    Output.printLine("{a.isSubset(u)} {u.isSubset(a)} {u.isSuperset(a)} {none.isEmpty()} {none.isSubset(a)} {none == Set.difference(a, b)}");
    discard Debug.dump([a, u]);
    discard Debug.dump(new Tags(s, null));
    Output.printLine("{u.toList()[3]} {Seen.all == Set.of([6, 5])}");
}"#,
        r#"true false false true
true true true true
true
list set array none Set
4 true false true 10 none
[9][010][][é] 2 true false
3 1 2 9 i3 i2 i9 d9 true false true true true true
[Set { 1, 2, 3 }, Set { 3, 1, 2, 9 }]
Tags { more: null, names: Set { "10", "9", "010", "" } }
9 true
"#,
        "a_set_is_no_list",
    );
}

/// A program that names the type and makes no set emits no class for it.
#[test]
fn a_set_type_alone_needs_no_class() {
    let src = r#"import Core.Output;
function g(Set<int>? s): string { if (s is null) { return "a"; } return "b"; }
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(g(null)); }"#;
    agree_out_php(src, "a\n", "a_set_type_alone_needs_no_class");
}

/// `padLeft` and `padRight` count characters (DEC-775): `"café"` is four wide, and a pad is cut between
/// two of them, where it used to fault.
#[test]
fn a_pad_counts_characters() {
    let src = r#"import Core.Output; import Core.String;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    for (string s in ["", "7", "café", "日本", "toolong"]) {
        for (string p in [".", "é", "ab", "→日x"]) {
            for (int w in [-1, 0, 1, 4, 5, 6, 7, 11]) {
                Output.printLine("[{s.padLeft(w, p)}] [{s.padRight(w, p)}]");
            }
        }
    }
    Output.printLine("{"é".padLeft(1, "")}");
}"#;
    let out = cmd_treewalk(&with_pkg(src)).expect("runs");
    assert!(out.contains("[..café] [café..]\n"), "{out}");
    assert!(out.contains("[→日x日本] [日本→日x]\n"), "{out}");
    agree_out_php(src, &out, "a_pad_counts_characters");
    agree_err_php(
        r#"import Core.Output; import Core.String; #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("é".padLeft(3, "")); }"#,
    );
}

/// A comparator is the program's own code, so which pairs it sees, in which order, is part of the output
/// (DEC-603). PHP's `usort` asks about others: for `[3, 2, 1]` already.
#[test]
fn sort_with_asks_the_same_questions_on_every_leg() {
    let src = r#"import Core.Output; import Core.List;
function sorted(string tag, List<int> xs, (int, int) => int cmp): void {
    List<int> ys = List.sortWith(xs, function(int a, int b): int { Output.print(" {a}:{b}"); return cmp(a, b); });
    mutable string out = tag; for (int y in ys) { out = out + " {y}"; }
    Output.printLine(" | {out}");
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    for (int n in [0, 1, 2, 3, 5, 16, 17, 31, 32, 33, 48, 70]) {
        mutable List<int> ups = new List<int>(); mutable int i = 0;
        while (i < n) { ups = ups.append(i); i = i + 1; }
        List<int> down = ups.map(function(int x): int => n - x);
        List<int> mixed = ups.map(function(int x): int => (x * 37 + 11) % 23);
        List<int> blocks = ups.map(function(int x): int => (x / 16) * 16 + 15 - x % 16);
        for ((string tag, List<int> xs) in [("up", ups), ("down", down), ("mixed", mixed), ("blocks", blocks)]) {
            sorted("{tag} {n}", xs, function(int a, int b): int => a <=> b);
            sorted("{tag} {n} greater", xs, function(int a, int b): int => 1);
            sorted("{tag} {n} odd", xs, function(int a, int b): int => (a * 7 + b * 3) % 5 - 2);
        }
    }
}"#;
    let out = cmd_treewalk(&with_pkg(src)).expect("runs");
    assert_eq!(out.lines().count(), 144, "{out}");
    agree_out_php(src, &out, "the comparator's questions");
}

/// R9-AE-8: the natural float order and the folds follow PHP's `<=>`. Inside a sort `-0.0` and `0.0` are
/// EQUAL (the stable sort keeps their input order; the native comparator used `total_cmp`, which puts
/// every `-0` first). `min`/`max`/`minBy`/`maxBy` run the PHP helpers' loop (first element first, replaced
/// only on a strict `<`/`>`), where a NaN compares Greater both ways: `[NaN, 2, 1].max()` is `2` on PHP,
/// and was `NaN` natively.
#[test]
fn float_order_and_folds_follow_php_spaceship() {
    agree_out_php(
        r#"import Core.Output; import Core.List; import Core.Math;
function show(string tag, List<float> xs): void { mutable string s = tag; for (float x in xs) { s = s + " " + "{x}"; } Output.printLine(s); }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    List<float> z = [0.0, -0.0, 1.0, -0.0, 0.0, -1.0];
    show("sort", z.sort());
    show("desc", z.sortDescending());
    show("with", List.sortWith(z, function(float a, float b): int { return a <=> b; }));
    List<float> a = [-0.0, 0.0];
    List<float> b = [0.0, -0.0];
    Output.printLine("min {a.min() ?? 9.0} {b.min() ?? 9.0} max {a.max() ?? 9.0} {b.max() ?? 9.0}");
    float n = Math.nan();
    List<List<float>> ns = [[n, 2.0, 1.0], [2.0, n, 1.0], [2.0, 1.0, n], [n]];
    for (List<float> l in ns) { Output.printLine("nan min {l.min() ?? 9.0} max {l.max() ?? 9.0}"); }
    List<int> ids = [0, 1, 2, 3, 4];
    List<float> k1 = [0.0, -0.0, n, 3.0, -0.0];
    List<float> k2 = [n, 1.0, 5.0, -2.0, n];
    Output.printLine("by {List.minBy(ids, function(int i): float => k1[i]) ?? 9} {List.maxBy(ids, function(int i): float => k1[i]) ?? 9}");
    Output.printLine("by2 {List.minBy(ids, function(int i): float => k2[i]) ?? 9} {List.maxBy(ids, function(int i): float => k2[i]) ?? 9}");
}"#,
        "sort -1 0 -0 -0 0 1\ndesc 1 0 -0 -0 0 -1\nwith -1 0 -0 -0 0 1\nmin -0 0 max -0 0\nnan min NaN max 2\nnan min 1 max 1\nnan min 1 max NaN\nnan min NaN max NaN\nby 0 3\nby2 0 4\n",
        "float_order_and_folds_follow_php_spaceship",
    );
}

/// CLASS-DECL-ORDER: PHP declares a type when execution reaches it and hoists only one with no parent
/// and no interface, so a child emitted before such a parent fatals (`Class "B" not found`) while the
/// Phorj backends, which read the whole program first, run it. The transpiler emits every type after
/// what it extends, implements or uses: a chain declared child-first, a class implementing an interface
/// that extends a later one (itself extending a later one, so it is not hoisted), and a class whose later
/// parent implements a later interface.
#[test]
fn types_declared_before_their_parents_run_on_the_php_leg() {
    agree_out_php(
        r#"import Core.Output;
class C extends B { public constructor() {} }
open class B extends A { public constructor() {} }
open class A { public constructor() {} public function a(): string { return "a"; } }
class K implements Loud { public constructor() {} public function name(): string { return "k"; } public function shout(): string { return "K"; } public function tag(): string { return "t"; } }
interface Loud extends Named { function shout(): string; }
interface Named extends Tagged { function name(): string; }
interface Tagged { function tag(): string; }
class D extends E { public constructor() {} }
open class E implements Named { public constructor() {} public function name(): string { return "e"; } public function tag(): string { return "u"; } }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    C c = new C();
    Loud k = new K();
    D d = new D();
    Output.printLine(c.a() + k.name() + k.shout() + d.name() + k.tag() + d.tag());
}"#,
        "akKetu\n",
        "types_declared_before_their_parents_run_on_the_php_leg",
    );
}

/// CLASS-DECL-ORDER: a program already in dependency order keeps its source order (the emit moves a
/// type only when an edge forces it), and a child declared first is emitted after its parent.
#[test]
fn declaration_order_moves_a_type_only_when_it_must() {
    let pos = |php: &str, decl: &str| {
        php.find(decl)
            .unwrap_or_else(|| panic!("`{decl}` not emitted:\n{php}"))
    };
    let ordered = cli::cmd_transpile(&with_pkg(
        "open class A { public constructor() {} }\nclass X { public constructor() {} }\nclass B extends A { public constructor() {} }\n#[Entry(kind: EntryKind.Cli)] function main(): void {}",
    ))
    .expect("transpile ok");
    assert!(
        pos(&ordered, "class A ") < pos(&ordered, "class X "),
        "{ordered}"
    );
    assert!(
        pos(&ordered, "class X ") < pos(&ordered, "class B "),
        "{ordered}"
    );
    let reversed = cli::cmd_transpile(&with_pkg(
        "class X { public constructor() {} }\nclass B extends A { public constructor() {} }\nopen class A { public constructor() {} }\n#[Entry(kind: EntryKind.Cli)] function main(): void {}",
    ))
    .expect("transpile ok");
    assert!(
        pos(&reversed, "class X ") < pos(&reversed, "class A "),
        "{reversed}"
    );
    assert!(
        pos(&reversed, "class A ") < pos(&reversed, "class B "),
        "{reversed}"
    );
}

/// OVERLOAD-DISPATCH-ORDER: the PHP dispatcher tests the overloads in a stable sort of the "more
/// specific than" partial order, and a stable sort cannot place `f(A)` ahead of `f(B)` (for
/// `A extends B`) when an unrelated `f(X)` sits between them: it compares only neighbours, which are
/// incomparable. `f(new A())` took `f(B)` on PHP (`BBX`, not `ABX`). Free functions and methods.
#[test]
fn overload_dispatch_tests_the_most_specific_overload_first() {
    agree_out_php(
        r#"import Core.Output;
open class B { public constructor() {} }
class A extends B { public constructor() {} }
class X { public constructor() {} }
function f(B x): string { return "B"; }
function f(X x): string { return "X"; }
function f(A x): string { return "A"; }
class Pick {
    public constructor() {}
    public function g(B x): string { return "b"; }
    public function g(X x): string { return "x"; }
    public function g(A x): string { return "a"; }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Pick p = new Pick();
    Output.printLine(f(new A()) + f(new B()) + f(new X()) + p.g(new A()) + p.g(new B()) + p.g(new X()));
}"#,
        "ABXabx\n",
        "overload_dispatch_tests_the_most_specific_overload_first",
    );
}

/// CLASS-DECL-ORDER across packages: each package is a `namespace X {}` block, emitted alphabetically,
/// so `Acme\Kid extends \Zed\Base` came before the `Zed` block, and `Base` (it implements an interface)
/// is not hoisted: `Class "Zed\Base" not found` on PHP. A block now follows the blocks it depends on.
#[test]
fn a_child_in_an_earlier_package_than_its_parent_runs_on_the_php_leg() {
    let entry = write_plain_project(
        "decl_order_xns",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Acme.Kid;\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    Output.printLine(new Kid().name());\n}\n",
            ),
            (
                "Acme/Kid.phg",
                "package Acme;\nimport Zed.Base;\nclass Kid extends Base {\n    public constructor() {}\n}\n",
            ),
            (
                "Zed/Base.phg",
                "package Zed;\nopen class Base implements Named {\n    public constructor() {}\n    public function name(): string { return \"base\"; }\n}\n",
            ),
            (
                "Zed/Named.phg",
                "package Zed;\ninterface Named {\n    function name(): string;\n}\n",
            ),
        ],
    );
    project_agrees_php(
        &entry,
        "base\n",
        "a_child_in_an_earlier_package_than_its_parent_runs_on_the_php_leg",
    );
}

/// GENERIC-INFERRED-RECEIVER: a generic instance held in a `var` (its type never written) reached the
/// transpiler as the bare class, so its generic members were untyped on the PHP leg: `var h = new
/// Holder(4611686018427387904); h.v * 4` printed a float on PHP where both native legs fault, and a
/// `decimal` read printed `2.5` for `2.50`. The annotated form (`Holder<int> h`) was already typed.
#[test]
fn an_inferred_generic_receiver_takes_its_type_arguments_operator() {
    agree_out_php(
        r#"import Core.Output;
class Holder<T> { constructor(public T v) {} function get() -> T { return this.v; } }
class Pair<A, B> { constructor(public A a, public B b) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var h = new Holder(1.25d);
    var p = new Pair("x", 1.10d);
    var f = new Holder(2.5);
    var s = new Holder("7");
    var b = new Holder(true);
    var m = (match (h.v) { x => x + 1 }) * 2;
    Output.printLine("{h.v * 2} {h.get() * 2} {p.b * 3} {m}");
    Output.printLine("{f.v * 2.0} {s.v + "1"} {b.v} {h.v == 1.250d}");
}"#,
        "2.50 2.50 3.30 4.50\n5 71 true true\n",
        "an_inferred_generic_receiver_takes_its_type_arguments_operator",
    );
    // A generic enum (one type argument left unbound by its constructor), a generic interface, a
    // generic function's result and a non-generic class returned by a generic function.
    agree_out_php(
        r#"import Core.Output;
enum Opt<T> { Nothing, Some(T value) }
enum Result<T, E> { Success(T value), Failure(E error) }
class Box<T> { constructor(public T v) {} }
interface Src<T> { function get(): T; }
class DecSrc implements Src<decimal> { constructor() {} function get(): decimal { return 1.25d; } }
class Big { constructor() {} function n(): decimal { return 2.20d; } }
function mk(): Src<decimal> { return new DecSrc(); }
function same<T>(Src<T> s): Src<T> { return s; }
function wrap<T>(T x): Box<T> { return new Box(x); }
function first<T>(List<T> xs): T { return xs[0]; }
class Pair<A, B> { constructor(public A a, public B b) {} }
function half<T>(T x): string { var p = new Pair(x, 1.25d); return "{p.b * 2}"; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var o = new Opt.Some(1.25d);
    var a = match (o) { Opt.Some(x) => x * 2, Opt.Nothing() => 0.00d };
    var r = new Success(1.25d);
    var c = match (r) { Success(v) => v * 2, Failure(e) => 0.00d };
    var s = same(mk());
    var w = wrap(1.25d);
    var b = first([new Big()]);
    Output.printLine("{a} {c} {s.get() * 2} {w.v * 2} {b.n() * 2} {half(true)}");
}"#,
        "2.50 2.50 2.50 2.50 4.40 2.50\n",
        "an_inferred_generic_receiver_takes_its_type_arguments_operator (enum, interface, function result)",
    );
    // The product is PRINTED, never stored through a typed slot (a PHP TypeError would pass as parity).
    for (label, src) in [
        (
            "field",
            r#"import Core.Output; class Holder<T> { constructor(public T v) {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { var h = new Holder(4611686018427387904); Output.printLine("before"); Output.printLine("{h.v * 4}"); }"#,
        ),
        (
            "method",
            r#"import Core.Output; class Holder<T> { constructor(public T v) {} function get() -> T { return this.v; } } #[Entry(kind: EntryKind.Cli)] function main() -> void { var h = new Holder(4611686018427387904); Output.printLine("before"); Output.printLine("{h.get() * 4}"); }"#,
        ),
    ] {
        assert_eq!(
            pre_fault_stdout(cmd_run_exit(&with_pkg(src))),
            "before\n",
            "{label}"
        );
        agree_err_php(src);
    }
}

/// VALIDATION-regex-trailing-newline: `isInt`/`isNumber`/`isAlpha`/`isAlnum`/`isHex` transpiled to
/// `preg_match('/^…$/')`, whose `$` also matches before a final `\n`, so `isAlpha("abc\n")` was
/// `true` on PHP and `false` natively. Every predicate, on a trailing `\n`, a trailing `\r`, an inner
/// `\n` and the clean input.
#[test]
fn validation_predicates_reject_a_trailing_newline_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
import Core.Validation;
#[Entry(kind: EntryKind.Cli)] function main(): void {
    for (string s in ["42", "42\n", "-7\n", "3.5\n", "abc\n", "ab1\n", "ff\n", "ff\r", "a\nb", "ff"]) {
        Output.printLine("{Validation.isInt(s)} {Validation.isNumber(s)} {Validation.isAlpha(s)} {Validation.isAlnum(s)} {Validation.isHex(s)}");
    }
}"#,
        "true true false true true\nfalse false false false false\nfalse false false false false\nfalse false false false false\nfalse false false false false\nfalse false false false false\nfalse false false false false\nfalse false false false false\nfalse false false false false\nfalse false true true true\n",
        "validation_predicates_reject_a_trailing_newline_on_every_leg",
    );
}

/// ARM-JOIN-NARROW: a `match` or list literal whose first arm is a subclass and a later one its parent
/// was typed as the subclass, so `Kid om = match (…)` held a `Par` and the VM's `with` rebuilt it as
/// a `Kid` (`match kid` natively on the VM, `match par` on the tree-walker and PHP). The wider type
/// now wins, so the `var` forms below hold a `Par` on every leg.
#[test]
fn a_match_or_list_of_a_class_and_its_parent_is_the_parent() {
    agree_out_php(
        r#"import Core.Output;
open class Par { constructor(public int x) {} public open function who(): string { return "par"; } }
class Kid extends Par { constructor(public int x) {} public function who(): string { return "kid"; } }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    int k = 1;
    var om = match (k) { 0 => new Kid(0), default => new Par(3) };
    var w = om with { x = 4 };
    var l = [new Kid(1), new Par(2)];
    var c = l[1] with { x = 9 };
    var m = ["a" => new Kid(1), "b" => new Par(2)];
    var d = m["b"] with { x = 7 };
    Output.printLine("match {w.who()} {w.x} list {c.who()} {c.x} map {d.who()} {d.x}");
}"#,
        "match par 4 list par 9 map par 7\n",
        "a_match_or_list_of_a_class_and_its_parent_is_the_parent",
    );
}

/// LIST-CONTAINS-INSTANCES: the list searches compared with PHP's strict `in_array`/`array_search`,
/// which is IDENTITY on two instances, scale-sensitive on two decimals and order-sensitive on two
/// maps, where native equality (`eq_val`) is field-wise, numeric and order-independent. Each line
/// below printed the wrong answer on PHP. Strings stay exact (`"10"` is not `"10.0"`, inside an
/// instance too) and a closure equals nothing, not even itself.
#[test]
fn list_searches_use_value_equality_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
import Core.Map;
class Pt { constructor(public int x) {} }
class Name { constructor(public string s) {} }
open class Base { constructor(public int k) {} }
class KidB extends Base { constructor(public int k, public decimal d) {} }
function has<T>(List<T> xs, T v): bool { return List.contains(xs, v); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    List<Pt> ps = [new Pt(1), new Pt(2), new Pt(1)];
    Output.printLine("pt {List.contains(ps, new Pt(2))} {List.indexOf(ps, new Pt(2)) ?? -1} {List.lastIndexOf(ps, new Pt(1)) ?? -1} {List.length(List.unique(ps))} {List.length(List.difference(ps, [new Pt(1)]))} {List.length(List.intersection(ps, [new Pt(1)]))}");
    List<decimal> ds = [1.50d, 2.0d, 1.5d];
    Output.printLine("dec {List.contains(ds, 1.5d)} {List.indexOf(ds, 2d) ?? -1} {List.lastIndexOf(ds, 1.500d) ?? -1} {List.length(List.unique(ds))} {List.length(List.difference(ds, [1.5d]))} {List.length(List.intersection(ds, [2d]))}");
    List<Map<string, int>> ms = [["a" => 1, "b" => 2]];
    Map<string, int> m2 = ["b" => 2, "a" => 1];
    Map<string, Pt> mp = ["k" => new Pt(3)];
    Output.printLine("map {List.contains(ms, m2)} {Map.containsValue(mp, new Pt(3))} {Map.containsValue(mp, new Pt(4))}");
    List<Name> ns = [new Name("10")];
    Output.printLine("str {List.contains(["10"], "10.0")} {List.contains(ns, new Name("10.0"))} {List.contains(ns, new Name("10"))} {List.indexOf(["1e1", "10"], "10") ?? -1}");
    Output.printLine("sib {List.length(List.unique([new Base(1), new KidB(1, 1.50d), new KidB(1, 1.5d)]))}");
    List<Pt?> os = [null, new Pt(1)];
    Output.printLine("opt {List.contains(os, null)} {List.indexOf(os, new Pt(1)) ?? -1}");
    Output.printLine("gen {has(ps, new Pt(1))} {has([1, 2], 2)} {has(["10"], "10.0")}");
    Output.printLine("scalar {List.contains([1, 2], 2)} {List.contains([0.0], -0.0)} {List.indexOf([true, false], false) ?? -1}");
    var f = function(int x) -> int { return x; };
    List<(int) -> int> fs = [f];
    Output.printLine("fn {List.contains(fs, f)}");
}"#,
        "pt true 1 2 2 1 2\ndec true 1 2 2 1 1\nmap true true false\nstr false false true 1\nsib 2\nopt true 1\ngen true true false\nscalar true true 1\nfn false\n",
        "list_searches_use_value_equality_on_every_leg",
    );
}

/// LIST-CONTAINS-INSTANCES, the other structural kinds: an enum variant is a class on the PHP leg, so
/// strict `in_array` was identity there too (`[new Color.Red()]` did not contain `new Color.Red()`),
/// and tuples and nested lists take the same `__phorj_eq` path; the pipe form reaches the same lowering.
#[test]
fn list_searches_on_enums_tuples_and_nested_lists_agree() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
import Core.Map;
enum Color { Red, Green, Blue }
enum Shape { Circle(int r), Square(int s) }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    List<Color> cs = [new Color.Red(), new Color.Green(), new Color.Red()];
    Output.printLine("unit {List.contains(cs, new Color.Green())} {List.contains(cs, new Color.Blue())} {List.indexOf(cs, new Color.Red()) ?? -1} {List.lastIndexOf(cs, new Color.Red()) ?? -1} {List.length(List.unique(cs))} {List.length(List.difference(cs, [new Color.Red()]))}");
    List<Shape> ss = [new Shape.Circle(1), new Shape.Square(2), new Shape.Circle(1)];
    Output.printLine("payload {List.contains(ss, new Shape.Square(2))} {List.contains(ss, new Shape.Square(3))} {List.lastIndexOf(ss, new Shape.Circle(1)) ?? -1} {List.length(List.intersection(ss, [new Shape.Circle(1)]))}");
    Map<string, Color> mc = ["a" => new Color.Red()];
    Output.printLine("map {Map.containsValue(mc, new Color.Red())} {Map.containsValue(mc, new Color.Blue())}");
    List<(int, string)> ts = [(1, "a"), (2, "b")];
    List<List<int>> ns = [[1, 2], [3]];
    Output.printLine("tuple {List.indexOf(ts, (2, "b")) ?? -1} {List.contains(ts, (2, "c"))} nested {List.contains(ns, [3])} {List.contains(ns, [2, 1])}");
    bool p = ss |> List.contains(%, new Shape.Circle(1));
    Output.printLine("pipe {p}");
}"#,
        "unit true false 0 2 2 1\npayload true false 2 2\nmap true false\ntuple 1 false nested true false\npipe true\n",
        "list searches on enums, tuples and nested lists",
    );
}

/// LIST-CONTAINS-INSTANCES: the comparison is chosen from the kinds. Scalars and strings keep PHP's
/// strict search byte for byte (no helper, no loop); a decimal list compares with `==` (mode 1) and an
/// instance list with `__phorj_eq` (mode 2).
#[test]
fn list_search_comparison_follows_the_element_kind() {
    let php = transpile_ok(
        r#"import Core.Output;
import Core.List;
class Pt { constructor(public int x) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    List<int> xs = [1, 2];
    List<string> ss = ["a"];
    List<decimal> ds = [1.5d];
    List<Pt> ps = [new Pt(1)];
    Output.printLine("{List.contains(xs, 2)} {List.contains(ss, "b")} {List.contains(ds, 1.50d)} {List.contains(ps, new Pt(1))} {List.indexOf(xs, 2) ?? -1}");
}"#,
    );
    for want in [
        "in_array(2, $xs, true)",
        r#"in_array("b", $ss, true)"#,
        r#"__phorj_search("1.50", $ds, 1, 1)"#,
        "__phorj_search(new Pt(1), $ps, 1)",
        "__phorj_index_of($xs, 2)",
    ] {
        assert!(php.contains(want), "missing `{want}` in:\n{php}");
    }
}

/// LIST-CONTAINS-INSTANCES in a namespaced (multi-package) project: the helper call takes its `\`
/// prefix and the structural search still finds a field-equal instance from another package.
#[test]
fn list_searches_use_value_equality_across_packages() {
    let entry = write_plain_project(
        "list_search_xpkg",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.List;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.Pt;\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    List<Pt> ps = [new Pt(1), new Pt(1)];\n    List<decimal> ds = [1.50d];\n    Output.printLine(\"{List.contains(ps, new Pt(1))} {List.length(List.unique(ps))} {List.indexOf(ds, 1.5d) ?? -1}\");\n}\n",
            ),
            (
                "Lib/Pt.phg",
                "package Lib;\nclass Pt {\n    public constructor(public int x) {}\n}\n",
            ),
        ],
    );
    project_agrees_php(
        &entry,
        "true 1 0\n",
        "list_searches_use_value_equality_across_packages",
    );
}

/// GENERIC-INFERRED-RECEIVER across packages, under an aliased import: the materialized type names the
/// class's canonical package, and the PHP leg prints the decimal's scale.
#[test]
fn an_inferred_generic_receiver_from_another_package_takes_its_operator() {
    let entry = write_plain_project(
        "generic_inferred_xpkg",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.Holder as Box;\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    var h = new Box(1.25d);\n    Output.printLine(\"{h.v * 2} {h.get() * 2}\");\n}\n",
            ),
            (
                "Lib/Holder.phg",
                "package Lib;\nclass Holder<T> {\n    public constructor(public T v) {}\n    public function get(): T { return this.v; }\n}\n",
            ),
        ],
    );
    project_agrees_php(
        &entry,
        "2.50 2.50\n",
        "an_inferred_generic_receiver_from_another_package_takes_its_operator",
    );
}

/// TRAIT-DECIMAL-EQ (found by the 6C of INTERFACE-RECEIVER): object `==` on the PHP leg picks the
/// decimal-aware helper only when the class holds a `decimal`, and that test read a class's own fields
/// and parents, never a used trait's: `1.10d` against `1.1d` in a trait's field or promoted
/// constructor param compared unequal on PHP and equal natively.
#[test]
fn object_equality_sees_a_trait_decimal_field() {
    agree_out_php(
        r#"import Core.Output;
trait Holds { public constructor(public decimal d) {} }
class U { use Holds; }
trait Fld { public mutable decimal p = 1.10d; }
class V { use Fld; public constructor(public int k) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    U a = new U(1.10d);
    U b = new U(1.1d);
    V c = new V(1);
    V e = new V(1);
    e.p = 1.1d;
    Output.printLine("{a == b} {c == e} {a != b}");
}"#,
        "true true false\n",
        "object_equality_sees_a_trait_decimal_field",
    );
}

/// R9-CJ-4 CSV-TRAILING-CR: `Csv.parse` follows `str_getcsv` on line endings (one cut off the row, one
/// more off every unquoted field) and on whitespace before an opening quote (any C `isspace`). A row
/// that is only a line ending gives zero fields, like `""`: `str_getcsv` gives `[null]` for both, which
/// the PHP emission maps to `[]`. Before the fix `a\r` parsed to `a\r` natively and to `a` on PHP.
#[test]
fn csv_parse_cuts_line_endings_like_php() {
    agree_out_php(
        r#"import Core.Output;
import Core.Csv;
import Core.List;
function show(string s): void {
    var fs = Csv.parse(s);
    mutable string out = "{List.length(fs)}";
    for (string f in fs) { out = out + "[" + f + "]"; }
    Output.printLine(out);
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    show("a\r");
    show("a,b\r\n");
    show("a\r\r\r,b");
    show("\"a\"\r,b");
    show("\"a\r");
    show("\u{C}\"a\",b");
    show("\r");
    show("\n");
    show("\r\n");
    show("\r\r");
    show("\n\r");
    show("");
}"#,
        "1[a]\n2[a][b]\n2[a\r\r][b]\n2[a\r][b]\n1[a\r]\n2[a][b]\n0\n0\n0\n1[]\n1[]\n0\n",
        "csv_parse_cuts_line_endings_like_php",
    );
}

/// INTERFACE-RECEIVER (widens GENERIC-INTERFACE-RECEIVER): a method result read through an interface-typed
/// receiver, or a method or field from a `use`d trait, reached the transpiler untyped, so it took PHP's bare operator: a
/// `decimal` through an interface printed `3.3` where the native legs print `3.30`, and an `int` past i64
/// printed a float on PHP where both native legs fault. Every scalar kind is checked through the interface
/// (a wrong kind is worse than none).
#[test]
fn interface_and_trait_method_results_take_their_operator() {
    agree_out_php(
        r#"import Core.Output;
interface Kinds { function f(): float; function b(): bool; function s(): string; function d(): decimal; }
class K implements Kinds {
    public constructor() {}
    public function f(): float { return 2.5; }
    public function b(): bool { return true; }
    public function s(): string { return "7"; }
    public function d(): decimal { return 1.10d; }
}
interface Src<T> { function get(): T; }
class Box<T> implements Src<T> { public constructor(public T v) {} public function get(): T { return this.v; } }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Kinds k = new K();
    Output.printLine("f {k.f() * 2.0} b {k.b()} s {k.s() + "1"} d {k.d() * 3} eq {k.d() == 1.1d}");
    Src<decimal> s = new Box(1.25d);
    Output.printLine("src {s.get() * 2}");
    UsesP u = new UsesP();
    Output.printLine("trait {u.p * 3} {u.q() * 3}");
}
trait Priced { public decimal p = 1.10d; public function q(): decimal { return 2.10d; } }
class UsesP { use Priced; public constructor() {} }"#,
        "f 5 b true s 71 d 3.30 eq true\nsrc 2.50\ntrait 3.30 6.30\n",
        "interface_and_trait_method_results_take_their_operator",
    );
    // The product is PRINTED, never stored through a typed slot (a PHP TypeError would pass as parity).
    for (label, src) in [
        (
            "interface method",
            r#"import Core.Output; interface Cnt { function n(): int; } class Big implements Cnt { public constructor() {} public function n(): int { return 4611686018427387904; } } #[Entry(kind: EntryKind.Cli)] function main() -> void { Cnt c = new Big(); Output.printLine("before"); Output.printLine("{c.n() * 4}"); }"#,
        ),
        (
            "method of a parent interface",
            r#"import Core.Output; interface Cnt { function n(): int; } interface Cnt2 extends Cnt { function m(): int; } class Big implements Cnt2 { public constructor() {} public function n(): int { return 4611686018427387904; } public function m(): int { return 1; } } #[Entry(kind: EntryKind.Cli)] function main() -> void { Cnt2 c = new Big(); Output.printLine("before"); Output.printLine("{c.n() * 4}"); }"#,
        ),
        (
            "generic interface",
            r#"import Core.Output; interface Src<T> { function get(): T; } class Box<T> implements Src<T> { public constructor(public T v) {} public function get(): T { return this.v; } } #[Entry(kind: EntryKind.Cli)] function main() -> void { Src<int> s = new Box(4611686018427387904); Output.printLine("before"); Output.printLine("{s.get() * 4}"); }"#,
        ),
        (
            "trait field",
            r#"import Core.Output; trait Holds { public int n = 4611686018427387904; } class UsesH { use Holds; public constructor() {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { UsesH u = new UsesH(); Output.printLine("before"); Output.printLine("{u.n * 4}"); }"#,
        ),
        (
            "trait method",
            r#"import Core.Output; trait Counts { public function t(): int { return 4611686018427387904; } } class UsesT { use Counts; public constructor() {} } #[Entry(kind: EntryKind.Cli)] function main() -> void { UsesT u = new UsesT(); Output.printLine("before"); Output.printLine("{u.t() * 4}"); }"#,
        ),
    ] {
        assert_eq!(
            pre_fault_stdout(cmd_run_exit(&with_pkg(src))),
            "before\n",
            "{label}"
        );
        agree_err_php(src);
    }
}

/// UNTYPED-CHECKED-OPERAND: `var x = f()?` is not typed from the `Result`'s type arguments. `?` is
/// duck-typed (DEC-329.3): a program's own `enum Result<E, T>` puts the `Success` payload second, so
/// reading the first argument made `x + 1` a PHP string concatenation (`411`, not `42`).
#[test]
fn propagated_var_from_a_flipped_user_result_keeps_its_operator() {
    agree_out_php(
        r#"import Core.Output; enum Result<E, T> { Success(T value), Failure(E error) } function f(int n): Result<string, int> { return new Success(n); } function g(int n): Result<string, int> { var x = f(n)?; int y = x + 1; Output.printLine("{y}"); return new Success(y); } #[Entry(kind: EntryKind.Cli)] function main() -> void { discard g(41); }"#,
        "42\n",
        "propagated_var_from_a_flipped_user_result_keeps_its_operator",
    );
}

/// TRY-UNWRAP-OPERAND: programs that already ran now type their `var x = f()?` local, so it must behave
/// exactly as before outside arithmetic — a subclass payload keeps its runtime class through `with`, hooks
/// and `instanceof`; an interface payload dispatches; an optional, a bool, a string, a float and a list
/// payload read as before; a bare `T` payload in a generic function stays unknown and still runs.
#[test]
fn try_unwrapped_var_keeps_its_runtime_behaviour() {
    agree_out_php(
        r##"import Core.Output;
import Core.Result;

interface Named { function nm(): string; }
open class Par implements Named {
  constructor(public mutable int x) {}
  public open function who(): string { return "par"; }
  public function nm(): string { return "P{this.x}"; }
  mutable string tag = "t";
  string label {
    get => "par:" + this.tag;
    set(string v) { this.tag = v; }
  }
}
class Kid extends Par {
  constructor(public mutable int x) {}
  public function who(): string { return "kid"; }
  string label {
    get => "kid:" + this.tag;
    set(string v) { this.tag = v + "!"; }
  }
}
function getPar(): Result<Par, string> { Par k = new Kid(1); return new Result.Success(k); }
function usePar(): Result<string, string> {
  var p = getPar()?;
  var w = p with { x = 9 };
  p.label = "z";
  return new Result.Success("{p.who()} {w.who()} {w.x} {w instanceof Kid} {p.label} {p.x + 1}");
}
function getNamed(): Result<Named, string> { Named k = new Kid(4); return new Result.Success(k); }
function useNamed(): Result<string, string> {
  var n = getNamed()?;
  return new Result.Success(n.nm() + "/" + n.nm());
}
function fetchOpt(bool some): Result<int?, string> {
  int? seven = 7;
  int? none = null;
  if (some) { return new Result.Success(seven); }
  return new Result.Success(none);
}
function useOpt(bool some): Result<string, string> {
  var o = fetchOpt(some)?;
  int d = o ?? -1;
  int e = (o ?? 0) + 1;
  return new Result.Success("{d} {e}");
}
function getI(): Result<int, string> { return new Result.Success(3); }
function twice(int n): int { return n * 2; }
function useI(): Result<string, string> {
  var i = getI()?;
  return new Result.Success("i={i} eq={i == 3} lt={i < 5} call={twice(i)}");
}
function getB(bool v): Result<bool, string> { return new Result.Success(v); }
function useB(bool v): Result<string, string> {
  var b = getB(v)?;
  if (b) { return new Result.Success("yes"); }
  return new Result.Success("no {!b}");
}
function getS(): Result<string, string> { return new Result.Success("ab"); }
function useS(): Result<string, string> {
  var s = getS()?;
  return new Result.Success("{s} {s == "ab"} {s + "c"}");
}
function getF(): Result<float, string> { return new Result.Success(1.5); }
function useF(): Result<string, string> {
  var f = getF()?;
  return new Result.Success("{f} {f == 1.5} {f > 1.0}");
}
function pass<T>(Result<T, string> r): Result<T, string> {
  var v = r?;
  return new Result.Success(v);
}
function useT(): Result<string, string> {
  int a = match (pass(getI())) { Result.Success(v) => v + 1, Result.Failure(e) => 0 };
  return new Result.Success("t {a}");
}
function getL(): Result<List<int>, string> { return new Result.Success([1, 2, 3]); }
function useL(): Result<string, string> {
  var l = getL()?;
  return new Result.Success("{l[1]} {l[0] + l[2]}");
}
function show(Result<string, string> r): string {
  return match (r) { Result.Success(v) => v, Result.Failure(e) => "err " + e };
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Output.printLine(show(usePar()));
  Output.printLine(show(useNamed()));
  Output.printLine(show(useOpt(true)) + " | " + show(useOpt(false)));
  Output.printLine(show(useI()));
  Output.printLine(show(useB(true)) + " | " + show(useB(false)));
  Output.printLine(show(useS()));
  Output.printLine(show(useF()));
  Output.printLine(show(useT()));
  Output.printLine(show(useL()));
}
"##,
        "kid kid 9 true kid:z! 2\nP4/P4\n7 8 | -1 1\ni=3 eq=true lt=true call=6\nyes | no true\nab true abc\n1.5 true true\nt 4\n2 4\n",
        "TRY-UNWRAP-OPERAND already-running shapes",
    );
}

/// GENERIC-PAYLOAD-OPERAND: a class or interface payload binding now types as its declared class (it
/// was unknown); it must behave exactly as a local of that type — `with` on a `Par`-typed binding
/// holding a `Kid` keeps `Kid`, the runtime class's hooks run, an interface method dispatches, and an
/// exact class's `with` and method calls specialize.
#[test]
fn generic_payload_class_binding_keeps_its_runtime_class() {
    agree_out_php(
        r##"import Core.Output;
import Core.Option;
interface Named { function nm(): string; }
open class Par implements Named {
  constructor(public mutable int x) {}
  public open function who(): string { return "par"; }
  public function nm(): string { return "P{this.x}"; }
  mutable string tag = "t";
  string label {
    get => "par:" + this.tag;
    set(string v) { this.tag = v; }
  }
}
class Kid extends Par {
  constructor(public mutable int x) {}
  public function who(): string { return "kid"; }
  string label {
    get => "kid:" + this.tag;
    set(string v) { this.tag = v + "!"; }
  }
}
class Solo { constructor(public int y) {} public function dbl(): int { return this.y * 2; } }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Par k1 = new Kid(1);
  Option<Par> op = new Option.Some(k1);
  var v = match (op) { Option.Some(b) => b, Option.None() => new Par(0) };
  var w = match (op) { Option.Some(b) => b with { x = 9 }, Option.None() => new Par(0) };
  Output.printLine("with {w.who()} {w.x} {w instanceof Kid}");
  v.label = "z";
  int vx = match (op) { Option.Some(b) => b.x + 1, Option.None() => 0 };
  string lb = match (op) { Option.Some(b) => b.label + b.who() + b.nm(), Option.None() => "" };
  Output.printLine("hook {v.label} {vx} {lb}");
  Named k4 = new Kid(4);
  Option<Named> on = new Option.Some(k4);
  string s = match (on) { Option.Some(n) => n.nm() + "/" + n.nm(), Option.None() => "" };
  Output.printLine("iface {s}");
  Option<Solo> os = new Option.Some(new Solo(6));
  int d = match (os) { Option.Some(q) => q.dbl() + q.y, Option.None() => 0 };
  var sw = match (os) { Option.Some(q) => q with { y = 2 }, Option.None() => new Solo(0) };
  Output.printLine("solo {d} {sw.dbl()}");
}
"##,
        "with kid 9 true\nhook kid:z! 2 kid:z!kidP1\niface P4/P4\nsolo 18 4\n",
        "GENERIC-PAYLOAD-OPERAND class payload binding",
    );
}

/// LAMBDA-CAPTURE-MATCH-BINDING (P0): a lambda inside a `match` arm that names the arm's binding
/// failed on `phg run` with `undefined variable` for any payload type, because a capture was looked
/// up with `resolve_local` only and a binding is not a local (it is re-extracted from the `$match`
/// slot along its payload path). Shapes: an int capture; a binding beside a local, two same-typed
/// bindings and a nested lambda, each weighted by position so a capture slot swap changes the
/// output; a nested pattern (`Some(v)` inside a payload) and a struct pattern (a field path); a
/// block body; a closure that escapes its arm; a guard; `this` plus a binding in a method; two
/// capturing lambdas in one arm. A binding never shares its name with an enclosing local
/// (`E-SHADOW-LOCAL`) or a top-level function, and a lambda cannot read a bare field
/// (`E-BARE-FIELD`), so those orders need no case.
#[test]
fn a_lambda_captures_a_match_arm_binding() {
    agree_out_php(
        r##"import Core.Output;
import Core.List;
import Core.Option;
import Core.String;
enum Shape { Sq(int n), Dot }
enum Two { Ab(int a, int b) }
enum Pair { Two(Option<int> a, string tag) }
class Pt {
  constructor(public int x) {}
  public function scaled(Shape s): int {
    return match (s) { Shape.Sq(n) => List.sum(List.map([1, 2], function(int i) => i * n + this.x)), Shape.Dot() => 0 };
  }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Shape s = new Shape.Sq(5);
  int a = match (s) { Shape.Sq(n) => List.sum(List.map([1, 2], function(int i) => i + n)), Shape.Dot() => 0 };
  Output.printLine("lam {a}");
  int base = 7;
  int b = match (s) { Shape.Sq(n) => List.sum(List.map([1], function(int i) => n * 1000 + base * 10 + i)), Shape.Dot() => 0 };
  Output.printLine("mix {b}");
  Two t = new Two.Ab(3, 4);
  int ab = match (t) { Two.Ab(a2, b2) => List.sum(List.map([1], function(int i) => a2 * 100 + b2 * 10 + i)) };
  Output.printLine("two {ab}");
  Pair p = new Pair.Two(new Option.Some(7), "t");
  int c = match (p) { Pair.Two(Option.Some(v), tag) => List.sum(List.map([1, 2], function(int i) => i * v * 10 + tag.length())), default => 0 };
  Output.printLine("nest {c}");
  int d = match (s) { Shape.Sq(n) => List.sum(List.map([1, 2], function(int i) => List.sum(List.map([10], function(int j) => j * 100 + i * 10 + n)))), Shape.Dot() => 0 };
  Output.printLine("inner {d}");
  int e = match (s) { Shape.Sq(n) => List.sum(List.map([3], function(int i): int { int u = i * n; return u + 1; })), Shape.Dot() => 0 };
  Output.printLine("block {e}");
  var f = match (s) { Shape.Sq(n) => function(int i): int => i * n, Shape.Dot() => function(int i): int => 0 };
  int fv = f(4);
  Output.printLine("later {fv}");
  int g = match (s) { Shape.Sq(n) when List.sum(List.map([1], function(int i) => i + n)) > 5 => n, Shape.Sq(n) => 0 - n, Shape.Dot() => 0 };
  Output.printLine("guard {g}");
  int h = new Pt(1).scaled(s);
  Output.printLine("this {h}");
  int two = match (s) { Shape.Sq(n) => List.sum(List.map([1], function(int i) => i + n)) * 100 + List.sum(List.map([2], function(int i) => i * n)), Shape.Dot() => 0 };
  Output.printLine("pair {two}");
  Pt pt = new Pt(6);
  int st = match (pt) { Pt { x } => List.sum(List.map([1, 2], function(int i) => i * x)), default => 0 };
  Output.printLine("struct {st}");
}
"##,
        "lam 13\nmix 5071\ntwo 341\nnest 212\ninner 2040\nblock 16\nlater 20\nguard 5\nthis 17\npair 610\nstruct 18\n",
        "LAMBDA-CAPTURE-MATCH-BINDING lambda captures an arm binding",
    );
}

/// LAMBDA-CAPTURE-MATCH-BINDING: a captured class-typed binding keeps its runtime class (field read,
/// method call, a virtual `who()` resolving to the subclass), and a binding named like a static of
/// the enclosing class is the binding inside the lambda, as on the tree-walker and PHP (the checker
/// accepts that name; a const cannot collide, being SCREAMING_SNAKE while a binding is lowercase).
#[test]
fn a_lambda_captures_a_class_binding_and_one_named_like_a_static() {
    agree_out_php(
        r##"import Core.Output;
import Core.List;
import Core.Option;
enum Shape { Sq(int n), Dot }
open class Par {
  constructor(public int x) {}
  public open function who(): string { return "par"; }
  public function twice(): int { return this.x * 2; }
}
class Kid extends Par {
  constructor(public int x) {}
  public function who(): string { return "kid"; }
}
class Cfg {
  public static int scale = 3;
  public static function viaStatic(Shape s): int {
    return match (s) { Shape.Sq(scale) => List.sum(List.map([1], function(int i) => i + scale)), Shape.Dot() => 0 };
  }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Par k = new Kid(4);
  Option<Par> o = new Option.Some(k);
  int a = match (o) { Option.Some(b) => List.sum(List.map([1, 2], function(int i) => i * b.x + b.twice())), Option.None() => 0 };
  string w = match (o) { Option.Some(b) => List.map([1], function(int i): string => b.who()).first() ?? "", Option.None() => "" };
  Output.printLine("cls {a} {w}");
  Output.printLine("static {Cfg.viaStatic(new Shape.Sq(5))}");
}
"##,
        "cls 28 kid\nstatic 6\n",
        "LAMBDA-CAPTURE-MATCH-BINDING class binding and static-named binding",
    );
}

#[test]
fn s8_trait_method_reuse_is_byte_identical() {
    // M-RT S8 T1: a class composes a trait via `use`; the trait's method is flattened in and dispatches
    // identically on both backends and through native PHP `trait`/`use`.
    agree_out_php(
        "import Core.Output;
trait Loud { function shout(string s) -> string { return s; } function greet() -> string { return this.shout(\"hi\"); } }
class Crier { use Loud; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(new Crier().greet()); }",
        "hi\n",
        "s8_trait_method_reuse",
    );
}

#[test]
fn dec356_an_html_literal_inside_a_trait_method_is_resolved_before_any_backend() {
    // DEC-356 (item level): `rewrite_html`'s item walk named `Item::Trait(..)` in its "no
    // expression-bearing body" leaf set — which is FALSE: `TraitDecl.members` carries full
    // method/constructor/hook bodies, and a trait's bodies reach both backends (they flatten into
    // the using class). So an `html"…"` inside a trait method was never resolved, `phg check`
    // reported `OK (type-checks clean)`, and BOTH backends then hit
    // `unreachable!("html literal not resolved before compilation")` — exit 101 on valid user code,
    // the exact panic this decision was ratified to prevent. Verified against the shipped release
    // binary before the fix.
    agree_out_php(
        "import Core.Output;
import Core.Html;
trait Greeter { function greet(string who) -> Html { return html\"<p>hello {who}</p>\"; } }
class App { use Greeter; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(Html.render(new App().greet(\"world\"))); }",
        "<p>hello world</p>\n",
        "dec356_html_in_trait",
    );
}

#[test]
fn dec356_an_html_literal_in_a_field_initializer_is_resolved_before_any_backend() {
    // CD-31, same class as the trait case: `rewrite_html`'s member walk had
    // `ClassMember::Field { .. } => {}`, so an `html"…"` used as a field initializer reached the
    // backends unresolved — `phg check` clean, then `unreachable!("html literal not resolved before
    // compilation")`, exit 101. `rewrite_ufcs` walks field inits and its comment even NAMES the
    // asymmetry ("resolve_html skips fields") without treating it as the bug it was.
    agree_out_php(
        "import Core.Output;
import Core.Html;
class Card { Html banner = html\"<b>hi</b>\"; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(Html.render(new Card().banner)); }",
        "<b>hi</b>\n",
        "dec356_html_in_field_init",
    );
}

#[test]
fn dec356_a_ufcs_call_inside_a_trait_method_is_rewritten_before_any_backend() {
    // CD-31: `rewrite_ufcs`'s item walk ended in `other => other`, so a UFCS receiver call inside a
    // TRAIT method was never rewritten to the plain call. `phg check` reported clean (the checker
    // records the UFCS resolution), then the backend failed with `unknown field `toFloat``. The
    // identical body in a class works — that asymmetry is the whole defect.
    agree_out_php(
        "import Core.Output;
import Core.Conversion;
trait Doubler { function twice(int n) -> string { return Conversion.toString(n.toFloat()); } }
class App { use Doubler; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(new App().twice(5)); }",
        "5\n",
        "dec356_ufcs_in_trait",
    );
}

#[test]
fn dec356_a_variant_import_inside_a_trait_method_resolves_like_one_in_a_class() {
    // CD-31: `resolve_variant_imports`'s item walk ended in `other => other`, so `import
    // Core.Option.Some;` then `new Some(n)` was rewritten to the qualified form inside a CLASS
    // method and left bare inside a TRAIT method — raising a spurious `E-INJECTED-VARIANT-BARE` on
    // code that is correct. A wrong diagnostic, not a crash, but the same missing arm.
    agree_out_php(
        "import Core.Output;
import Core.Option;
import Core.Option.Some;
trait Maker { function make(int n) -> Option<int> { return new Some(n); } }
class App { use Maker; }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    match new App().make(3) { Option.Some(v) => Output.printLine(\"got {v}\"), Option.None() => Output.printLine(\"none\") };
}",
        "got 3\n",
        "dec356_variant_import_in_trait",
    );
}

#[test]
fn dec356_an_inject_call_inside_a_trait_method_is_expanded_before_any_backend() {
    // CD-31: `desugar_di`'s item walk ended in `other => other`, so `inject<T>()` inside a TRAIT
    // method was never expanded — `phg check` clean, then
    // `unreachable!("inject() not expanded before compilation")`, exit 101. The project memory
    // already warned "the DI walker MUST STAY TOTAL, else backend unreachable!"; it was total over
    // `Expr`, and not over `Item`.
    agree_out_php(
        "import Core.Output;
import Core.DependencyInjection.Injectable;
import Core.DependencyInjection.inject;
#[Injectable] class Clock { function now() -> string { return \"T0\"; } }
trait Timed { function stamp() -> string { Clock c = inject<Clock>(); return c.now(); } }
class App { use Timed; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(new App().stamp()); }",
        "T0\n",
        "dec356_inject_in_trait",
    );
}

#[test]
fn dec356_a_generic_method_in_a_trait_erases_its_type_params_like_one_in_a_class() {
    // CD-31 — an INVARIANT-1 SPINE BREAK, not just a missed rewrite. `rewrite_generics`'s item walk
    // erased type parameters for `Function`, `Class`, `Enum` and `Interface` and fell through to
    // `other => other` for `Trait`. Both native legs ran fine (they ignore the un-erased `Ty::Param`),
    // but the transpiler emitted `function echoBack(U $x): U` — a PHP type named `U` — so the PHP
    // leg died with `TypeError: Argument #1 ($x) must be of type U, int given`, exit 255, while
    // interpreter and VM printed `7`. The class control correctly emits `mixed`.
    agree_out_php(
        "import Core.Output;
trait Identity { function echoBack<U>(U x) -> U { return x; } }
class App { use Identity; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(\"{new App().echoBack<int>(7)}\"); }",
        "7\n",
        "dec356_generic_method_in_trait",
    );
}

#[test]
fn dec356_a_return_overloaded_trait_method_has_its_definition_mangled_like_a_class_one() {
    // CD-31, the SIXTH defect — found only because the arm was challenged rather than trusted. I
    // added `Item::Trait` to `rename_overload_defs` reasoning that leaving the declaration unmangled
    // "would break dispatch", then let a green suite stand in for proof. It does break it:
    // `collect_trait` builds a synthetic `ClassDecl` and calls `collect_class`, so a trait's method
    // spans DO reach `overload_def_renames`, and `rewrite_ufcs` rewrites the call site to the mangled
    // name. Without the arm the declaration keeps its original name and the run dies with
    // `unknown field `read__ret_int``, while the transpiler silently falls back to the PARAMETER
    // -overload shim (`read__ovl_<signature>` + a variadic `read`) — a different dispatch model on the PHP leg.
    //
    // Reachable today only through a `this` receiver INSIDE the trait: the overload set is keyed
    // `(trait name, method)` while an outside call resolves the using class, so `<int>app.read(…)`
    // is `E-OVERLOAD-SELECT-UNKNOWN`. That key asymmetry is a separate, still-open gap.
    agree_out_php(
        "import Core.Output;
trait Reader {
    function read(string k) -> int { return 42; }
    function read(string k) -> string { return \"s:{k}\"; }
    function both() -> string { int i = <int>this.read(\"a\"); string s = <string>this.read(\"b\"); return \"{i} {s}\"; }
}
class App { use Reader; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(new App().both()); }",
        "42 s:b\n",
        "dec356_return_overload_in_trait",
    );
}

#[test]
fn s8_trait_mutable_field_is_byte_identical() {
    // M-RT S8 T2: a trait carries `mutable` instance state; the using class sets it in its ctor and a
    // trait method mutates it. Field access is by name, so the flattened field works on both backends.
    agree_out_php(
        "import Core.Output;
trait Counter { mutable int n; function bump() -> void { this.n = this.n + 1; } function read() -> int { return this.n; } }
class C { use Counter; constructor() { this.n = 0; } }
#[Entry(kind: EntryKind.Cli)] function main() -> void { C c = new C(); c.bump(); c.bump(); c.bump(); Output.printLine(\"{c.read()}\"); }",
        "3\n",
        "s8_trait_mutable_field",
    );
}

#[test]
fn s8_trait_static_is_per_using_class_copy() {
    // M-RT S8 T2: a trait `static` field is a PER-USING-CLASS copy (PHP `use` semantics) — each class
    // gets its own `Class.field`. Byte-identical across backends and real PHP.
    agree_out_php(
        "import Core.Output;
trait Counted { static mutable int total = 0; }
class E { use Counted; }
class F { use Counted; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { E.total = 5; F.total = 9; Output.printLine(\"{E.total} {F.total}\"); }",
        "5 9\n",
        "s8_trait_static_per_class",
    );
}

#[test]
fn s8_trait_private_method_is_byte_identical() {
    // M-RT S8 T2: a `private` trait method is flattened with its visibility and callable by a sibling
    // trait method; the transpiler emits it `private` inside the native trait.
    agree_out_php(
        "import Core.Output;
trait Loud { private function amp(string s) -> string { return \"{s}!\"; } function shout(string s) -> string { return this.amp(s); } }
class C { use Loud; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(new C().shout(\"hi\")); }",
        "hi!\n",
        "s8_trait_private_method",
    );
}

#[test]
fn s8_trait_constructor_promotion_is_byte_identical() {
    // M-RT S8 T3: a `use`d trait's constructor (pure promotion) becomes the using class's ctor; PHP
    // auto-inherits the trait's __construct. Byte-identical across backends and real PHP.
    agree_out_php(
        "import Core.Output;
trait Stamped { constructor(public int id) {} }
class Doc { use Stamped; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Doc d = new Doc(7); Output.printLine(\"{d.id}\"); }",
        "7\n",
        "s8_trait_ctor_promotion",
    );
}

#[test]
fn s8_trait_constructor_body_is_byte_identical() {
    // M-RT S8 T3: a trait ctor with a BODY (deriving a stored field) runs identically; folded into
    // ctor_plan on both backends, emitted as the trait's __construct in PHP.
    agree_out_php(
        "import Core.Output;
trait Paid { mutable int annual; constructor(int monthly) { this.annual = monthly * 12; } }
class Emp { use Paid; }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Emp e = new Emp(1000); Output.printLine(\"{e.annual}\"); }",
        "12000\n",
        "s8_trait_ctor_body",
    );
}

#[test]
fn s8_trait_get_hook_is_byte_identical() {
    // M-RT S8 T4: a `use`d trait's property get-hook flattens into the using class; the synthetic
    // `$get` method dispatches on both backends and transpiles to a native PHP 8.4 trait hook.
    agree_out_php(
        "import Core.Output;
trait Labeled { mutable string raw; string display { get => \"<{this.raw}>\"; } }
class Tag { use Labeled; constructor() { this.raw = \"x\"; } }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Tag t = new Tag(); Output.printLine(t.display); }",
        "<x>\n",
        "s8_trait_get_hook",
    );
}

#[test]
fn s8_trait_get_set_hook_is_byte_identical() {
    // M-RT S8 T4: a trait get+set hook — the set intercepts the write (doubles it), the get reads back.
    agree_out_php(
        "import Core.Output;
trait Clamped { mutable int raw; int value { get => this.raw; set(int v) { this.raw = v * 2; } } }
class Box { use Clamped; constructor() { this.raw = 0; } }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Box b = new Box(); b.value = 5; Output.printLine(\"{b.value}\"); }",
        "10\n",
        "s8_trait_get_set_hook",
    );
}

#[test]
fn s8_trait_abstract_requirement_satisfied_is_byte_identical() {
    // A trait may *require* a method (abstract); a using class that provides it composes cleanly, and a
    // trait method calling the requirement dispatches to the class's implementation on both backends.
    agree_out_php(
        "import Core.Output;
trait Greeter { abstract function name() -> string; function hello() -> string { return this.name(); } }
class Person { use Greeter; function name() -> string { return \"Ada\"; } }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(new Person().hello()); }",
        "Ada\n",
        "s8_trait_abstract_requirement",
    );
}

/// Pattern cluster S5.1 — match-arm guards over an enum: multiple arms share a shape with different
/// `when` conditions (first-match-wins, fall-through on a false guard), and a guard does arithmetic
/// on the bound payload (`n + 1` — the CTy-operand path must specialize identically on the VM).
#[test]
fn match_arm_guards_enum_byte_identical() {
    agree_out_php(
        "import Core.Output;
enum Code { Num(int n) }
function classify(Code c) -> string {
    return match c {
        Num(n) when n + 1 > 500 => \"server\",
        Num(n) when n >= 400 => \"client\",
        Num(n) => \"other ({n})\",
    };
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(classify(new Num(503)));
    Output.printLine(classify(new Num(404)));
    Output.printLine(classify(new Num(200)));
}",
        "server\nclient\nother (200)\n",
        "match_arm_guards_enum",
    );
}

/// DEC-302 backed enums — `.value`, `cases()`, `from`, `tryFrom` (hit + miss) across all three
/// backends. A backed enum is repr B (base class + emitted methods), so this exercises the enum
/// static methods, the `value` property read, and the `?.`/`??` optional path on a `tryFrom` miss.
#[test]
fn backed_enum_value_cases_from_tryfrom_byte_identical() {
    agree_out_php(
        "import Core.Output;
enum Suit: string { Hearts = \"H\", Spades = \"S\", Clubs = \"C\" }
enum Priority: int { Low = 1, High = 9 }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Suit s = Suit.from(\"S\");
    Output.printLine(s.value);
    for (Suit c in Suit.cases()) { Output.printLine(c.value); }
    Output.printLine(Suit.tryFrom(\"C\")?.value ?? \"none\");
    Output.printLine(Suit.tryFrom(\"Z\")?.value ?? \"none\");
    Priority p = Priority.from(9);
    Output.printLine(\"{p.value}\");
}",
        "S\nH\nS\nC\nC\nnone\n9\n",
        "backed_enum_surface",
    );
}

/// DEC-302 Invariant 7 (CTy-operand trap): an int-backed `.value` — including on the result of
/// `from(x)` — must type as an `int` operand so the VM specializes the arithmetic exactly as the
/// interpreter. Without the `ctype` arms for `.value` and `Enum.from(x)` the VM rejects this.
#[test]
fn backed_enum_int_value_is_arithmetic_operand() {
    agree_out_php(
        "import Core.Output;
enum Priority: int { Low = 1, High = 9 }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    int a = Priority.from(9).value + 1;
    Priority p = Priority.from(1);
    int b = p.value * 10;
    Output.printLine(\"{a} {b}\");
}",
        "10 10\n",
        "backed_enum_int_operand",
    );
}

/// DEC-302 `cases()` on a PLAIN (non-backed) payload-less enum — the requirement that `cases()`
/// generalizes beyond backed enums. Declaration order, byte-identical across all three backends.
#[test]
fn plain_enum_cases_byte_identical() {
    agree_out_php(
        "import Core.Output;
enum Direction { North, South, East, West }
function nm(Direction d) -> string {
    return match d { North() => \"N\", South() => \"S\", East() => \"E\", West() => \"W\" };
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    for (Direction d in Direction.cases()) { Output.printLine(nm(d)); }
}",
        "N\nS\nE\nW\n",
        "plain_enum_cases",
    );
}

/// DEC-302 `Enum.from(x)` with no matching value faults identically on `run`, the VM, AND the
/// transpiled PHP (Invariant 1 — identical failure behaviour, incl. the PHP leg). A fault can't be
/// a runnable example (Invariant 9), so it lives here; `agree_err_php` drives the transpiled PHP and
/// asserts a non-zero exit (the emitted `from` scan ends in `throw new \ValueError`).
#[test]
fn backed_enum_from_miss_faults_all_backends() {
    agree_err_php(
        "enum Suit: string { Hearts = \"H\", Spades = \"S\" }
#[Entry(kind: EntryKind.Cli)] function main() -> void { Suit s = Suit.from(\"Z\"); }",
    );
}

/// Pattern cluster S5.1 — guards on type-patterns over a union, with a field access in the guard
/// (`c.r > 1.0`). A guarded `Circle` arm and an unguarded `Circle` fallback make the match exhaustive.
#[test]
fn match_arm_guards_union_type_pattern_byte_identical() {
    agree_out_php(
        "import Core.Output;
class Circle { constructor(public float r) {} }
class Square { constructor(public float side) {} }
function describe(Circle | Square sh) -> string {
    return match sh {
        Circle c when c.r > 1.0 => \"big circle\",
        Circle c => \"small circle\",
        Square s => \"square\",
    };
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(describe(new Circle(2.0)));
    Output.printLine(describe(new Circle(0.5)));
    Output.printLine(describe(new Square(3.0)));
}",
        "big circle\nsmall circle\nsquare\n",
        "match_arm_guards_union",
    );
}

/// Primitives sweep P1 — number-literal formats (hex / binary / octal / underscore separators). The
/// literal's *value* (not its surface form) reaches the AST, so every base collapses to the same
/// integer and stays byte-identical across backends + PHP; the result is also a real arithmetic operand.
#[test]
fn number_literal_formats_byte_identical() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    int mask = 0xFF;
    int flags = 0b1010;
    int perms = 0o17;
    int big = 1_000_000;
    Output.printLine(\"{mask} {flags} {perms} {big}\");
    Output.printLine(\"{mask + flags}\");
}",
        "255 10 15 1000000\n265\n",
        "number_literal_formats",
    );
}

/// Primitives sweep P2 — bitwise operators `& | ^ ~ << >>` (int-only, PHP-identical). Includes the
/// CTy-operand case `(a & b) + 1` (a bitwise result must specialize as an arithmetic operand on the
/// VM) and shift-right `>>` (two adjacent `Gt` in the parser, so nested generics are unaffected).
#[test]
fn bitwise_operators_byte_identical() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    int a = 0b1100;
    int b = 0b1010;
    Output.printLine(\"{a & b} {a | b} {a ^ b} {a << 2} {a >> 1} {~a} {(a & b) + 1}\");
}",
        "8 14 6 48 6 -13 9\n",
        "bitwise_operators",
    );
}

/// L2 / DEC-505 as amended by DEC-512 — the three-way comparison `<=>`, and ordering over TUPLES.
/// `<=>` sits in the EQUALITY tier and is non-associative in PHP (both measured on the 8.5 oracle,
/// not recalled), so phorj's uniformly-left-associative `parse_binary_from` must parenthesize on the
/// PHP leg. Tuples compare lexicographically; a tuple's arity is static, so lexicographic and PHP's
/// count-first array rule provably coincide — which is exactly why DEC-512 admits tuples and refuses
/// `List<T>`, whose runtime arity makes the two disagree (`[2] <=> [1,1]` is `-1` in PHP, `+1`
/// lexicographically). Carries the Invariant-7 CTy case `(a <=> b) + 1`: `<=>` yields an `int`, so
/// the compiler's `CTy` resolver must type it as one, or the VM rejects what the interpreter accepts.
#[test]
fn spaceship_and_tuple_ordering_byte_identical() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    int a = 3;
    int b = 7;
    var p = (1, 2);
    var q = (1, 3);
    var r = (1, 2);
    int lt = if (p < q) { 1 } else { 0 };
    int ge = if (q >= p) { 1 } else { 0 };
    Output.printLine(\"{a <=> b} {b <=> a} {a <=> a} {(a <=> b) + 1}\");
    Output.printLine(\"{p <=> q} {q <=> p} {p <=> r} {lt} {ge} {(p <=> q) + 1}\");
}",
        "-1 1 0 0\n-1 1 0 1 1 0\n",
        "spaceship_tuple_ordering",
    );
}

/// Audit panel 2026-10-08 (Invariant 7): the compiler's `CTy` resolver had no arm for `null`, so
/// `(null ?? 4) + 1` type-checked and ran on the tree-walker while the VM refused it at compile time
/// (`cannot infer numeric type of Null`) — the catch-all made it an error instead of a non-operand.
#[test]
fn null_coalesce_operand_byte_identical() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    int? a = null;
    int b = (null ?? 4) + 1;
    Output.printLine(\"{b} {(a ?? 2) + 1} {(null ?? 6) * 2}\");
}",
        "5 3 12\n",
        "null_coalesce_operand",
    );
}

/// Panel 2026-10-08, round 3: the scalar `??` typing has four cases and the test above exercised only
/// `int`. `float`, `decimal` and `string` right-hand sides, with an erased (`Result` binder) or a literal
/// `null` left side, each refused to compile on the VM before the batch.
#[test]
fn null_coalesce_scalar_operands_byte_identical() {
    agree_out_php(
        "import Core.Output;
import Core.Result;
function gs(bool n): Result<string?, string> { mutable string? a = null; if (!n) { a = \"a\"; } return new Result.Success(a); }
function gd(bool n): Result<decimal?, string> { mutable decimal? a = null; if (!n) { a = 2.50d; } return new Result.Success(a); }
function gi(bool n): Result<int?, string> { mutable int? a = null; if (!n) { a = 3; } return new Result.Success(a); }
function gf(bool n): Result<float?, string> { mutable float? a = null; if (!n) { a = 0.5; } return new Result.Success(a); }
function ks(Result<string?, string> r): string {
    return match (r) { Result.Success(v) => (v ?? \"s\") + \"!\" + (v ?? \"t\"), Result.Failure(e) => e };
}
function kd(Result<decimal?, string> r): string {
    return match (r) { Result.Success(v) => \"{(v ?? 1.5d) + 1.25d} {(v ?? 1.5d) * 2} {2 * (v ?? 1.5d)}\", Result.Failure(e) => e };
}
function ki(Result<int?, string> r): string {
    return match (r) { Result.Success(v) => \"{(v ?? 4) + (v ?? 5)} {(v ?? 4) / 2} {(v ?? 7) % 4} {(v ?? 2) ** 3}\", Result.Failure(e) => e };
}
function kf(Result<float?, string> r): string {
    return match (r) { Result.Success(v) => \"{(v ?? 4.0) + 1.0} {(v ?? 3.0) / 2.0} {(v ?? 2.0) ** 2.0}\", Result.Failure(e) => e };
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(ks(gs(true))); Output.printLine(ks(gs(false)));
    Output.printLine(kd(gd(true))); Output.printLine(kd(gd(false)));
    Output.printLine(ki(gi(true))); Output.printLine(ki(gi(false)));
    Output.printLine(kf(gf(true))); Output.printLine(kf(gf(false)));
    Output.printLine(\"{(null ?? 4) + 1} {(null ?? 2.5) * 2.0} {(null ?? \\\"q\\\") + \\\"r\\\"} {(null ?? 1.10d) + 1}\");
    Output.printLine(\"{((null ?? 4) + (null ?? 5)) * (null ?? 2)}\");
}",
        "s!t\na!a\n2.75 3.0 3.0\n3.75 5.00 5.00\n9 2 3 8\n6 1 3 27\n5 1.5 4\n1.5 0.25 0.25\n5 5 qr 2.10\n18\n",
        "null_coalesce_scalar_operands",
    );
}

/// Panel 2026-10-08, round 2: the `??` typing above must not take the RHS type for a CLASS. A subclass
/// on the right is a legal widening, so `(v ?? new Dog("d")).name` with an erased `v` made the VM read
/// `Dog`'s property hook off the runtime `Animal` (`no method name$get on Animal`).
#[test]
fn null_coalesce_class_rhs_keeps_the_runtime_class() {
    agree_out_php(
        "import Core.Output;
import Core.Result;
open class Animal { constructor(public string name) {} }
class Dog extends Animal { string name { get => \"hooked\"; } }
function get(): Result<Animal?, string> { Animal? a = new Animal(\"a\"); return new Result.Success(a); }
function k(Result<Animal?, string> r): string {
    return match (r) { Result.Success(v) => (v ?? new Dog(\"d\")).name, Result.Failure(e) => e };
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(k(get()));
}",
        "a\n",
        "null_coalesce_class_rhs",
    );
}

/// Panel 2026-10-08, round 4: nothing tested `new` inside a tagged-template hole. It works and also
/// worked before the batch (the panic the panel saw came from a tuple in the same probe), and moving
/// `TaggedTemplate` out of `unwrap_new`'s hole walk leaves this green, so this pins the BEHAVIOUR, not
/// that arm.
#[test]
fn new_inside_a_tagged_template_hole_is_unwrapped() {
    agree_out_php(
        "import Core.Output;
import Core.String;
import Core.List;
class Box { constructor(public string v) {} }
function joined(List<string> lits, List<string> holes): string {
    return \"{List.length(lits)} literals, holes=[{String.join(holes, \", \")}]\";
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    string s = \"q\";
    Output.printLine(joined\"x{new Box(s).v}y\");
}",
        "2 literals, holes=[q]\n",
        "new_in_tagged_template",
    );
}

/// DEC-512's NaN pin. PHP yields `1` for EVERY NaN comparison — `NAN <=> 1.0`, `1.0 <=> NAN` and
/// `NAN <=> NAN` alike — and an array compare STOPS at the first uncomparable element rather than
/// treating it as equal: `[NAN, 1] <=> [NAN, 2]` is `1`, not `-1` (measured on the oracle). So the
/// `(List, List)` arm of `compare_ord` must return `Ok(None)` the moment an element compares `None`,
/// and the `None -> 1` projection must be written identically in the interpreter, the VM and the JIT
/// or the three legs split on a value no scalar case can expose.
#[test]
fn spaceship_nan_projection_byte_identical() {
    agree_out_php(
        "import Core.Output;
import Core.Math;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    float n = Math.nan();
    var s = (n, 1.0);
    var t = (n, 2.0);
    Output.printLine(\"{n <=> n} {n <=> 1.0} {1.0 <=> n} {s <=> t}\");
}",
        "1 1 1 1\n",
        "spaceship_nan",
    );
}

/// The shape scout actually uses — `/stack/projects/scout/src/php/Rent/Core/Classification.php:48`
/// sorts by a two-key tuple inside a comparator closure:
///
/// ```php
/// usort($ordered, static fn (TenureSignal $a, TenureSignal $b): int
///     => [$a->tier, $a->position] <=> [$b->tier, $b->position]);
/// ```
///
/// Two things this pins that the scalar cases do not. The comparator body is compiled as a LAMBDA,
/// so a tuple-typed `<=>` has to survive that path and return an `int` the sort can consume — the
/// Invariant-7 `CTy` question in its real setting rather than as `(a <=> b) + 1`. And it exercises
/// `List.sortWith`'s stability: the two `(1, …)` entries keep their input order, which is DEC-505's
/// build-time obligation (Rust's `sort_by` is stable, matching PHP 8.0+ `usort`), and nothing pinned
/// it before this test.
#[test]
fn spaceship_tuple_comparator_sort_byte_identical() {
    agree_out_php(
        "import Core.Output;
import Core.List;
class Signal {
    constructor(public int tier, public int position, public string tag) {}
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    var rows = [new Signal(2, 10, \"b\"), new Signal(1, 30, \"a\"),
                new Signal(2, 5, \"c\"), new Signal(1, 30, \"d\")];
    var sorted = List.sortWith(rows, function(Signal a, Signal b) =>
        (a.tier, a.position) <=> (b.tier, b.position));
    mutable string out = \"\";
    foreach (sorted as row) { out = out + row.tag; }
    Output.printLine(out);
}",
        "adcb\n",
        "spaceship_tuple_comparator",
    );
}

/// DEC-504 L4 — **the Invariant-7 case, and the reason it is written first.** Named-field tuples
/// erase to positional lists like every tuple (Invariant 5), and the compiler's `CTy::List` carries
/// ONE homogeneous element type taken from `elems.first()` (`src/compiler/cty.rs`). So a field that
/// is not in position 0 inherits position 0's operand type: with `(source: string, bp: int)`, the VM
/// would type `t.bp + 1` as a `String` operand while the interpreter reads an `int` and is right.
///
/// Positional tuples never had element access at all, so this trap was unreachable until this slice
/// made `t.bp` legal. The int field is deliberately placed SECOND — put first, the bug hides.
#[test]
fn named_tuple_field_arithmetic_byte_identical() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    (source: string, bp: int) t = (source: \"x\", bp: 3);
    Output.printLine(\"{t.bp + 1} {t.source}\");
}",
        "4 x\n",
        "named_tuple_field_arith",
    );
}

/// The same trap reached through the two receiver shapes that do NOT carry a written annotation, so
/// the operand type has to come from the checker's inference rather than from a `Type::Tuple` the
/// compiler can read directly: a local inferred from the literal, and one inferred from a call's
/// declared return. A fix that only handles the annotated form passes the case above and fails here.
#[test]
fn named_tuple_field_arithmetic_inferred_receivers_byte_identical() {
    agree_out_php(
        "import Core.Output;
function probe() -> (source: string, bp: int) { return (source: \"y\", bp: 10); }
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    var lit = (source: \"z\", bp: 7);
    var ret = probe();
    Output.printLine(\"{lit.bp + 1} {ret.bp + 1}\");
}",
        "8 11\n",
        "named_tuple_field_inferred",
    );
}

/// Float variant of the same trap — a non-first `float` field used as a multiplicative operand. The
/// int case can pass by accident wherever a fallback happens to specialize to `Int`; this one cannot.
#[test]
fn named_tuple_float_field_arithmetic_byte_identical() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    var t = (label: \"r\", rate: 1.5);
    Output.printLine(\"{t.rate * 2.0}\");
}",
        "3\n",
        "named_tuple_float_field",
    );
}

/// The FOURTH receiver shape: a `foreach` binder over a `List<(source: string, bp: int)>`, whose
/// type reaches the backends through `ty_to_ast_type` (`materialize_for_binds`) rather than through
/// a declaration.
///
/// **This case is COVERAGE, not a mutation-guarded regression test, and the difference is worth
/// stating.** Reverting `ty_to_ast_type`'s tuple arm to `Type::Erased` leaves this case GREEN
/// (measured, not assumed — it was run). Without the fix the binder does not resolve to the WRONG
/// type here, it resolves to none: an unspecialized operand that takes the runtime-helper path and
/// is slower but still correct, and the PHP leg still emits `+`. Only a confidently-wrong type
/// breaks byte-identity, which is why the three cases above red under mutation and this one does
/// not. It is kept because it pins a distinct receiver shape that a future change could break in a
/// way the others would not catch.
///
/// The int field is SECOND, as in every case above. Written with `bp` first the case is doubly
/// vacuous — the binder's fallback element type would then have the int in position 0 and agree by
/// accident. It was first written that way; the mutation run is what exposed it.
#[test]
fn named_tuple_field_arithmetic_foreach_binder_byte_identical() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    var rows = [(source: \"a\", bp: 3), (source: \"b\", bp: 4)];
    mutable int total = 0;
    mutable string tags = \"\";
    foreach (rows as r) { total = total + r.bp + 1; tags = tags + r.source; }
    Output.printLine(\"{total} {tags}\");
}",
        "9 ab\n",
        "named_tuple_field_foreach",
    );
}

/// `<=>` is NON-associative in PHP — `1 <=> 2 <=> 3` is a parse error there — while phorj's
/// `parse_binary_from` is uniformly left-associative and accepts it. That is a deliberate superset,
/// so the transpiler must parenthesize or it emits PHP that will not parse. Pins that `(1 <=> 2) <=> 3`
/// is what lands on the PHP leg, and that all three legs agree on its value.
#[test]
fn spaceship_left_assoc_parenthesized_on_php_leg() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(\"{1 <=> 2 <=> 3} {(3 <=> 2) <=> 0}\");
}",
        "-1 1\n",
        "spaceship_left_assoc",
    );
}

/// Primitives sweep P3 — `Output.print` (no trailing newline; space-joins like `println`). Composes
/// with `println` and string interpolation; transpiles to a bare PHP `echo`.
#[test]
fn console_print_byte_identical() {
    agree_out_php(
        "import Core.Output;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.print(\"a\");
    Output.print(\"b\");
    Output.printLine(\"c\");
    Output.print(\"x {1 + 2} \");
    Output.printLine(\"y\");
}",
        "abc\nx 3 y\n",
        "console_print",
    );
}

/// Pattern cluster S5.2 — struct (named-field) destructuring: shorthand `Circle { r }`, rename
/// `Point { x: px }`, and nesting `Line { from: Point { x, y }, to }`. The instance test reuses
/// `Op::IsInstance` (no new op); each field is read by name. The nested `fx + fy` exercises the CTy
/// operand path (a struct-bound int must be an arithmetic operand on the VM). interp ≡ VM ≡ real PHP.
#[test]
fn struct_destructuring_byte_identical() {
    agree_out_php(
        "import Core.Output;
class Circle { constructor(public float r) {} }
class Square { constructor(public float side) {} }
class Point { constructor(public int x, public int y) {} }
class Line { constructor(public Point from, public Point to) {} }
function areaOf(Circle | Square sh) -> float {
    return match sh { Circle { r } => r, Square { side } => side, };
}
function originSum(Line l) -> int {
    return match l { Line { from: Point { x: fx, y: fy }, to } => fx + fy + to.x, default => 0, };
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    float a = areaOf(new Circle(2.5));
    float b = areaOf(new Square(4.0));
    int d = originSum(new Line(new Point(1, 2), new Point(10, 20)));
    Output.printLine(\"a={a} b={b} d={d}\");
}",
        "a=2.5 b=4 d=13\n",
        "struct_destructuring",
    );
}

/// Pattern cluster S5.3 — if-let `when` guard. `if (var u = e when g)` binds an optional and tests a
/// condition on the binding in one header; the then-branch runs only when the bind succeeds AND the
/// guard holds. The guard is the if-let's `guard` field (no new `Op`). interp ≡ VM ≡ real PHP.
#[test]
fn if_let_when_guard_byte_identical() {
    agree_out_php(
        "import Core.Output;
class User { constructor(public string name, public int age) {} }
function lookup(int id) -> User? {
    if (id == 1) { return new User(\"Ada\", 36); }
    if (id == 2) { return new User(\"Bob\", 15); }
    return null;
}
function greet(int id) -> string {
    if (var u = lookup(id) when u.age >= 18 && u.name != \"\") {
        return \"welcome {u.name}\";
    } else {
        return \"denied\";
    }
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(greet(1));
    Output.printLine(greet(2));
    Output.printLine(greet(3));
}",
        "welcome Ada\ndenied\ndenied\n",
        "if_let_when_guard",
    );
}

/// Pattern cluster S5.3-T3 — early-return flow-narrowing. After a diverging guard
/// `if (!(s instanceof Circle)) { return … }`, the rest of the function sees `s : Circle`. Narrowing
/// is checker-only — this confirms a program relying on it runs byte-identically.
#[test]
fn flow_narrowing_early_return_byte_identical() {
    agree_out_php(
        "import Core.Output;
class Circle { constructor(public float r) {} }
class Square { constructor(public float side) {} }
function dim(Circle | Square s) -> float {
    if (!(s instanceof Circle)) { return s.side; }
    return s.r;
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    float a = dim(new Circle(2.5));
    float b = dim(new Square(4.0));
    Output.printLine(\"a={a} b={b}\");
}",
        "a=2.5 b=4\n",
        "flow_narrowing_early_return",
    );
}

/// Pattern cluster S5.3 — flow-narrowing (else / negative). After `if (s instanceof Circle)` the
/// else-branch narrows `s` to the remaining union member (`Square`), so the Square-only field reads
/// there. Narrowing is checker-only — this confirms a program relying on it runs byte-identically.
#[test]
fn flow_narrowing_else_byte_identical() {
    agree_out_php(
        "import Core.Output;
class Circle { constructor(public float r) {} }
class Square { constructor(public float side) {} }
function dim(Circle | Square s) -> float {
    if (s instanceof Circle) { return s.r; } else { return s.side; }
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    float a = dim(new Circle(2.5));
    float b = dim(new Square(4.0));
    Output.printLine(\"a={a} b={b}\");
}",
        "a=2.5 b=4\n",
        "flow_narrowing_else",
    );
}

/// Pattern cluster S5.2-T2 — a nested type pattern inside a variant payload (`W(Circle c)`). The
/// payload (an interface) is matched to a concrete class via the same `Op::IsInstance` test, then the
/// binding's field is read (`c.r + 1.0` exercises the CTy operand path on a nested-pattern binding).
/// A refutable payload doesn't discharge the variant's coverage, so a `_` fallback is required.
/// interp ≡ VM ≡ real PHP.
#[test]
fn nested_type_pattern_in_variant_payload_byte_identical() {
    agree_out_php(
        "import Core.Output;
interface Shape {}
class Circle implements Shape { constructor(public float r) {} }
class Square implements Shape { constructor(public float side) {} }
enum Boxed { W(Shape inner) }
function f(Boxed b) -> float {
    return match b { W(Circle c) => c.r + 1.0, W(Square s) => s.side, default => 0.0, };
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    float a = f(new W(new Circle(2.5)));
    float b = f(new W(new Square(4.0)));
    Output.printLine(\"a={a} b={b}\");
}",
        "a=3.5 b=4\n",
        "nested_type_pattern_in_variant_payload",
    );
}

/// Primitives sweep P3.2 — the byte-safe stdlib subset: `String.startsWith`/`endsWith`/`repeat`,
/// `Math.round` (→ int, half-away-from-zero like PHP's default), and `List.length`. Each erases 1:1
/// to a PHP builtin (`str_starts_with`/`str_ends_with`/`str_repeat`/`(int)round`/`count`). Bools are
/// rendered through an expression-`if` (PHP echoes a bool as `1`/`""`, not `true`/`false`).
#[test]
fn p3_byte_safe_stdlib_byte_identical() {
    agree_out_php(
        "import Core.Output;
import Core.String;
import Core.Math;
import Core.List;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    string sw = if (String.startsWith(\"hello\", \"he\")) { \"yes\" } else { \"no\" };
    string ew = if (String.endsWith(\"hello\", \"lo\")) { \"yes\" } else { \"no\" };
    string rep = String.repeat(\"ab\", 3);
    Output.printLine(\"sw={sw} ew={ew} rep={rep}\");
    int r1 = Math.round(2.5);
    int r2 = Math.round(2.4);
    int r3 = Math.round(-2.5);
    Output.printLine(\"round: {r1} {r2} {r3}\");
    List<int> xs = [10, 20, 30];
    int len = List.length(xs);
    Output.printLine(\"len={len}\");
}",
        "sw=yes ew=yes rep=ababab\nround: 3 2 -3\nlen=3\n",
        "p3_byte_safe_stdlib",
    );
}

#[test]
fn m_num_s2_decimal_div_by_zero_faults_identically() {
    // `Decimal.divide` with a zero divisor faults the same way on both backends (the `decimal division
    // by zero` body contains `division by zero`, so it classifies as FaultKind::DivZero). The PHP
    // helper throws the same body — but a fault is not a runnable example (Ok-only rule), so this is a
    // interp ≡ VM parity check, not a 3-way one.
    agree_err(
        "import Core.Decimal; import Core.Decimal.RoundingMode; #[Entry(kind: EntryKind.Cli)] function main() -> void { decimal r = Decimal.divide(10.00d, 0d, 2, new RoundingMode.HalfUp()); }",
    );
}

#[test]
fn m_num_s2_decimal_scale_out_of_range_faults_identically() {
    // A negative `scale` faults `decimal scale out of range` on both backends (FaultKind::Other, but
    // the body is byte-identical so `agree_err` is satisfied).
    agree_err(
        "import Core.Decimal; import Core.Decimal.RoundingMode; #[Entry(kind: EntryKind.Cli)] function main() -> void { decimal r = Decimal.divide(10.00d, 3d, -1, new RoundingMode.HalfUp()); }",
    );
    agree_err(
        "import Core.Decimal; import Core.Decimal.RoundingMode; #[Entry(kind: EntryKind.Cli)] function main() -> void { decimal r = Decimal.round(2.345d, -1, new RoundingMode.HalfUp()); }",
    );
}

#[test]
fn m_num_s2_decimal_div_overflow_faults_identically() {
    // A target scale that overflows 10^k before the division faults `decimal overflow` on both.
    agree_err(
        "import Core.Decimal; import Core.Decimal.RoundingMode; #[Entry(kind: EntryKind.Cli)] function main() -> void { decimal r = Decimal.divide(1d, 3d, 200, new RoundingMode.HalfUp()); }",
    );
}

// ---- M6 W4 green threads (S4.3, step 2 synchronous-degenerate) -------------------------------------

#[test]
fn m6w4_spawn_join_agrees() {
    // `spawn <call>` returns a `Task<T>`; `join` collects the result. Step-2 eager, byte-identical.
    agree(
        "import Core.Output; function sq(int n) -> int { return n*n; } \
         #[Entry(kind: EntryKind.Cli)] function main() -> void { Task<int> t = spawn sq(7); Output.printLine(\"{t.join()}\"); }",
    );
}

#[test]
fn m6w4_fork_join_arithmetic_agrees() {
    // Several tasks joined and summed — a `join()` result used directly as an arithmetic operand runs
    // on both backends (the polymorphic arithmetic path; no specialized op needed for parity).
    agree(
        "import Core.Output; function id(int n) -> int { return n; } \
         #[Entry(kind: EntryKind.Cli)] function main() -> void { Task<int> a = spawn id(2); Task<int> b = spawn id(3); \
         Output.printLine(\"{a.join() + b.join()}\"); }",
    );
}

#[test]
fn m6w4_channel_send_recv_agrees() {
    // A typed channel: send three, receive three in FIFO order; byte-identical on both backends.
    agree(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { Channel<int> ch = Channel.create(); \
         ch.send(1); ch.send(2); ch.send(3); \
         Output.printLine(\"{ch.receive()} {ch.receive()} {ch.receive()}\"); }",
    );
}

#[test]
fn m6w4_channel_carries_strings_agrees() {
    agree(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { Channel<string> ch = Channel.create(); \
         ch.send(\"a\"); ch.send(\"b\"); Output.printLine(\"{ch.receive()}{ch.receive()}\"); }",
    );
}

#[test]
fn m6w4_recv_empty_faults_identically() {
    // `recv` on an empty channel faults the same on both backends (no scheduler to yield to in step 2).
    agree_err("#[Entry(kind: EntryKind.Cli)] function main() -> void { Channel<int> ch = Channel.create(); int x = ch.receive(); }");
}

#[test]
fn m6w4_spawned_call_fault_agrees() {
    // A fault inside a `spawn`ned call must fault identically on both backends. `spawn f()` compiles
    // the call **inline** (not via a thunk lambda) precisely so the VM stack trace matches the
    // interpreter's — a thunk lambda would surface as a `<lambda@N>` frame only on the VM (closures
    // are real frames there, invisible in the tree-walker), a run≢vm trace divergence. This guards
    // fault-kind parity; the trace-text parity is verified at the CLI level (the rendered trace).
    agree_err(
        "function risky(int n) -> int { return 100 / n; } \
         #[Entry(kind: EntryKind.Cli)] function main() -> void { Task<int> t = spawn risky(0); int r = t.join(); }",
    );
}

#[test]
fn m6w4_cooperative_cutover_interleaves_identically() {
    // S4.3 cutover litmus: a `recv`-ing consumer is SPAWNED, so the eager model would run it at
    // `spawn` and fault `recv from empty channel`. The cooperative driver defers it — `main` sends
    // first, then the consumer runs and finds the value — so the program succeeds, and must do so
    // byte-identically on `run` (coroutine-hosted interpreter) and the VM (coroutine-hosted VM), both
    // driven by the shared `green::sched` scheduler. PHP-quarantined (no green threads in PHP).
    agree(
        "import Core.Output; \
         function consume(Channel<int> ch) -> int { int v = ch.receive(); Output.printLine(\"got {v}\"); return v; } \
         #[Entry(kind: EntryKind.Cli)] function main() -> void { \
             Channel<int> ch = Channel.create(); \
             Task<int> t = spawn consume(ch); \
             ch.send(42); \
             int got = t.join(); \
             Output.printLine(\"done {got}\"); \
         }",
    );
    // Genuine suspend/resume: `main` recvs on an empty channel (producer spawned, not yet run), blocks,
    // is woken by the producer's `send`, resumes — no deadlock, identical on both backends.
    agree(
        "import Core.Output; \
         function produce(Channel<int> ch) -> int { ch.send(99); return 1; } \
         #[Entry(kind: EntryKind.Cli)] function main() -> void { \
             Channel<int> ch = Channel.create(); \
             Task<int> p = spawn produce(ch); \
             int v = ch.receive(); \
             Output.printLine(\"recv {v}\"); \
             int r = p.join(); \
             Output.printLine(\"done {r}\"); \
         }",
    );
}

#[test]
fn m6w4_spawn_is_a_usable_identifier() {
    // `spawn` is contextual: still usable as an ordinary variable name when not leading a call.
    agree(
        "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int spawn = 5; Output.printLine(\"{spawn}\"); }",
    );
}

// --- Import redesign S1: qualified injected-type references in type position ------------------
// `Http.Router` / `Time.Duration` / `Decimal.RoundingMode` as a type ANNOTATION resolve to the bare
// injected type (the S1 collapse pass), and are byte-identical across interp/VM/PHP to the bare form.
// Zero `.phg` edits — the surface migration is S2. No `E-INJECTED-TYPE-BARE` enforcement yet (S2),
// so bare `Router` still works; S1 only ADDS the qualified spelling.

#[test]
fn s1_qualified_http_router_type_resolves_and_is_byte_identical() {
    // `Http.Router` stays QUALIFIED (the S1 feature under test); the other injected types are
    // member-imported so S2 enforcement (E-INJECTED-TYPE-BARE) is satisfied. `import Core.Http`
    // is kept for the `Http.autoRouter()` module native + the qualified `Http.Router`.
    agree_out_php(
        r#"import Core.Output;
import Core.Http;
import Core.Http.Request;
import Core.Http.Response;
import Core.Http.Route;

#[Route("GET", "/")]
function home(Request req): Response { return Response.text(200, "hi"); }

function serve(Http.Router rt, bytes raw): void {
  if (var req = Request.parse(raw)) {
    Response resp = rt.handle(req);
    Output.printLine("{resp.status}");
  } else {
    Output.printLine("bad");
  }
}

#[Entry(kind: EntryKind.Cli)] function main(): void {
  Http.Router rt = Http.autoRouter();
  serve(rt, b"GET / HTTP/1.1\x0d\x0aHost: x\x0d\x0a\x0d\x0a");
}"#,
        "200\n",
        "s1_qualified_http_router",
    );
}

#[test]
fn s1_qualified_form_checks_and_runs_identically_to_member_import() {
    // The `Http.Router` QUALIFIED annotation (S1 collapse) and the member-imported bare `Router`
    // (S2) name the same type and must produce identical check + run + vm output. Both are legal
    // under S2 enforcement; a plain `import Core.Http` + bare `Router` would now be E-INJECTED-TYPE-BARE.
    let member = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Http; import Core.Http.Router;\n\
        function useRouter(Router rt): int { return 0; }\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Router rt = Http.autoRouter(); Output.printLine(\"{useRouter(rt)}\"); }";
    let qualified = "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Http;\n\
        function useRouter(Http.Router rt): int { return 0; }\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Http.Router rt = Http.autoRouter(); Output.printLine(\"{useRouter(rt)}\"); }";
    assert!(
        cli::cmd_check(member).is_ok(),
        "member-import form must check clean"
    );
    assert!(
        cli::cmd_check(qualified).is_ok(),
        "qualified form must check clean"
    );
    assert_eq!(
        cli::cmd_treewalk(member),
        cli::cmd_treewalk(qualified),
        "member-import vs qualified run output"
    );
    assert_eq!(
        cli::cmd_run(member),
        cli::cmd_run(qualified),
        "member-import vs qualified vm output"
    );
}

#[test]
fn s1_qualified_time_and_decimal_types_resolve() {
    // `Time.Duration` (member of the Time module) and `Decimal.RoundingMode` (member of Decimal)
    // both collapse to their bare injected types in annotation position.
    agree_out_php(
        r#"import Core.Output;
import Core.Time;

function label(Time.Duration d): string { return "{d.toMilliseconds()}ms"; }

#[Entry(kind: EntryKind.Cli)] function main(): void {
  Time.Duration d = Duration.milliseconds(250);
  Output.printLine(label(d));
}"#,
        "250ms\n",
        "s1_qualified_time_duration",
    );
}

#[test]
fn s1_qualified_injected_type_inside_a_lambda_resolves() {
    // A qualified injected type in a lambda's parameter, return and body is collapsed like one in
    // a statement (COLLAPSE-INJECTED-SKIPS-EXPRESSIONS: it was refused as an unknown type).
    agree_out_php(
        r#"import Core.Output;
import Core.Time;

#[Entry(kind: EntryKind.Cli)] function main(): void {
  Time.Duration a = Duration.milliseconds(250);
  mutable var f = function(Time.Duration d): Time.Duration { Time.Duration e = d; return e; };
  Output.printLine("{f(a).toMilliseconds()}ms");
}"#,
        "250ms\n",
        "s1_qualified_injected_type_in_lambda",
    );
}

#[test]
fn s1_qualified_injected_type_in_member_expressions_resolves() {
    // The same collapse in a field initializer, a hook getter and `new List<...>()` type arguments.
    agree_out_php(
        r#"import Core.Output; import Core.List; import Core.Time; import Core.Time.Duration;
class Box {
  public (Duration) -> int f = function(Time.Duration d): int { return d.toMilliseconds(); };
  int h { get => (function(Time.Duration d): int { return d.toMilliseconds() + 1; })(Duration.milliseconds(5)); }
  constructor() {}
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
  var b = new Box();
  var f = b.f;
  mutable var g = function(): int { var l = new List<Time.Duration>(); return List.length(l); };
  Output.printLine("{f(Duration.milliseconds(3))} {b.h} {g()}");
}"#,
        "3 6 0\n",
        "s1_qualified_injected_type_in_members",
    );
}

#[test]
fn s1_qualified_injected_type_as_call_type_argument_resolves() {
    agree_out_php(
        r#"import Core.Output; import Core.Time; import Core.Time.Duration;
function id<T>(T x): T { return x; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Duration d = id<Time.Duration>(Duration.milliseconds(4));
  Output.printLine("{d.toMilliseconds()}");
}"#,
        "4\n",
        "s1_qualified_injected_type_in_turbofish",
    );
}

#[test]
fn s1_qualified_injected_type_in_selector_and_destructure_resolves() {
    // A return-overload selector `<Time.Duration>mk()` and a tuple-destructure binder type.
    agree_out_php(
        r#"import Core.Output; import Core.Time; import Core.Time.Duration;
function mk(): Duration { return Duration.milliseconds(4); }
function mk(): int { return 9; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Duration d = <Time.Duration>mk();
  (Time.Duration a, int b) = (d, 3);
  Output.printLine("{a.toMilliseconds() + b}");
}"#,
        "7\n",
        "s1_qualified_injected_type_in_selector_destructure",
    );
}

// --- Import redesign S2 (stage A): member-imports (import Core.Http.Response etc.) -------------
// A member-import triggers the injected prelude and binds the leaf type; a type whose prelude
// self-references its module (Time's Instant.now -> Time.nowMilliseconds) is self-contained. Bare
// usage stays byte-identical across interp/VM/PHP. Enforcement (bare-without-import) is stage C.

#[test]
fn s2a_http_member_import_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Http.Response;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Response r = Response.text(200, "hi");
  Output.printLine("{r.status}");
}"#,
        "200\n",
        "s2a_http_member_import",
    );
}

#[test]
fn s2a_time_member_import_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Time.Duration;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Duration d = Duration.milliseconds(250);
  Output.printLine("{d.toMilliseconds()}ms");
}"#,
        "250ms\n",
        "s2a_time_member_import",
    );
}

#[test]
fn s2a_time_instant_member_import_is_self_contained() {
    // `Instant.now()` internally reads the clock via the module-native `Time.nowMilliseconds()`; a
    // member-import of just `Instant` must still make it work (self-contained, hidden internal). The
    // clock is non-deterministic, so assert only that it checks + runs identically on both backends.
    let src =
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Time.Instant;\n\
        #[Entry(kind: EntryKind.Cli)] function main(): void { Instant n = Instant.now(); Output.printLine(\"ok\"); }";
    assert!(
        cli::cmd_check(src).is_ok(),
        "member-imported Instant must check"
    );
    assert_eq!(cli::cmd_treewalk(src), cli::cmd_run(src), "interp vs VM");
    assert_eq!(cli::cmd_treewalk(src).unwrap(), "ok\n");
}

// --- Import redesign S2 (stage C): E-INJECTED-TYPE-BARE enforcement ---------------------------
// A bare injected Core member type / `#[Route]` used without a member-import is rejected. The fix is
// a member-import (`import Core.Http.Router;`) or the qualified form (`Http.Router`). A user's own
// type of the same name is exempt (its prelude is not injected).

#[test]
fn s2c_bare_injected_type_annotation_is_rejected() {
    let e = cli::cmd_check(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Http;\n\
         function f(Router rt): void { Output.printLine(\"x\"); }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }",
    )
    .unwrap_err();
    assert!(e.contains("E-INJECTED-TYPE-BARE"), "{e}");
    assert!(e.contains("Router"), "{e}");
}

#[test]
fn s2c_bare_route_attribute_is_rejected() {
    let e = cli::cmd_check(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Http; import Core.Http.Request; import Core.Http.Response;\n\
         #[Route(\"GET\", \"/\")] function home(Request req): Response { return Response.text(200, \"hi\"); }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }",
    )
    .unwrap_err();
    // Request/Response are member-imported; only the bare `#[Route]` remains a violation.
    assert!(e.contains("E-INJECTED-TYPE-BARE"), "{e}");
    assert!(e.contains("Route"), "{e}");
}

#[test]
fn s2c_member_import_satisfies_enforcement() {
    // The migrated form: member-import makes the bare type legal.
    assert!(cli::cmd_check(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Http.Router;\n\
         function f(Router rt): void { Output.printLine(\"x\"); }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }",
    )
    .is_ok());
}

#[test]
fn s2c_qualified_form_satisfies_enforcement() {
    // The qualified form (needs the module import for the `Http` qualifier) is also legal.
    assert!(cli::cmd_check(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Http;\n\
         function f(Http.Router rt): void { Output.printLine(\"x\"); }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }",
    )
    .is_ok());
}

#[test]
fn s2c_user_type_shadows_injected_name() {
    // A user's own `Router` (no Core.Http import) is unaffected by the injected-type rule.
    assert!(cli::cmd_check(
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;\n\
         class Router { constructor() {} }\n\
         function f(Router rt): void { Output.printLine(\"x\"); }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { Router r = new Router(); f(r); }",
    )
    .is_ok());
}

// --- Import redesign S2 (spec-completeness): qualified expr-position forms ---------------------
// `#[Http.Route]` and `new Http.Router()` / `new Time.Duration()` — the module-qualified alternative
// to the member-import form. Both erase to the bare form before the backends (byte-identical), and
// need the module import for the qualifier (they are NOT flagged by E-INJECTED-TYPE-BARE — dotted).

#[test]
fn s2d_qualified_http_route_attribute_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Http;
import Core.Http.Request;
import Core.Http.Response;
#[Http.Route("GET", "/")] function home(Request req): Response { return Response.text(200, "home"); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Http.Router rt = Http.autoRouter();
  if (var q = Request.parse(b"GET / HTTP/1.1\x0d\x0aHost: x\x0d\x0a\x0d\x0a")) {
    Output.printLine("{rt.handle(q).status}");
  }
}"#,
        "200\n",
        "s2d_qualified_http_route",
    );
}

#[test]
fn s2d_qualified_construction_is_byte_identical() {
    agree_out_php(
        r#"import Core.Output;
import Core.Time;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Time.Duration d = new Time.Duration(250);
  Output.printLine("{d.toMilliseconds()}ms");
}"#,
        "250ms\n",
        "s2d_qualified_construction",
    );
}

// ── DEC-329.3: variant names shared by two enums ─────────────────────────────────────────────────

/// Two enums declaring the SAME variant name: qualified construction must build each value with
/// its OWN enum identity (pre-329.3 both backends resolved the bare post-erasure name through a
/// last-declaration-wins map — `new A.Dup(7)` could silently carry ty `B`), and a qualified
/// pattern must test the owning enum, not just the variant name. The rendered `Ty.Variant(…)`
/// debug form makes the constructed identity observable.
#[test]
fn dec329_shared_variant_names_keep_their_owning_enum() {
    let src = r#"import Core.Output;
import Core.DebugModule;
enum A { Dup(int x) }
enum B { Dup(string y) }
function tagA(A a): string { return match (a) { A.Dup(x) => "A:{x}" }; }
function tagB(B b): string { return match (b) { B.Dup(y) => "B:{y}" }; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  A a = new A.Dup(7);
  B b = new B.Dup("s");
  discard Debug.dump(a);
  discard Debug.dump(b);
  Output.printLine(tagA(a));
  Output.printLine(tagB(b));
}"#;
    // The FIRST line proves construction identity: `a` renders with ty `A` (not `B`).
    agree_out_php(
        src,
        "A.Dup(7)\nB.Dup(\"s\")\nA:7\nB:s\n",
        "dec329_shared_variant_names",
    );
}

/// DEBUG-DUMP-DROPS-CLOSING-BRACE: `Debug.dump` of a map whose last value is a map or an instance
/// dropped a closing brace per level on the native legs (PHP was right), and a 61-byte form that must
/// wrap was printed inline as 60 bytes.
#[test]
fn debug_dump_of_nested_brace_containers_keeps_every_brace() {
    let src = r#"import Core.DebugModule;
import Core.DebugModule.Debug;
class P { constructor(public int x, public int y) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  discard Debug.dump(["a" => ["b" => 1]]);
  discard Debug.dump(["p" => new P(1, 2)]);
  discard Debug.dump(["a" => ["b" => ["c" => 3]]]);
  discard Debug.dump([["k" => 2]]);
  discard Debug.dump(["k" => ["j" => "sssssssssssssssssssssssssssssssssssss"]]);
}"#;
    agree_out_php(
        src,
        "{ \"a\" => { \"b\" => 1 } }\n{ \"p\" => P { x: 1, y: 2 } }\n{ \"a\" => { \"b\" => { \"c\" => 3 } } }\n[{ \"k\" => 2 }]\n{\n    \"k\" => { \"j\" => \"sssssssssssssssssssssssssssssssssssss\" }\n}\n",
        "debug_dump_nested_braces",
    );
}

/// DUMP-READS-HOOK: `Debug.dump` prints an object's stored fields on every leg: private and
/// protected ones too (the PHP leg listed public ones only), no virtual hook (PHP read every hook),
/// and a field's stored value, never a get hook's result.
#[test]
fn debug_dump_prints_stored_fields_of_every_visibility() {
    let src = r#"import Core.Output;
import Core.DebugModule;
import Core.DebugModule.Debug;
class P { private int a = 1; int b = 2; protected int c = 3; function get(): int { return this.a + this.c; } }
open class Q { private int z = 9; }
class R extends Q { int y = 8; }
class H { mutable string raw = "r"; string name { get => "hk"; } }
class D { mutable string name = "init"; string name2 { get => this.name; } }
class E { string name { get => "g"; set(string v) { Output.printLine("set:{v}"); } } }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  discard Debug.dump(new P());
  discard Debug.dump(new R());
  discard Debug.dump(new H());
  D d = new D();
  d.name = "e";
  discard Debug.dump(d);
  E e = new E();
  e.name = "x";
  discard Debug.dump(e);
  Output.printLine("{new P().get()} {e.name}");
}"#;
    agree_out_php(
        src,
        "P { a: 1, b: 2, c: 3 }\nR { y: 8, z: 9 }\nH { raw: \"r\" }\nD { name: \"e\" }\nset:x\nE {}\n4 g\n",
        "debug_dump_stored_fields",
    );
}

/// A hook that replaces a stored field leaves nothing to dump: PHP keeps no value for it (DEC-817). The
/// parent's own object still shows its field, and `==` does not change.
#[test]
fn debug_dump_leaves_out_a_field_a_hook_replaces() {
    let src = r#"import Core.Output;
import Core.DebugModule;
import Core.DebugModule.Debug;
open class Animal { constructor(public mutable string name, public int age) {} }
open class Dog extends Animal { string name { get => "hooked"; set(string v) { } } }
class Puppy extends Dog { int toys = 2; }
trait U { mutable string name = "u"; }
class Tf { use U; string name { get => "h"; set(string v) { } } }
open class N { int n = 1; }
class M extends N, Animal { string name { get => "m"; set(string v) { } } }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  discard Debug.dump(new Animal("a", 1));
  discard Debug.dump(new Dog("d", 2));
  discard Debug.dump(new Puppy("p", 3));
  discard Debug.dump(new Tf());
  discard Debug.dump([new M("q", 4)]);
  Output.printLine("{new Dog("d", 2).name} {new Dog("d", 2) == new Dog("d", 2)}");
}"#;
    agree_out_php(
        src,
        "Animal { age: 1, name: \"a\" }\nDog { age: 2 }\nPuppy { age: 3, toys: 2 }\nTf {}\n[M { age: 4, n: 1 }]\nhooked true\n",
        "debug_dump_hook_over_field",
    );
}

/// A hooked property of a generic class has the type the instance was built with, read and written.
#[test]
fn a_hook_of_a_generic_class_has_the_type_of_its_instance() {
    let src = r#"import Core.Output;
import Core.String;
open class Box<T> {
    constructor(private mutable T v, private mutable List<T> all) {}
    T value { get => this.v; set(T n) { this.v = n; } }
    List<T> many { get => this.all; }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Box<int> b = new Box(1, [2, 3]);
    b.value = b.value + 1;
    Box<string> s = new Box("a", ["z"]);
    s.value = "{s.value}b";
    Box<int>? o = b;
    Output.printLine("{b.value + 1} {b.many[1] + 1} {s.value.length()} {o?.value ?? 0}");
}"#;
    agree_out_php(src, "3 4 2 2\n", "generic_hook");
}

/// METHOD-VISIBILITY-PHP: a `private` or `protected` method keeps that keyword in PHP. Pinned here: the
/// shapes PHP is stricter about than the checker. A lambda callback and a peer instance reaching a
/// private method; an overload set; trait-private methods; a hook calling a private method; a
/// decomposed class (its body runs in a child that does not extend it, so its methods stay public);
/// overrides, one of a method emitted public because it carries an attribute; a protected overload
/// set reached from a child; a trait-private method reached on a peer from an MI child.
#[test]
fn a_method_keeps_its_visibility_and_every_leg_still_runs() {
    let src = r#"import Core.Output;
import Core.List;
trait T { private function tp(): int { return 7; } protected function tq(): int { return 8; } }
open class A {
    use T;
    private function p(int x): int { return x + 1; }
    open protected function q(): int { return 2; }
    open public function w(): int { return 9; }
    private static function u(): int { return 5; }
    private function o(int x): int { return x; }
    private function o(string s): int { return 100; }
    public function r(): int {
        List<int> xs = [1, 2];
        List<int> ys = xs.map(function(int v): int { return this.p(v); });
        return ys[0] + ys[1] + A.u() + this.tp() + this.o(3) + this.o("s");
    }
    public function peer(A other): int { return other.p(0); }
    public function tpeer(A other): int { return other.tp(); }
}
open class B { protected function bq(): int { return 30; } }
class C extends A, B {
    public function q(): int { return 20; }
    public function w(): int { return 90; }
    public function s(): int { return this.q() + this.tq() + this.bq() + this.r(); }
}
class H { private function k(): string { return "k"; } string name { get => this.k(); } }
open class P {
    open public function w(): int { return 9; }
    open protected function v(): int { return 3; }
    public function both(): int { return this.w() + this.v(); }
}
class Q extends P {
    public function w(): int { return 90; }
    protected function v(): int { return 30; }
}
open class O {
    protected function o(int x): int { return x; }
    protected function o(string s): int { return 100; }
    function use(): int { return this.o(1) + this.o("s"); }
}
class O2 extends O { function more(): int { return this.o(5); } }
class St { private int v = 2; #[ToString] private function show(): string { return "st{this.v}"; } }
class Iv { #[Invoke] private function go(int x): int { return x * 2; } }
open class E { use T; function e(): int { return this.tq(); } }
class F extends E { protected function tq(): int { return 9; } }
open class Az { open public function z(): int { return 1; } public function cz(): int { return this.z(); } }
trait Tz { public function z(): int { return 2; } }
class Cz extends Az { use Tz; use Tz.z; }
open class Ay { open protected function y(): int { return 1; } public function cy(): int { return this.y(); } }
trait Ty { protected function y(): int { return 3; } }
class Cy extends Ay { use Ty; use Ty.y; }
class Ks { static int x = Ks.seed(); private static function seed(): int { return 6; } }
open class Sp { #[ToString] open protected function show(): string { return "s"; } }
class Sc extends Sp { protected function show(): string { return "sc"; } }
open class Vp { #[Invoke] open protected function go(int x): int { return x; } }
class Vc extends Vp { protected function go(int x): int { return x * 3; } }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  C c = new C();
  Output.printLine("{c.s()} {c.peer(new A())} {new A().r()} {new H().name} {new Q().both()}");
  Output.printLine("{c.tpeer(new A())} {new O2().use()} {new O2().more()} {new St()} {new Iv()(4)} {new Sc()} {new Vc()(2)} {new F().e()} {Ks.x} {new Cz().cz()} {new Cy().cy()}");
}"#;
    agree_out_php(
        src,
        "178 1 120 k 120\n7 101 5 st2 8 sc 6 9 6 2 3\n",
        "method_visibility_runs",
    );
}

/// `?` is DUCK-TYPED (any Result-shaped enum) — with BOTH a user Result-shaped enum and the
/// injected `Core.Result` in scope, the `Failure` test must stay a variant-NAME test
/// (`Op::MatchTagName`), never the (ty, variant) `MatchTag` against whichever descriptor the bare
/// owner map picked (DEC-329.3 would otherwise have turned this working program into one whose
/// `Failure` silently unwraps as `Success`).
#[test]
fn dec329_propagate_stays_duck_typed_beside_injected_result() {
    let src = r#"import Core.Output;
import Core.Result;
import Core.DebugModule;
enum MyRes { Success(int v), Failure(string e) }
function half(int x): MyRes {
  if (x % 2 == 0) { return new MyRes.Success(x / 2); }
  return new MyRes.Failure("odd");
}
function driver(int x): MyRes {
  int v = half(x)?;
  return new MyRes.Success(v + 100);
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
  discard Debug.dump(driver(8));
  discard Debug.dump(driver(3));
}"#;
    agree_out_php(
        src,
        "MyRes.Success(104)\nMyRes.Failure(\"odd\")\n",
        "dec329_propagate_duck_typed",
    );
}

/// A newline INSIDE a string literal inside a CLOSURE must survive the PHP leg (found 2026-07-31 while
/// building DEC-347).
///
/// This was a live Invariant-1 divergence: the emitter wrote literals with RAW newlines, and rendering a
/// closure body on one line turned a newline inside the literal into a SPACE. Both Rust backends printed
/// `a\nb\n`; PHP printed `a b `. Nothing caught it because no example had put a newline-bearing literal
/// inside a closure. Fixed by escaping control characters at the literal (`transpile::escapes`), so no
/// downstream single-line rendering can corrupt one.
///
/// The tab and carriage return are here for the same reason — they are the other two characters whose
/// raw form a single-line rendering would eat.
#[test]
fn a_newline_inside_a_literal_inside_a_closure_survives_the_php_leg() {
    let src = r#"import Core.Output;
function apply(() => string f): string { return f(); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Output.print(apply(function(): string { return "a\nb\n"; }));
  Output.print(apply(function(): string { return "t\tab\n"; }));
  Output.print(apply(function(): string { return "c\r\nrlf\n"; }));
}"#;
    agree_out_php(
        src,
        "a\nb\nt\tab\nc\r\nrlf\n",
        "newline_in_literal_in_closure",
    );
}

/// DEC-420 — a phorj free function named after a PHP builtin runs identically on all three legs.
///
/// This is the case that was BROKEN: `function count(…)` type-checked, ran on the interpreter and the
/// VM, and its PHP leg died with `Cannot redeclare function count()` (exit 255). Ruled to MANGLE rather
/// than reject, so no program that compiles today stops compiling. `agree_out_php` runs the real PHP, so
/// a regression here fails on the actual fatal rather than on a string comparison.
#[test]
fn free_functions_named_after_php_builtins_still_run_on_the_php_leg() {
    let src = r#"import Core.Output;
function count(int n): int { return n * 2; }
function sort(int a): int { return a + 1; }
function key(): string { return "k"; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Output.printLine("{count(21)}");
  Output.printLine("{sort(6)}");
  Output.printLine(key());
}"#;
    agree_out_php(src, "42\n7\nk\n", "php_builtin_function_name_collision");
}

/// PHP-BUILTIN-FN-COLLISION — `getopt` is a PHP internal function the hand-curated DEC-420 list never
/// named, so `function getOpt()` ran natively and its PHP leg died `Cannot redeclare function getOpt()`.
/// Every call shape that names the function goes through the mangle: a direct call, a call inside an
/// interpolation, a first-class reference passed to a higher-order function, a bare value binding and a
/// pipe; an OVERLOADED `count` exercises the overload dispatcher, which is a free function too.
#[test]
fn a_function_named_after_any_php_internal_function_runs_on_the_php_leg() {
    let src = r#"import Core.Output;
function getOpt(int n): int { return n * 3; }
function strRev(string s): string { return s + "!"; }
function count(int n): int { return n; }
function count(string s): int { return 7; }
function applyTwice(int x, (int) => int f): int { return f(f(x)); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Output.printLine("{getOpt(1)}");
  Output.printLine("{applyTwice(1, getOpt)}");
  var g = getOpt;
  Output.printLine("{g(4)}");
  Output.printLine("{5 |> getOpt}");
  Output.printLine(strRev("a"));
  Output.printLine("{count(2)} {count("x")}");
}"#;
    agree_out_php(
        src,
        "3\n9\n12\n15\na!\n2 7\n",
        "php_internal_function_name_collision",
    );
}

/// The same collision in a PROJECT, where the transpiler emits `namespace … { }` blocks. A function
/// declared inside a namespace never collides with a global PHP function, so its definition is emitted
/// unmangled, and every call to it must stay unmangled too (a bare same-namespace call, a qualified
/// cross-package call, a bare function import, a first-class reference). Found while fixing
/// PHP-BUILTIN-FN-COLLISION: a `Main` function named `count` was defined `count` and called `count_()`,
/// and `let` (DEC-594) stayed unrenamed in a namespace, where PHP 8.6 still prints `Deprecated:`. Both
/// modes now rename the leaf at every site, `use function \Main\…` included.
#[test]
fn builtin_named_functions_in_a_namespaced_project_run_on_the_php_leg() {
    let main_src = r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Util;
import Acme.Util.getOpt as pick;
function count(int n): int { return n + 1; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("{count(1)}");
    Output.printLine("{Util.getOpt(2)}");
    Output.printLine("{pick(3)}");
    var c = count;
    Output.printLine("{c(10)}");
}
"#;
    let lib_src = r#"package Acme.Util;
function count(int c): int { return c * 2; }
function let(int c): int { return c; }
function getOpt(int n): int { return count(let(n)) + 100; }
"#;
    let entry = write_plain_project(
        "builtin_ns",
        &[("main.phg", main_src), ("Acme/Util/Util.phg", lib_src)],
    );
    project_agrees_php(&entry, "2\n104\n106\n11\n", "builtin_named_fns_namespaced");
}

/// The entry bootstrap and a UFCS call name a free function too: an `#[Entry]` function named `exec`
/// is emitted `exec_`, so the bootstrap must call `exec_()` (it called PHP's own `exec()`), and
/// `"a".strRev()` must reach the user's `strRev`, not PHP's `strrev`.
#[test]
fn an_entry_and_a_ufcs_call_named_after_php_builtins_run_on_the_php_leg() {
    let src = r#"import Core.Output;
function strRev(string s): string { return s + "!"; }
#[Entry(kind: EntryKind.Cli)] function exec(): void {
  Output.printLine("a".strRev());
}"#;
    agree_out_php(src, "a!\n", "php_builtin_named_entry_and_ufcs");
}

/// A builtin-named function in a NON-`Main` package. Inside `namespace Acme\Util` the emitted code
/// calls PHP builtins bare (`intdiv(` for an integer `/`), so an unrenamed `function intDiv` declared
/// there would capture them; in `Main` it would be `use function`-imported into every other namespace
/// and capture them there. Covers the cross-package first-class reference. (No overload set: a project
/// refuses one in any package, `E-DUP-DEF`, so the namespaced dispatcher is never emitted.)
#[test]
fn builtin_named_functions_never_capture_the_builtins_the_emitted_code_calls() {
    let main_src = r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Calc;
import Acme.Util;
import Acme.Util.getOpt;
function intDiv(int a, int b): int { return 99; }
function applyTwice(int x, (int) => int f): int { return f(f(x)); }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("{intDiv(7, 2)}");
    Output.printLine("{Calc.half(7)}");
    Output.printLine("{Util.halve(9)}");
    Output.printLine("{applyTwice(1, getOpt)}");
}
"#;
    let calc_src = r#"package Acme.Calc;
function half(int n): int { return n / 2; }
"#;
    let util_src = r#"package Acme.Util;
function intDiv(int a, int b): int { return a * 1000 + b; }
function halve(int n): int { return n / 2 + intDiv(0, 1); }
function getOpt(int n): int { return n + 10; }
"#;
    let entry = write_plain_project(
        "builtin_capture",
        &[
            ("main.phg", main_src),
            ("Acme/Calc/Calc.phg", calc_src),
            ("Acme/Util/Util.phg", util_src),
        ],
    );
    project_agrees_php(&entry, "99\n3\n5\n21\n", "builtin_named_fns_capture");
}

/// The mangle set must cover every GLOBAL internal function of the gating PHP, or a newer PHP brings a
/// `Cannot redeclare` back silently (8.6 added `clamp`; the hand list missed `getopt` for months). Only
/// names a Phorj function can spell are checked: no `_` (Phorj names are camelCase, E-NAME-CASE) and no
/// `\` (a namespaced internal function cannot collide with a global user one).
#[test]
fn every_internal_function_of_the_oracle_php_is_mangled() {
    let Some(php) = php_or_gate("every_internal_function_of_the_oracle_php_is_mangled") else {
        return;
    };
    let out = Command::new(&php)
        .args(php_n_args(&php))
        .args([
            "-r",
            r#"foreach (get_defined_functions()["internal"] as $f) { echo $f, "\n"; }"#,
        ])
        .output()
        .expect("php runs");
    assert!(out.status.success(), "php failed: {out:?}");
    let names = String::from_utf8(out.stdout).expect("utf-8 names");
    assert!(
        names.lines().count() > 500,
        "too few internal functions listed: {names}"
    );
    let missing: Vec<&str> = names
        .lines()
        .filter(|n| !n.contains('_') && !n.contains('\\'))
        .filter(|n| !phorj::php_names::is_php_builtin_function_name(n))
        .collect();
    assert!(
        missing.is_empty(),
        "internal functions of {php} the mangle set does not cover (add them to \
         src/lift/lifter/php_internal_functions.txt): {missing:?}"
    );
}

/// PHP-BUILTIN-CLASS-LIST-INCOMPLETE: every global class, interface and trait the oracle declares
/// from an extension PHP cannot be built without (Core, standard, SPL, date, json, pcre, random,
/// Reflection, hash) is in the reserved-name list, so a user type of that name is refused at check
/// instead of redeclaring the builtin on the PHP leg. Optional extensions (session, openssl, …) stay
/// out, as the list's module doc rules. The list lacked the `Reflection*` family, `RoundingMode`,
/// `HashContext` and others, and spelled `__PHP_Incomplete_Class` without its underscores.
#[test]
fn every_always_present_class_of_the_oracle_php_is_reserved() {
    let Some(php) = php_or_gate("every_always_present_class_of_the_oracle_php_is_reserved") else {
        return;
    };
    let out = Command::new(&php)
        .args(php_n_args(&php))
        .args([
            "-r",
            r#"$keep = ["Core", "standard", "SPL", "date", "json", "pcre", "random", "Reflection", "hash"];
foreach (array_merge(get_declared_classes(), get_declared_interfaces(), get_declared_traits()) as $c) {
    $e = (new ReflectionClass($c))->getExtensionName();
    if (strpos($c, '\\') === false && in_array($e, $keep, true)) { echo $c, "\n"; }
}"#,
        ])
        .output()
        .expect("php runs");
    assert!(out.status.success(), "php failed: {out:?}");
    let names = String::from_utf8(out.stdout).expect("utf-8 names");
    assert!(
        names.lines().count() > 100,
        "too few classes listed: {names}"
    );
    let missing: Vec<&str> = names
        .lines()
        .filter(|n| !phorj::php_names::is_php_builtin_class_name(n))
        // Renamed by the transpiler instead (`php_class_name`, src/transpile/names.rs): Core.Decimal's
        // own `RoundingMode` and any user type of that name emit as `RoundingMode_`.
        .filter(|n| *n != "RoundingMode")
        .collect();
    assert!(
        missing.is_empty(),
        "always-present classes of {php} the reserved list does not cover (add them to \
         src/php_names.rs): {missing:?}"
    );
}

/// Write a throwaway multi-package project whose construction sites sit at the SAME byte offset in
/// every file. `files` is `(relative path under src/, source)`, entry FIRST; each file shorter up to
/// `needle` gets a comment line spliced after its package line, so the alignment is computed, not a
/// brittle literal. Returns the entry path. `Lib/Box.phg` (a defaulted constructor) is always added.
fn write_aligned_project(tag: &str, files: &[(&str, &str)], needle: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("phorj_span_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let src = root.join("src");
    fn pad_to(shorter: &str, by: usize) -> String {
        // A comment line of exactly `by` bytes ("//" + filler + "\n"), placed after `package …;\n`.
        assert!(by >= 3, "padding must fit `//\\n`");
        let nl = shorter.find('\n').expect("package line") + 1;
        let filler = "x".repeat(by - 3);
        format!("{}//{filler}\n{}", &shorter[..nl], &shorter[nl..])
    }
    let target = files
        .iter()
        .map(|(_, f)| f.find(needle).expect("needle in every file"))
        .max()
        .unwrap();
    for (rel, text) in files {
        let at = text.find(needle).unwrap();
        let text = if at < target {
            pad_to(text, target - at)
        } else {
            (*text).to_string()
        };
        assert_eq!(
            text.find(needle),
            Some(target),
            "{rel}: the construction sites must share a byte offset for this test to mean anything"
        );
        let path = src.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    std::fs::create_dir_all(src.join("Lib")).unwrap();
    std::fs::write(
        src.join("Lib").join("Box.phg"),
        "package Lib;\nclass Box { constructor(public string a, public string b = \"d\") {} }\n",
    )
    .unwrap();
    src.join(files[0].0)
}

/// KNOWN_ISSUES §interpolation-spans (P0, 2026-09-14): an interpolated sub-expression's `Span.start`
/// must be as unique as any other token's. A `"{…}"` in a NON-ENTRY project file used to keep its
/// file-relative offset (the loader rebased the string TOKEN but not the offset its interpolation
/// segment carries), so an interpolated UFCS call there shared a key with the entry file's — the
/// rewrite for `a.upperCase()` was spliced into `b.lowerCase()`'s file. The expected output is
/// stated, not derived from a leg.
#[test]
fn interpolated_ufcs_calls_in_two_project_files_at_one_offset_keep_their_own_receivers() {
    let main_src = r#"package Main;
import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Util;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string a = "Hi";
    Output.printLine("{a.upperCase()}" + Util.show("Yo"));
}
"#;
    let lib_src = r#"package Acme.Util;
import Core.String;
function show(string b): string {
    return "{b.lowerCase()}";
}
"#;
    let entry = write_aligned_project(
        "interp",
        &[("main.phg", main_src), ("Acme/Util/Show.phg", lib_src)],
        "Case()",
    );
    let label = "interpolated_ufcs_calls_in_two_project_files_at_one_offset";
    let expected = "HIyo\n";
    let unit = loader::load(&entry).unwrap_or_else(|e| panic!("{label}: load: {e}"));
    let tree = cli::treewalk_program(&unit);
    let vm = cli::run_program(&unit);
    assert_eq!(tree.as_deref(), Ok(expected), "interpreter for {label}");
    assert_eq!(vm.as_deref(), Ok(expected), "VM for {label}");
    if let Some(php) = php_or_gate(label) {
        let php_src = cli::transpile_program(&unit.program, &unit.diag_src)
            .unwrap_or_else(|e| panic!("{label}: transpile: {e}"));
        assert_eq!(run_php(&php, &php_src, label), expected, "PHP for {label}");
    }
}

/// KNOWN_ISSUES §interpolation-spans: a string NESTED inside an interpolation is re-lexed from offset
/// 0, and its own interpolation offsets used to stay relative to that sub-source — so the inner
/// `a.upperCase()` and `b.lowerCase()` below, one per literal, shared a span key inside ONE file and
/// every leg printed `yoyo`.
#[test]
fn nested_interpolations_in_one_file_keep_their_own_ufcs_receivers() {
    agree_out_php(
        r#"import Core.Output;
import Core.String;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    string a = "Hi";
    string b = "Yo";
    Output.printLine("{ "{a.upperCase()}" }" + "{ "{b.lowerCase()}" }");
}"#,
        "HIyo\n",
        "nested_interpolation_ufcs",
    );
}

/// KNOWN_ISSUES §interpolation-spans: a tagged-template hole (`html"…{x}…"`) was re-lexed from offset
/// 0 with no rebasing at all, so every hole in the program started at `Span.start` 0 — two holes of
/// the same shape always collided, whatever their position, and every leg printed `yoyo`.
#[test]
fn html_template_holes_in_one_file_keep_their_own_ufcs_receivers() {
    agree_out_php(
        r#"import Core.Output;
import Core.String;
import Core.Html;
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    string a = "Hi";
    string b = "Yo";
    Output.printLine(Html.render(html"{a.upperCase()}") + Html.render(html"{b.lowerCase()}"));
}"#,
        "HIyo\n",
        "html_hole_ufcs",
    );
}

// ── DEC-527 (scout row 5h): UFCS on a free function outside `package Main` ──
//
// `try_ufcs` looked the call-site name up BARE in the checker's function table, whose keys are the
// loader-mangled `Pkg\name` for every non-`Main` package — so `s.shout()` inside `Acme.Util` never
// found `Acme.Util`'s own `shout`. The same-package half resolves through the mangled key; `private`
// is file-scoped exactly like a bare call; the cross-package half stays loud (deferred to L7).

/// A project of plain files under `src/`, no offset alignment. Returns the entry (the first file).
fn write_plain_project(tag: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("phorj_proj_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (rel, text) in files {
        let path = root.join("src").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    root.join("src").join(files[0].0)
}

/// A parameter default naming a variant of an enum from another package, at every parameter site
/// (DEFAULT-CROSS-PACKAGE-UNRESOLVED): the loader resolves defaults like any other expression.
#[test]
fn a_default_may_name_a_variant_of_an_imported_enum() {
    let entry = write_plain_project(
        "default_xpkg",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.Color;\nimport Lib;\n\
                 function f(Color c = new Color.Red()): string { return Lib.pick(c); }\n\
                 interface Namer { function n(Color c = new Color.Red()): string; }\n\
                 class K implements Namer {\n  constructor(Color c = new Color.Red()) { Output.printLine(Lib.pick(c)); }\n  \
                 public function n(Color c = new Color.Red()): string { return Lib.pick(c); }\n}\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n  Output.printLine(f());\n  K k = new K();\n  \
                 Output.printLine(k.n());\n  Output.printLine(Lib.pick());\n  \
                 mutable var h = function(Color c = new Color.Red()): string { return Lib.pick(c); };\n  \
                 Output.printLine(h(new Color.Blue()));\n}\n",
            ),
            ("Lib/Color.phg", "package Lib;\nenum Color { Red, Blue }\n"),
            (
                "Lib/pick.phg",
                "package Lib;\nfunction pick(Color c = new Color.Blue()): string { return match (c) { Red() => \"red\", Blue() => \"blue\" }; }\n",
            ),
        ],
    );
    project_agrees_php(
        &entry,
        "red\nred\nred\nblue\nblue\n",
        "default naming an imported enum",
    );
}

/// Load `entry` and require the interpreter, the VM and transpiled PHP to print `expected`.
fn project_agrees_php(entry: &std::path::Path, expected: &str, label: &str) {
    let unit = loader::load(entry).unwrap_or_else(|e| panic!("{label}: load: {e}"));
    let tree = cli::treewalk_program(&unit);
    let vm = cli::run_program(&unit);
    assert_eq!(tree.as_deref(), Ok(expected), "interpreter for {label}");
    assert_eq!(vm.as_deref(), Ok(expected), "VM for {label}");
    if let Some(php) = php_or_gate(label) {
        let php_src = cli::transpile_program(&unit.program, &unit.diag_src)
            .unwrap_or_else(|e| panic!("{label}: transpile: {e}"));
        assert_eq!(run_php(&php, &php_src, label), expected, "PHP for {label}");
    }
}

const UFCS_PKG_MAIN: &str = r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Util;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(Util.greet("hi"));
}
"#;

const UFCS_PKG_GREET: &str = r#"package Acme.Util;
function greet(string s): string {
    return s.shout();
}
"#;

#[test]
fn ufcs_on_a_same_package_function_in_another_file_resolves_on_every_leg() {
    let entry = write_plain_project(
        "ufcs_pkg",
        &[
            ("main.phg", UFCS_PKG_MAIN),
            ("Acme/Util/Greet.phg", UFCS_PKG_GREET),
            (
                "Acme/Util/Shout.phg",
                "package Acme.Util;\nfunction shout(string s): string {\n    return s + \"!\";\n}\n",
            ),
        ],
    );
    project_agrees_php(&entry, "hi!\n", "ufcs_same_package_other_file");
}

#[test]
fn ufcs_on_a_private_function_from_another_file_is_e_vis_private() {
    let entry = write_plain_project(
        "ufcs_priv",
        &[
            ("main.phg", UFCS_PKG_MAIN),
            ("Acme/Util/Greet.phg", UFCS_PKG_GREET),
            (
                "Acme/Util/Shout.phg",
                "package Acme.Util;\nprivate function shout(string s): string {\n    return s + \"!\";\n}\n",
            ),
        ],
    );
    let unit = loader::load(&entry).expect("the project loads (UFCS visibility is the checker's)");
    let err = cli::check_program(&unit.program, &unit.diag_src)
        .expect_err("a private function is file-scoped for UFCS exactly as for a bare call");
    assert!(err.contains("E-VIS-PRIVATE"), "got:\n{err}");
}

/// The private function and its interpolated UFCS call sit in a NON-ENTRY file, at the same byte
/// offset as the entry's own `.shout()` — which resolves to a DIFFERENT `shout`, `Main`'s. A bare-name
/// lookup would silently pick `Main`'s and print `hi?`; the call span only lands inside the private
/// function's file window because interpolation offsets are rebased (row 5h0).
#[test]
fn ufcs_on_a_private_function_in_its_own_non_entry_file_resolves_inside_interpolation() {
    let main_src = r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Acme.Util;
function shout(string s): string {
    return s + "?";
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string b = "yo";
    Output.printLine("{b.shout()}" + Util.greet("hi"));
}
"#;
    let lib_src = r#"package Acme.Util;
private function shout(string s): string {
    return s + "!";
}
function greet(string s): string {
    return "{s.shout()}";
}
"#;
    let entry = write_aligned_project(
        "ufcs_priv_interp",
        &[("main.phg", main_src), ("Acme/Util/Greet.phg", lib_src)],
        ".shout()",
    );
    project_agrees_php(&entry, "yo?hi!\n", "ufcs_private_same_file_interpolated");
}

/// The cross-package half is deferred (DEC-527, L7): `Main` calling `Acme.Util`'s public `shout` in
/// method position stays a loud error — with no import, and with a member function import, which
/// binds the bare-call form only.
#[test]
fn ufcs_on_a_function_of_another_package_stays_loud() {
    let lib = (
        "Acme/Util/Shout.phg",
        "package Acme.Util;\npublic function shout(string s): string {\n    return s + \"!\";\n}\n",
    );
    for (tag, import) in [
        ("ufcs_xpkg_bare", ""),
        ("ufcs_xpkg_import", "import Acme.Util.shout;\n"),
    ] {
        let main_src = format!(
            "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n{import}\
             #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n    string s = \"hi\";\n    Output.printLine(s.shout());\n}}\n"
        );
        let entry = write_plain_project(tag, &[("main.phg", &main_src), lib]);
        let err = match loader::load(&entry) {
            Err(e) => e,
            Ok(unit) => cli::check_program(&unit.program, &unit.diag_src)
                .expect_err("cross-package UFCS must not resolve silently"),
        };
        assert!(
            err.contains("shout"),
            "{tag}: the error must name the call, got:\n{err}"
        );
    }
}

// ── scout row 5h1: a template tag inside a library package resolves to the library's own tag ──
// The loader never resolved a `TaggedTemplate` tag, while the checker's `funcs`/`classes` are keyed by
// the mangled `Pkg\name` outside `Main` — so `mark"…"` inside `Acme.Text` was `E-UNKNOWN-TAG`, or, with
// a same-named `Main` tag, ran `Main`'s on the native legs while PHP ran the library's.

const TAG_LIB_RENDER_FN: (&str, &str) = (
    "Acme/Text/render.phg",
    "package Acme.Text;\npublic function render(string a): string {\n    return mark\"<{a}>\";\n}\n",
);

fn tag_lib_mark_fn(vis: &str) -> String {
    format!(
        "package Acme.Text;\nimport Core.List;\n{vis} function mark(List<string> lits, List<string> holes): string {{\n    return \"lib:\" + lits[0] + holes[0] + lits[1];\n}}\n"
    )
}

/// A `Main` entry that imports `render`, optionally declares its own `mark` decoy, and prints `tail`.
fn tag_main(decoy: bool, tail: &str) -> String {
    let decoy = if decoy {
        "import Core.List;\nfunction mark(List<string> lits, List<string> holes): string {\n    return \"MAIN:\" + lits[0] + holes[0] + lits[1];\n}\n"
    } else {
        ""
    };
    format!(
        "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Acme.Text.render;\n{decoy}\
         #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n    string m = \"m\";\n    Output.printLine(render(\"x\"){tail});\n}}\n"
    )
}

#[test]
fn a_function_mode_tag_in_a_library_resolves_to_its_own_package() {
    let mark = tag_lib_mark_fn("internal");
    let main = tag_main(false, "");
    let entry = write_plain_project(
        "tag_fn_nodecoy",
        &[
            ("main.phg", &main),
            TAG_LIB_RENDER_FN,
            ("Acme/Text/mark.phg", &mark),
        ],
    );
    project_agrees_php(&entry, "lib:<x>\n", "tag_fn_same_package");
}

/// `Main` declares its own `mark` and uses it too: each package's tag runs in its own package.
#[test]
fn a_function_mode_tag_in_a_library_ignores_a_same_named_main_tag() {
    let mark = tag_lib_mark_fn("internal");
    let main = tag_main(true, " + mark\"-{m}-\"");
    let entry = write_plain_project(
        "tag_fn_decoy",
        &[
            ("main.phg", &main),
            TAG_LIB_RENDER_FN,
            ("Acme/Text/mark.phg", &mark),
        ],
    );
    project_agrees_php(&entry, "lib:<x>MAIN:-m-\n", "tag_fn_main_decoy");
}

#[test]
fn a_protocol_mode_tag_in_a_library_ignores_a_same_named_main_type() {
    let proto = |vis: &str, text: &str| {
        format!(
            "import Core.String;\nimport Core.List;\n{vis}class Mark {{\n    static function raw(string s): string {{ return s; }}\n    \
             static function text(string s): string {{ return \"{text}[{{s}}]\"; }}\n    \
             static function concat(List<string> parts): string {{ return String.join(parts, \"\"); }}\n}}\n"
        )
    };
    let main = format!(
        "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Acme.Text.render;\n{}\
         #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {{\n    string m = \"m\";\n    Output.printLine(render(\"x\") + Mark\"-{{m}}\");\n}}\n",
        proto("", "MAIN")
    );
    let lib_mark = format!("package Acme.Text;\n{}", proto("internal ", "lib"));
    let entry = write_plain_project(
        "tag_proto_decoy",
        &[
            ("main.phg", &main),
            (
                "Acme/Text/render.phg",
                "package Acme.Text;\npublic function render(string a): string {\n    return Mark\"<{a}>\";\n}\n",
            ),
            ("Acme/Text/Mark.phg", &lib_mark),
        ],
    );
    project_agrees_php(&entry, "<lib[x]>-MAIN[m]\n", "tag_proto_main_decoy");
}

/// A `private` tag function is file-scoped exactly like a bare call to it.
#[test]
fn a_private_tag_function_used_from_another_file_is_e_vis_private() {
    let mark = tag_lib_mark_fn("private");
    let main = tag_main(false, "");
    let entry = write_plain_project(
        "tag_fn_private",
        &[
            ("main.phg", &main),
            TAG_LIB_RENDER_FN,
            ("Acme/Text/mark.phg", &mark),
        ],
    );
    let err = match loader::load(&entry) {
        Err(e) => e,
        Ok(unit) => cli::check_program(&unit.program, &unit.diag_src)
            .expect_err("a private tag function must not be reachable from another file"),
    };
    assert!(err.contains("E-VIS-PRIVATE"), "got:\n{err}");
}

/// DEC-197 applied to a tag: a member-imported public function of another package works as a tag,
/// exactly as it does as a bare call.
#[test]
fn a_member_imported_tag_function_of_another_package_resolves() {
    let mark = tag_lib_mark_fn("public");
    let main = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Acme.Text.mark;\n\
                #[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    string x = \"x\";\n    Output.printLine(mark\"<{x}>\");\n}\n";
    let entry = write_plain_project(
        "tag_fn_imported",
        &[("main.phg", main), ("Acme/Text/mark.phg", &mark)],
    );
    project_agrees_php(&entry, "lib:<x>\n", "tag_fn_member_imported");
}

/// The reverse direction: the library declares no `mark`, only `Main` does. The legs agreed before
/// 5h1 and must still agree; a tag here behaves exactly like a bare `mark(…)` call from the library.
/// Load `entry`, then require every leg to refuse the program at check with `code` (the
/// interpreter, the VM and the transpiler run the same checker first).
fn project_refused(entry: &std::path::Path, code: &str, label: &str) {
    let unit = loader::load(entry).unwrap_or_else(|e| panic!("{label}: load: {e}"));
    let tree = cli::treewalk_program(&unit);
    let vm = cli::run_program(&unit);
    let php = cli::transpile_program(&unit.program, &unit.diag_src);
    for (leg, r) in [("interpreter", tree), ("VM", vm), ("transpiler", php)] {
        let e = r.expect_err(&format!("{label}: the {leg} ran a program it must refuse"));
        assert!(
            e.contains(code),
            "{label}: the {leg} refused without `{code}`: {e}"
        );
    }
}

/// LIBRARY-REACHES-MAIN (DEC-671 (a), "nothing in the wind"): a library's template tag that names no
/// function of its package and no import does NOT reach `Main`'s same-named function. It once ran
/// `Main`'s `mark` and printed `MAIN:<x>` on every leg.
#[test]
fn a_library_tag_declared_only_in_main_is_refused() {
    let main = tag_main(true, "");
    let entry = write_plain_project("tag_fn_reverse", &[("main.phg", &main), TAG_LIB_RENDER_FN]);
    project_refused(&entry, "E-UNKNOWN-TAG", "tag_fn_declared_only_in_main");
}

const LIB_MAIN_REACH_MAIN: &str = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Acme.Text;\n\nfunction helper(string s): string {\n    return \"main-helper:\" + s;\n}\n\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    Output.printLine(helper(\"m\"));\n    Output.printLine(Text.plain(\"phorj\"));\n}\n";

/// LIBRARY-REACHES-MAIN: the same for a bare call (`helper(name)` in a library reached `Main`'s
/// `helper`, printing `main-helper:phorj`), and for a bare function value.
#[test]
fn a_library_bare_call_to_a_main_function_is_refused() {
    for (tag, body, refusal) in [
        (
            "lib_main_call",
            "return helper(name);",
            "unknown function `helper`",
        ),
        (
            "lib_main_value",
            "var f = helper;\n    return f(name);",
            "E-UNKNOWN-IDENT",
        ),
    ] {
        let lib = format!(
            "package Acme.Text;\n\npublic function plain(string name): string {{\n    {body}\n}}\n"
        );
        let entry = write_plain_project(
            tag,
            &[
                ("main.phg", LIB_MAIN_REACH_MAIN),
                ("Acme/Text/plain.phg", &lib),
            ],
        );
        project_refused(&entry, refusal, tag);
    }
}

/// LIBRARY-REACHES-MAIN: a library LOCAL named like a `Main` function stays refused as a shadow
/// (`E-SHADOW-FN`): the run backends dispatch a bare call functions-first, so it would run `Main`'s
/// function (measured: `main-helper:phorj`). Lifting it needs the backends' half (queued
/// LIBRARY-LOCAL-MAIN-NAME). The library's own function of a non-`Main` name runs as its own.
#[test]
fn a_library_local_named_like_a_main_function_is_still_a_shadow() {
    let lib = "package Acme.Text;\n\npublic function plain(string name): string {\n    var helper = function(string s) => \"lib-local:\" + s;\n    return helper(name) + \" \" + own(name);\n}\n\nfunction own(string s): string {\n    return \"own:\" + s;\n}\n";
    let entry = write_plain_project(
        "lib_local_like_main",
        &[
            ("main.phg", LIB_MAIN_REACH_MAIN),
            ("Acme/Text/plain.phg", lib),
        ],
    );
    project_refused(&entry, "E-SHADOW-FN", "lib_local_like_main");
    let lib = lib.replace("helper", "local");
    let entry = write_plain_project(
        "lib_local_other_name",
        &[
            ("main.phg", LIB_MAIN_REACH_MAIN),
            ("Acme/Text/plain.phg", &lib),
        ],
    );
    project_agrees_php(
        &entry,
        "main-helper:m\nlib-local:phorj own:phorj\n",
        "lib_local_other_name",
    );
}

/// PROJECT-FN-OVERLOAD-DUP-DEF (DEC-670 (a)): a project overloads a free function as a single file
/// does: in the entry file of a project, and split over two files of a library package. The loader
/// once refused the second member with `E-DUP-DEF`. (`Main`'s sibling files never merge, DEC-525, so
/// a `Main` set lives in one file.)
#[test]
fn a_project_overloads_free_functions_like_a_single_file() {
    let main = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Acme.Text;\n\nfunction count(int n): string {\n    return \"int {n}\";\n}\n\nfunction count(string s): string {\n    return \"string {s}\";\n}\n\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    Output.printLine(count(3));\n    Output.printLine(count(\"x\"));\n    Output.printLine(Text.size(3));\n    Output.printLine(Text.size(\"x\"));\n}\n";
    let entry = write_plain_project(
        "fn_overload_split",
        &[
            ("main.phg", main),
            (
                "Acme/Text/a.phg",
                "package Acme.Text;\n\npublic function size(int n): string {\n    return \"size int {n}\";\n}\n",
            ),
            (
                "Acme/Text/b.phg",
                "package Acme.Text;\n\npublic function size(string s): string {\n    return \"size string {s}\";\n}\n",
            ),
        ],
    );
    project_agrees_php(
        &entry,
        "int 3\nstring x\nsize int 3\nsize string x\n",
        "fn_overload_split",
    );
}

/// KNOWN_ISSUES §default_fills (P0): the checker's span-keyed rewrite maps are keyed by
/// `Span.start`, a byte offset into EACH file, so two files of one project can collide and one
/// file's default-filled call gets spliced over the other's — on the interpreter, the VM AND the
/// PHP leg alike, which is why the byte-identity harness could never see it. Both confirmed shapes
/// are pinned here at one aligned offset: a user-defined defaulted constructor across packages
/// (`Lib.Box`) and the member-imported prelude constructor (`Core.Http.Cookie`). The expected
/// output is stated, not derived from a leg.
#[test]
fn two_project_files_with_the_same_byte_offset_keep_their_own_default_fills() {
    let main_src = r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Core.Http.Cookie;
import Lib.Box;
import App.Two.pair;
import App.Three.trio;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Box x = new Box("AAA");
    Cookie c = new Cookie("AAA", "111");
    Output.printLine("A {x.a}={x.b} {c.name}={c.value} p={c.cookiePath}");
    pair();
    trio();
}
"#;
    let other_src = r#"package App.Two;
import Core.Output;
import Core.Http.Cookie;
import Lib.Box;
function pair(): void {
    Box x = new Box("BBB");
    Cookie c = new Cookie("BBB", "222");
    Output.printLine("B {x.a}={x.b} {c.name}={c.value} p={c.cookiePath}");
}
"#;
    let third_src = r#"package App.Three;
import Core.Output;
import Core.Http.Cookie;
import Lib.Box;
function trio(): void {
    Box x = new Box("CCC");
    Cookie c = new Cookie("CCC", "333");
    Output.printLine("C {x.a}={x.b} {c.name}={c.value} p={c.cookiePath}");
}
"#;
    let entry = write_aligned_project(
        "fills",
        &[
            ("main.phg", main_src),
            ("App/Two/two.phg", other_src),
            ("App/Three/three.phg", third_src),
        ],
        "new Box(",
    );
    let label = "two_project_files_with_the_same_byte_offset_keep_their_own_default_fills";
    let expected = "A AAA=d AAA=111 p=/\nB BBB=d BBB=222 p=/\nC CCC=d CCC=333 p=/\n";
    let unit = loader::load(&entry).unwrap_or_else(|e| panic!("{label}: load: {e}"));
    let tree = cli::treewalk_program(&unit);
    let vm = cli::run_program(&unit);
    assert_eq!(tree, vm, "interp vs VM for {label}");
    let out = tree.unwrap_or_else(|e| panic!("{label}: run: {e}"));
    assert_eq!(
        out, expected,
        "interpreter output for {label} (file B must keep ITS arguments)"
    );
    if let Some(php) = php_or_gate(label) {
        let php_src = cli::transpile_program(&unit.program, &unit.diag_src)
            .unwrap_or_else(|e| panic!("{label}: transpile: {e}"));
        let got = run_php(&php, &php_src, label);
        assert_eq!(got, expected, "PHP ≠ expected for {label}");
    }
}

/// A RUNTIME fault raised inside a rebased sibling file must render the same on the interpreter and
/// the VM, name the sibling's own `line:col`, and never panic — the fault renderer attributes frames
/// through `fn_files` and draws the caret from `line`/`col`, not from a byte offset into the entry.
#[test]
fn a_runtime_fault_in_a_rebased_project_file_renders_identically_on_both_backends() {
    let main_src = r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Lib.Box;
import App.Two.pair;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Box x = new Box("AAA");
    Output.printLine(x.a);
    pair();
}
"#;
    let other_src = r#"package App.Two;
import Core.Output;
import Lib.Box;
function pair(): void {
    Box x = new Box("BBB");
    int z = 0;
    int q = 10 / z;
    Output.printLine("{x.a} {q}");
}
"#;
    let entry = write_aligned_project(
        "fault",
        &[("main.phg", main_src), ("App/Two/two.phg", other_src)],
        "new Box(",
    );
    let unit = loader::load(&entry).expect("the project loads");
    let tree = cli::treewalk_program(&unit);
    let vm = cli::run_program(&unit);
    assert_eq!(
        tree, vm,
        "interp vs VM on a runtime fault in a rebased file"
    );
    let err = tree.expect_err("division by zero in the sibling must fault");
    // The sibling may have received a padding line, so derive its faulting line from the file
    // actually written rather than hard-coding it.
    let sibling = entry
        .parent()
        .unwrap()
        .join("App")
        .join("Two")
        .join("two.phg");
    let written = std::fs::read_to_string(&sibling).unwrap();
    let line = written
        .lines()
        .position(|l| l.contains("10 / z"))
        .expect("the faulting statement is in the sibling")
        + 1;
    assert!(
        err.contains(&format!("two.phg:{line}"))
            && err.contains(&format!("runtime error at {line}:")),
        "the fault must name the sibling's own line ({line}), got:\n{err}"
    );
}

/// Re-basing a non-entry file's offsets must leave its DIAGNOSTICS untouched: `line`/`col` are the
/// user-facing position, and a checker error in the second file must still name that file's own
/// line and column (the same text `phg check` prints), not a rebased offset.
#[test]
fn a_checker_error_in_a_rebased_project_file_still_reports_its_own_line_and_col() {
    let main_src = r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Lib.Box;
import App.Two.pair;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Box x = new Box("AAA");
    Output.printLine(x.a);
    pair();
}
"#;
    let other_src = r#"package App.Two;
import Core.Output;
import Lib.Box;
function pair(): void {
    Box x = new Box("BBB");
    Output.printLine(x.nope);
}
"#;
    let entry = write_aligned_project(
        "diag",
        &[("main.phg", main_src), ("App/Two/two.phg", other_src)],
        "new Box(",
    );
    let unit = loader::load(&entry).expect("the project loads (errors come from the checker)");
    let err = cli::check_program(&unit.program, &unit.diag_src)
        .expect_err("`x.nope` must be a checker error");
    assert!(
        err.contains("7:23"),
        "the error must point at the second file's own line:col (7:23), got:\n{err}"
    );
}

// ── DEC-461 (REGEX-B): the two engines, the replacement grammar, and the linear engine's reject list ──
//
// Panel round 3 C1–C5/C11 (2026-09-02). Every case runs interp ≡ VM ≡ real PHP through `agree_out_php`
// (or `agree_err_php` for faults), so a silent divergence between the `regex` crate and PCRE — the class
// of every finding below — fails loudly here. Patterns and replacement templates are RAW phorj strings
// (`r"…"`): a `{` inside a normal string is interpolation.

fn regex_prog(body: &str) -> String {
    format!(
        "import Core.Output;\nimport Core.Regex;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {{\n{body}\n}}"
    )
}

/// C1 — `Regex.replace`'s replacement grammar is phorj's own, expanded identically on every leg:
/// `$N`/`${N}` numbered, `${name}`/`$name` named, `$$` a literal `$`, and `\1` a LITERAL backslash-one
/// (never a PCRE back-reference). Before: `\1-`, `$$`, `$1a` and `${x}` each rendered differently native
/// vs PHP with every leg exiting 0.
#[test]
fn regex_replace_grammar_is_identical_on_every_leg() {
    for (repl, expected, label) in [
        (r#"r"\1-""#, "\\1--\n", "backslash-one is literal"),
        (r#"r"$$""#, "$-\n", "dollar-dollar is one dollar"),
        (r#"r"$1a""#, "aa-\n", "numbered group then a literal"),
        (r#"r"[${x}]""#, "[a]-\n", "named group in braces"),
        (r#"r"<$x>""#, "<a>-\n", "bare named group"),
        (r#"r"${1}${1}""#, "aa-\n", "numbered group in braces"),
        (
            r#"r"${99999999999999999999}|""#,
            "|-\n",
            "an index past the integer range is an absent group",
        ),
        (
            r#"r"$99999999999999999999|""#,
            "|-\n",
            "a bare index past the integer range is an absent group",
        ),
    ] {
        agree_out_php(
            &regex_prog(&format!(
                "var re = Regex.compile(r\"(?<x>a)\");\n    Output.printLine(Regex.replace(re, \"a-\", {repl}));"
            )),
            expected,
            &format!("C1 replace grammar: {label}"),
        );
    }
}

/// A `$` before a non-ASCII character in an interpolating string stays a literal `$` on every leg. PHP
/// reads any byte from 0x80 up as a variable-name character, so the transpiled literal must escape it;
/// it was left bare and PHP printed nothing for `$é` (an undefined variable).
#[test]
fn a_dollar_before_a_non_ascii_character_is_literal_on_every_leg() {
    agree_out_php(
        "import Core.Output;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n    string x = \"z\";\n    Output.printLine(\"a$é {x} $π-$€ $\u{80}!\");\n}",
        "a$é z $π-$€ $\u{80}!\n",
        "dollar before a non-ASCII character",
    );
}

/// A literal `{` followed by `$` in an interpolating string stays literal on every leg. PHP reads `{$`
/// as the opening of a complex interpolation, so the transpiled literal must escape that `$` whatever
/// follows it; `{$5}` was emitted bare and the PHP file did not parse.
#[test]
fn a_brace_before_a_dollar_is_literal_on_every_leg() {
    agree_out_php(
        "import Core.Output;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n    string x = \"z\";\n    Output.printLine(\"a\\{$5\\} b\\{$ \\} c\\{$\\} d\\{$-{x}\");\n}",
        "a{$5} b{$ } c{$} d{$-z\n",
        "brace before a dollar",
    );
}

/// C3 — `$` means end of SUBJECT on every leg: the PHP helper emits PCRE's `D` modifier, so `a$` no
/// longer matches `"a\n"` under PHP while the Rust engines say false.
#[test]
fn regex_dollar_anchors_at_the_true_end_on_every_leg() {
    agree_out_php(
        &regex_prog(
            "var re = Regex.compile(r\"a$\");\n    bool nl = Regex.matches(re, \"a\\n\");\n    bool plain = Regex.matches(re, \"a\");\n    Output.printLine(\"{nl} {plain}\");",
        ),
        "false true\n",
        "C3 dollar + trailing newline",
    );
}

/// C2/C5 — PCRE-only constructs are REJECTED by the linear engine at compile time (a literal pattern is
/// gated by the checker, `E-REGEX-UNSUPPORTED`), so `a++` can no longer parse as `(a+)+` natively while
/// PCRE reads it as possessive, and `(?=b)`/`(a)\1`/`\G`/`\R`/`\Z`/`a{,3}b` can no longer fault natively
/// while PHP says `true`. A DYNAMIC pattern is rejected by the runtime on both legs (`agree_err_php`).
#[test]
fn linear_engine_rejects_pcre_only_constructs_on_every_leg() {
    for pat in [
        "a++", "a(?=b)", r"(a)\1", r"a\G", r"a\R", r"a\Z", "a{,3}b", "(?>a)b", "a*+",
    ] {
        // Literal: a check-time error on both native legs (the transpile leg never emits it).
        let src = with_pkg(&regex_prog(&format!(
            "var re = Regex.compile(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"ab\\\")}}\");"
        )));
        let err = cmd_treewalk(&src).expect_err(&format!("literal `{pat}` must not check"));
        assert!(err.contains("E-REGEX-UNSUPPORTED"), "`{pat}`: {err}");
        assert_eq!(
            cmd_treewalk(&src).is_err(),
            cmd_run(&src).is_err(),
            "`{pat}` interp vs VM"
        );
        // Dynamic: the same pattern assembled at runtime faults on every leg, PHP included.
        agree_err_php(&regex_prog(&format!(
            "string p = r\"{}\" + r\"{}\";\n    var re = Regex.compile(p);\n    Output.printLine(\"{{Regex.matches(re, \\\"ab\\\")}}\");",
            &pat[..1],
            &pat[1..]
        )));
    }
}

/// REGEX-B — `Regex.compileBacktracking` accepts the PCRE-class syntax the linear engine refuses, and
/// both constructors emit the same `preg_*` on the PHP leg.
#[test]
fn backtracking_engine_matches_pcre_class_syntax_on_every_leg() {
    for (pat, subject, expected, label) in [
        ("(?<=a)b", "ab", "true", "lookbehind"),
        ("a(?=b)", "ab", "true", "lookahead"),
        (r"(a)\1", "aa", "true", "backreference"),
        ("a++", "aaa", "true", "possessive"),
        ("(?>a+)b", "aab", "true", "atomic group"),
        ("(?<=a)b", "cb", "false", "lookbehind (no match)"),
    ] {
        agree_out_php(
            &regex_prog(&format!(
                "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"{subject}\\\")}}\");"
            )),
            &format!("{expected}\n"),
            &format!("REGEX-B {label}"),
        );
    }
    // The query natives read the engine off the value: `find`/`replace` on a backtracking pattern.
    agree_out_php(
        &regex_prog(
            "var re = Regex.compileBacktracking(r\"(?<=x)(?<n>\\d+)\");\n    string found = Regex.find(re, \"x12 y3\") ?? \"none\";\n    string swapped = Regex.replace(re, \"x12 y3\", r\"<${n}>\");\n    Output.printLine(\"{found} {swapped}\");",
        ),
        "12 x<12> y3\n",
        "REGEX-B find + replace",
    );
}

/// REGEX-B — the step budget: a catastrophic pattern on the backtracking engine raises a typed fault
/// on every leg (PHP's `preg_*` reports `PREG_BACKTRACK_LIMIT_ERROR` and the helper throws) instead of
/// hanging. The look-ahead INSIDE the repeated group forces the backtracking VM. (Until fancy-regex
/// 0.19 this used `^(?=a)(a|a)+$`, which the newer crate resolves without backtracking — see the next
/// test. `^(a+)+\1$` was resolved that way from 0.19 to 0.20, with a wrong group 1; since 0.22 it
/// backtracks and faults like PHP.)
#[test]
fn backtracking_engine_step_budget_faults_instead_of_hanging() {
    for pat in [r"^((?=a)a|a)+$", r"^(a+)+\1$"] {
        let src = regex_prog(&format!(
            "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab\\\")}}\");"
        ));
        let err = cmd_treewalk(&with_pkg(&src)).expect_err("must fault, not hang");
        assert!(err.contains("step budget"), "{pat}: {err}");
        agree_err_php(&src);
    }
}

/// Disclosed PHP-leg limitation, widened by the fancy-regex 0.11 → 0.19.2 upgrade (DEC-521): the newer
/// crate answers some PCRE-class catastrophic patterns WITHOUT backtracking, so the native legs print
/// the correct `false` while PCRE still exhausts its limit and the PHP helper faults loudly. Before the
/// upgrade all three legs faulted. Not an `agree_err_php` case: the native legs succeed.
#[test]
fn pcre_class_patterns_the_crate_resolves_without_backtracking_are_a_loud_php_leg_limitation() {
    for pat in [r"^(?=a)(a|a)+$", r"^(?:(?=a)(a|a))+$"] {
        let src = regex_prog(&format!(
            "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab\\\")}}\");"
        ));
        let out = cmd_treewalk(&with_pkg(&src)).expect("resolved natively");
        assert_eq!(out, "false\n", "{pat}");
        assert_eq!(cmd_run(&with_pkg(&src)).expect("vm"), out, "{pat} VM");
        php_leg_fails_with(&src, "step budget", &format!("{pat} PCRE limit"));
    }
}

/// The gate's OTHER code: a literal pattern that does not parse is `E-REGEX-INVALID` at check time on
/// BOTH constructors — and never `E-REGEX-UNSUPPORTED`, which is reserved for the linear engine's
/// reject list. (The `unsupported` branch of the gate was the only one exercised before this case.)
#[test]
fn an_unparseable_literal_pattern_is_e_regex_invalid_on_both_constructors() {
    for ctor in ["compile", "compileBacktracking"] {
        let src = with_pkg(&regex_prog(&format!(
            "var re = Regex.{ctor}(r\"(\");\n    Output.printLine(\"{{Regex.matches(re, \\\"a\\\")}}\");"
        )));
        let err = cmd_treewalk(&src).expect_err("an unbalanced pattern must not check");
        assert!(err.contains("E-REGEX-INVALID"), "{ctor}: {err}");
        assert!(!err.contains("E-REGEX-UNSUPPORTED"), "{ctor}: {err}");
        assert_eq!(cmd_treewalk(&src).is_err(), cmd_run(&src).is_err());
    }
}

/// Run `src` through real PHP EXPECTING a fatal whose text contains `needle` — for the cases where
/// the native legs SUCCEED and the PHP leg is a disclosed, loud limitation (so `agree_err_php`, which
/// requires a native fault, cannot express them). Skips without PHP like the other oracle helpers.
fn php_leg_fails_with(src: &str, needle: &str, label: &str) {
    let src = with_pkg(src);
    let Some(php) = php_bin_cached() else {
        return;
    };
    let php_src = cli::cmd_transpile(&src).expect("transpile ok");
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("phorj_phpleg_{}_{n}.php", std::process::id()));
    std::fs::write(&path, &php_src).expect("write temp php");
    let out = Command::new(php)
        .args(php_n_args(php))
        .arg(&path)
        .output()
        .expect("spawn php");
    let _ = std::fs::remove_file(&path);
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !out.status.success(),
        "{label}: PHP must fail, got exit 0:\n{all}"
    );
    assert!(
        all.contains(needle),
        "{label}: PHP failure must name `{needle}`:\n{all}"
    );
}

/// DEC-589 (a), defect REGEX-DUP-GROUP-NAME: a group name used twice is refused on every leg. The
/// native engines accepted it and PHP died (`invalid regex`: PCRE refuses a duplicate name unless
/// `(?J)` is set). A literal pattern is a check error; a pattern built at run time faults on every leg.
#[test]
fn a_duplicate_group_name_is_refused_on_every_leg() {
    for pat in [
        r"(?<a>x)|(?<a>y)",
        r"(?P<a>x)(?<a>y)",
        r"(?<a>x)(?P<a>y)",
        r"(?<ab>x)(?<c>y)(?<ab>z)",
    ] {
        let src = with_pkg(&regex_prog(&format!(
            "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"y\\\")}}\");"
        )));
        let err = cmd_treewalk(&src).expect_err(&format!("literal `{pat}` must not check"));
        assert!(err.contains("E-REGEX-UNSUPPORTED"), "`{pat}`: {err}");
        assert!(err.contains("twice"), "`{pat}` names the duplicate: {err}");
        let (a, b) = pat.split_at(pat.len() / 2);
        let dynamic = regex_prog(&format!(
            "string p = r\"{a}\" + r\"{b}\";\n    var re = Regex.compileBacktracking(p);\n    Output.printLine(\"{{Regex.matches(re, \\\"y\\\")}}\");"
        ));
        agree_err_php(&dynamic);
        // The PHP leg refuses it through the ported scan, not through PCRE's own compile error.
        php_leg_fails_with(&dynamic, "used twice", &format!("dynamic `{pat}`"));
    }
    // A name outside PCRE's grammar (a leading digit, a `-` or `.`, over 128 bytes): the native
    // engines accept it, PCRE refuses it.
    let long = format!("(?<{}>x)y", "a".repeat(129));
    let edge = format!("(?<{}>y)", "a".repeat(128));
    for pat in [
        r"(?<1>x)y",
        r"(?P<0a>x)y",
        r"(?<a-b>x)y",
        r"(?<a.b>x)y",
        long.as_str(),
    ] {
        let src = with_pkg(&regex_prog(&format!(
            "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"xy\\\")}}\");"
        )));
        let err = cmd_treewalk(&src).expect_err(&format!("literal `{pat}` must not check"));
        assert!(err.contains("group name PCRE refuses"), "`{pat}`: {err}");
        let (a, b) = pat.split_at(pat.len() / 2);
        let dynamic = regex_prog(&format!(
            "string p = r\"{a}\" + r\"{b}\";\n    var re = Regex.compileBacktracking(p);\n    Output.printLine(\"{{Regex.matches(re, \\\"xy\\\")}}\");"
        ));
        agree_err_php(&dynamic);
        php_leg_fails_with(
            &dynamic,
            "group name PCRE refuses",
            &format!("dynamic `{pat}`"),
        );
    }
    // Distinct names, and look-behinds (`(?<=`, `(?<!`), are not named groups and stay accepted.
    for (pat, expected) in [
        (r"(?<é_1>x)|(?<b>y)", "true"),
        (r"(?<a>x)|(?<b>y)", "true"),
        (r"(?<=a)(?<=a)y", "false"),
        (r"(?<!a)(?<!a)y", "true"),
        (edge.as_str(), "true"),
    ] {
        agree_out_php(
            &regex_prog(&format!(
                "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"y\\\")}}\");"
            )),
            &format!("{expected}\n"),
            &format!("distinct names `{pat}`"),
        );
    }
}

/// Round-4 correctness R1–R3/R6–R7, safety F1–F2: syntax that the `regex` crate (and, by delegation,
/// `fancy-regex`) reads DIFFERENTLY from PCRE — or that only one side accepts — is rejected on BOTH
/// constructors, at check time for a literal and at run time on every leg for a dynamic pattern. Before
/// this, `[a-z&&[^aeiou]]`, `[[ab]]`, `\v` and `[[:alpha:]]` matched differently under PHP with every leg
/// exiting 0, and `\Q…\E` / `(?|…)` faulted natively while PHP ran them.
#[test]
fn pcre_divergent_syntax_is_rejected_on_both_engines_on_every_leg() {
    let constructs = [
        r"[[ab]]",
        r"[a-z&&[^aeiou]]",
        r"[a-z--[aeiou]]",
        r"[a-z~~[b]]",
        r"[[:alpha:]]",
        r"a\v",
        r"a\V",
        // A hex digit to `fancy-regex`, horizontal whitespace under PCRE (audit F7, 2026-10-06).
        r"a\h",
        r"a\H",
        r"[\h]x",
        r"(?-u)\w",
        r"(?u)a",
        r"\<a",
        r"a\>",
        r"\b{start}a",
        r"\Qa.b\E",
        r"(?#note)a",
        r"(?|a)",
        r"(?'n'a)",
        r"(?P<n>a)(?P=n)",
        r"(?<n>a)(?&n)",
        r"a\X",
        r"a\N",
        r"a\0",
        r"a\e",
        r"a\cA",
        r"(?C)a",
        // Accepted by fancy-regex since 0.15 / 0.18 (the 2026-09-13 upgrade surfaced them); PCRE refuses.
        r"a\Ob",
        r"(?~abc)",
        // A code point to the native engines, refused by PCRE.
        r"a\u0041",
        r"a\u{41}",
        r"a\U00000041",
        r"[\u0041]a",
        // A quantifier from PCRE2 10.43, literal text before — CI's ubuntu-24.04 ships 10.42 (DEC-522).
        r"x{,2}y",
        r"x{ 2}y",
        r"x{2 }y",
        r"x{1 , 2}y",
        // Any number of times to `fancy-regex`, literal text under PCRE.
        r"x{,}y",
        // Back-references under PCRE; `fancy-regex` calls the group for the first and refuses the second.
        r"(a|b)\g1",
        r"(a|b)\g{1}",
        // Group calls: `fancy-regex` keeps what the call matched as the group's text, PCRE restores it.
        r"(a|b)\g<1>",
        r"^(?<n>a)?(?(n)b|c)$",
        r"^(a)?(?(R)b|c)$",
        r"^(?(DEFINE)(?<n>a))b$",
        r"^(a)?(?(VERSION>=10.0)b|c)$",
        r"^(?(a)b|c)$",
        r"^(?()b|c)$",
        r"^(a)?(?(1)b|c|d)$",
        r"^(a)?(?(<1>)b|c)$",
        r"^(a)?(?('-1')b|c)$",
        r"^(a)\k<1>b$",
        r"^(a)?(?(1)b|c|d)$",
        r"^(a)?(?(1)(x|y)|[|]|d)$",
        r"^(a)\k'-1'b$",
        r"(a|b)\g'1'",
        r"[a\g]",
    ];
    for ctor in ["compile", "compileBacktracking"] {
        for pat in constructs {
            let src = with_pkg(&regex_prog(&format!(
                "var re = Regex.{ctor}(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"ab\\\")}}\");"
            )));
            let err =
                cmd_treewalk(&src).expect_err(&format!("{ctor}: literal `{pat}` must not check"));
            assert!(err.contains("E-REGEX-UNSUPPORTED"), "{ctor} `{pat}`: {err}");
            let (a, b) = pat.split_at(pat.len() / 2);
            agree_err_php(&regex_prog(&format!(
                "string p = r\"{a}\" + r\"{b}\";\n    var re = Regex.{ctor}(p);\n    Output.printLine(\"{{Regex.matches(re, \\\"ab\\\")}}\");"
            )));
        }
    }
    // Positive controls — portable syntax must keep working on both engines and all three legs.
    for (pat, subject, expected) in [
        (r"[a-z]+", "abc", "true"),
        (r"[^\]]", "a", "true"),
        (r"\p{L}+", "é", "true"),
        (r"[\[\]]", "]", "true"),
        (r"x{2,3}", "xx", "true"),
        (r"(?i)a", "A", "true"),
        (r"(?P<n>a)b", "ab", "true"),
        (r"\bword\b", "a word", "true"),
        (r"[a-]", "-", "true"),
        (r"a{2}", "a", "false"),
        (r"x{2,}", "xxx", "true"),
        // An ESCAPED backslash before `h` is a literal `\` then `h`, not the `\h` escape (audit F7): it
        // stays accepted, and needs the backslash `ah` lacks.
        (r"a\\h", "ah", "false"),
    ] {
        for ctor in ["compile", "compileBacktracking"] {
            agree_out_php(
                &regex_prog(&format!(
                    "var re = Regex.{ctor}(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"{subject}\\\")}}\");"
                )),
                &format!("{expected}\n"),
                &format!("portable control {ctor} `{pat}`"),
            );
        }
    }
    // PCRE refuses a third branch by itself; the generated PHP says why, as the other legs do.
    if let Some(php) = php_or_gate("three branches") {
        let src = with_pkg(&regex_prog(
            r#"string p = r"(a)?(?(1)b" + r"|c|d)";
    var re = Regex.compileBacktracking(p);"#,
        ));
        let file = std::env::temp_dir().join(format!("phorj-branches-{}.php", std::process::id()));
        std::fs::write(&file, cli::cmd_transpile(&src).expect("transpile ok")).unwrap();
        let out = Command::new(php).arg(&file).output().unwrap();
        let _ = std::fs::remove_file(&file);
        let said = [out.stdout, out.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        assert!(said.contains("more than two branches"), "{said}");
    }
    // In a class a `\k` is the letter to both, though not to the linear engine.
    agree_out_php(
        &regex_prog(
            r#"var re = Regex.compileBacktracking(r"(a)\1[\k<1>]");
    Output.printLine("{Regex.matches(re, "aak")} {Regex.matches(re, "aag")}");"#,
        ),
        "true false\n",
        "a `\\k` in a class",
    );
    // Other braces with no digit are literal text under every PCRE2 and on the backtracking engine, so
    // they stay accepted there. Anchored: an unanchored `x{,}y` once matched the lone `y` and hid that
    // the engine read a quantifier.
    for pat in [r"x{ }y", r"x{ , }y"] {
        agree_out_php(
            &regex_prog(&format!(
                "string s = r\"{pat}\";\n    var re = Regex.compileBacktracking(r\"^{pat}$\");\n    Output.printLine(\"{{Regex.matches(re, s)}}\");"
            )),
            "true\n",
            &format!("literal braces `{pat}`"),
        );
    }
}

/// The fancy-regex 0.11 → 0.19.2 upgrade (2026-09-13) changed or added backtracking-engine behaviour:
/// case-insensitive back-references (0.15; strict Unicode fold since 0.19), `(*FAIL)` (0.18; its `\g<n>`
/// calls are refused, DEC-866), Oniguruma quantifier parsing that makes `++`/`?+`/`{n,m}+` possessive
/// (0.19). Each pin was checked against PHP 8.5 `preg_*` before it was written; a pin that stops
/// agreeing is a regression on one leg, never a baseline to update. `{,n}` was pinned here too, until
/// CI's PCRE2 10.42 read it as literal text: its PHP meaning depends on the host's PCRE2 build, so it
/// is now refused on every leg (DEC-522, `pcre_divergent_syntax_is_rejected_on_both_engines_on_every_leg`).
#[test]
fn backtracking_behaviours_changed_by_the_fancy_regex_upgrade_agree_with_php() {
    for (pat, subject, expected) in [
        (r"(?i)(a)\1", "aA", "true"),
        (r"(?i)(é)\1", "éÉ", "true"),
        (r"a(*FAIL)|b", "a", "false"),
        (r"a(*FAIL)|b", "ab", "true"),
        (r"a++a", "aaa", "false"),
        (r"a?+a", "a", "false"),
        (r"a{1,2}+a", "aa", "false"),
        (r"(?>a+)a", "aaa", "false"),
        (r"(?<=a|bc)x", "bcx", "true"),
    ] {
        agree_out_php(
            &regex_prog(&format!(
                "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"{subject}\\\")}}\");"
            )),
            &format!("{expected}\n"),
            &format!("fancy-regex 0.19 pin `{pat}` on `{subject}`"),
        );
    }
}

/// The fancy-regex 0.19.2 → 0.20.2 upgrade (2026-11-19) fixed behaviours where the native legs
/// disagreed with PHP or crashed (each listed in fancy-regex's 0.20.1 changelog, each checked on the
/// 0.19.2 release binary first): an inline flag leaked out of its group (`flags`: native `true`, PHP
/// `false`); a positive lookahead was backtracked into (`look`: same split); a back-reference inside
/// the group it names PANICKED both native legs (`selfref`: `slice index starts at 2 but ends at 1`,
/// exit 101, a no-crash breach). The other rows already agreed and pin the remaining 0.20.1 fixes.
#[test]
fn backtracking_behaviours_changed_by_fancy_regex_0_20_agree_with_php() {
    for (pat, subject, expected) in [
        (r"^(a(?i)b)c$", "aBC", "false"),
        (r"^(?=x|(x))\1x$", "xx", "false"),
        (r"^(?:(\1|a)b){2}$", "abab", "true"),
        (r"^(a)?b(?(1)c)$", "b", "true"),
        (r"^(?:a|(?=b)){2,}b$", "ab", "true"),
        (r"(?<=ab|c)d", "abd", "true"),
    ] {
        agree_out_php(
            &regex_prog(&format!(
                "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"{subject}\\\")}}\");"
            )),
            &format!("{expected}\n"),
            &format!("fancy-regex 0.20 pin `{pat}` on `{subject}`"),
        );
    }
}

/// The fancy-regex 0.20.2 → 0.22.0 upgrade (2026-12-22) fixed behaviours where the native legs disagreed
/// with PHP: a repeated group kept the text of all its iterations instead of the last one, for its
/// captures and for a back-reference to it; a case-insensitive back-reference refused a case pair of
/// another UTF-8 length (KELVIN SIGN, capital sharp s). Each row printed `false` natively on 0.20.2.
#[test]
fn backtracking_behaviours_changed_by_fancy_regex_0_22_agree_with_php() {
    for (pat, subject, expected) in [
        (r"^(?:(\d+)+,)\1$", "12,2", "true"),
        (r"^(a+)+\1$", "aaa", "true"),
        (r"^((?(1)a|b)+)+$", "baa", "true"),
        (r"^(?i)(.)\1$", "K\u{212a}", "true"),
        (r"^(?i)(.)\1$", "\u{df}\u{1e9e}", "true"),
    ] {
        agree_out_php(
            &regex_prog(&format!(
                "var re = Regex.compileBacktracking(r\"{pat}\");\n    Output.printLine(\"{{Regex.matches(re, \\\"{subject}\\\")}}\");"
            )),
            &format!("{expected}\n"),
            &format!("fancy-regex 0.22 pin `{pat}` on `{subject}`"),
        );
    }
}

/// Round-4 correctness R4 / safety F3 — the disclosed PHP-leg limitation: a catastrophic pattern that
/// stays inside the REGULAR subset runs in linear time on both native constructors (fancy-regex
/// delegates it; no budget is involved) but PCRE backtracks and trips its limit. The PHP helper names
/// the cause loudly instead of returning a silent `false` (which was byte-identical only for a
/// NON-matching subject). Not an `agree_err_php` case: the native legs succeed.
#[test]
fn catastrophic_regular_pattern_is_a_loud_php_leg_limitation() {
    for ctor in ["compile", "compileBacktracking"] {
        let src = regex_prog(&format!(
            "var re = Regex.{ctor}(r\"^(a+)+$\");\n    Output.printLine(\"{{Regex.matches(re, \\\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab\\\")}}\");"
        ));
        let out = cmd_treewalk(&with_pkg(&src)).expect("linear natively");
        assert_eq!(out, "false\n", "{ctor}");
        assert_eq!(cmd_run(&with_pkg(&src)).expect("vm"), out, "{ctor} VM");
        php_leg_fails_with(
            &src,
            "PCRE backtrack limit",
            &format!("{ctor} catastrophic regular"),
        );
    }
}

/// Round-4 correctness R5 — constructing the injected carrier directly (`new Regex(p, e)`) bypasses
/// `compile`'s gates; the value is validated at first USE on every leg instead (the PHP helpers check
/// the engine name and run the same reject scans, memoized), so both legs fault.
#[test]
fn a_directly_constructed_regex_value_is_validated_at_first_use_on_every_leg() {
    agree_err_php(&regex_prog(
        "var re = new Regex(\"(?=a)b\", \"linear\");\n    Output.printLine(\"{Regex.matches(re, \\\"ab\\\")}\");",
    ));
    agree_err_php(&regex_prog(
        "var re = new Regex(\"a\", \"bogus\");\n    Output.printLine(\"{Regex.matches(re, \\\"a\\\")}\");",
    ));
}

/// DEC-487 — the targeted oracle case for `Time.sleep`, replacing the corpus coverage that
/// `examples/guide/sleep.phg` loses by being impure-quarantined like every other `Core.Time`
/// example.
///
/// The property under test is the one that can silently rot: **a frozen clock makes `sleep` a
/// no-op on the PHP leg too.** If `__phorj_sleep` ever stops reading `__phorj_now_frozen()`, this
/// program keeps producing identical stdout on all three legs — byte-identity would still hold —
/// while the PHP leg quietly starts sleeping for a real hour. Only the elapsed-time assertion
/// catches that, which is why it is here and not left to the differential's output comparison.
#[test]
fn sleep_is_byte_identical_and_free_under_a_frozen_clock_on_every_leg() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Time;\n\
               import Core.Time.Duration;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
                   Time.freeze(1700000000000);\n\
                   Time.sleep(Duration.hours(1));\n\
                   Time.sleep(Duration.milliseconds(0));\n\
                   Time.sleep(Duration.seconds(5).negate());\n\
                   Output.printLine(\"awake\");\n\
               }";
    let t0 = std::time::Instant::now();
    let interp = cmd_treewalk(src).expect("interp ok");
    let vm = cmd_run(src).expect("vm ok");
    assert_eq!(interp, vm, "interp vs VM");
    assert_eq!(interp, "awake\n");
    // 60s, not 5s: this must separate "no-op" from "slept the requested HOUR", and nothing in
    // between. A tight bound measures the box instead of the code — it passed alone in 0.67s and
    // failed at 9.7s inside the full parallel run, which is scheduler noise, not a regression.
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(60),
        "a frozen clock must make sleep free on the native legs, took {:?}",
        t0.elapsed()
    );

    if let Some(php) = php_or_gate("sleep_frozen_noop") {
        let php_src = cli::cmd_transpile(src).expect("transpile ok");
        assert!(
            php_src.contains("__phorj_now_frozen()"),
            "the emitted __phorj_sleep must consult the frozen clock, or a frozen program sleeps \
             for real on this leg only:\n{php_src}"
        );
        let t1 = std::time::Instant::now();
        let out = run_php(&php, &php_src, "sleep_frozen_noop");
        assert_eq!(out, interp, "php vs interp\n{php_src}");
        assert!(
            t1.elapsed() < std::time::Duration::from_secs(60),
            "the PHP leg slept for real under a frozen clock, took {:?}",
            t1.elapsed()
        );
    }
}

/// DEC-204 / DEC-497 — `Runtime.onShutdown` handlers run after `main`, in registration order, on
/// BOTH native backends and on the PHP leg.
///
/// The VM half is the one that needed the care: a handler runs with an EMPTY frame stack, so it must
/// use the root-frame contract (`run_to_completion` + `exit_value`) rather than the re-entrant
/// `call_closure_value`, whose trailing `self.pop()` is only correct with a caller beneath it. The
/// first version used the re-entrant path and panicked with `vm stack underflow (compiler bug)` —
/// straight through the no-crash contract — which is what this test pins.
#[test]
fn shutdown_handlers_run_after_main_in_registration_order_on_every_leg() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Runtime;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
                   Runtime.onShutdown(function() => Output.printLine(\"first\"));\n\
                   Runtime.onShutdown(function() => Output.printLine(\"second\"));\n\
                   Output.printLine(\"body\");\n\
               }";
    let want = "body\nfirst\nsecond\n";
    assert_eq!(cmd_treewalk(src).expect("interp ok"), want, "interpreter");
    assert_eq!(cmd_run(src).expect("vm ok"), want, "vm");
    if let Some(php) = php_or_gate("shutdown_order") {
        let php_src = cli::cmd_transpile(src).expect("transpile ok");
        assert_eq!(
            run_php(&php, &php_src, "shutdown_order"),
            want,
            "php\n{php_src}"
        );
    }
}

/// DEC-530 (row 5f0) — a program that prints and then faults keeps its earlier stdout, on BOTH native
/// backends and on the PHP leg. Before the fix the backends handed their buffer back only on success,
/// so `phg run` printed nothing where PHP printed `before`; no gate compared stdout on a fault path.
#[test]
fn a_faulting_program_keeps_its_earlier_stdout_on_every_leg() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
                   Output.printLine(\"before\");\n\
                   var z = 0;\n\
                   Output.printLine(\"{10 / z}\");\n\
               }";
    let tw = cmd_treewalk_exit(src).expect_err("interpreter faults");
    let vm = cmd_run_exit(src).expect_err("vm faults");
    assert_eq!(tw.stdout, "before\n", "interpreter");
    assert_eq!(vm.stdout, "before\n", "vm");
    assert!(vm.message.contains("division by zero"), "{}", vm.message);
    if let Some(php) = php_or_gate("fault_keeps_stdout") {
        let php_src = cli::cmd_transpile(src).expect("transpile ok");
        let (stdout, ok, stderr) = run_php_fault(&php, &php_src);
        assert!(!ok, "php must fault too\n{stderr}");
        assert_eq!(stdout, "before\n", "php\n{php_src}");
    }
}

/// DEC-530 with a shutdown handler: the handlers run after a faulting `main` too (cleanup is not
/// skipped by the fault that triggered it), and their output is part of what the fault hands back —
/// the same bytes on both native backends.
#[test]
fn a_faulting_program_keeps_its_shutdown_handler_output() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Runtime;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
                   Runtime.onShutdown(function() => Output.printLine(\"cleanup\"));\n\
                   Output.printLine(\"body\");\n\
                   var xs = [1];\n\
                   Output.printLine(\"{xs[5]}\");\n\
               }";
    let want = "body\ncleanup\n";
    assert_eq!(
        cmd_treewalk_exit(src).expect_err("interp faults").stdout,
        want,
        "interpreter"
    );
    assert_eq!(cmd_run_exit(src).expect_err("vm faults").stdout, want, "vm");
}

/// A `Runtime.exit` inside a NESTED call ends the program there; a shutdown handler must not resume
/// it. On the VM the ended program's frames were still stacked under the handler's "root" frame, so
/// the handler's return resumed `main` after the exit point — `body cleanup 1 after`, exit 3, where
/// the interpreter printed `body cleanup` [measured 2026-09-24 on the shipped binary]. Found while
/// building DEC-530, whose fault-path test hit the same stale frames.
#[test]
fn a_shutdown_handler_does_not_resume_a_program_that_exited_in_a_nested_call() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Runtime;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               function stop(): int {\n\
                   Runtime.exit(3);\n\
                   return 1;\n\
               }\n\
               #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
                   Runtime.onShutdown(function() => Output.printLine(\"cleanup\"));\n\
                   Output.printLine(\"body\");\n\
                   Output.printLine(\"{stop()}\");\n\
                   Output.printLine(\"after\");\n\
               }";
    let want = ("body\ncleanup\n".to_string(), 3);
    assert_eq!(
        cmd_treewalk_exit(src).expect("interp ok"),
        want,
        "interpreter"
    );
    assert_eq!(cmd_run_exit(src).expect("vm ok"), want, "vm");
}

/// A handler runs on `Runtime.exit` too — the exit sentinel is a termination, and cleanup that only
/// fires on the fall-off-the-end path would miss every program that exits with a status.
#[test]
fn shutdown_handlers_run_on_runtime_exit() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Runtime;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               #[Entry(kind: EntryKind.Cli)] function main(): int {\n\
                   Runtime.onShutdown(function() => Output.printLine(\"cleaned\"));\n\
                   Output.printLine(\"before\");\n\
                   Runtime.exit(3);\n\
                   return 0;\n\
               }";
    let interp = cmd_treewalk_exit(src).expect("interp ok");
    let vm = cmd_run_exit(src).expect("vm ok");
    assert_eq!(interp, vm, "interp vs VM (stdout, exit)");
    assert_eq!(
        interp,
        ("before\ncleaned\n".to_string(), 3),
        "the handler must run AND the exit status must survive it"
    );
}

/// `main`'s exit status must survive the handlers. Each handler completes as a root frame on the VM,
/// which overwrites `exit_value` with its own result — so reading the exit code after the drain
/// would silently hand back the last handler's value as the process status.
#[test]
fn a_handler_cannot_overwrite_mains_exit_status() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Runtime;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               #[Entry(kind: EntryKind.Cli)] function main(): int {\n\
                   Runtime.onShutdown(function() => Output.printLine(\"bye\"));\n\
                   return 7;\n\
               }";
    assert_eq!(cmd_run_exit(src).expect("vm ok"), ("bye\n".to_string(), 7));
    assert_eq!(
        cmd_treewalk_exit(src).expect("interp ok"),
        ("bye\n".to_string(), 7)
    );
}

/// `Runtime.isShuttingDown()` is the cooperating half of DEC-497: without it a watch loop wakes early
/// from `Time.sleep` and then loops forever, so the handlers could never fire for the case the
/// feature exists for. In an unsignalled run it is `false` on every leg — which is also why the PHP
/// leg's constant `false` is correct rather than a stub.
#[test]
fn is_shutting_down_is_false_in_an_unsignalled_run_on_every_leg() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Runtime;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
                   mutable int n = 0;\n\
                   while (!Runtime.isShuttingDown() && n < 3) { n = n + 1; }\n\
                   Output.printLine(\"ticks={n}\");\n\
               }";
    let want = "ticks=3\n";
    assert_eq!(cmd_treewalk(src).expect("interp ok"), want);
    assert_eq!(cmd_run(src).expect("vm ok"), want);
    if let Some(php) = php_or_gate("is_shutting_down") {
        let php_src = cli::cmd_transpile(src).expect("transpile ok");
        assert_eq!(run_php(&php, &php_src, "is_shutting_down"), want);
    }
}

/// A lambda whose body is a void native emits PHP's `echo`, which is a STATEMENT — so the arrow form
/// `fn() => echo "x"` does not parse. The transpiler must fall back to the block-closure form. Found
/// by `examples/guide/on-shutdown.phg`: it ran on both native legs while the PHP leg failed to parse.
#[test]
fn a_lambda_whose_body_is_a_statement_emits_the_block_closure_form() {
    let src = "package Main;\n\
               import Core.Output;\n\
               import Core.Runtime;\n\
               import Core.Runtime.Entry;\n\
               import Core.Runtime.EntryKind;\n\
               \n\
               #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
                   Runtime.onShutdown(function() => Output.printLine(\"x\"));\n\
               }";
    let php_src = cli::cmd_transpile(src).expect("transpile ok");
    assert!(
        !php_src.contains("fn() => echo"),
        "`fn() => echo …` is a PHP parse error:\n{php_src}"
    );
    assert!(
        php_src.contains("function() { echo"),
        "expected the block-closure fallback:\n{php_src}"
    );
    // The arrow form must survive for ordinary value-returning bodies — the fallback is narrow.
    let arrow = "package Main;\n\
                 import Core.Output;\n\
                 import Core.List;\n\
                 import Core.Runtime.Entry;\n\
                 import Core.Runtime.EntryKind;\n\
                 \n\
                 #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
                     List<int> ys = List.map([1, 2], function(int x) => x + 1);\n\
                     Output.printLine(\"{ys.length()}\");\n\
                 }";
    let arrow_php = cli::cmd_transpile(arrow).expect("transpile ok");
    assert!(
        arrow_php.contains("fn($x) =>"),
        "value-bodied lambdas must still use the arrow form:\n{arrow_php}"
    );
}

/// Invariant 7 (CTy-operand trap), found while building scout row 5g: an IDENTITY cast (`T as T`)
/// reaches the backend unchanged, and the VM's `ctype` had no `Cast` arm, so `(x as float) / 2.0`
/// with `x` already a `float` was `compile error: cannot infer numeric type of Cast` — while
/// `phg check` passed it with only a `W-REDUNDANT-CAST` lint and the tree-walker printed `2.5`. A
/// converting cast (`int as float`) is rewritten to a native call before the backend, so it never
/// showed. DEC-523's lift of PHP `/` emits exactly this shape when an operand is already a float.
#[test]
fn identity_cast_is_an_arithmetic_operand() {
    agree_out_php(
        "import Core.Output;
function f(float x, int n) -> float {
    float a = (x as float) / 2.0;
    float b = (x as float) + 1.0 - (x as float);
    int c = (n as int) * 3 + 1;
    return a + b + (c as float);
}
#[Entry(kind: EntryKind.Cli)] function main() -> void {
    Output.printLine(\"{f(5.0, 2)}\");
}",
        "10.5\n",
        "identity_cast_operand",
    );
}

/// DEC-531 (scout row 5k): a reserved word names a MEMBER — a method, a field, a promoted parameter,
/// the name after `.`/`?.`/`::`, a `with` field and a named argument — and all three legs agree. PHP 8
/// accepts the same names (`C::match`, `->type`), so the transpiled members keep them.
#[test]
fn keyword_named_members_are_byte_identical() {
    agree_out_php(
        "import Core.Output;
class Rule {
    public int class = 7;
    constructor(public string type, public mutable int match) {}
    public static function match(int x): int { return x * 2; }
    public function open(): string { return \"{this.type}:{this.match}\"; }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    var r = new Rule(match: 3, type: \"lease\");
    var s = r with { type = \"sale\" };
    r.match = r.match + Rule.match(5);
    Rule? n = r;
    Output.printLine(r.open());
    Output.printLine(s.open());
    Output.printLine(\"{r.class} {n?.type ?? \"-\"}\");
}",
        "lease:13\nsale:3\n7 lease\n",
        "keyword_named_members",
    );
}

/// DEC-532 (scout row 5l): a throw-expression in each of its four positions — `??`, both `if`-expression
/// arms, a `match` arm (first and last), a lambda body — thrown and not thrown, agrees on every leg.
#[test]
fn throw_expressions_in_all_four_positions_are_byte_identical() {
    agree_out_php(
        "import Core.Output;
class BadError implements Error { constructor(public string message) {} }
function key(string? s): string throws BadError {
    return s ?? throw new BadError(\"no key\");
}
function thenArm(bool c, int n): int throws BadError {
    return if (c) { throw new BadError(\"then\") } else { n };
}
function elseArm(bool c, int n): int throws BadError {
    return if (c) { n } else { throw new BadError(\"else\") };
}
function rank(string a): int throws BadError {
    return match (a) { \"t\" => throw new BadError(\"first arm\"), \"x\" => 1, default => throw new BadError(\"rank {a}\") };
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    try { Output.printLine(key(\"k\")); Output.printLine(key(null)); } catch (BadError e) { Output.printLine(e.message); }
    try { Output.printLine(\"{thenArm(false, 2)}\"); Output.printLine(\"{thenArm(true, 2)}\"); } catch (BadError e) { Output.printLine(e.message); }
    try { Output.printLine(\"{elseArm(true, 3)}\"); Output.printLine(\"{elseArm(false, 3)}\"); } catch (BadError e) { Output.printLine(e.message); }
    try { Output.printLine(\"{rank(\"x\")}\"); Output.printLine(\"{rank(\"q\")}\"); } catch (BadError e) { Output.printLine(e.message); }
    try { Output.printLine(\"{rank(\"t\")}\"); } catch (BadError e) { Output.printLine(e.message); }
    var f = function(int y): int throws BadError => throw new BadError(\"lambda {y}\");
    try { Output.printLine(\"{f(7)}\"); } catch (BadError e) { Output.printLine(e.message); }
}",
        "k\nno key\n2\nthen\n3\nelse\n1\nrank q\nfirst arm\nlambda 7\n",
        "throw_expr_positions",
    );
}

/// DEC-532: the two VM traps a throw-expression walks into. Invariant 7 — the operand's compile type
/// must come from the arm that does NOT throw, in either order (`(… ?? throw e) + 1`, a throwing FIRST
/// `if`/`match` arm); `+ \"!\"` must stay string concatenation on the PHP leg. Invariant 8 — two `??`
/// scratch slots in one interpolation, and the `if`-else merge after a throwing ELSE arm, whose height
/// only the dead push after `Throw` keeps right: `join`'s first argument `x` sits below it on the stack,
/// so a stash one slot too low reads `9`, not `null`.
#[test]
fn throw_expressions_keep_operand_types_and_scratch_slots() {
    agree_out_php(
        "import Core.Output;
class BadError implements Error { constructor(public string message) {} }
function inc(int? n): int throws BadError { return (n ?? throw new BadError(\"n\")) + 1; }
function thenInc(bool c): int throws BadError { return (if (c) { throw new BadError(\"c\") } else { 1 }) + 1; }
function armInc(string a): int throws BadError { return (match (a) { \"t\" => throw new BadError(\"t\"), default => 2 }) + 1; }
function bang(string? s): string throws BadError { return (s ?? throw new BadError(\"s\")) + \"!\"; }
function two(string? a, string? b): string throws BadError { return \"{a ?? throw new BadError(\"a\")} {b ?? throw new BadError(\"b\")}\"; }
function join(int x, string s): string { return \"{x} {s}\"; }
function mid(bool c, string? s, int x): string throws BadError { return join(x, (if (c) { s } else { throw new BadError(\"e\") }) ?? \"d\"); }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    try {
        Output.printLine(\"{inc(4)} {thenInc(false)} {armInc(\"q\")} {bang(\"hi\")}\");
        Output.printLine(two(\"p\", \"q\"));
        Output.printLine(mid(true, null, 9));
        Output.printLine(mid(true, \"s\", 9));
        Output.printLine(two(\"p\", null));
    } catch (BadError e) { Output.printLine(\"caught {e.message}\"); }
}",
        "5 2 3 hi!\np q\n9 d\n9 s\ncaught b\n",
        "throw_expr_traps",
    );
}

/// DEC-532: the thrown operand must pass through every front-end rewrite — scout's three operand shapes
/// (a static factory, `new` with a call argument, `new` with a named argument) plus a pipe, an
/// interpolation and a `parent.m()` call inside it. A rewriter that treated the throw as a leaf would
/// leave one of these unlowered.
#[test]
fn throw_expression_operands_are_rewritten_like_any_expression() {
    agree_out_php(
        "import Core.Output;
class BadError implements Error {
    constructor(public string message) {}
    public static function of(string what): BadError { return new BadError(\"bad {what}\"); }
}
function twice(int x): int { return x * 2; }
function fmt(string a, int n): string { return \"{a}#{n}\"; }
open class Base { open function tag(): string { return \"base\"; } }
class Child extends Base {
    function tag(): string { return \"child\"; }
    function check(string? s): string throws BadError { return s ?? throw new BadError(parent.tag()); }
}
function viaFactory(string? s): string throws BadError { return s ?? throw BadError.of(\"factory\"); }
function viaCall(int? n, int x): int throws BadError { return n ?? throw new BadError(fmt(\"call\", x |> twice(%))); }
function viaNamed(string? s): string throws BadError { return s ?? throw new BadError(message: \"named\"); }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    try { Output.printLine(viaFactory(null)); } catch (BadError e) { Output.printLine(e.message); }
    try { Output.printLine(\"{viaCall(null, 3)}\"); } catch (BadError e) { Output.printLine(e.message); }
    try { Output.printLine(viaNamed(null)); } catch (BadError e) { Output.printLine(e.message); }
    try { Output.printLine(new Child().check(null)); } catch (BadError e) { Output.printLine(e.message); }
}",
        "bad factory\ncall#6\nnamed\nbase\n",
        "throw_expr_rewrites",
    );
}

/// DEC-533 (scout row 5m): a collection constant reads, indexes and iterates identically on every
/// leg; a duplicate key keeps its FIRST position and LAST value (PHP's rule, `build_map`); a map
/// value is an arithmetic operand (Invariant 7); a negative literal is a constant.
#[test]
fn collection_constants_are_byte_identical() {
    agree_out_php(
        "import Core.Output;
class Text {
    private const Map<string, string> FOLD = [\"à\" => \"a\", \"é\" => \"e\"];
    public const Map<int, int> TIER = [1 => 97, 2 => 90, 1 => 99];
    public const Map<string, List<int>> BANDS = [\"A\" => [1, 2], \"B\" => [3]];
    public const Map<string, string?> NAMES = [\"x\" => \"y\", \"z\" => null];
    public const int NEG = -5;
    public const float HALF = -0.5;
    public const decimal FEE = -1.50d;
    public static function fold(string c): string { return Text.FOLD[c]; }
}
enum Level: int { Low = -1, High = 1 }
class Counter { static mutable int floor = -3; }
function shifted(int by = -2): int { return by * 3; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(Text.fold(\"é\"));
    var next = Text.TIER[1] + 1;
    Output.printLine(\"{next}\");
    for (int k, int v in Text.TIER) { Output.printLine(\"{k}={v}\"); }
    var bands = Text.BANDS;
    var a = bands[\"A\"];
    Output.printLine(\"{a[1]}\");
    var z = Text.NAMES[\"z\"];
    Output.printLine(z ?? \"none\");
    int low = Level.from(-1).value;
    Output.printLine(\"{Text.NEG * 2} {Text.HALF} {low} {Counter.floor} {shifted()} {Text.FEE}\");
}",
        "e\n100\n1=99\n2=90\n2\nnone\n-10 -0.5 -1 -3 -6 -1.50\n",
        "collection_constants",
    );
}

/// DEC-533: a constant is shared, never aliased — mutating a copy (in a loop, so the in-place
/// append/assign fast paths see a warm slot) leaves the constant untouched on every leg, and a hot
/// loop reading a map constant agrees whether or not the JIT takes it.
#[test]
fn a_collection_constant_survives_mutation_of_its_copies() {
    agree_out_php(
        "import Core.Output;
class T {
    public const List<string> WORDS = [\"a\", \"b\"];
    public const Map<string, int> SCORE = [\"a\" => 1, \"b\" => 2];
}
function total(int n): int {
    mutable int s = 0;
    mutable int i = 0;
    while (i < n) { s = s + T.SCORE[\"b\"] + i % 2; i = i + 1; }
    return s;
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    mutable int i = 0;
    while (i < 3) {
        mutable List<string> w = T.WORDS;
        w[0] = \"z{i}\";
        mutable Map<string, int> m = T.SCORE;
        m[\"a\"] = m[\"a\"] + 10;
        var mine = m[\"a\"];
        var theirs = T.SCORE[\"a\"];
        Output.printLine(w[0] + T.WORDS[0] + \" {mine} {theirs}\");
        i = i + 1;
    }
    Output.printLine(\"{total(5000)}\");
}",
        "z0a 11 1\nz1a 11 1\nz2a 11 1\n12500\n",
        "collection_const_copies",
    );
}

/// Row 5p (found at the DEC-534 research, 2026-09-25): `Map.merge` on INT keys. The kernel keeps every
/// key — a shared key takes the second map's value at the first's position, new keys append — but the
/// PHP leg was `array_merge`, which RENUMBERS int keys (`0=a 1=x 2=b 3=y`). A string-keyed merge hid
/// it: every earlier usage was string-keyed. `array_replace` is the kernel's rule exactly.
#[test]
fn map_merge_keeps_int_keys_on_every_leg() {
    agree_out_php(
        "import Core.Map;
import Core.Output;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Map<int, string> a = [5 => \"a\", 9 => \"x\"];
    Map<int, string> b = [7 => \"b\", 9 => \"y\"];
    for (int k, string v in Map.merge(a, b)) {
        Output.printLine(\"{k}={v}\");
    }
}
",
        "5=a\n9=y\n7=b\n",
        "map_merge_int_keys",
    );
}

/// DEC-534 (scout row 5q): `Map.union(a, b)` is PHP's `$a + $b` — `a`'s entries in order, then `b`'s
/// NEW keys; a shared key keeps the LEFT value (the mirror of `Map.merge`). Int keys are kept, as
/// PHP `+` keeps them; nesting and the receiver form (`s.union(…)`, beside `Set.union`) agree too.
#[test]
fn map_union_is_left_biased_on_every_leg() {
    agree_out_php(
        "import Core.Map;
import Core.Output;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Map<int, string> a = [5 => \"a\", 9 => \"x\"];
    Map<int, string> b = [7 => \"b\", 9 => \"y\"];
    for (int k, string v in Map.union(a, b)) {
        Output.printLine(\"{k}={v}\");
    }
    Map<string, int> s = [\"p\" => 1];
    var t = Map.union(Map.union(s, [\"q\" => 2, \"p\" => 9]), [\"r\" => 3]);
    for (string k, int v in t) {
        Output.printLine(\"{k}={v}\");
    }
    var u = s.union([\"z\" => 0, \"p\" => 7]);
    var p = u[\"p\"];
    Output.printLine(\"{Map.size(u)} {p}\");
}
",
        "5=a\n9=x\n7=b\np=1\nq=2\nr=3\n2 1\n",
        "map_union",
    );
}

/// DEC-545/549 (scout row 4n), DEC-588: `String.trimAscii` is PHP 8.6's `trim()` with its default list
/// exactly — `" \t\n\r\0\x0B\x0C"` stripped, U+00A0 kept (where `String.trim` strips it) — and it
/// transpiles to `trim($s, " \t\n\r\0\x0B\x0C")`, the list explicit so PHP 8.5 (whose default lacks
/// `\f`) agrees too; the PHP leg is PHP's own function on both.
#[test]
fn trim_ascii_is_php_trim_on_every_leg() {
    agree_out_php(
        "import Core.Output;
import Core.String;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string s = \" \\t\\n\\r\\u{0}\\u{B}x y \\t\\u{0}\";
    Output.printLine(\"[{s.trimAscii()}]\");
    string ff = \"\\u{C}x\\u{C}\";
    Output.printLine(\"{String.length(String.trimAscii(ff))} {String.length(ff.trim())}\");
    string nb = \"\\u{A0}x\\u{A0}\";
    Output.printLine(\"[{nb.trimAscii()}] [{nb.trim()}]\");
    Output.printLine(\"[{String.trimAscii(\\\"\\\")}]\");
}
",
        "[x y]\n1 1\n[\u{a0}x\u{a0}] [x]\n[]\n",
        "trim_ascii",
    );
}

/// DEC-594: a function named `let`, `is` or `readonly` (each deprecated as a PHP function name by
/// 8.6) is renamed in the PHP output, at its definition AND at every way of calling it — directly,
/// through UFCS and as a function value — so the PHP leg prints no `Deprecated:` line on 8.6 (CLI
/// `php -n` prints it to stdout, so this case fails on the 8.6 `gate` if a call site escapes the rename).
#[test]
fn functions_named_after_8_6_deprecated_words_run_on_every_leg() {
    agree_out_php(
        "import Core.Output;
function let(int x): int { return x + 1; }
function is(int x): bool { return x > 0; }
function readonly(string s): string { return \"[{s}]\"; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int a = let(1);
    int b = 2.let();
    var f = let;
    var g = readonly;
    Output.printLine(\"{a} {b} {f(3)} {is(a)} {readonly(\\\"x\\\")} {g(\\\"y\\\")} {\\\"z\\\".readonly()}\");
}
",
        "2 3 4 true [x] [y] [z]\n",
        "php86_deprecated_fn_names",
    );
}

/// DEC-524 (scout row 5j): an immutable field with no initializer, assigned exactly once on every path
/// of its own class's constructor — both arms of an `if`, then read after — prints identically on the
/// VM, the tree-walker and transpiled PHP (phorj emits no PHP `readonly`, so the PHP leg is a plain
/// property write; immutability is the checker's guarantee).
#[test]
fn ctor_once_assignment_agrees_on_every_leg() {
    agree_out_php(
        "import Core.Output;
class Signal {
    public int length;
    public string label;
    constructor(string evidence, bool known, int length) {
        if (known) {
            this.length = length;
        } else {
            this.length = 7;
        }
        this.label = \"{evidence}:{this.length}\";
    }
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    var a = new Signal(\"lease\", false, 0);
    var b = new Signal(\"x\", true, 9);
    Output.printLine(\"{a.label} {b.label} {a.length + b.length}\");
}
",
        "lease:7 x:9 16\n",
        "ctor_once",
    );
}

/// DEC-535 (scout row 5r): narrowing through `&&` / `||` and if-expression arms runs identically on
/// every leg. The first function is a PRE-EXISTING break found while planning the row: the checker
/// narrowed a statement `if`'s ELSE block by the negated test, the VM compiler did not, so this
/// type-checked clean and then failed `compile error: x is not numeric` on the VM only. The
/// `(if … ) + 1` line is the Invariant-7 shape: an if-expression whose arm is typed only under its
/// narrowing, used as an arithmetic operand. `flip` puts the narrowed operand in the ELSE arm under a
/// negated test (row 5r's 6C: that arm had no test until then).
#[test]
fn tuple_field_assignment_agrees_on_every_leg() {
    // DEC-536 (row 5s): `place.f = v` rebuilds the named tuple at a mutable local place. The tuple is a
    // VALUE: a copy taken before the write keeps the old field (PHP arrays agree). The nested and
    // list-element writes are read back field by field, so a wrong recorded position cannot hide.
    agree_out_php(
        "import Core.Output;
import Core.List;
type Inner = (x: int, y: int);
type Row = (id: int, tags: List<string>, inner: Inner);
function dedup(List<Row> rows): string {
    mutable var kept = new List<Row>();
    for (Row r in rows) {
        if (List.length(kept) > 0 && kept[0].id == r.id) {
            kept[0].tags = List.append(kept[0].tags, \"dup\");
        } else {
            kept = List.append(kept, r);
        }
    }
    return \"{List.length(kept)} {List.length(kept[0].tags)} {kept[0].tags[1]}\";
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Row a = (id: 1, tags: [\"a\"], inner: (x: 7, y: 8));
    mutable Row b = a;
    b.id = 9;
    b.inner.x = 5;
    b.tags[0] = \"z\";
    Output.printLine(\"{a.id} {a.inner.x} {a.tags[0]} {b.id} {b.inner.x} {b.inner.y} {b.tags[0]}\");
    mutable var kept = [a, a];
    Row c = kept[0];
    kept[0].id = 4;
    kept[1].inner.y = 6;
    Output.printLine(\"{c.id} {kept[0].id} {kept[1].id} {kept[1].inner.y} {kept[0].inner.y}\");
    Row d = (id: 1, tags: [\"q\"], inner: (x: 0, y: 0));
    Output.printLine(dedup([a, d]));
}
",
        "1 7 a 9 5 8 z\n1 4 1 6 8\n1 2 dup\n",
        "tuple_field_assign",
    );
}

#[test]
fn tuple_field_write_through_a_narrowed_optional_agrees_on_every_leg() {
    // Rows 5r/5t × 5s (6C composition probe): a field write on a `Row?` local AFTER a null guard, in
    // the `else` arm, and right after a DEC-537 reassignment in the narrowed block. Both features act
    // on the same VM slot (narrowing retypes it, the write is `SetPathLocal` on it); the caller's `r`
    // must stay untouched.
    agree_out_php(
        "import Core.Output;
import Core.List;
type Row = (id: int, tags: List<string>);
function guarded(Row? r0): string {
    mutable Row? t = r0;
    if (t instanceof null) {
        return \"none\";
    }
    t.id = 5;
    t.tags[0] = \"z\";
    t.id += 2;
    return \"{t.id} {t.tags[0]} {t.tags[1]}\";
}
function elseArm(Row? r0): string {
    mutable Row? u = r0;
    if (u instanceof null) {
        u = (id: 9, tags: [\"q\"]);
    } else {
        u.id = 3;
        u.tags[0] = \"w\";
    }
    if (u instanceof null) {
        return \"none\";
    }
    return \"{u.id} {u.tags[0]}\";
}
function fill(Row? r0): string {
    mutable Row? v = r0;
    if (v instanceof null) {
        v = (id: 0, tags: [\"new\"]);
        v.id = 4;
        v.tags[0] = \"set\";
    }
    if (v instanceof null) {
        return \"none\";
    }
    return \"{v.id} {v.tags[0]}\";
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Row r = (id: 1, tags: [\"a\", \"b\"]);
    Output.printLine(guarded(r));
    Output.printLine(guarded(null));
    Output.printLine(elseArm(r));
    Output.printLine(elseArm(null));
    Output.printLine(fill(null));
    Output.printLine(fill(r));
    Output.printLine(\"{r.id} {r.tags[0]}\");
}
",
        "7 z b\nnone\n3 w\n9 q\n4 set\n1 a\n1 a\n",
        "tuple_field_narrowed",
    );
}

#[test]
fn narrowed_reassignment_agrees_on_every_leg() {
    // DEC-537 (row 5t): a direct assignment in a narrowed block checks against the DECLARED type and
    // the narrowing follows the value. The primitive cases are the VM-visible ones: the compiler keys
    // its operand `CTy` on the slot, so a stale `int` there after `x = 2.5` would compile `x * 2.0` as
    // an int multiply.
    agree_out_php(
        "import Core.Output;
type Row = (id: int, name: string);
function scale(int | float x0): float {
    mutable int | float x = x0;
    if (x is int) {
        x = 2.5;
        return x * 2.0;
    }
    return 0.0;
}
function label(int | string x0): string {
    mutable int | string x = x0;
    if (x is int) {
        x = \"n\";
        return \"{x}{x}\";
    }
    return \"-\";
}
function first(List<(id: int, name: string)> rows): string {
    mutable (id: int, name: string)? seen = null;
    for (Row r in rows) {
        if (seen instanceof null) {
            seen = r;
        }
    }
    if (seen instanceof null) {
        return \"none\";
    }
    return seen.name;
}
function guard((id: int, name: string)? s0): int {
    mutable (id: int, name: string)? s = s0;
    if (s instanceof null) {
        return -1;
    }
    var id = s.id;
    s = null;
    if (s instanceof null) {
        return id;
    }
    return 0;
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int | float three = 3;
    int | string seven = 7;
    Output.printLine(\"{scale(three)} {label(seven)}\");
    (id: int, name: string)? none = null;
    var f = first([(id: 1, name: \"a\"), (id: 2, name: \"b\")]);
    var g = guard((id: 4, name: \"d\"));
    Output.printLine(\"{f} {g} {guard(none)}\");
}
",
        "5 nn\na 4 -1\n",
        "narrowed_reassign",
    );
}

#[test]
fn narrowing_through_operators_agrees_on_every_leg() {
    agree_out_php(
        "import Core.Output;
function elseArm(int | string x): int {
    if (!(x is int)) {
        return 0;
    } else {
        return x + 1;
    }
}
function both(int | string x): bool {
    return x is int && x + 1 > 2;
}
function either(int | string x): bool {
    return !(x is int) || x + 1 > 2;
}
function arm(int | string x): int {
    return (if (x is int) { x + 1 } else { 0 }) + 1;
}
function flip(int | string x): int {
    return if (!(x is int)) { 0 } else { x + 1 };
}
function seen((tenure: string, bp: int)? s): string {
    if (s instanceof null || s.tenure == \"x\") {
        return \"none\";
    }
    return if (!(s instanceof null) && s.bp > 3) { s.tenure } else { \"low\" };
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int | string str = \"s\";
    int | string four = 4;
    int | string one = 1;
    Output.printLine(\"{elseArm(four)} {elseArm(str)}\");
    Output.printLine(\"{both(four)} {both(one)} {both(str)}\");
    Output.printLine(\"{either(four)} {either(one)} {either(str)}\");
    Output.printLine(\"{arm(four)} {arm(str)}\");
    Output.printLine(\"{flip(four)} {flip(str)}\");
    (tenure: string, bp: int)? none = null;
    var x = seen((tenure: \"x\", bp: 9));
    var a = seen((tenure: \"a\", bp: 9));
    var b = seen((tenure: \"b\", bp: 1));
    Output.printLine(\"{seen(none)} {x} {a} {b}\");
}
",
        "5 0\ntrue false false\ntrue false true\n6 1\n5 0\nnone none a low\n",
        "narrowing_operators",
    );
}

/// Row 5x (P0): `compiler::stack_effect` counted `CallValue(argc)` as `1 - argc`, but the VM pops the
/// `argc` args AND the closure below them — net `-argc`. The tracked height was therefore one too
/// high after every call through a function VALUE, and any construct that picks a slot from the
/// height read past the live stack: a `??` / `!` stash on the call's result (VM panic, `index out of
/// bounds`), a `match` scrutinee (the arm reads the wrong slot). The tree-walker and PHP were right.
/// Two of each in one expression (Invariant 8), plus the general-callee path `adder(1)(k)`.
#[test]
fn a_call_through_a_function_value_keeps_the_stack_height_exact() {
    agree_out_php(
        "import Core.Output;
function adder(int n): (int) => int? {
    return function(int k): int? {
        if (k > 0) {
            return k + n;
        }
        return null;
    };
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    () => int? four = function(): int? { return 4; };
    () => int? none = function(): int? { return null; };
    (int) => int? twice = function(int k): int? { return k * 2; };
    (int) => int sq = function(int k): int { return k * k; };
    int a = four() ?? -1;
    int b = (none() ?? -1) + (twice(5) ?? -2);
    int c = four()! + twice(3)!;
    int d = adder(1)(2) ?? 0;
    int e = adder(1)(-2) ?? 0;
    string m = match (sq(2)) { 4 => \"four\", default => \"other\" };
    string n = match (four() ?? 0) { 4 => \"hit\", default => \"miss\" };
    Output.printLine(\"{a} {b} {c} {d} {e} {m} {n}\");
}
",
        "4 9 10 3 0 four hit\n",
        "call_value_stack_height",
    );
}

/// Row 5z (P0): `String.substring` and `List.slice` mirror PHP's `substr` / `array_slice` clamping,
/// but computed the end as `start + length` in plain `i64` — a length near `PHP_INT_MAX` (PHP's own
/// idiom for "to the end") overflowed: a panic in debug, a wrapped negative end and a slice-index
/// panic in release, on BOTH backends, where PHP prints the tail. The add now saturates.
/// SUBSTRING-PHP-SPLITS-WHOLE-TEXT: the PHP twin of a codepoint `substring` split non-ASCII text into one
/// array entry per codepoint, so a slice of a 4-million-codepoint string exhausted `memory_limit`. It now
/// walks byte offsets; the grid pins every `substr` clamping case on text of 1- to 4-byte codepoints.
#[test]
fn substring_of_non_ascii_text_clamps_like_php_and_fits_in_memory() {
    agree_out_php(r#"package Main;
import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string s = "aé€𝄞b";
    List<int> ns = [-9223372036854775807 - 1, -7, -5, -4, -1, 0, 1, 3, 4, 5, 6, 9223372036854775807];
    mutable string out = "";
    for (int a in ns) {
        for (int b in ns) {
            out = "{out}[{s.substring(a, b)}]";
        }
        out = "{out}\n";
    }
    Output.print(out);
    string big = String.repeat("é", 4000000);
    Output.printLine("{big.substring(1, 3)} {big.substring(-2, 9223372036854775807).length()} {big.substring(3999998, 5).length()}");
}"#, "[][][][a][aé€𝄞][][a][aé€][aé€𝄞][aé€𝄞b][aé€𝄞b][aé€𝄞b]\n[][][][a][aé€𝄞][][a][aé€][aé€𝄞][aé€𝄞b][aé€𝄞b][aé€𝄞b]\n[][][][a][aé€𝄞][][a][aé€][aé€𝄞][aé€𝄞b][aé€𝄞b][aé€𝄞b]\n[][][][][é€𝄞][][é][é€𝄞][é€𝄞b][é€𝄞b][é€𝄞b][é€𝄞b]\n[][][][][][][b][b][b][b][b][b]\n[][][][a][aé€𝄞][][a][aé€][aé€𝄞][aé€𝄞b][aé€𝄞b][aé€𝄞b]\n[][][][][é€𝄞][][é][é€𝄞][é€𝄞b][é€𝄞b][é€𝄞b][é€𝄞b]\n[][][][][𝄞][][𝄞][𝄞b][𝄞b][𝄞b][𝄞b][𝄞b]\n[][][][][][][b][b][b][b][b][b]\n[][][][][][][][][][][][]\n[][][][][][][][][][][][]\n[][][][][][][][][][][][]\nééé 2 2\n", "substring_non_ascii_grid");
}

/// CHARSET-ENCODE-SPLITS-WHOLE-TEXT: every charset encodes and decodes a few million codepoints on the PHP
/// leg inside its default 128 MB memory limit, as the native legs do (the twins split the whole text into
/// one array entry per codepoint and ran out of memory).
#[test]
fn every_charset_transcodes_long_text_within_php_memory() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Bytes;
import Core.String;
import Core.Encoding;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string s = String.repeat("é€", 1000000);
    string l = String.repeat("é", 2000000);
    bytes a = Encoding.encode(String.repeat("a", 2000000), new Charset.Ascii()) ?? b"";
    bytes l1 = Encoding.encode(l, new Charset.Latin1()) ?? b"";
    bytes l9 = Encoding.encode(s, new Charset.Latin9()) ?? b"";
    bytes w = Encoding.encode(s, new Charset.Windows1252()) ?? b"";
    bytes le = Encoding.encode(String.repeat("é𝄞", 1000000), new Charset.Utf16Le()) ?? b"";
    bytes be = Encoding.encode(s, new Charset.Utf16Be()) ?? b"";
    Output.printLine("{Bytes.length(a)} {Bytes.length(l1)} {Bytes.length(l9)} {Bytes.length(w)} {Bytes.length(le)} {Bytes.length(be)}");
    Output.printLine("{String.length(Encoding.decode(a, new Charset.Ascii()) ?? "?")} {String.length(Encoding.decode(l1, new Charset.Latin1()) ?? "?")} {(Encoding.decode(l9, new Charset.Latin9()) ?? "?") == s} {(Encoding.decode(w, new Charset.Windows1252()) ?? "?") == s} {String.length(Encoding.decode(le, new Charset.Utf16Le()) ?? "?")} {(Encoding.decode(be, new Charset.Utf16Be()) ?? "?") == s}");
    bytes big1 = Encoding.encode(String.repeat("é", 8000000), new Charset.Latin1()) ?? b"";
    bytes big16 = Encoding.encode(String.repeat("é", 6000000), new Charset.Utf16Be()) ?? b"";
    Output.printLine("{String.length(Encoding.decode(big1, new Charset.Latin1()) ?? "?")} {String.length(Encoding.decode(big16, new Charset.Utf16Be()) ?? "?")}");
}
"#,
        "2000000 2000000 2000000 2000000 6000000 4000000\n2000000 2000000 true true 2000000 true\n8000000 6000000\n",
        "charset_long_text",
    );
}

/// Every charset's boundaries: the last byte each one encodes and the first it refuses, the Latin-9 and
/// Windows-1252 remaps and holes, UTF-16 surrogate pairs, a lone or reversed surrogate, an odd length,
/// and empty input. Pins that the streaming twins answer exactly as the split-based ones did.
#[test]
fn every_charset_answers_its_boundaries_alike() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Encoding;
import Core.Encoding.Charset;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
function enc(string s, Charset c, bytes want): string {
    bytes b = Encoding.encode(s, c) ?? b"\xEE\xEE\xEE";
    if (b == b"\xEE\xEE\xEE") { return "null"; }
    if (b == want) { return "ok"; }
    return "bad";
}
function dec(bytes b, Charset c): string {
    return Encoding.decode(b, c) ?? "null";
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine("{enc("\u{7F}", new Charset.Ascii(), b"\x7F")} {enc("\u{80}", new Charset.Ascii(), b"")} {dec(b"\x7F", new Charset.Ascii()) == "\u{7F}"} {dec(b"\x80", new Charset.Ascii())}");
    Output.printLine("{enc("\u{FF}", new Charset.Latin1(), b"\xFF")} {enc("\u{100}", new Charset.Latin1(), b"")} {dec(b"\xFF", new Charset.Latin1())}");
    Output.printLine("{enc("€Šž", new Charset.Latin9(), b"\xA4\xA6\xB8")} {enc("¤", new Charset.Latin9(), b"")} {enc("\u{A5}", new Charset.Latin9(), b"\xA5")} {dec(b"\xA4\xA6\xBE\xA5", new Charset.Latin9())}");
    Output.printLine("{enc("€‚Ÿ", new Charset.Windows1252(), b"\x80\x82\x9F")} {enc("\u{81}", new Charset.Windows1252(), b"")} {dec(b"\x80\x9F\xA0", new Charset.Windows1252()) == "€Ÿ\u{A0}"} {dec(b"\x81", new Charset.Windows1252())}");
    Output.printLine("{enc("a𝄞é", new Charset.Utf16Le(), b"a\x00\x34\xD8\x1E\xDD\xE9\x00")} {enc("a𝄞é", new Charset.Utf16Be(), b"\x00a\xD8\x34\xDD\x1E\x00\xE9")} {dec(b"\x34\xD8\x1E\xDD", new Charset.Utf16Le())} {dec(b"\xD8\x34", new Charset.Utf16Be())} {dec(b"\x00\xDC", new Charset.Utf16Le())} {dec(b"\x00", new Charset.Utf16Le())} {dec(b"\xD8\x34\x00\x41", new Charset.Utf16Be())}");
    Output.printLine("{enc("", new Charset.Utf16Le(), b"")}|{dec(b"", new Charset.Latin1())}|{enc("é", new Charset.Utf8(), b"\xC3\xA9")} {dec(b"\xC3", new Charset.Utf8())}");
}
"#,
        "ok null true null\nok null ÿ\nok null ok €ŠŸ¥\nok null true null\nok ok 𝄞 null null null null\nok||ok null\n",
        "charset_boundaries",
    );
}

/// STRING-FOR-IN-PHP-ITERATES-BYTES: a `for` over a string walks codepoints on every leg (the PHP leg
/// walked bytes through `str_split`), keeps `break`/`continue` and nesting, and holds a few million
/// codepoints within PHP's memory (no per-codepoint array).
#[test]
fn a_for_over_a_string_walks_codepoints_on_every_leg() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    mutable string o = "";
    for (string c in "aé€𝄞b") { o = "{o}[{c}]"; }
    Output.printLine(o);
    mutable string p = "";
    for (string c in "xé€y") {
        if (c == "€") { continue; }
        if (c == "y") { break; }
        for (string d in "ñ1") { p = "{p}{c}{d} "; }
    }
    Output.printLine(p);
    mutable int empty = 0;
    for (string c in "") { empty = empty + 1; }
    Output.printLine("{empty}");
    mutable int n = 0;
    mutable int wide = 0;
    for (string c in String.repeat("é𝄞a", 1500000)) {
        n = n + 1;
        if (c == "𝄞") { wide = wide + 1; }
    }
    Output.printLine("{n} {wide}");
}
"#,
        "[a][é][€][𝄞][b]\nxñ x1 éñ é1 \n0\n4500000 1500000\n",
        "string_for_in_codepoints",
    );
}

/// TEXT-HELPERS-SPLIT-WHOLE-TEXT: `String.reverse` answers on a few million codepoints within PHP's 128 MB
/// memory limit, as the native legs do (the PHP twin split the whole text into one array entry per
/// codepoint). `t` puts a 3-byte codepoint and `u` a 4-byte one across the twin's 64 KB block edge.
#[test]
fn reverse_answers_on_long_text_within_php_memory() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.String;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string big = String.repeat("é", 4000000);
    string t = "{String.repeat("a", 65535)}€𝄞{String.repeat("b", 70000)}é";
    string u = "{String.repeat("a", 65534)}𝄞{String.repeat("b", 70000)}é";
    string r = String.reverse("{big}x");
    Output.printLine("{String.length(r)} {String.substring(r, 0, 2)} {String.reverse(t) == "é{String.repeat("b", 70000)}𝄞€{String.repeat("a", 65535)}"} {String.reverse(u) == "é{String.repeat("b", 70000)}𝄞{String.repeat("a", 65534)}"}");
}
"#,
        "4000001 xé true true\n",
        "reverse_long_text",
    );
}

/// TEXT-HELPERS-SPLIT-WHOLE-TEXT: `String.chunk` answers on a few million codepoints within PHP's memory
/// limit, and a chunk carried across the twin's 64 KB block edge keeps its codepoints whole.
#[test]
fn chunk_answers_on_long_text_within_php_memory() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.String;
import Core.List;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string big = String.repeat("é", 4000000);
    string t = "{String.repeat("a", 65535)}€𝄞{String.repeat("b", 70000)}é";
    string u = "{String.repeat("a", 65534)}𝄞{String.repeat("b", 70000)}é";
    List<string> cs = String.chunk(big, 1000);
    List<string> tc = String.chunk(t, 65536);
    List<string> uc = String.chunk(u, 65535);
    Output.printLine("{List.length(cs)} {String.length(cs[3999])} {List.length(tc)} {String.substring(tc[0], 65534, 5)} {String.substring(tc[1], 0, 3)} {String.length(tc[2])} {List.length(uc)} {String.substring(uc[1], 0, 2)}");
}
"#,
        "4000 1000 3 a€ 𝄞bb 4466 3 bb\n",
        "chunk_long_text",
    );
}

/// TEXT-HELPERS-SPLIT-WHOLE-TEXT: `String.wordWrap` answers on a few million codepoints within PHP's memory
/// limit; the digests pin where every break lands, a multi-codepoint break included.
#[test]
fn word_wrap_answers_on_long_text_within_php_memory() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.String;
import Core.List;
import Core.Bytes;
import Core.Hash;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string big = String.repeat("é", 4000000);
    string t = "{String.repeat("a", 65535)}€𝄞{String.repeat("b", 70000)}é";
    string u = "{String.repeat("a", 65534)}𝄞{String.repeat("b", 70000)}é";
    string w = String.wordWrap(big, 1000, "\n", true);
    string ws = String.wordWrap(String.repeat("ééé €", 1000000), 7, "¶", false);
    string wu = String.wordWrap("{u} {t}", 65535, "€𝄞", true);
    Output.printLine("{String.length(w)} {Hash.sha256(Bytes.fromString(w))}");
    Output.printLine("{String.length(ws)} {Hash.sha256(Bytes.fromString(ws))}");
    Output.printLine("{String.length(wu)} {Hash.sha256(Bytes.fromString(wu))}");
}
"#,
        "4003999 731e5f5608853cded03c9631f5bd3a3a41cd7a473620ec5c6443e9137d35a42f\n5000000 a40d4583ff34b21780a078ee3c2daebd186790360cccc89380ff3f6a311b1724\n271082 f55b3ec3e39fe209a53d4bc885243641a58e4f8c78d88beb28bccb7609dd3f78\n",
        "word_wrap_long_text",
    );
}

/// The streaming `reverse` / `chunk` / `wordWrap` twins answer every edge exactly as the split-based ones did
/// (the digest pins the wrap grid: widths below 1, breaks of one to three codepoints, a break already in the
/// text or cut short at its end, runs of spaces, leading and trailing spaces, `cut` on and off). Recorded
/// from the old helpers on PHP 8.6 and 8.5, where all legs agreed.
#[test]
fn text_helpers_answer_their_edges_as_before() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.String;
import Core.List;
import Core.Bytes;
import Core.Hash;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    mutable string all = "";
    List<string> ss = ["", "a", "ab", "aé€𝄞b", "𝄞", "hello world", "é é  é€ € 𝄞𝄞𝄞 x"];
    for (string s in ss) {
        mutable string o = "[{String.reverse(s)}]";
        for (int n in [1, 2, 3, 5, 100]) { o = "{o} {String.join(String.chunk(s, n), "|")}"; }
        all = "{all}{o}\n";
        Output.printLine(o);
    }
    List<string> ws = ["", "a", "The quick brown fox", "ééé ééé éééé", "aaaaaaaaaa", "a  b   c", " lead and trail ", "x¶y¶¶z long¶word", "€€€€€ 𝄞𝄞 é", "aaa <b", "a<bx<br>y <b<br", "€𝄞€ x€𝄞"];
    List<string> brks = ["\n", "¶", "<br>", "€𝄞"];
    for (string s in ws) {
        for (int w in [-3, 0, 1, 2, 3, 5, 100]) {
            mutable string o = "{w}:";
            for (string b in brks) {
                o = "{o} [{String.wordWrap(s, w, b, false)}] [{String.wordWrap(s, w, b, true)}]";
            }
            all = "{all}{o}\n";
        }
    }
    Output.printLine(Hash.sha256(Bytes.fromString(all)));
    Output.printLine("[{String.wordWrap("abc", 2, "", true)}] [{String.wordWrap("ab¶cd", 1, "¶", false)}] [{String.wordWrap("ab", 5, "abcdef", true)}]");
}
"#,
        "[]     \n[a] a a a a a\n[ba] a|b ab ab ab ab\n[b𝄞€éa] a|é|€|𝄞|b aé|€𝄞|b aé€|𝄞b aé€𝄞b aé€𝄞b\n[𝄞] 𝄞 𝄞 𝄞 𝄞 𝄞\n[dlrow olleh] h|e|l|l|o| |w|o|r|l|d he|ll|o |wo|rl|d hel|lo |wor|ld hello| worl|d hello world\n[x 𝄞𝄞𝄞 € €é  é é] é| |é| | |é|€| |€| |𝄞|𝄞|𝄞| |x é |é | é|€ |€ |𝄞𝄞|𝄞 |x é é|  é|€ €| 𝄞𝄞|𝄞 x é é  |é€ € |𝄞𝄞𝄞 x é é  é€ € 𝄞𝄞𝄞 x\nd745538abeba94cebc9f47e828f2a2422ce504ac4d96707a24bb1ecc6bf43f7b\n[abc] [ab¶cd] [ab]\n",
        "text_helpers_edges",
    );
}

/// NUMBER-FORMAT-DIGITS-ARRAY: `Math.numberFormat` with millions of decimals answers within PHP's 128 MB
/// memory limit, as the native legs do (the PHP twin padded the fraction one array entry per digit).
#[test]
fn number_format_pads_millions_of_digits_within_php_memory() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.String;
import Core.Math;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string a = Math.numberFormat(1.5, 8000000);
    string b = Math.numberFormat(-1234567.89, 9000000);
    string c = Math.numberFormat(0.0, 8000000);
    Output.printLine("{String.length(a)} {String.substring(a, 0, 4)} {String.substring(a, -2, 2)}");
    Output.printLine("{String.length(b)} {String.substring(b, 0, 14)} {String.substring(b, -2, 2)}");
    Output.printLine("{String.length(c)} {String.substring(c, 0, 3)}");
}
"#,
        "8000002 1.50 00\n9000011 -1,234,567.890 00\n8000002 0.0\n",
        "number_format_many_digits",
    );
}

/// `Math.numberFormat` rounds, groups and pads exactly as before the padding change: negative and zero
/// decimals, a carry into the integer part, a negative zero after rounding, a long float string. Recorded
/// from the old helper on PHP 8.6 and 8.5, where all legs agreed.
#[test]
fn number_format_answers_its_edges_as_before() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Math;
import Core.List;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    List<float> vs = [0.0, -0.0, 0.5, 1.5, -1.5, 0.125, 2.5, 9.995, 999999.9999, -0.0004, 1.0e21, 1.0e-7, 123456789.987654321, -999.5, 0.05];
    for (float v in vs) {
        mutable string o = "";
        for (int d in [-2, 0, 1, 2, 3, 10, 25]) { o = "{o} {Math.numberFormat(v, d)}"; }
        Output.printLine(o);
    }
}
"#,
        " 0 0 0.0 0.00 0.000 0.0000000000 0.0000000000000000000000000\n 0 0 0.0 0.00 0.000 0.0000000000 0.0000000000000000000000000\n 1 1 0.5 0.50 0.500 0.5000000000 0.5000000000000000000000000\n 2 2 1.5 1.50 1.500 1.5000000000 1.5000000000000000000000000\n -2 -2 -1.5 -1.50 -1.500 -1.5000000000 -1.5000000000000000000000000\n 0 0 0.1 0.13 0.125 0.1250000000 0.1250000000000000000000000\n 3 3 2.5 2.50 2.500 2.5000000000 2.5000000000000000000000000\n 10 10 10.0 10.00 9.995 9.9950000000 9.9950000000000000000000000\n 1,000,000 1,000,000 1,000,000.0 1,000,000.00 1,000,000.000 999,999.9999000000 999,999.9999000000000000000000000\n 0 0 0.0 0.00 0.000 -0.0004000000 -0.0004000000000000000000000\n 1,000,000,000,000,000,000,000 1,000,000,000,000,000,000,000 1,000,000,000,000,000,000,000.0 1,000,000,000,000,000,000,000.00 1,000,000,000,000,000,000,000.000 1,000,000,000,000,000,000,000.0000000000 1,000,000,000,000,000,000,000.0000000000000000000000000\n 0 0 0.0 0.00 0.000 0.0000001000 0.0000001000000000000000000\n 123,456,790 123,456,790 123,456,790.0 123,456,789.99 123,456,789.988 123,456,789.9876543300 123,456,789.9876543300000000000000000\n -1,000 -1,000 -999.5 -999.50 -999.500 -999.5000000000 -999.5000000000000000000000000\n 0 0 0.1 0.05 0.050 0.0500000000 0.0500000000000000000000000\n",
        "number_format_edges",
    );
}

/// FAULTS-CATCHABLE-ON-PHP, the structural half: no PHP twin may throw an `\Exception`-family class, which
/// a Phorj `catch (Error e)` (`catch (\Exception $e)`) would catch. A fault throws `\Error` or one of its
/// subclasses. Typed Phorj errors never travel as a helper's throw (they are `<<Kind>>` returns), so the
/// allowlist is empty. Scans every emitter file under `src/transpile`, `src/native` and `src/ext`.
#[test]
fn no_php_twin_throws_a_catchable_exception() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("read_dir") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "tests") {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                let n = p.file_name().unwrap().to_string_lossy().to_string();
                if !(n == "tests.rs" || n.starts_with("tests_") || n.ends_with("_tests.rs")) {
                    out.push(p);
                }
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for d in ["src/transpile", "src/native", "src/ext"] {
        walk(&root.join(d), &mut files);
    }
    assert!(
        files.len() > 50,
        "the scan found only {} files",
        files.len()
    );
    let mut bad = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).expect("read");
        for (n, line) in text.lines().enumerate() {
            for (at, _) in line.match_indices("throw new \\") {
                let class: String = line[at + "throw new ".len()..]
                    .chars()
                    .skip_while(|c| *c == '\\')
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if class.ends_with("Exception") {
                    bad.push(format!("{}:{}: {class}", f.display(), n + 1));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "a PHP twin throws a class `catch (Error e)` catches:\n{}",
        bad.join("\n")
    );
}

/// FAULTS-CATCHABLE-ON-PHP: a fault ends the program on every leg and no `catch` sees it. The PHP twins
/// used to throw `\Exception` subclasses, and `catch (Error e)` transpiles to `catch (\Exception $e)`, so
/// PHP printed `caught` and went on where the VM and the tree-walker stopped. One case per kind of throw
/// the twins emit (overflow, a helper's `\RuntimeException`, `unreachable`'s `\LogicException`, a missing
/// key's `\OutOfRangeException`, `panic`, `assert`, force-unwrap).
#[test]
fn a_fault_is_not_caught_on_any_leg() {
    let cases: [(&str, &str, &str); 10] = [
        (
            "",
            "function rem(int a, int b): int { return a % b; }",
            "int r = rem(-9223372036854775807 - 1, -1); Output.printLine(\"{r}\");",
        ),
        (
            "",
            "function add(int a, int b): int { return a + b; }",
            "int r = add(9223372036854775807, 1); Output.printLine(\"{r}\");",
        ),
        (
            "",
            "",
            "List<int> xs = [1, 2]; int v = xs[5]; Output.printLine(\"{v}\");",
        ),
        (
            "",
            "",
            "Map<string, int> m = [\"a\" => 1]; int v = m[\"z\"]; Output.printLine(\"{v}\");",
        ),
        (
            "import Core.Math;",
            "",
            "int v = Math.clamp(5, 3, 1); Output.printLine(\"{v}\");",
        ),
        (
            "import Core.Conversion;",
            "",
            "int v = Conversion.round(1.0e300); Output.printLine(\"{v}\");",
        ),
        ("import Core.Abort.unreachable;", "", "unreachable();"),
        ("import Core.Abort.panic;", "", "panic(\"stop\");"),
        (
            "import Core.Assert;",
            "function no(): bool { return false; }",
            "Assert.assert(no(), \"held\");",
        ),
        (
            "",
            "",
            "int? o = null; int x = o!; Output.printLine(\"{x}\");",
        ),
    ];
    for (imports, pre, body) in cases {
        let src = format!(
            "import Core.Output; {imports} {pre} #[Entry(kind: EntryKind.Cli)] function main(): void {{ \
             Output.printLine(\"before\"); try {{ {body} }} catch (Error e) {{ Output.printLine(\"caught\"); }} \
             Output.printLine(\"went on\"); }}"
        );
        // Not vacuous: `agree_err_php` skips a source that does not transpile, so require both legs here.
        let full = with_pkg(&src);
        assert!(
            cli::cmd_transpile(&full).is_ok(),
            "the case must transpile:\n{full}"
        );
        let err = cmd_run(&full).expect_err("the case must fault on the VM");
        assert!(
            err.contains("runtime error"),
            "the VM must fault at run time, got: {err}"
        );
        agree_err_php(&src);
    }
    // Control: an error the program throws is still caught on every leg.
    agree_out_php(
        "import Core.Output; class BoomError implements Error { } #[Entry(kind: EntryKind.Cli)] function main(): void { \
         Output.printLine(\"before\"); try { throw new BoomError(); } catch (Error e) { Output.printLine(\"caught\"); } \
         Output.printLine(\"went on\"); }",
        "before\ncaught\nwent on\n",
        "a thrown error is caught",
    );
}

#[test]
fn substring_and_slice_clamp_a_huge_length_like_php() {
    agree_out_php(
        "import Core.Output;
import Core.String;
import Core.List;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    int big = 9223372036854775807;
    List<int> xs = [1, 2, 3];
    List<int> tail = xs.slice(1, big);
    List<int> all = xs.slice(-9223372036854775807 - 1, big);
    Output.printLine(\"[{\\\"abc\\\".substring(1, big)}] [{\\\"abc\\\".substring(-3, big)}] {tail.length()} {tail[0]} {all.length()}\");
}
",
        "[bc] [abc] 2 2 3\n",
        "substring_slice_huge_length",
    );
}

/// A native whose PHP template is an OPERATOR expression (`count($xs) === 0`, `($s) === ''`,
/// `($n) % 2 === 0`) must stay one operand on the PHP leg. The transpiler treats a call as primary,
/// so `!xs.isEmpty()` used to emit `!count($xs) === 0` — `(!count($xs)) === 0`, always false — and
/// `xs.isEmpty() == b` a chained non-associative `===`/`==`. Found by lift row 4h's round-trip.
#[test]
fn a_native_whose_php_is_an_operator_expression_stays_one_operand() {
    agree_out_php(
        "import Core.Output;
import Core.String;
import Core.List;
import Core.Map;
import Core.Math;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    List<int> xs = [1];
    Map<string, int> m = [\"a\" => 1];
    string s = \"x\";
    bool no = false;
    Output.printLine(\"{!xs.isEmpty()} {!List.isEmpty(xs)} {!m.isEmpty()} {!s.isEmpty()} {!Math.isEven(3)}\");
    Output.printLine(\"{xs.isEmpty() == no}\");
}
",
        "true true true true true\ntrue\n",
        "negated_operator_template",
    );
}

/// Row 4j1 — a throws-mode `?` used as a UFCS RECEIVER is erased like any other. `rewrite_ufcs`
/// splices a replacement captured at CHECK time, so the `?` inside its receiver never met the erasure
/// pass that had already run over the main tree: `check` clean, then the VM refused to compile
/// (`Failure` variant), the tree-walker faulted ("`?` requires a Result value") and the transpiler hit
/// an internal error. A method receiver (`(mk(s)?).size()`) was never affected — it is not relocated.
#[test]
fn a_throws_propagate_as_a_ufcs_receiver_is_erased_on_every_leg() {
    agree_out_php(
        "import Core.Output;
import Core.String;
import Core.ErrorModule.RuntimeError;
class BadError extends RuntimeError {
}
class Box {
    constructor(public string v) {}
    public function size(): int {
        return 7;
    }
}
function fold(string s): string throws BadError {
    if (s == \"\") {
        throw new BadError(\"empty\");
    }
    return s;
}
function mk(string s): Box throws BadError {
    return new Box(fold(s)?);
}
function ufcs(string s): int throws BadError {
    return (fold(s)?).length() + (fold(s)?).trim().length();
}
function method(string s): int throws BadError {
    return (mk(s)?).size();
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    try {
        Output.printLine(\"{method(\\\"ab\\\")} {ufcs(\\\"ab\\\")}\");
        Output.printLine(\"{ufcs(\\\"\\\")}\");
    } catch (BadError e) {
        Output.printLine(\"caught\");
    }
}
",
        "7 4\ncaught\n",
        "throws_propagate_ufcs_receiver",
    );
}

/// Row 4j1 (6C) — the same relocation hole for an `html"…"` literal: as a UFCS receiver
/// (`html"…".render()`) the replacement is a check-time clone, so the literal must be resolved inside
/// it too — every backend panics or refuses on a surviving `Expr::Html`.
#[test]
fn an_html_literal_as_a_ufcs_receiver_is_resolved_on_every_leg() {
    agree_out_php(
        "import Core.Output;
import Core.Html;
import Core.List;
import Core.String;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string who = \"<Ann>\";
    Output.printLine(html\"<b>{who}</b>\".render());
    Output.printLine([1, 2].map(function(int n): string => html\"<i>{n}</i>\".render()).join(\",\"));
}
",
        "<b>&lt;Ann&gt;</b>\n<i>1</i>,<i>2</i>\n",
        "html_literal_ufcs_receiver",
    );
}

/// DEC-560 — where the native legs fault, the PHP leg faults too: `i64::MIN % -1` (PHP: `0`) and
/// `List.product` overflow (PHP: a float). Each was a silent success on the PHP leg. (Its third case,
/// `String.substring` splitting a character, cannot happen since DEC-677: codepoint indices.)
#[test]
fn dec560_remainder_product_and_substring_faults_also_fault_on_php() {
    agree_err_php(
        r#"import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int m = -9223372036854775807 - 1; int n = -1; Output.printLine("{m % n}"); }"#,
    );
    agree_err_php(
        r#"import Core.Output; #[Entry(kind: EntryKind.Cli)] function main() -> void { int m = -9223372036854775807 - 1; Output.printLine("{m % -1}"); }"#,
    );
    agree_err_php(
        r#"import Core.Output; import Core.List; #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{List.product([9223372036854775807, 2])}"); }"#,
    );
}

/// TEXT-ONE-INDEX-SPACE (DEC-677 (a)): `String.length`, `indexOf`, `lastIndexOf` and `substring` count
/// codepoints on every leg. They counted bytes, and `substring` faulted inside `café`. The clamping
/// cases follow PHP `substr`'s rules over codepoints (negative start/length from the end, out of range
/// empty, `PHP_INT_MAX` to the end); expected output stated, not taken from a leg.
#[test]
fn text_indices_count_codepoints_on_every_leg() {
    agree_out_php(
        r#"import Core.Output; import Core.String;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    string s = "café:latte";
    Output.printLine("length={String.length(s)}");
    Output.printLine("indexOf={String.indexOf(s, ":") ?? -1}");
    Output.printLine("lastIndexOf={String.lastIndexOf(s, "t") ?? -1}");
    Output.printLine("after={String.substring(s, (String.indexOf(s, ":") ?? -1) + 1, String.length(s))}");
    Output.printLine("head={String.substring(s, 0, 4)}");
    Output.printLine("[{String.substring(s, -5, 2)}|{String.substring(s, 2, -6)}|{String.substring(s, 99, 1)}|{String.substring(s, -99, 3)}|{String.substring(s, 5, 9223372036854775807)}|{String.substring(s, 3, -9)}|{String.substring("", 0, 1)}]");
    Output.printLine("empty needle {String.indexOf(s, "") ?? -1} {String.lastIndexOf(s, "") ?? -1} {String.indexOf(s, "z") ?? -1}");
    string w = "a😀b";
    Output.printLine("{String.length(w)} {String.indexOf(w, "b") ?? -1} [{String.substring(w, 1, 1)}] {String.length("")}");
    Output.printLine("{s.length()} {w.length() + 1} {String.length("ñu")} {"日本語".substring(1, 1)} {"añb".indexOf("b") ?? -1} {"añbñ".lastIndexOf("ñ") ?? -1}");
    // ASCII text takes PHP's `substr` path in the helper: the same clamping rules.
    string h = "hello";
    Output.printLine("[{String.substring(h, -9, 2)}|{String.substring(h, 2, -9)}|{String.substring(h, 9, 1)}|{String.substring(h, 1, 9223372036854775807)}|{String.substring(h, -2, -1)}]");
}"#,
        "length=10\nindexOf=4\nlastIndexOf=8\nafter=latte\nhead=café\n[la|fé||caf|latte||]\nempty needle 0 10 -1\n3 2 [😀] 0\n10 4 2 本 2 3\n[he|||ello|l]\n",
        "text_indices_codepoints",
    );
}

/// DEC-561 — a bcrypt hash faults on every leg (PHP's `password_verify` would have verified it).
#[test]
fn dec561_bcrypt_hash_faults_also_fault_on_php() {
    agree_err_php(
        r#"import Core.Output; import Core.Cryptography; #[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine("{Cryptography.verifyPassword("secret", "$2y$10$abcdefghijklmnopqrstuuABCDEFGHIJKLMNOPQRSTUVWXYZ01234")}"); }"#,
    );
}

/// Audit F1 (2026-10-06): `a ?? b` is `T?` whenever `b` may itself be null — a second optional, a `null`
/// literal, an unresolved operand (`o?.s`), or a chained `??` ending in one. The transpiler typed it as
/// `a`'s peeled `string` (DEC-557 round 5), so `==` took the strict path and its `(string)` cast turned
/// a runtime `null` into `""`: PHP answered `false true true` where both native legs said `true false
/// true`. Every shape below is all-null first, then null against `""`, then a non-null match.
#[test]
fn coalesce_with_a_nullable_default_compares_equal_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
class Named { constructor(public string? s) {} }
function pick(string? a, string? b, string? c): bool { return (a ?? b) == c; }
function viaNull(string? a, string? c): bool { return (a ?? null) == c; }
function viaSafe(string? a, Named? o, string? c): bool { return (a ?? o?.s) == c; }
function chained(string? a, string? b, string? c, string? d): bool { return (a ?? b ?? c) == d; }
function differ(string? a, string? b, string? c): bool { return (a ?? b) != c; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("{pick(null, null, null)} {pick(null, null, \"\")} {pick(\"x\", null, \"x\")}");
    Output.printLine("{viaNull(null, null)} {viaNull(null, \"\")} {viaNull(\"x\", \"x\")}");
    Output.printLine("{viaSafe(null, new Named(null), null)} {viaSafe(null, new Named(null), \"\")} {viaSafe(null, new Named(\"y\"), \"y\")}");
    Output.printLine("{chained(null, null, null, null)} {chained(null, null, null, \"\")} {chained(null, null, \"z\", \"z\")}");
    Output.printLine("{differ(null, null, null)} {differ(null, null, \"\")} {differ(\"x\", null, \"x\")}");
}"#,
        "true false true\ntrue false true\ntrue false true\ntrue false true\nfalse true false\n",
        "coalesce_with_a_nullable_default",
    );
}

/// Audit-fix panel P0-1 and completeness P1 (2026-10-06): the F1 fix first wrapped EVERY kind behind a `??`
/// with an unresolved default, which hid a list/map/tuple from the index, native-bind, `var` and
/// match-binding kind sites (PHP printed `3` for `3.00`, or died with a TypeError). It also missed a
/// `string | null` default, because the `null` type kinded as a class. Only a SCALAR is wrapped now, and
/// `null` kinds as `Other`. The last line pins a side effect of the operand peel: arithmetic on
/// `Box<decimal>.v` goes through the decimal helpers (PHP printed `3 2.5 -1.5` before).
#[test]
fn coalesce_over_an_unresolved_default_keeps_structural_kinds_on_every_leg() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
class Box<T> { constructor(public T v) {} }
function eqIndex(List<decimal>? xs, List<decimal>? zs, bool c): bool {
    return (xs ?? match (c) { true => [1.50d], default => [2.5d] })[0] == (zs ?? match (c) { true => [1.5d], default => [2.50d] })[0];
}
function viaIndex(List<decimal>? xs, bool c): decimal { return (xs ?? match (c) { true => [1.50d], default => [2.5d] })[0] * 2; }
function viaMap(Map<string, decimal>? m, bool c): decimal { return (m ?? match (c) { true => ["k" => 1.50d], default => ["k" => 2.5d] })["k"] * 2; }
function viaReverse(List<decimal>? xs, bool c): decimal { return List.reverse(xs ?? match (c) { true => [1.50d, 0.25d], default => [2.5d] })[0] * 2; }
function viaMatchBind(List<decimal>? xs, bool c): decimal { return match (xs ?? match (c) { true => [1.50d], default => [2.5d] }) { ys => ys[0] * 3 }; }
function viaTuple((name: string, amt: decimal)? t, bool c): decimal { return (t ?? match (c) { true => (name: "a", amt: 1.25d), default => (name: "b", amt: 2.5d) }).amt * 2; }
function viaUnion(string? a, string | null b, string? c): bool { return (a ?? b) == c; }
function viaVar(string? a, string? b, string? c): bool { var x = a ?? b; return x == c; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    List<decimal>? none = null;
    bool c = true;
    var ys = none ?? match (c) { true => [1.50d], default => [2.5d] };
    Output.printLine("{ys[0] * 2} {ys[0] + 1} {ys[0] == 1.5d}");
    Output.printLine("{eqIndex(null, null, true)} {viaIndex(null, true)} {viaMap(null, true)} {viaReverse(null, true)} {viaMatchBind(null, true)} {viaTuple(null, true)}");
    Output.printLine("{viaUnion(null, null, null)} {viaUnion(null, null, \"\")} {viaVar(null, null, null)} {viaVar(null, null, \"\")}");
    Box<decimal> bx = new Box(1.50d);
    Output.printLine("{bx.v * 2} {bx.v + 1} {-bx.v}");
}"#,
        "3.00 2.50 true\ntrue 3.00 3.00 0.50 4.50 2.50\ntrue false true false\n3.00 2.50 -1.50\n",
        "coalesce_over_an_unresolved_default",
    );
}

/// Re-check after panel round 5 (2026-10-08): in a context with NO instance, a bare name shared by a
/// field and a top-level function is the function — the tree-walker (the oracle) runs it. The VM gave
/// every static method a receiver slot and read the field (`cannot read .k on unit`), and the PHP leg
/// emitted `$this->k` inside a `static function`.
#[test]
fn a_function_named_like_a_field_in_a_static_method_byte_identical() {
    agree_out_php(
        "import Core.Output;
function k(): int { return 5; }
function apply(() => int f): int { return f(); }
class C {
    int k = 9;
    static function s(): int { return apply(k); }
    static function l(): int { return apply(function() => apply(k)); }
}
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(\"{C.s()} {C.l()}\"); }",
        "5 5\n",
        "static_method_fn_named_like_field",
    );
}

/// Same re-check: a non-literal static initializer runs in the class-static `main`'s frame, which the
/// VM compiled with the entry class's fields, so `apply(k)` read the entry class's field `k`.
#[test]
fn a_function_named_like_a_field_in_a_static_initializer_byte_identical() {
    for (label, entry_fields, init_fields) in [
        ("static_init_fn_named_like_entry_field", "int k = 9;", ""),
        ("static_init_fn_named_like_own_field", "", "int k = 9;"),
    ] {
        agree_out_php(
            &format!(
                "import Core.Output;
function k(): int {{ return 5; }}
function apply(() => int f): int {{ return f(); }}
class C {{ {init_fields} static int s = apply(k); }}
class E {{
    {entry_fields}
    #[Entry(kind: EntryKind.Cli)] static function main(): void {{ Output.printLine(\"{{C.s}}\"); }}
}}"
            ),
            "5\n",
            label,
        );
    }
}

/// Same re-check: a STATIC field is never a bare name (the checker types `k` as the function), but the
/// PHP leg counted statics as instance fields and emitted `$this->k`.
#[test]
fn a_function_named_like_a_static_field_byte_identical() {
    agree_out_php(
        "import Core.Output;
function k(): int { return 5; }
function apply(() => int f): int { return f(); }
class C {
    static int k = 1;
    const int K = 2;
    function m(): int { return apply(k); }
}
#[Entry(kind: EntryKind.Cli)] function main() -> void { Output.printLine(\"{new C().m()} {C.k} {C.K}\"); }",
        "5 1 2\n",
        "static_field_fn_named_like_field",
    );
}

/// TRANSPILE-WITH-CALL (plan row 4b): a method call or field read directly on a `with` result. The
/// backends always ran it; the PHP leg emitted `clone(…)->d()`, a PHP 8.5 parse error.
#[test]
fn clone_with_as_a_receiver_agrees_on_every_leg() {
    agree_out_php(
        "import Core.Output; class P { constructor(public int x) {} function d(): int { return this.x * 2; } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { P p = new P(1); int a = p with { x = 5 }.d(); \
         int b = (p with { x = 6 }).x; Output.printLine(\"{a} {b} {p.x}\"); }",
        "10 6 1\n",
        "clone_with_as_a_receiver",
    );
}

// ── VM-WITH-STATIC-CLASS (plan row 4b step 2) ─────────────────────────────────────────────────────
// The VM used to pick a `with` target and a property hook at COMPILE time from the receiver's
// compiler type; the tree-walker (the oracle) and PHP use the RUNTIME class. Each program below
// split the legs on the pre-fix binary; the expected text is the oracle's output.
const VWSC_ANIMAL: &str = "open class Animal { constructor(public string name) {} \
    open function kind(): string { return \"animal\"; } }";

#[test]
fn vm_with_through_a_supertype_keeps_the_runtime_class() {
    agree_out_php(
        &format!("import Core.Output; {VWSC_ANIMAL} class Dog extends Animal {{ function kind(): string {{ return \"dog\"; }} }} \
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Animal a = new Dog(\"q\"); Animal b = a with {{ name = \"z\" }}; \
         Output.printLine(\"{{b.kind()}} {{b.name}} {{a.name}}\"); }}"),
        "dog z q\n",
        "vwsc_with_supertype",
    );
}

#[test]
fn vm_hook_read_through_a_supertype_runs_the_hook() {
    agree_out_php(
        &format!("import Core.Output; {VWSC_ANIMAL} class Dog extends Animal {{ string name {{ get => \"hooked\"; }} }} \
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Dog d = new Dog(\"d\"); Animal a = d; \
         Output.printLine(\"{{d.name}} {{a.name}}\"); }}"),
        "hooked hooked\n",
        "vwsc_hook_supertype",
    );
}

#[test]
fn vm_hook_read_on_an_untyped_receiver_runs_the_hook() {
    agree_out_php(
        &format!("import Core.Output; import Core.Result; {VWSC_ANIMAL} class Dog extends Animal {{ string name {{ get => \"hooked\"; }} }} \
         function get(): Result<Dog, string> {{ return new Result.Success(new Dog(\"d\")); }} \
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ string s = match (get()) {{ Result.Success(c) => c.name, Result.Failure(e) => e }}; \
         Dog e = null ?? new Dog(\"e\"); Output.printLine(\"{{s}} {{(null ?? new Dog(\"e\")).name}} {{e.name}}\"); }}"),
        "hooked hooked hooked\n",
        "vwsc_hook_untyped",
    );
}

#[test]
fn vm_hook_only_property_on_an_untyped_receiver_compiles_and_runs() {
    agree_out_php(
        "import Core.Output; import Core.Result; class Cat { constructor(public string tag) {} string name { get => \"cat:\" + this.tag; } } \
         function get(): Result<Cat, string> { return new Result.Success(new Cat(\"x\")); } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { string s = match (get()) { Result.Success(c) => c.name, Result.Failure(e) => e }; \
         Output.printLine(\"{s} {(null ?? new Cat(\"z\")).name}\"); }",
        "cat:x cat:z\n",
        "vwsc_hook_only",
    );
}

#[test]
fn vm_with_on_an_untyped_receiver_compiles_and_keeps_the_runtime_class() {
    agree_out_php(
        &format!("import Core.Output; import Core.Result; {VWSC_ANIMAL} class Dog extends Animal {{ function kind(): string {{ return \"dog\"; }} }} \
         function get(): Result<Dog?, string> {{ Dog? d = new Dog(\"r\"); return new Result.Success(d); }} \
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Animal x = (null ?? new Dog(\"q\")) with {{ name = \"z\" }}; \
         string s = match (get()) {{ Result.Success(c) => ((c ?? new Dog(\"n\")) with {{ name = \"y\" }}).kind(), Result.Failure(e) => e }}; \
         Output.printLine(\"{{x.kind()}} {{x.name}} {{s}}\"); }}"),
        "dog z dog\n",
        "vwsc_with_untyped",
    );
}

#[test]
fn null_coalesce_class_rhs_null_path_runs_the_hook() {
    agree_out_php(
        "import Core.Output; import Core.Result; open class Animal { constructor(public string name) {} } \
         class Dog extends Animal { string name { get => \"hooked\"; } } \
         function get(): Result<Animal?, string> { Animal? a = null; return new Result.Success(a); } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { \
         string s = match (get()) { Result.Success(v) => (v ?? new Dog(\"d\")).name, Result.Failure(e) => e }; Output.printLine(s); }",
        "hooked\n",
        "null_coalesce_class_rhs_null_path",
    );
}

/// A write through a supertype runs the runtime class's setter, and (DEC-571 RULED (a), plan row 4f,
/// SET-HOOK-DURING-CONSTRUCTION) so does the parent constructor's promoted assignment: `set:d` at
/// construction on every leg, as PHP prints it. Until row 4f this test pinned the native legs'
/// missing `set:d` line.
#[test]
fn vm_hook_write_through_a_supertype_runs_the_setter() {
    let src = with_pkg(
        "import Core.Output; open class Animal { constructor(public mutable string name) {} } \
         class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog(\"d\"); Animal a = d; a.name = \"w\"; \
         Output.printLine(\"{d.name} {a.name}\"); }",
    );
    let tree = cmd_treewalk(&src);
    let vm = cmd_run(&src);
    assert_eq!(tree, vm, "interp vs VM for vwsc_hook_write_supertype");
    assert_eq!(
        tree.as_deref(),
        Ok("set:d\nset:w\nhooked hooked\n"),
        "oracle output"
    );
    if let Some(php) = php_or_gate("vwsc_hook_write_supertype") {
        let php_src = cli::cmd_transpile(&src).expect("transpile ok");
        assert_eq!(
            run_php(&php, &php_src, "vwsc_hook_write_supertype"),
            "set:d\nset:w\nhooked hooked\n",
            "PHP leg"
        );
    }
}

/// DEC-571 RULED (a) (SET-HOOK-DURING-CONSTRUCTION, audit plan row 4f): a subclass's set hook runs for
/// the parent constructor's promoted assignment and for `with`, on every leg, as PHP runs it — at
/// construction after the promotion and before the parent's body, through a grandchild that inherits
/// the hook, through a supertype-typed `with`, and with every `with` override evaluated before any
/// setter runs (`clone($o, [...])`). Before the fix the native legs wrote the slot and printed no
/// `set:` line. Every expected string is PHP 8.6's.
#[test]
fn a_subclass_set_hook_runs_at_construction_and_with_on_every_leg() {
    let hooks = "open class Animal { constructor(public mutable string name, public mutable int n) { Output.printLine(\"body\"); } } \
         open class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
         class Puppy extends Dog {} \
         function ev(string s): string { Output.printLine(\"eval:{s}\"); return s; } \
         function evn(int i): int { Output.printLine(\"evaln:{i}\"); return i; } ";
    let cases: &[(&str, &str, &str)] = &[
        (
            "Dog d = new Dog(\"d\", 1); Output.printLine(\"{d.name} {d.n}\");",
            "set:d\nbody\nhooked 1\n",
            "sethook_ctor",
        ),
        (
            "Puppy p = new Puppy(\"p\", 1); Output.printLine(p.name);",
            "set:p\nbody\nhooked\n",
            "sethook_ctor_grandchild",
        ),
        (
            "Dog d = new Dog(\"d\", 1); Dog e = d with { name = ev(\"x\"), n = evn(2) }; Output.printLine(\"{e.name} {e.n} {d.n}\");",
            "set:d\nbody\neval:x\nevaln:2\nset:x\nhooked 2 1\n",
            "sethook_with_order",
        ),
        (
            "Animal a = new Puppy(\"p\", 1); Animal e = a with { n = evn(3), name = ev(\"y\") }; Output.printLine(\"{e.name} {e.n}\");",
            "set:p\nbody\nevaln:3\neval:y\nset:y\nhooked 3\n",
            "sethook_with_supertype",
        ),
        (
            "Animal a = new Animal(\"a\", 1); Animal e = a with { name = ev(\"z\") }; Output.printLine(\"{e.name} {a.name}\");",
            "body\neval:z\nz a\n",
            "sethook_with_unhooked_runtime_class",
        ),
        (
            "Dog d = new Dog(\"d\", 1); var f = function(Dog a, Dog b): string => a.name + b.name; \
             Output.printLine(f(d with { name = ev(\"a\") }, d with { name = ev(\"b\") }));",
            "set:d\nbody\neval:a\nset:a\neval:b\nset:b\nhookedhooked\n",
            "sethook_two_with_in_one_expression",
        ),
        (
            "Puppy p = new Puppy(\"p\", 1); Puppy e = p with { name = ev(\"x\") }; Output.printLine(e.name);",
            "set:p\nbody\neval:x\nset:x\nhooked\n",
            "sethook_with_exact_class_inheriting_the_hook",
        ),
    ];
    for (body, expected, label) in cases {
        agree_out_php(
            &format!(
                "import Core.Output; {hooks}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}"
            ),
            expected,
            label,
        );
    }
    // The same construction-time writes: an explicit `parent.constructor(..)`, a parent field
    // initializer and a hook from a `use`d trait each run the setter; a setter that faults at
    // construction faults on every leg.
    let more: &[(&str, &str, &str)] = &[
        (
            "open class Animal { constructor(public mutable string name) { Output.printLine(\"body\"); } } \
             class Dog extends Animal { constructor(string n) { Output.printLine(\"pre\"); parent.constructor(n); Output.printLine(\"post\"); } \
             string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog(\"d\"); Output.printLine(d.name); }",
            "pre\nset:d\nbody\npost\nhooked\n",
            "sethook_explicit_parent_call",
        ),
        (
            "open class Animal { mutable string name = \"init\"; } \
             class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog(); Animal a = new Animal(); Output.printLine(\"{d.name} {a.name}\"); }",
            "set:init\nhooked init\n",
            "sethook_field_initializer",
        ),
        (
            "trait T { string name { get => \"trait\"; set(string v) { Output.printLine(\"tset:{v}\"); } } } \
             open class Animal { constructor(public mutable string name) {} } class Dog extends Animal { use T; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog(\"d\"); Dog e = d with { name = \"w\" }; Output.printLine(e.name); }",
            "tset:d\ntset:w\ntrait\n",
            "sethook_trait_hook",
        ),
        // An exact class with no hook keeps the plain `with` while another class hooks the name.
        (
            "open class Animal { constructor(public mutable string name) {} } \
             class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             class Cat extends Animal {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Cat c = new Cat(\"c\"); Cat e = c with { name = \"k\" }; Output.printLine(\"{e.name} {c.name}\"); }",
            "k c\n",
            "sethook_exact_unhooked_with",
        ),
        // A constant field value applies before the promoted parameter's setter runs: what it stores stays.
        (
            "open class Animal { constructor(public mutable string name) {} } \
             class Dog extends Animal { mutable string log = \"init\"; string name { get => this.log; set(string v) { this.log = \"set:\" + v; } } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog(\"d\"); Output.printLine(d.name); }",
            "set:d\n",
            "sethook_before_initializers",
        ),
        // The hook two levels below an explicit `parent.constructor` call.
        (
            "open class A { constructor(public mutable string name) { Output.printLine(\"body\"); } } \
             open class B extends A { constructor(string n) { Output.printLine(\"pre\"); parent.constructor(n); Output.printLine(\"post\"); } } \
             class C extends B { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(\"c\"); Output.printLine(c.name); }",
            "pre\nset:c\nbody\npost\nhooked\n",
            "sethook_two_levels_below_explicit_parent",
        ),
        // A promoted parameter's default, omitted at `new`, goes through the setter too.
        (
            "open class Animal { constructor(public mutable string name = \"dflt\", public mutable int n = 3) { Output.printLine(\"body\"); } } \
             class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog(); Dog e = new Dog(\"x\"); Output.printLine(\"{d.name} {d.n} {e.n}\"); }",
            "set:dflt\nbody\nset:x\nbody\nhooked 3 3\n",
            "sethook_promoted_default_omitted",
        ),
    ];
    for (src, expected, label) in more {
        agree_out_php(&format!("import Core.Output; {src}"), expected, label);
    }
    agree_err_php(
        "import Core.Output; open class Animal { constructor(public mutable int n) {} } \
         class Dog extends Animal { int n { get => 1; set(int v) { int z = 10 / v; Output.printLine(\"{z}\"); } } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Dog(0); Output.printLine(\"{d.n}\"); }",
    );
}

/// DEC-572 RULED (a) (defect HOOK-INHERITANCE, plan row 4e): a property hook is inherited like a
/// method, per accessor, on every leg — through an exact subclass (compile-time hook path), a
/// parent-typed receiver (runtime-class path), a three-level chain, a `use`d trait on the parent,
/// a second parent, compound assignment, and a hot loop. Before the fix the native legs read the
/// stored field (`p p p`), faulted `no field label on Puppy`, or silently dropped a write that PHP
/// sends through the inherited setter. Every expected string is PHP's.
/// LIST-DECIMAL-ORDER (DEC-604, DEC-631): a list of decimals sorts and folds by value on every leg. The
/// native comparator had no decimal arm (the list kept its input order) and PHP compared the strings
/// with `strcmp`; a `minBy`/`maxBy` key declared `decimal` had both faults too.
#[test]
fn a_list_of_decimals_orders_by_value_on_every_leg() {
    agree_out_php(
        "import Core.Output; import Core.List; import Core.String; \
         #[Entry(kind: EntryKind.Cli)] function main(): void { \
         List<decimal> xs = [10.5d, 9.25d, 100d, -2d, 9.3d, 9007199254740993.00d, 9007199254740992.50d]; \
         Output.printLine(String.join(List.map(List.sort(xs), function(decimal d): string { return \"{d}\"; }), \" \")); \
         Output.printLine(String.join(List.map(List.sortDescending(xs), function(decimal d): string { return \"{d}\"; }), \" \")); \
         Output.printLine(\"{List.min(xs) ?? 0d} {List.max(xs) ?? 0d}\"); \
         List<string> ws = [\"aa\", \"b\", \"cccc\"]; \
         string lo = List.minBy(ws, function(string w): decimal { return 12.0d - w.length() * 1.5d; }) ?? \"\"; \
         string hi = List.maxBy(ws, function(string w): decimal { return 12.0d - w.length() * 1.5d; }) ?? \"\"; \
         Output.printLine(\"{lo} {hi}\"); \
         List<decimal> tie = [1.50d, 1.5d, 1.500d]; Output.printLine(String.join(List.map(List.sort(tie), function(decimal d): string { return \"{d}\"; }), \" \")); }",
        "-2 9.25 9.3 10.5 100 9007199254740992.50 9007199254740993.00\n9007199254740993.00 9007199254740992.50 100 10.5 9.3 9.25 -2\n-2 9007199254740993.00\ncccc b\n1.50 1.5 1.500\n",
        "list_dec_order",
    );
    // The key as a named function, and the method-call forms.
    agree_out_php(
        "import Core.Output; import Core.List; import Core.String; \
         function key(string w): decimal { return 12.0d - w.length() * 1.5d; } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { \
         List<string> ws = [\"aa\", \"b\", \"cccc\"]; List<decimal> xs = [10.5d, 9.25d, 100d]; \
         string lo = List.minBy(ws, key) ?? \"\"; string hi = List.maxBy(ws, key) ?? \"\"; \
         string nr = List.minBy(ws, function(string w) => 12.0d - w.length() * 1.5d) ?? \"\"; \
         decimal w = 1.0d; string sh = List.minBy([\"b\", \"aa\"], function(string w) => w) ?? \"\"; \
         decimal pk = List.minBy(xs, function(decimal p) => p) ?? 0d; \
         Output.printLine(\"{lo} {hi} {xs.min() ?? 0d} {xs.max() ?? 0d} {xs.sort()[0]} {nr} {sh} {w} {pk}\"); }",
        "cccc b 9.25 100 9.25 cccc aa 1.0 9.25\n",
        "list_dec_order_ref",
    );
}

/// DEC-631 (DECIMAL-ORDER, DECIMAL-EQ-PRECISION): two decimals compare exactly on every leg. PHP read their
/// bcmath strings as floats under `<` and `==`, so values past a double's precision (the integer part above
/// 2^53, or digits past ~15) compared wrong on the PHP leg; a typed decimal comparison now goes through `bccomp`.
#[test]
fn decimal_comparisons_are_exact_on_every_leg() {
    let body = "decimal big = 9007199254740992.00d; decimal big1 = 9007199254740993.00d; \
        decimal a = 1.0000000000000000001d; decimal b = 1.0000000000000000002d; \
        decimal n = -9007199254740993.5d; decimal m = -9007199254740993.25d; \
        Output.printLine(\"{big < big1} {big1 > big} {big <= big1} {big1 >= big} {big1 < big} {big > big1}\"); \
        Output.printLine(\"{a == b} {a != b} {a < b} {a == a} {1.50d == 1.5d} {1.50d != 1.5d} {1.50d <= 1.5d}\"); \
        Output.printLine(\"{n < m} {m < n} {n == m} {0.0d == -0.0d} {-0.10d < 0.1d}\");";
    agree_out_php(
        &format!(
            "import Core.Output; #[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}"
        ),
        "true true true true false false\nfalse true true true true false true\ntrue false false true true\n",
        "dec_cmp_exact",
    );
    // Operands whose decimal kind comes from a field, a method, an index, a sum, an optional, an
    // int beside a decimal, or a function parameter; a null `decimal?` side stays equal only to null.
    agree_out_php(
        "import Core.Output; class M { constructor(public decimal a) {} function get(): decimal { return this.a; } } \
         function lt(decimal a, decimal b): bool { return a < b; } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { \
         M x = new M(9007199254740992.00d); M y = new M(9007199254740993.00d); List<decimal> xs = [x.a, y.a]; \
         decimal? a = 1.0000000000000000001d; decimal? b = 1.0000000000000000002d; decimal? n = null; \
         Output.printLine(\"{x.a < y.a} {x.get() < y.get()} {xs[0] < xs[1]} {(x.a + 0.0d) < y.a} {x.a == y.a}\"); \
         Output.printLine(\"{a == b} {(a ?? 0.0d) < (b ?? 0.0d)} {a == n} {n == n} {a != n}\"); \
         Output.printLine(\"{y.a > 9007199254740992} {1 < 1.5d} {lt(y.a, x.a)} {lt(x.a, y.a)}\"); }",
        "true true true true false\nfalse true false true true\ntrue true false true\n",
        "dec_cmp_shapes",
    );
    // The comparison only in another package's method and field initializer: the namespaced call resolves.
    let entry = write_plain_project(
        "dec_cmp_xpkg",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.Gauge;\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { Gauge g = new Gauge(9007199254740993.00d); Output.printLine(\"{g.over(9007199254740992.00d)} {g.same(9007199254740993.000d)} {g.flag}\"); }\n",
            ),
            (
                "Lib/Gauge.phg",
                "package Lib;\nclass Gauge {\n    public bool flag = 9007199254740992.00d < 9007199254740993.00d;\n    constructor(public decimal v) {}\n    public function over(decimal x): bool { return this.v > x; }\n    public function same(decimal x): bool { return this.v == x; }\n}\n",
            ),
        ],
    );
    project_agrees_php(&entry, "true true true\n", "dec_cmp_xpkg");
}

/// OWN-TRAIT-HOOK-SPLIT: a class's own hook wins over the hook of the same name its `use`d trait declares, as an
/// own method wins over a trait's (the oracle's rule). The VM registered the trait's last, so it ran the trait's;
/// PHP refused the composition. Getter and setter, and a plain class beside a multi-parent one.
#[test]
fn a_class_hook_wins_over_its_traits_hook_on_every_leg() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "trait T { int label { get => 7; } } class A { use T; int label { get => 1; } } ",
            "Output.printLine(\"{new A().label}\");",
            "1\n",
            "othook_get",
        ),
        (
            "trait T { mutable int store = 0; int v { get => this.store + 100; set(int x) { this.store = x + 100; } } } \
             class A { use T; int v { get => this.store; set(int x) { this.store = x; } } } ",
            "A a = new A(); a.v = 5; Output.printLine(\"{a.v} {a.store} {a.v + 1}\");",
            "5 5 6\n",
            "othook_get_set",
        ),
        (
            "trait T { int label { get => 7; } } open class A { use T; int label { get => 1; } } open class B {} \
             class C extends A, B {} class P { use T; } ",
            "Output.printLine(\"{new C().label} {new A().label} {new P().label}\");",
            "1 1 7\n",
            "othook_through_a_parent",
        ),
    ];
    for (decls, body, expected, label) in cases {
        agree_out_php(
            &format!(
                "import Core.Output; {decls}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}"
            ),
            expected,
            label,
        );
    }
}

#[test]
fn hooks_are_inherited_like_methods() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "import Core.Output; open class Animal { constructor(public mutable string name) {} } \
             open class Dog extends Animal { string name { get => \"hooked\"; } } class Puppy extends Dog {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Puppy p = new Puppy(\"p\"); Animal a = p; Dog d = p; \
             Dog c = new Dog(\"c\"); Output.printLine(\"{p.name} {a.name} {d.name} {c.name}\"); }",
            "hooked hooked hooked hooked\n",
            "hookinh_read_over_stored",
        ),
        (
            "import Core.Output; open class Dog { string label { get => \"L\"; } } class Puppy extends Dog {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Puppy(); Puppy p = new Puppy(); \
             Output.printLine(\"{d.label} {p.label} {new Dog().label}\"); }",
            "L L L\n",
            "hookinh_hook_only_read",
        ),
        (
            "import Core.Output; open class Dog { constructor(public mutable int raw) {} \
             int label { get => this.raw; set(int v) { this.raw = v * 10; } } } class Puppy extends Dog {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Puppy(1); d.label = 5; \
             Puppy p = new Puppy(1); p.label = 6; Dog e = new Dog(1); e.label = 7; \
             Output.printLine(\"{d.raw} {p.raw} {e.raw} {p.label}\"); }",
            "50 60 70 60\n",
            "hookinh_write_setter",
        ),
        (
            "import Core.Output; open class Dog { constructor(public mutable int raw) {} \
             int label { get => this.raw; set(int v) { this.raw = v * 10; } } } \
             class Pup extends Dog { int label { get => this.raw + 1; } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Dog d = new Pup(1); d.label = 5; \
             Output.printLine(\"{d.raw} {d.label}\"); }",
            "50 51\n",
            "hookinh_override_get_inherit_set",
        ),
        (
            "import Core.Output; open class Dog { constructor(public mutable int raw) {} \
             int label { get => this.raw; set(int v) { this.raw = v * 10; } } } \
             open class Pup extends Dog {} class Tiny extends Pup {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Tiny t = new Tiny(1); t.label = 4; Dog d = t; Pup p = t; \
             Output.printLine(\"{t.label} {d.label} {p.label} {t.raw}\"); }",
            "40 40 40 40\n",
            "hookinh_three_levels",
        ),
        (
            "import Core.Output; trait Lab { mutable int store = 3; \
             int label { get => this.store * 2; set(int v) { this.store = v + 100; } } } \
             open class Dog { use Lab; } class Pup extends Dog {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Pup p = new Pup(); Dog d = p; \
             Output.printLine(\"{p.label} {d.label}\"); p.label = 1; Output.printLine(\"{p.store} {d.label}\"); }",
            "6 6\n101 202\n",
            "hookinh_trait_on_parent",
        ),
        (
            "import Core.Output; open class A { constructor(public mutable int raw) {} int label { get => this.raw + 1; } } \
             open class B { function other(): int { return 0; } } class C extends A, B {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(4); A a = c; Output.printLine(\"{c.label} {a.label}\"); }",
            "5 5\n",
            "hookinh_second_parent",
        ),
        (
            "import Core.Output; open class Dog { constructor(public mutable int raw) {} \
             int label { get => this.raw; set(int v) { this.raw = v * 10; } } } class Pup extends Dog {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Pup p = new Pup(1); p.label += 2; Dog d = p; \
             d.label += 1; Output.printLine(\"{p.raw}\"); }",
            "310\n",
            "hookinh_compound_assign",
        ),
        (
            "import Core.Output; open class Dog { constructor(public mutable int raw) {} int label { get => this.raw; } } \
             class Pup extends Dog { string tag { get => \"t\"; } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Pup p = new Pup(7); Dog d = p; \
             Output.printLine(\"{p.label} {p.tag} {d.label}\"); }",
            "7 t 7\n",
            "hookinh_own_unrelated_hook",
        ),
        (
            "import Core.Output; open class Dog { constructor(public mutable int raw) {} int label { get => this.raw + 1; } } \
             class Pup extends Dog {} \
             function hot(Dog d): int { mutable int s = 0; mutable int i = 0; while (i < 1000) { s = s + d.label; i = i + 1; } return s; } \
             function hotP(Pup d): int { mutable int s = 0; mutable int i = 0; while (i < 1000) { s = s + d.label; i = i + 1; } return s; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{hot(new Pup(2))} {hotP(new Pup(3))} {hot(new Dog(1))}\"); }",
            "3000 4000 2000\n",
            "hookinh_hot_loop",
        ),
    ];
    for (src, want, label) in cases {
        agree_out_php(src, want, label);
    }

    // A subclass cannot store a field where its parent has a hook.
    let shadow = with_pkg(
        "open class Dog { int label { get => 4; } } class Pup extends Dog { constructor(public int label) {} } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { }",
    );
    for out in [cmd_run(&shadow), cmd_treewalk(&shadow)] {
        let e = out.expect_err("refused");
        assert!(e.contains("[E-HOOK-DUP]"), "{e}");
    }
}

/// A backed enum's `.value` stays `EnumValue` when some class has a hook-only `value` property:
/// the hook gate is per receiver class, and an enum has no hook (panel round 1, P0 on the frozen
/// row-4b commit: the VM compiled `c.value` to `CallMethod(value$get)` and faulted).
#[test]
fn backed_enum_value_ignores_an_unrelated_hook_only_value_property() {
    agree_out_php(
        "import Core.Output; enum Color: string { Red = \"r\", Blue = \"b\" } \
         class Box { constructor(public int v) {} string value { get => \"boxed\"; } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { Color c = Color.from(\"r\"); \
         Output.printLine(c.value); Output.printLine(new Box(1).value); }",
        "r\nboxed\n",
        "vwsc_enum_value_hook",
    );
}

/// Panel round 2 (safety F2): behind a receiver the compiler cannot type (an erased `Result`
/// binder, `null ?? …`), a backed enum's `.value` reaches `GetFieldOrHook` when some class hooks
/// `value`; it must read the backing as `EnumValue` does, not fault `cannot read .value on enum`.
#[test]
fn backed_enum_value_through_an_untyped_receiver_reads_the_backing() {
    agree_out_php(
        "import Core.Output; import Core.Result; enum Color: string { Red = \"r\", Blue = \"b\" } \
         class K { string value { get => \"hook\"; } } \
         function pick(): Result<Color?, string> { Color? c = null; return new Result.Success(c); } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { Color? m = null; \
         Output.printLine((m ?? Color.from(\"r\")).value); Output.printLine(new K().value); \
         string s = match (pick()) { Result.Success(v) => (v ?? Color.from(\"b\")).value, Result.Failure(e) => e }; \
         Output.printLine(s); }",
        "r\nhook\nb\n",
        "vwsc_enum_value_untyped",
    );
}

/// Panel round 3 (safety F2, pre-existing): with NO class declaring a `value` field or hook, a
/// backed enum's `.value` behind a receiver the compiler cannot type (`m ?? …`, a Result binder) was
/// a VM compile error (`unknown field value`) while the tree-walker read the backing. An untyped
/// `.value` whose name is no field anywhere can only be a backed enum, so it lowers to `EnumValue`.
#[test]
fn backed_enum_value_through_an_untyped_receiver_with_no_value_member_anywhere() {
    agree_out_php(
        "import Core.Output; import Core.Result; enum Color: string { Red = \"r\", Blue = \"b\" } \
         function pick(): Result<Color?, string> { Color? c = null; return new Result.Success(c); } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { Color? m = null; \
         Output.printLine((m ?? Color.from(\"r\")).value); \
         string s = match (pick()) { Result.Success(v) => (v ?? Color.from(\"b\")).value, Result.Failure(e) => e }; \
         Output.printLine(s); }",
        "r\nb\n",
        "vwsc_enum_value_untyped_no_member",
    );
}

/// Panel round 4 (correctness F2, pre-existing): when some class stores a field or declares a method
/// named `value` (no hook), the name is interned, so an untyped `.value` compiles to `GetField` — and
/// the VM faulted `cannot read .value on enum` on a backed enum while the tree-walker read the
/// backing. `GetField` of `value` on an enum now reads the backing, as `GetFieldOrHook` does. Also
/// pins the untyped `?.value` form (completeness F7), which shares `emit_field_read`.
#[test]
fn backed_enum_value_through_an_untyped_receiver_beside_a_value_field_or_method() {
    for (member, tag) in [
        (
            "constructor(public int value) {}",
            "vwsc_enum_value_beside_field",
        ),
        (
            "function value(): int { return 1; }",
            "vwsc_enum_value_beside_method",
        ),
    ] {
        agree_out_php(
            &format!(
                "import Core.Output; import Core.Result; enum Color: string {{ Red = \"r\", Blue = \"b\" }} \
                 class K {{ {member} }} \
                 function pick(): Result<Color, string> {{ return new Result.Success(Color.from(\"r\")); }} \
                 function pickn(): Result<Color?, string> {{ Color? c = Color.from(\"b\"); return new Result.Success(c); }} \
                 #[Entry(kind: EntryKind.Cli)] function main(): void {{ \
                 string s = match (pick()) {{ Result.Success(v) => v.value, Result.Failure(e) => e }}; \
                 Output.printLine(s); \
                 string? s2 = match (pickn()) {{ Result.Success(v) => v?.value, Result.Failure(e) => e }}; \
                 Output.printLine(s2 ?? \"-\"); }}"
            ),
            "r\nb\n",
            tag,
        );
    }
}
/// Panel round 5 (completeness F1): the untyped `?.value` form on its two other lowerings — no class
/// names a `value` member (the uninterned name compiles to `EnumValue`, round 3) and a class HOOKS
/// `value` (`GetFieldOrHook`, round 2). The round-4 test above reaches only `GetField`. Both binders
/// also take the null path (`?.` short-circuits, so the fallback prints).
#[test]
fn backed_enum_safe_value_through_an_untyped_receiver_on_every_lowering() {
    for (member, tag) in [
        ("", "vwsc_enum_safe_value_no_member"),
        (
            "class K { string value { get => \"hooked\"; } }",
            "vwsc_enum_safe_value_beside_hook",
        ),
    ] {
        agree_out_php(
            &format!(
                "import Core.Output; import Core.Result; enum Color: string {{ Red = \"r\", Blue = \"b\" }} {member} \
                 function pickn(): Result<Color?, string> {{ Color? c = Color.from(\"b\"); return new Result.Success(c); }} \
                 function pickz(): Result<Color?, string> {{ Color? c = null; return new Result.Success(c); }} \
                 #[Entry(kind: EntryKind.Cli)] function main(): void {{ \
                 string? s = match (pickn()) {{ Result.Success(v) => v?.value, Result.Failure(e) => e }}; \
                 Output.printLine(s ?? \"-\"); \
                 string? z = match (pickz()) {{ Result.Success(v) => v?.value, Result.Failure(e) => e }}; \
                 Output.printLine(z ?? \"-\"); }}"
            ),
            "b\n-\n",
            tag,
        );
    }
}

/// `this` in a trait body is any using class or a subclass of one, so a hook a subclass declares
/// is found at run time — the trait-body form of a base-class method reading `this.name`.
#[test]
fn vm_trait_body_this_read_runs_a_subclass_hook() {
    let src = with_pkg(
        "import Core.Output; trait Tagged { mutable string name = \"stored\"; function tag(): string { return this.name; } } \
         open class Base { use Tagged; } class Sub extends Base { string name { get => \"hooked\"; } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { Base b = new Sub(); Output.printLine(b.name); \
         Output.printLine(b.tag()); }",
    );
    let tree = cmd_treewalk(&src);
    assert_eq!(tree, cmd_run(&src), "interp vs VM for vwsc_trait_this_hook");
    assert_eq!(tree.as_deref(), Ok("hooked\nhooked\n"), "oracle output");
}

#[test]
fn vm_with_evaluates_overrides_in_source_order() {
    agree_out_php(
        "import Core.Output; class P { constructor(public int x, public int y) {} } \
         function f(string tag, int v): int { Output.printLine(tag); return v; } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { P p = new P(1, 2); \
         P q = p with { y = f(\"y\", 9), x = f(\"x\", 8) }; Output.printLine(\"{q.x} {q.y}\"); }",
        "y\nx\n8 9\n",
        "vwsc_with_override_order",
    );
}

/// Invariant 8 (two `with` scratch slots in one expression, and one nested in an override), plus
/// two shapes the same compile-time decision broke: a base-class method reading `this.name` that a
/// subclass hooks, and a `?.` read through the runtime-class path.
#[test]
fn vm_runtime_class_ops_compose_in_one_expression() {
    agree_out_php(
        "import Core.Output; open class Animal { constructor(public string name) {} \
         open function kind(): string { return \"animal\"; } function show(): string { return \"show:\" + this.name; } } \
         class Dog extends Animal { string name { get => \"hooked\"; } function kind(): string { return \"dog\"; } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { Animal a = new Dog(\"q\"); \
         Output.printLine((a with { name = \"x\" }).kind() + \"/\" + (a with { name = \"y\" }).kind()); \
         Animal n = a with { name = (a with { name = \"inner\" }).kind() }; Animal? m = a; \
         Output.printLine(\"{n.kind()} {a.show()} {m?.name ?? \"none\"}\"); }",
        "dog/dog\ndog show:hooked hooked\n",
        "vwsc_compose",
    );
}

/// The runtime-class hook ops cache their lookup per site, keyed on the runtime class. One site
/// (`this.name` in `Animal.tag`) alternately sees a hookless `Animal` and a hooked `Dog`, so a cache
/// that ignored the class would answer the second with the first's result.
#[test]
fn vm_runtime_hook_cache_is_keyed_on_the_runtime_class() {
    agree_out_php(
        "import Core.Output; open class Animal { constructor(public string name) {} \
         function tag(): string { return this.name; } } \
         class Dog extends Animal { string name { get => \"rex\"; } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { List<Animal> xs = [new Animal(\"a\"), new Dog(\"x\"), new Animal(\"b\"), new Dog(\"y\")]; \
         mutable string out = \"\"; for (Animal x in xs) { out = out + x.tag() + \" \"; } Output.printLine(out); }",
        "a rex b rex \n",
        "vwsc_hook_cache_polymorphic",
    );
}

/// TRAIT-BARE-NAME (plan row 4b step 3): with no using class storing `k`, a trait body's bare `k` is
/// the function on every leg. (A using class that stores `k` now makes it `E-BARE-FIELD` — see
/// `src/checker/tests/trait_bare_name.rs`.)
#[test]
fn trait_bare_name_without_a_using_field_is_the_function_on_every_leg() {
    agree_out_php(
        "import Core.Output; function k(): int { return 5; } function apply(() => int f): int { return f(); } \
         trait T { function m(): int { return apply(k); } } class C { use T; int other = 9; } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{new C().m()}\"); }",
        "5\n",
        "trait_bare_name_function",
    );
}

/// DEC-573 RULED (a) (BARE-NAME-SUBCLASS, audit plan row 4g): a bare name is never a field, so one
/// that matches a field only a SUBCLASS stores is the top-level function on every leg, as in PHP. Before
/// the fix the tree-walker read the runtime instance's field (`f` is not a function) from a method or a
/// trait body, and both native legs read it from a parent constructor body the subclass inherits (the
/// VM compiled that body with the subclass's fields).
#[test]
fn a_bare_name_matching_only_a_subclass_field_is_the_function_on_every_leg() {
    let fns = "function k(): int { return 5; } function apply(() => int f): int { return f(); } ";
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "open class C { function m(): int { return apply(k); } } class D extends C { int k = 9; } ",
            "C c = new D(); Output.printLine(\"{c.m()}\");",
            "5\n",
            "bare_name_subclass_method",
        ),
        (
            "trait T { function m(): int { return apply(k); } } open class C { use T; } class D extends C { int k = 9; } ",
            "C c = new D(); Output.printLine(\"{c.m()}\");",
            "5\n",
            "bare_name_subclass_trait",
        ),
        (
            "open class C { constructor() { Output.printLine(\"{apply(k)}\"); } } class D extends C { int k = 9; } ",
            "C c = new D(); Output.printLine(\"ok\");",
            "5\nok\n",
            "bare_name_inherited_ctor_body",
        ),
        (
            "open class C { constructor(public int n) { Output.printLine(\"{apply(k) + n}\"); } } \
             class D extends C { constructor(int x) { parent.constructor(x); } int k = 9; } ",
            "D d = new D(1); Output.printLine(\"{d.n}\");",
            "6\n1\n",
            "bare_name_explicit_parent_ctor_body",
        ),
        (
            "open class C { function m(): int { return apply(k) + k(); } } open class D extends C { int k = 9; } \
             class E extends D {} ",
            "C c = new E(); C d = new C(); Output.printLine(\"{c.m()} {d.m()}\");",
            "10 10\n",
            "bare_name_grandchild_field",
        ),
        // A CALLABLE subclass field: a field-first callee lookup would not fall through on it.
        (
            "open class C { function m(): int { return k() + apply(k); } } \
             class D extends C { () => int k = function(): int { return 9; }; } ",
            "C c = new D(); Output.printLine(\"{c.m()}\");",
            "10\n",
            "bare_name_callable_field",
        ),
    ];
    for (decls, body, expected, label) in cases {
        agree_out_php(
            &format!(
                "import Core.Output; {fns}{decls}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}"
            ),
            expected,
            label,
        );
    }
}

// ── Plan row 4c — statics and composition parity (KNOWN_ISSUES STATIC-COMPOSITION-PARITY) ──

/// Item 3: a multi-parent class whose parent has a static method. The native legs agreed; the PHP leg was fatal (`Cannot make non static method IA::fa() static in class A`) because
/// the synthesized parent interface declared the method non-static. (`B` has a method, not a field:
/// a multi-parent parent's field initializer is item 4.)
#[test]
fn static_method_on_a_decomposed_parent_agrees() {
    agree_out_php(
        "import Core.Output; open class A { static function fa(): int { return 1; } } \
         open class B { function g(): int { return 2; } } class M extends A, B {} \
         #[Entry(kind: EntryKind.Cli)] function main(): void { M m = new M(); \
         Output.printLine(\"{A.fa()} {M.fa()} {m.g()}\"); }",
        "1 1 2\n",
        "row4c_static_method_decomposed_parent",
    );
}

/// KNOWN_ISSUES DECOMPOSED-PARENT-TRAITS (row 4c close round 3) and the trait rows of
/// MI-TRANSPILE-COMPOSITION: a multi-parent class, and every class decomposed for one, keeps the
/// traits it `use`s. The native legs agreed on every case; the transpiled `trait T<A>` and the
/// multi-parent class dropped `c.uses`, so PHP lost the trait's methods, fields and statics (`Call
/// to undefined method M::hi()`, a dynamic property). Collisions between a parent's member and a
/// trait's are resolved in one `use` block (`insteadof`/`as` over parents and traits together), and
/// a multi-parent class that is itself a parent is decomposed (it had no `I<A>`/`T<A>`).
#[test]
fn a_decomposed_or_multi_parent_class_keeps_its_traits_on_every_leg() {
    let hi = "trait T { function hi(): string { return \"hi\"; } } ";
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "trait S { function hi(): string { return \"hi\"; } static int s = 3; } \
             open class A { use S; } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{new M().hi()} {M.s} {new A().hi()}\");",
            "hi 3 hi\n",
            "dpt_parent_uses_trait",
        ),
        (
            "trait P { protected static int s = 3; } \
             open class A { use P; static function get(): int { return A.s; } } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{M.get()}\");",
            "3\n",
            "dpt_protected_trait_static",
        ),
        (
            "open class A {} open class B {} class M extends A, B { use T; } ",
            "Output.printLine(new M().hi());",
            "hi\n",
            "dpt_multi_parent_own_use",
        ),
        (
            "open class A {} open class B { use T; } class M extends A, B {} ",
            "Output.printLine(new M().hi());",
            "hi\n",
            "dpt_second_parent_uses_trait",
        ),
        (
            "trait U { int n = 4; function get(): int { return this.n; } } \
             open class A { use U; } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{new M().get()} {new A().get()} {new M().n}\");",
            "4 4 4\n",
            "dpt_trait_field_through_parent",
        ),
        (
            "trait U { mutable int store = 3; } open class A { use U; } open class B { use U; } \
             class C extends A, B {} ",
            "C c = new C(); c.store = c.store + 1; Output.printLine(\"{c.store}\");",
            "4\n",
            "dpt_two_parents_same_trait_field",
        ),
        (
            "trait U { int store = 3; } open class A { use U; } open class B { use U; } class C extends A, B {} ",
            "Output.printLine(\"{new C().store}\");",
            "3\n",
            "dpt_two_parents_same_trait_immutable_field",
        ),
        (
            "trait U { static mutable int s = 3; } open class A { use U; } open class B {} class M extends A, B {} ",
            "A.s = 5; Output.printLine(\"{M.s} {A.s}\"); M.s = 9; Output.printLine(\"{M.s} {A.s}\");",
            "5 5\n9 9\n",
            "dpt_trait_static_one_slot",
        ),
        (
            "trait U { function hi(): string { return \"u\"; } } \
             open class A { use T; use U; use U.hi; } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{new M().hi()} {new A().hi()}\");",
            "u u\n",
            "dpt_decomposed_parent_resolves_two_traits",
        ),
        (
            "open class R { use T; } open class A extends R {} open class B extends R {} class M extends A, B {} ",
            "Output.printLine(new M().hi());",
            "hi\n",
            "dpt_diamond_base_uses_trait",
        ),
        (
            "trait U { int n = 4; } open class A {} open class B {} class M extends A, B { use U; } ",
            "Output.printLine(\"{new M().n}\");",
            "4\n",
            "dpt_multi_parent_own_trait_field",
        ),
        (
            "open class A { use T; } open class B { function hi(): string { return \"b\"; } } \
             class M extends A, B { use B.hi; } ",
            "Output.printLine(new M().hi());",
            "b\n",
            "dpt_parent_method_beats_parent_trait",
        ),
        (
            "open class A { function hi(): string { return \"a\"; } } open class B {} \
             class M extends A, B { use T; use T.hi; } ",
            "Output.printLine(new M().hi());",
            "hi\n",
            "dpt_own_trait_beats_parent_method",
        ),
        (
            "open class A { function hi(): string { return \"a\"; } } open class B {} \
             class M extends A, B { use T; use A.hi; } ",
            "Output.printLine(new M().hi());",
            "a\n",
            "dpt_parent_method_beats_own_trait",
        ),
        (
            "open class P { function hi(): string { return \"p\"; } } \
             open class A extends P { use T; use T.hi; } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{new M().hi()} {new A().hi()}\");",
            "hi hi\n",
            "dpt_decomposed_trait_beats_its_parent",
        ),
        (
            "open class A { function hi(): string { return \"a\"; } } open class B {} \
             class M extends A, B { use T; use A.hi; rename T.hi as thi; } ",
            "M m = new M(); Output.printLine(\"{m.hi()} {m.thi()}\");",
            "a hi\n",
            "dpt_rename_own_trait_method",
        ),
        (
            "open class P { function hi(): string { return \"p\"; } } \
             open class Q { function hi(): string { return \"q\"; } } \
             open class A extends P, Q { use Q.hi; } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{new M().hi()} {new A().hi()}\");",
            "q q\n",
            "dpt_multi_parent_class_is_a_parent",
        ),
        (
            "trait U { int label { get => 7; } } open class A { use U; } open class B {} class C extends A, B {} ",
            "C c = new C(); Output.printLine(\"{c.label} {new A().label}\");",
            "7 7\n",
            "dpt_trait_hook_through_one_parent",
        ),
        (
            "trait U { function hi(): string { return \"hi\"; } int n = 2; } \
             open class A { use U; } open class B {} class M extends A, B { use U; } ",
            "M m = new M(); Output.printLine(\"{m.hi()} {m.n}\");",
            "hi 2\n",
            "dpt_same_trait_through_parent_and_own",
        ),
        (
            "trait U { function hi(): string { return \"t\"; } function call(): string { return this.hi(); } } \
             open class A { use U; function hi(): string { return \"a\"; } } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{new M().call()} {new A().call()}\");",
            "a a\n",
            "dpt_parent_overrides_its_trait",
        ),
        // 6C round 1: a multi-parent class that is itself a parent, with constructors, initializers, a static and
        // a parent call; trait constructors, statics through two parents, computed statics, static methods.
        (
            "open class P { constructor(public int x) {} function m(): int { return this.x; } } open class Q { int y = 2; } \
             open class A extends P, Q { static int s = 7; } open class B {} class M extends A, B {} ",
            "M o = new M(5); A a = new A(4); Output.printLine(\"{o.x} {o.y} {o.m()} {M.s} {a.x} {a.y}\");",
            "5 2 5 7 4 2\n",
            "dpt_multi_parent_parent_with_members",
        ),
        (
            "open class P { function m(): int { return 1; } } open class Q { int y = 2; } \
             open class A extends P, Q { int z; constructor(int z) { this.z = z; } function n(): int { return parent(P).m() + this.z; } } \
             open class B {} class M extends A, B {} ",
            "M o = new M(5); Output.printLine(\"{o.n()} {o.y} {new A(1).n()}\");",
            "6 2 2\n",
            "dpt_multi_parent_parent_own_ctor_and_parent_call",
        ),
        (
            "trait U { constructor(public int v) {} } open class A { use U; } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{new A(5).v} {new M(6).v}\");",
            "5 6\n",
            "dpt_trait_ctor_through_parent",
        ),
        (
            "trait U { static mutable int s = 3; } open class A { use U; } open class B { use U; } class M extends A, B {} ",
            "A.s = 4; B.s = 5; Output.printLine(\"{M.s} {A.s} {B.s}\");",
            "4 4 5\n",
            "dpt_trait_static_through_two_parents",
        ),
        (
            "function k(): int { return 40; } trait U { static int s = k() + 2; static function f(): int { return 11; } } \
             open class A { use U; } open class B {} class M extends A, B {} ",
            "Output.printLine(\"{M.s} {A.s} {M.f()} {A.f()}\");",
            "42 42 11 11\n",
            "dpt_trait_computed_static_and_static_method",
        ),
        // MI-TRANSPILE-COMPOSITION: a hook reached through two parents. PHP refuses one hooked property
        // composed through two traits, so the hook lowers to methods there and each concrete class
        // declares the property once.
        (
            "trait U { int label { get => 7; } } open class A { use U; } open class B { use U; } class C extends A, B {} ",
            "C c = new C(); Output.printLine(\"{c.label} {new A().label} {new B().label}\");",
            "7 7 7\n",
            "mic_hooked_trait_two_parents",
        ),
        (
            "open class R { constructor(public mutable int raw) {} int view { get => this.raw + 1; } } \
             open class A extends R {} open class B extends R {} class C extends A, B {} ",
            "C c = new C(4, 5); Output.printLine(\"{c.view} {new A(1).view}\");",
            "6 2\n",
            "mic_hook_on_diamond_base",
        ),
        (
            "trait U { mutable int store = 1; int dbl { get => this.store * 2; set(int v) { this.store = v; } } } \
             open class A { use U; } open class B { use U; } class C extends A, B {} ",
            "C c = new C(); c.dbl = 5; Output.printLine(\"{c.dbl} {c.store}\");",
            "10 5\n",
            "mic_get_set_hook_two_parents",
        ),
        (
            "trait U { int label { get => 7; } } open class A { use U; } open class B { use U; } \
             open class C extends A, B {} open class D {} class E extends C, D {} ",
            "Output.printLine(\"{new E().label} {new C().label}\");",
            "7 7\n",
            "mic_hook_through_decomposed_multi_parent",
        ),
        (
            "trait U { int label { get => 7; } } open class A { use U; } open class B { use U; } \
             class C extends A, B { int label { get => 9; } } class P { use U; } ",
            "Output.printLine(\"{new C().label} {new A().label} {new P().label}\");",
            "9 7 7\n",
            "mic_own_hook_overrides_and_plain_user",
        ),
        // MI-HOOK-OVER-FIELD: a hook over an ancestor's real field, reached through a decomposed parent. PHP
        // refuses a plain and a hooked property of one name meeting in a composition, so the plain one
        // leaves the ancestor's trait and each composer that does not hook it declares it.
        (
            "open class Animal { constructor(public mutable string name, public mutable int n) { Output.printLine(\"body\"); } \
             function who(): string { return this.name; } } \
             open class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             open class B {} class M extends Dog, B {} ",
            "M m = new M(\"m\", 1); Output.printLine(\"{m.name} {m.n}\"); Dog d = new Dog(\"d\", 2); Output.printLine(\"{d.name}\"); \
             M e = m with { n = 5 }; Output.printLine(\"{e.name} {e.n}\"); \
             Animal a = new Animal(\"a\", 3); Output.printLine(\"{a.who()} {d.who()} {m.who()} {a.name}\");",
            "set:m\nbody\nhooked 1\nset:d\nbody\nhooked\nhooked 5\nbody\na hooked hooked a\n",
            "mic_hook_over_ancestor_promoted_field",
        ),
        (
            "open class Animal { mutable string name = \"init\"; function who(): string { return this.name; } } \
             open class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             open class B {} class M extends Dog, B {} ",
            "Animal a = new Animal(); M m = new M(); m.name = \"z\"; Output.printLine(\"{a.who()} {m.who()}\");",
            "set:init\nset:z\ninit hooked\n",
            "mic_hook_over_ancestor_plain_field",
        ),
        (
            "open class Animal { constructor(public mutable string name) {} } \
             open class Dog extends Animal { string name { get => \"g\"; } } open class B {} class M extends Dog, B {} ",
            "M m = new M(\"m\"); Output.printLine(\"{m.name} {new Dog(\"d\").name}\");",
            "g g\n",
            "mic_get_only_hook_over_ancestor_field",
        ),
        (
            "trait HN { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             open class Animal { constructor(public mutable string name) {} } open class Dog extends Animal { use HN; } \
             open class B {} class M extends Dog, B {} ",
            "M m = new M(\"m\"); Output.printLine(\"{m.name} {new Dog(\"d\").name}\");",
            "set:m\nset:d\nhooked hooked\n",
            "mic_trait_hook_over_ancestor_field",
        ),
        (
            "open class Animal { constructor(public mutable string name) {} } open class B {} \
             class M extends Animal, B { string name { get => \"g\"; } } ",
            "M m = new M(\"m\"); Output.printLine(m.name);",
            "g\n",
            "mic_inline_get_only_hook_in_composer",
        ),
        (
            "open class Animal { constructor(public mutable string name) {} } \
             class Pug extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             open class B {} class M extends Animal, B {} ",
            "Pug p = new Pug(\"p\"); M m = new M(\"m\"); Output.printLine(\"{p.name} {m.name}\");",
            "set:p\nhooked m\n",
            "mic_leaf_hook_beside_plain_composer",
        ),
        (
            "open class Animal { constructor(public mutable string name) {} } \
             class Pug extends Animal { string name { get => \"g\"; } } open class B {} class M extends Animal, B {} ",
            "Pug p = new Pug(\"p\"); M m = new M(\"m\"); Output.printLine(\"{p.name} {m.name}\");",
            "g m\n",
            "mic_leaf_get_only_hook_beside_plain_composer",
        ),
        (
            "open class Animal { constructor(public mutable string name) {} } open class Mid extends Animal {} \
             open class Dog extends Mid { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } \
             open class B {} class M extends Dog, B {} class N extends Mid, B {} ",
            "N n = new N(\"n\"); Mid d = new Mid(\"q\"); M m = new M(\"m\"); Output.printLine(\"{n.name} {d.name} {m.name}\");",
            "set:m\nn q hooked\n",
            "mic_plain_and_hooked_composers_side_by_side",
        ),
        (
            "trait U { mutable string name = \"u\"; } open class Animal { use U; } open class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } open class B {} class M extends Dog, B {} ",
            "M m = new M(); Output.printLine(\"{m.name} {new Animal().name}\");",
            "set:u\nhooked u\n",
            "mic_hook_over_trait_field_of_ancestor",
        ),
        (
            "trait U { mutable string name = \"u\"; } class Dog { use U; string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } class Other { use U; } open class P { use U; } class Q extends P {} ",
            "Other o = new Other(); o.name = \"x\"; Q q = new Q(); Output.printLine(\"{new Dog().name} {o.name} {q.name}\");",
            "set:u\nhooked x u\n",
            "trait_field_hooked_by_its_user_beside_plain_users",
        ),
        (
            "trait U { mutable string name = \"u\"; } open class Animal { use U; string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } open class B {} class M extends Animal, B {} ",
            "M m = new M(); Output.printLine(m.name);",
            "set:u\nhooked\n",
            "mic_decomposed_class_hooks_its_trait_field",
        ),
        (
            "trait U { mutable string name = \"u\"; } open class Animal { use U; } open class Dog extends Animal { string name { get => \"hooked\"; set(string v) { Output.printLine(\"set:{v}\"); } } } open class Cat { use U; } open class B {} class M extends Dog, B {} class N extends Cat, B {} ",
            "N n = new N(); n.name = \"z\"; Output.printLine(\"{new M().name} {n.name}\");",
            "set:u\nhooked z\n",
            "mic_trait_field_hooked_on_one_chain_plain_on_another",
        ),
        (
            "trait U { constructor(public mutable string name) {} } class Dog { use U; string name { get => \"g\"; set(string v) { Output.printLine(\"set:{v}\"); } } } class Cat { use U; } ",
            "Dog d = new Dog(\"d\"); d.name = \"e\"; Cat c = new Cat(\"c\"); c.name = \"c2\"; Output.printLine(\"{d.name} {c.name}\");",
            "set:d\nset:e\ng c2\n",
            "promoted_trait_param_hooked_by_its_user",
        ),
        (
            "trait U { constructor(public mutable string name) {} } open class Animal { use U; } open class Dog extends Animal { string name { get => \"h\"; set(string v) { Output.printLine(\"set:{v}\"); } } } open class B {} class M extends Dog, B {} ",
            "M m = new M(\"m\"); Output.printLine(\"{m.name} {new Animal(\"a\").name}\");",
            "set:m\nh a\n",
            "mic_promoted_trait_param_hooked_below_its_user",
        ),
        (
            "trait U { constructor(public mutable string name, public int n) { Output.printLine(\"body:{this.name} {this.n}\"); } } class Dog { use U; string name { get => \"g\"; set(string v) { Output.printLine(\"set:{v}\"); } } } class Cat { use U; } ",
            "Dog d = new Dog(\"d\", 1); Cat c = new Cat(\"c\", 2); Output.printLine(\"{d.name} {c.name} {d.n}\");",
            "set:d\nbody:g 1\nbody:c 2\ng c 1\n",
            "promoted_trait_param_hooked_then_read_by_the_body",
        ),
        (
            "trait U { constructor(public mutable string name = \"dflt\") {} } class Dog { use U; string name { get => \"g\"; set(string v) { Output.printLine(\"set:{v}\"); } } } ",
            "Dog d = new Dog(); Output.printLine(\"{d.name}\");",
            "set:dflt\ng\n",
            "promoted_trait_param_with_default_hooked",
        ),
        (
            "trait U { constructor(public string name, public int n) {} } class Dog { use U; string name { get => \"g\"; } } ",
            "Dog d = new Dog(\"d\", 3); Output.printLine(\"{d.name} {d.n}\");",
            "g 3\n",
            "promoted_trait_param_under_a_get_only_hook",
        ),
        (
            "trait U { constructor(public mutable string name) {} } open class Animal { use U; string name { get => \"h\"; set(string v) { Output.printLine(\"set:{v}\"); } } } open class B {} class M extends Animal, B {} ",
            "M m = new M(\"m\"); Output.printLine(\"{m.name}\");",
            "set:m\nh\n",
            "mic_decomposed_class_hooks_its_promoted_trait_param",
        ),
        (
            "trait U { constructor(public mutable string name, public mutable int n) {} } class Dog { use U; string name { get => \"g\"; set(string v) { this.n = 99; } } } ",
            "Dog d = new Dog(\"d\", 1); Output.printLine(\"{d.n}\");",
            "99\n",
            "promoted_trait_param_hook_writes_a_later_param",
        ),
        (
            "trait U { constructor(public mutable string name, public mutable int n) {} } class Dog { use U; string name { get => \"g\"; set(string v) { Output.printLine(\"n:{this.n}\"); } } } ",
            "Dog d = new Dog(\"d\", 1); Output.printLine(\"{d.n}\");",
            "n:1\n1\n",
            "promoted_trait_param_hook_reads_a_later_param",
        ),
        (
            "trait U { mutable string name = \"u\"; } open class P { use U; } class Dog extends P { string name { get => \"h\"; set(string v) { Output.printLine(\"set:{v}\"); } } } ",
            "Output.printLine(new Dog().name);",
            "set:u\nh\n",
            "trait_field_hooked_through_a_plain_extends",
        ),
        (
            "trait U { constructor(public mutable string name) {} } open class P { use U; } class Dog extends P { string name { get => \"g\"; } } ",
            "Output.printLine(new Dog(\"m\").name);",
            "g\n",
            "promoted_trait_field_hooked_through_a_plain_extends",
        ),
        (
            "trait U { mutable string name = \"u\"; } class Dog { use U; string name { get => \"g\"; } } ",
            "Output.printLine(new Dog().name);",
            "g\n",
            "trait_field_under_its_users_get_only_hook",
        ),
        (
            "trait U { mutable string name = \"u\"; } open class Animal { use U; string name { get => \"g\"; } } open class B {} class M extends Animal, B {} ",
            "Output.printLine(new M().name);",
            "g\n",
            "mic_decomposed_get_only_hook_over_its_trait_field",
        ),
        (
            "trait U { mutable string name = \"u\"; } open class Animal { use U; } open class Dog extends Animal { string name { get => \"g\"; } } open class B {} class M extends Dog, B {} ",
            "Output.printLine(new M().name);",
            "g\n",
            "mic_get_only_hook_over_ancestor_trait_field",
        ),
        (
            "trait U { mutable string name = \"u\"; } open class Animal { use U; } open class Dog extends Animal { string name { get => \"h\"; set(string v) { Output.printLine(\"set:{v}\"); } } } open class B {} class M extends Animal, B { use U; } class N extends Dog, B {} ",
            "M m = new M(); m.name = \"z\"; Output.printLine(\"{m.name} {new N().name}\");",
            "set:u\nz h\n",
            "mic_composer_names_the_trait_its_parent_also_reaches",
        ),
        (
            "trait U { mutable string name = \"u\"; } open class Animal { use U; } class Pug extends Animal { string name { get => \"h\"; set(string v) { Output.printLine(\"set:{v}\"); } } } open class B {} class M extends Animal, B {} ",
            "Output.printLine(\"{new Pug().name} {new M().name}\");",
            "set:u\nh u\n",
            "mic_leaf_hooks_a_decomposed_ancestors_trait_field",
        ),
    ];
    for (decls, body, expected, label) in cases {
        agree_out_php(
            &format!(
                "import Core.Output; {hi}{decls}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}"
            ),
            expected,
            label,
        );
    }
}

/// KNOWN_ISSUES CTOR-PLAN-SHARED-SCOPE (found 2026-12-07 working MI-TRANSPILE-COMPOSITION): a class with no own
/// constructor and several parents runs each parent's constructor in `extends` order. The tree-walker runs each
/// as its own call; the VM compiled every body into one frame (a body read a later entry's same-named parameter,
/// or an earlier body's local), and PHP into one `__construct` (a repeated parameter name was a compile fatal, a
/// local leaked forward, an early `return` skipped the later bodies). Each body now has its own scope on every leg.
#[test]
fn each_parent_constructor_body_has_its_own_scope_on_every_leg() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "open class R { constructor(public mutable int raw) {} } open class A extends R {} open class B extends R {} \
             class C extends A, B {} ",
            "C c = new C(4, 5); Output.printLine(\"{c.raw}\");",
            "5\n",
            "cps_diamond_promoted_param",
        ),
        (
            "open class A { constructor(int x) { Output.printLine(\"a{x + 1}\"); } } \
             open class B { constructor(string x) { Output.printLine(\"b{x}\"); } } class C extends A, B {} ",
            "C c = new C(4, \"s\"); Output.printLine(\"ok\");",
            "a5\nbs\nok\n",
            "cps_same_name_int_then_string",
        ),
        (
            "open class A { constructor(string x) { Output.printLine(\"a{x}\"); } } \
             open class B { constructor(int x) { Output.printLine(\"b{x + 1}\"); } } class C extends A, B {} ",
            "C c = new C(\"s\", 4); Output.printLine(\"ok\");",
            "as\nb5\nok\n",
            "cps_same_name_string_then_int",
        ),
        (
            "open class A { constructor(decimal x) { Output.printLine(\"a{x + 1.5d}\"); } } \
             open class B { constructor(int x) { Output.printLine(\"b{x + 1}\"); } } class C extends A, B {} ",
            "C c = new C(2.25d, 7); Output.printLine(\"ok\");",
            "a3.75\nb8\nok\n",
            "cps_same_name_decimal_then_int",
        ),
        (
            "open class R { int got; constructor(int raw) { this.got = raw * 10; Output.printLine(\"r{raw}\"); } } \
             open class A extends R {} open class B extends R {} class C extends A, B {} ",
            "C c = new C(4, 5); Output.printLine(\"{c.got}\");",
            "r4\nr5\n50\n",
            "cps_diamond_body_reads_its_param",
        ),
        (
            "open class A { constructor() { int y = 3; Output.printLine(\"a{y}\"); } } \
             open class B { constructor(int y) { Output.printLine(\"b{y}\"); } } class C extends A, B {} ",
            "C c = new C(8); Output.printLine(\"ok\");",
            "a3\nb8\nok\n",
            "cps_body_local_does_not_leak",
        ),
        (
            "open class A { mutable () => int f = function(): int { return 0; }; \
             constructor(int x) { this.f = function(): int { return x * 2; }; } } \
             open class B { constructor(int x) { Output.printLine(\"b{x}\"); } } class C extends A, B {} ",
            "C c = new C(4, 9); () => int g = c.f; Output.printLine(\"{g()}\");",
            "b9\n8\n",
            "cps_closure_captures_its_param",
        ),
        (
            "open class A { constructor(int x) { Output.printLine(\"a{x}\"); } } \
             open class B { constructor(int y, int x) { Output.printLine(\"b{x}{y}\"); } } \
             open class D { constructor(int x) { Output.printLine(\"d{x}\"); } } class C extends A, B, D {} ",
            "C c = new C(1, 2, 3, 4); Output.printLine(\"ok\");",
            "a1\nb32\nd4\nok\n",
            "cps_three_entries",
        ),
        (
            "open class A { constructor(int x) { if (x > 0) { Output.printLine(\"a-early\"); return; } Output.printLine(\"a-late\"); } } \
             open class B { constructor(int y) { Output.printLine(\"b{y}\"); } } class C extends A, B {} ",
            "C c = new C(1, 2); Output.printLine(\"ok\");",
            "a-early\nb2\nok\n",
            "cps_early_return_ends_one_body",
        ),
        (
            "open class A { constructor(int x) { Output.printLine(\"a{x + 1}\"); } } \
             open class B { constructor(string x) { Output.printLine(\"b{x}\"); } } open class C extends A, B {} class E extends C {} ",
            "E e = new E(7, \"t\"); Output.printLine(\"ok\");",
            "a8\nbt\nok\n",
            "cps_subclass_inherits_the_plan",
        ),
        (
            "open class R { constructor(public mutable int raw) {} function get(): int { return this.raw; } } \
             open class A extends R {} open class B extends R {} class C extends A, B {} ",
            "C c = new C(4, 5); c.raw = 9; C d = c with { raw = 11 }; Output.printLine(\"{c.raw} {c.get()} {d.get()}\");",
            "9 9 11\n",
            "cps_diamond_promoted_field_after_construction",
        ),
    ];
    for (decls, body, expected, label) in cases {
        agree_out_php(
            &format!(
                "import Core.Output; {decls}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}"
            ),
            expected,
            label,
        );
    }
}

/// CTOR-PLAN-SHARED-SCOPE: a fault in a later entry's body (its own PHP method since the fix) fails the
/// same way on every leg, after the earlier body's output; and a multi-parent class declared in another
/// package runs its whole plan (native legs: MI-CROSS-PACKAGE-TRANSPILE).
#[test]
fn a_multi_parent_constructor_plan_faults_alike_and_runs_across_packages() {
    agree_err_php(
        "import Core.Output; open class A { constructor(int x) { Output.printLine(\"a{x}\"); } } \
         open class B { constructor(int x) { int z = 10 / x; Output.printLine(\"b{z}\"); } } class C extends A, B {} \
         #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(1, 0); Output.printLine(\"ok\"); }",
    );
    let entry = write_plain_project(
        "ctor_plan_xpkg",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.C;\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    C c = new C(4, \"s\");\n    Output.printLine(\"ok {c.n}\");\n}\n",
            ),
            (
                "Lib/A.phg",
                "package Lib;\nimport Core.Output;\nopen class A {\n    public constructor(public int n) { Output.printLine(\"a{n + 1}\"); }\n}\n",
            ),
            (
                "Lib/B.phg",
                "package Lib;\nimport Core.Output;\nopen class B {\n    public constructor(string n) { Output.printLine(\"b{n}\"); }\n}\n",
            ),
            ("Lib/C.phg", "package Lib;\nclass C extends A, B {}\n"),
        ],
    );
    // MI-CROSS-PACKAGE-TRANSPILE: before the fix a multi-package program emitted a multi-parent class
    // as single inheritance (`C extends \\Lib\\A`, `B` dropped), so PHP never ran B's constructor.
    project_agrees_php(&entry, "a5\nbs\nok 4\n", "ctor_plan_across_packages");
}

/// MI-CROSS-PACKAGE-TRANSPILE: a multi-parent class, its parents and its users in different packages
/// run alike on every leg. The PHP leg lowers each parent to `interface I<leaf>` + `trait T<leaf>` in
/// the parent's own namespace, and every reference to them is namespaced (`\Lib\IA`, `\Lib\TA`).
#[test]
fn a_multi_parent_class_across_packages_runs_alike_on_every_leg() {
    // The multi-parent class in Main, its parents in Lib: `parent(B)`, a parent-typed parameter, `instanceof`.
    let entry = write_plain_project(
        "mi_xpkg_child_in_main",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.A;\nimport Lib.B;\nclass C extends A, B {\n    public function m(): string { return \"C:\" + parent(B).m() + parent(A).m(); }\n}\n\
                 function show(A x): string { return x.m(); }\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { C c = new C(); Output.printLine(\"{c.a} {c.b} {c.m()} {show(c)}\"); if (c instanceof B) { Output.printLine(\"isB\"); } }\n",
            ),
            ("Lib/A.phg", "package Lib;\nopen class A {\n    public int a = 1;\n    public open function m(): string { return \"A.m\"; }\n}\n"),
            ("Lib/B.phg", "package Lib;\nopen class B {\n    public int b = 2;\n    public open function m(): string { return \"B.m\"; }\n}\n"),
        ],
    );
    project_agrees_php(
        &entry,
        "1 2 C:B.mA.m C:B.mA.m\nisB\n",
        "mi_xpkg_child_in_main",
    );
    // A multi-parent class in Lib that is itself a parent of a multi-parent class in Main.
    let entry = write_plain_project(
        "mi_xpkg_decomposed_twice",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.M;\nimport Lib.A;\nopen class Q { public int q = 4; }\nclass N extends M, Q {}\n\
                 function asM(M x): int { return x.mm(); }\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { N n = new N(); Output.printLine(\"{n.a} {n.b} {n.m} {n.q} {n.am()} {asM(n)}\"); if (n instanceof A) { Output.printLine(\"isA\"); } }\n",
            ),
            ("Lib/A.phg", "package Lib;\nopen class A {\n    public int a = 1;\n    public function am(): int { return this.a + 10; }\n}\n"),
            ("Lib/B.phg", "package Lib;\nopen class B {\n    public int b = 2;\n}\n"),
            ("Lib/M.phg", "package Lib;\nopen class M extends A, B {\n    public int m = 3;\n    public function mm(): int { return this.a + this.b + this.m; }\n}\n"),
        ],
    );
    project_agrees_php(&entry, "1 2 3 4 11 6\nisA\n", "mi_xpkg_decomposed_twice");
    // MI-TRANSPILE-COMPOSITION across packages: a trait hook and a diamond base hook in Lib, reached through two parents in Main.
    let entry = write_plain_project(
        "mi_xpkg_hooks",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.A;\nimport Lib.B;\nimport Lib.RA;\nimport Lib.RB;\nclass C extends A, B {}\nclass D extends RA, RB {}\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { C c = new C(); D d = new D(4, 5); Output.printLine(\"{c.label} {d.view} {new A().label}\"); }\n",
            ),
            ("Lib/T.phg", "package Lib;\ntrait T {\n    int label { get => 7; }\n}\n"),
            ("Lib/A.phg", "package Lib;\nopen class A { use T; }\n"),
            ("Lib/B.phg", "package Lib;\nopen class B { use T; }\n"),
            ("Lib/R.phg", "package Lib;\nopen class R {\n    constructor(public mutable int raw) {}\n    int view { get => this.raw + 1; }\n}\n"),
            ("Lib/RA.phg", "package Lib;\nopen class RA extends R {}\n"),
            ("Lib/RB.phg", "package Lib;\nopen class RB extends R {}\n"),
        ],
    );
    project_agrees_php(&entry, "7 6 7\n", "mi_xpkg_hooks");
    // An own constructor forwarding to a parent in another package, and `parent.m()` in a method.
    let entry = write_plain_project(
        "mi_xpkg_forward",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.A;\nimport Lib.B;\nclass C extends A, B {\n    public constructor() { parent(A).constructor(7); Output.printLine(\"C\"); }\n    public function m(): int { return parent.m() + 100; }\n}\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { C c = new C(); Output.printLine(\"{c.a} {c.b} {c.m()} {c.n()}\"); }\n",
            ),
            ("Lib/A.phg", "package Lib;\nimport Core.Output;\nopen class A {\n    public int a = 5;\n    public constructor(int x) { Output.printLine(\"A{x}\"); }\n    public open function m(): int { return 1; }\n}\n"),
            ("Lib/B.phg", "package Lib;\nopen class B {\n    public int b = 6;\n    public open function n(): int { return 2; }\n}\n"),
        ],
    );
    project_agrees_php(&entry, "A7\nC\n5 6 101 2\n", "mi_xpkg_forward");
    // Parents from two packages, the multi-parent class in a third using a trait from another.
    let entry = write_plain_project(
        "mi_xpkg_three_packages",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Mid.M;\nimport Other.B;\nopen class Z { public int z = 9; }\nclass N extends M, Z {}\n\
                 function kind(B x): string { if (x instanceof N) { return \"N\"; } if (x instanceof M) { return \"M\"; } return \"B\"; }\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { N n = new N(); M m = new M(); Output.printLine(\"{n.a} {n.b} {n.z} {n.who()} {n.tag()} {kind(n)} {kind(m)}\"); }\n",
            ),
            ("Lib/A.phg", "package Lib;\nopen class A {\n    public int a = 1;\n}\n"),
            ("Other/B.phg", "package Other;\nopen class B {\n    public int b = 2;\n    public open function who(): string { return \"B\"; }\n}\n"),
            ("Other/T.phg", "package Other;\ntrait T {\n    public function tag(): string { return \"T\"; }\n}\n"),
            ("Mid/M.phg", "package Mid;\nimport Lib.A;\nimport Other.B;\nimport Other.T;\nopen class M extends A, B {\n    use T;\n    public function who(): string { return \"M>\" + parent.who(); }\n}\n"),
        ],
    );
    project_agrees_php(&entry, "1 2 9 M>B T N M\n", "mi_xpkg_three_packages");
}

/// XPKG-STATIC-NAME: a static field and a class constant of a packaged class are read and written alike
/// on every leg, from another package and from the class's own methods. The PHP leg names the class
/// absolutely (`\Lib\A::$count`, `\Lib\A::MAX`): a relative `Lib\A` resolved inside the current
/// namespace block (`Main\Lib\A`, or `Lib\Lib\A` inside `A` itself).
#[test]
fn a_packaged_class_static_field_and_constant_run_alike_across_packages() {
    let entry = write_plain_project(
        "xpkg_static_name",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Lib.A;\nimport Lib.B;\n\
                 #[Entry(kind: EntryKind.Cli)]\nfunction main(): void { A a = new A(); A.count = 3; Output.printLine(\"{a.am()} {A.count} {A.MAX}\"); B b = new B(); Output.printLine(\"{b.bm()} {B.count} {B.MAX}\"); }\n",
            ),
            ("Lib/A.phg", "package Lib;\nopen class A {\n    public static mutable int count = 0;\n    public const int MAX = 5;\n    public function am(): int { A.count = A.count + 1; return A.count + A.MAX; }\n}\n"),
            ("Lib/B.phg", "package Lib;\nclass B extends A {\n    public function bm(): int { B.count = B.count + 10; return B.count + B.MAX; }\n}\n"),
        ],
    );
    project_agrees_php(&entry, "9 4 5\n19 14 5\n", "xpkg_static_name");
}

/// PARENT-CTOR-AS-CALL: a fault inside a forwarded body fails alike on every leg, after the output
/// before it (the body now runs one call deeper, in a synthesized method).
#[test]
fn a_fault_in_a_forwarded_parent_constructor_fails_alike_on_every_leg() {
    agree_err_php(
        "import Core.Output; open class A { constructor(int x) { Output.printLine(\"a\"); int z = 10 / x; \
         Output.printLine(\"a{z}\"); } } \
         class D extends A { constructor() { Output.printLine(\"d\"); parent.constructor(0); } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { D d = new D(); Output.printLine(\"ok\"); }",
    );
}

/// PARENT-CTOR-AS-CALL: `parent.constructor(…)` runs the target's whole constructor plan, each body as
/// its own call — its own parameters, locals and `return`, and `parent` meaning the body's own class's
/// parent — as `new A(…)` runs it (PARENT-CTOR-INTO-MULTI-PARENT, PARENT-CTOR-RETURN-ESCAPES,
/// PARENT-CTOR-SCOPE-LEAK, PARENT-CTOR-PARENT-CALL). Before the fix the body was spliced into the child's
/// constructor.
#[test]
fn a_forwarded_parent_constructor_runs_as_its_own_call_on_every_leg() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "open class A { constructor(int x) { Output.printLine(\"a{x + 1}\"); } } \
             open class B { constructor(string x) { Output.printLine(\"b{x}\"); } } open class C extends A, B {} \
             class D extends C { constructor() { parent.constructor(4, \"s\"); Output.printLine(\"d\"); } } ",
            "D d = new D(); Output.printLine(\"ok\");",
            "a5\nbs\nd\nok\n",
            "pcc_into_multi_parent",
        ),
        (
            "open class A { constructor(int x) { if (x > 0) { Output.printLine(\"a-early\"); return; } \
             Output.printLine(\"a-late\"); } } \
             class D extends A { constructor() { parent.constructor(1); Output.printLine(\"d-after\"); } } ",
            "D d = new D(); Output.printLine(\"ok\");",
            "a-early\nd-after\nok\n",
            "pcc_return_ends_the_parent_body_only",
        ),
        (
            "open class A { constructor(int x) { Output.printLine(\"a{x}\"); } } \
             class D extends A { constructor(int x) { parent.constructor(x + 1); Output.printLine(\"d{x}\"); } } ",
            "D d = new D(4); Output.printLine(\"ok\");",
            "a5\nd4\nok\n",
            "pcc_parent_param_does_not_overwrite_the_childs",
        ),
        (
            "open class A { constructor(int x) { int y = x * 10; Output.printLine(\"a{y}\"); } } \
             class D extends A { constructor() { int y = 3; parent.constructor(2); Output.printLine(\"d{y}\"); } } ",
            "D d = new D(); Output.printLine(\"ok\");",
            "a20\nd3\nok\n",
            "pcc_parent_local_does_not_overwrite_the_childs",
        ),
        (
            "open class P { open function m(): string { return \"p\"; } } \
             open class A extends P { function m(): string { return \"a\"; } \
             constructor(int x) { Output.printLine(\"in-a:{parent.m()}\"); } } \
             class D extends A { constructor() { parent.constructor(1); } } ",
            "A a = new A(1); D d = new D(); Output.printLine(\"ok\");",
            "in-a:p\nin-a:p\nok\n",
            "pcc_parent_in_the_forwarded_body_is_the_owners_parent",
        ),
        (
            "open class A { int k; constructor(int x) { this.k = x * 2; } } \
             class D extends A { constructor() { parent.constructor(3); } } ",
            "D d = new D(); Output.printLine(\"{d.k}\");",
            "6\n",
            "pcc_immutable_field_set_in_the_forwarded_body",
        ),
        (
            "open class R { constructor(int raw) { Output.printLine(\"r{raw}\"); } } \
             open class A extends R {} open class B extends R {} open class C extends A, B {} \
             class D extends C { constructor() { parent.constructor(1, 2); } } ",
            "D d = new D(); Output.printLine(\"ok\");",
            "r1\nr2\nok\n",
            "pcc_diamond_runs_the_shared_body_twice",
        ),
        (
            "open class A { constructor(int x) { Output.printLine(\"a{x}\"); } } \
             class D extends A { constructor(bool b) { if (b) { parent.constructor(1); } else { parent.constructor(2); } } } ",
            "D d = new D(true); D e = new D(false); Output.printLine(\"ok\");",
            "a1\na2\nok\n",
            "pcc_two_forwards_in_if_else",
        ),
            (
            "open class A { constructor(int x) { Output.printLine(\"a{x}\"); } } open class B {} \
             class M extends A, B {} \
             class D extends A { constructor() { parent.constructor(3); Output.printLine(\"d\"); } } ",
            "D d = new D(); M m = new M(5); Output.printLine(\"ok\");",
            "a3\nd\na5\nok\n",
            "pcc_owner_is_a_decomposed_parent",
        ),
        (
            "import Core.Reflection; import Core.String; \
             open class A { constructor(int x) { Output.printLine(\"a{x}\"); } function m(): int { return 1; } } \
             class D extends A { constructor() { parent.constructor(1); } } ",
            "D d = new D(); A a = new A(2); \
             Output.printLine(\"{String.join(Reflection.methods(d), \",\")} {String.join(Reflection.methods(a), \",\")}\");",
            "a1\na2\nm m\n",
            "pcc_reflection_hides_the_lowering",
        ),
        (
            "open class G { constructor(int g) { Output.printLine(\"g{g}\"); } } \
             open class A extends G { constructor(int x) { parent.constructor(x * 2); if (x > 0) { return; } \
             Output.printLine(\"a-late\"); } } \
             class D extends A { constructor() { parent.constructor(5); Output.printLine(\"d\"); } } ",
            "D d = new D(); Output.printLine(\"ok\");",
            "g10\nd\nok\n",
            "pcc_nested_forward_and_return",
        ),
        (
            "open class A { constructor(public int v) { Output.printLine(\"a{v}\"); } } \
             class D extends A { int w; constructor(int v) { parent.constructor(v + 1); this.w = v; } } ",
            "D d = new D(4); Output.printLine(\"{d.v} {d.w}\");",
            "a5\n5 4\n",
            "pcc_promoted_param_through_a_forward",
        ),
        (
            "trait T { constructor(public int v) { Output.printLine(\"t{v}\"); } } open class A { use T; } \
             class D extends A { constructor() { parent.constructor(7); } } ",
            "D d = new D(); Output.printLine(\"{d.v}\");",
            "t7\n7\n",
            "pcc_trait_constructed_parent",
        ),
        (
            "open class G { constructor(int g) { Output.printLine(\"g{g}\"); } } \
             open class A extends G { int k = 4; constructor(int x) { parent.constructor(x); Output.printLine(\"a\"); } } \
             class D extends A { constructor() { parent(G).constructor(2); Output.printLine(\"d{this.k}\"); } } ",
            "D d = new D(); Output.printLine(\"ok\");",
            "g2\nd4\nok\n",
            "pcc_named_ancestor_skips_the_middle_body",
        ),
        (
            "open class A { constructor(private int p) { Output.printLine(\"a{this.p}\"); } \
             function get(): int { return this.p; } } \
             class D extends A { constructor() { parent.constructor(3); } } ",
            "D d = new D(); Output.printLine(\"{d.get()}\");",
            "a3\n3\n",
            "pcc_private_promoted_param_in_the_owners_scope",
        ),
        (
            "open class A { private int x = 4; constructor() { Output.printLine(\"a{this.x}\"); } \
             function getX(): int { return this.x; } } \
             class B extends A { int y = 2; constructor() { parent.constructor(); } } ",
            "B b = new B(); Output.printLine(\"{b.getX()} {b.y}\");",
            "a4\n4 2\n",
            "pcc_private_initializer_in_the_owners_scope",
        ),
        (
            "open class A { constructor(private int p) { Output.printLine(\"a{this.p}\"); } } \
             open class B { constructor(int q) { Output.printLine(\"b{q}\"); } } open class C extends A, B {} \
             class D extends C { constructor() { parent.constructor(3, 4); } } ",
            "D d = new D(); Output.printLine(\"ok\");",
            "a3\nb4\nok\n",
            "pcc_private_promoted_param_through_a_multi_parent_parent",
        ),
        (
            "open class A { constructor(int x) { Output.printLine(\"a{x}\"); } } \
             open class B { constructor(int x) { Output.printLine(\"b{x}\"); } } \
             class C extends A, B { constructor() { parent(A).constructor(1); parent(B).constructor(2); } } ",
            "C c = new C(); Output.printLine(\"ok\");",
            "a1\nb2\nok\n",
            "pcc_named_parents_from_a_multi_parent_class",
        ),
        (
            "open class A { int a = 2; constructor() { Output.printLine(\"a\"); } } \
             open class B { constructor(int q) { Output.printLine(\"b{q}\"); } } \
             open class C extends A, B { int c = 7; constructor() { Output.printLine(\"c\"); } } \
             class D extends C { constructor() { parent(B).constructor(4); } } ",
            "D d = new D(); Output.printLine(\"{d.a} {d.c}\");",
            "b4\n2 7\n",
            "pcc_named_ancestor_through_a_second_parent_initializes_the_rest",
        ),
        (
            "open class A { constructor(int q) { Output.printLine(\"a{q}\"); } } \
             open class M { int m = 8; } open class B extends M { int b = 3; } \
             open class C extends A, B { constructor() { Output.printLine(\"c\"); } } \
             class D extends C { constructor() { parent(A).constructor(1); } } ",
            "D d = new D(); Output.printLine(\"{d.m} {d.b}\");",
            "a1\n8 3\n",
            "pcc_named_first_parent_still_initializes_the_second_branch",
        ),
        (
            "function mark(string s): int { Output.printLine(\"init {s}\"); return 1; } \
             open class Z { int z = mark(\"z\"); } open class A extends Z { int a = 2; } \
             open class B extends Z { int b = 3; constructor(int q) { Output.printLine(\"b{q}\"); } } \
             open class C extends A, B { int c = 4; constructor() { Output.printLine(\"c\"); } } \
             class D extends C { constructor() { parent(B).constructor(5); } } ",
            "D d = new D(); Output.printLine(\"{d.z} {d.a} {d.b} {d.c}\");",
            "init z\nb5\n1 2 3 4\n",
            "pcc_named_ancestor_in_a_diamond_initializes_each_class_once",
        ),
        (
            "function mark(string s): int { Output.printLine(\"init {s}\"); return 1; } \
             open class A { int a = mark(\"a\"); constructor(int x) { Output.printLine(\"a{x}\"); } } \
             open class B { int b = mark(\"b\"); constructor(int x) { Output.printLine(\"b{x}\"); } } \
             class C extends A, B { constructor() { parent(A).constructor(1); parent(B).constructor(2); } } ",
            "C c = new C(); Output.printLine(\"ok\");",
            "init a\na1\ninit b\nb2\nok\n",
            "pcc_each_parent_forwarded_initializes_once_before_its_body",
        ),
        (
            "open class A { mutable int a = 5; constructor(int x) { this.a = x; } } \
             open class B { int b = 3; constructor(int x) { Output.printLine(\"b{x}\"); } } \
             class C extends A, B { constructor() { parent(A).constructor(1); parent(B).constructor(2); } } ",
            "C c = new C(); Output.printLine(\"{c.a} {c.b}\");",
            "b2\n1 3\n",
            "pcc_a_later_forward_keeps_an_earlier_bodys_write",
        ),
        (
            "open class A { constructor(int x) { Output.printLine(\"a{x}\"); } } \
             open class B { int b = 3; constructor(int x) { Output.printLine(\"b{x}\"); } } \
             class C extends A, B { constructor() { parent(A).constructor(1); } } ",
            "C c = new C(); Output.printLine(\"{c.b}\");",
            "a1\n3\n",
            "pcc_a_parent_no_forward_names_is_still_initialized",
        ),
        (
            "function mark(string s): int { Output.printLine(\"init {s}\"); return 1; } \
             open class A { int a = mark(\"a\"); constructor(int x) { Output.printLine(\"a{x}\"); } } \
             open class B { int b = mark(\"b\"); constructor(int x) { Output.printLine(\"b{x}\"); } } \
             open class C extends A, B { int c = mark(\"c\"); constructor() { Output.printLine(\"c\"); } } \
             class D extends C { constructor() { parent(A).constructor(1); parent(B).constructor(2); } } ",
            "D d = new D(); Output.printLine(\"ok\");",
            "init a\ninit c\na1\ninit b\nb2\nok\n",
            "pcc_two_direct_forwards_initialize_a_skipped_class_once",
        ),
        (
            "open class A { int a = 2; constructor(int x) { Output.printLine(\"a{x}\"); } } \
             open class B { int b = 3; constructor(int x) { Output.printLine(\"b{x}\"); } } \
             class C extends A, B { constructor(bool f) { if (f) { parent(A).constructor(1); } \
             else { parent(B).constructor(2); } } } ",
            "C t = new C(true); C e = new C(false); Output.printLine(\"{t.a} {t.b} {e.a} {e.b}\");",
            "a1\nb2\n2 3 2 3\n",
            "pcc_forwards_on_exclusive_branches_each_initialize_the_other_parent",
        ),
        (
            "open class A { int a = 1; constructor() { Output.printLine(\"a\"); } } \
             open class B extends A { int b = 2; constructor() { Output.printLine(\"b\"); } } \
             open class C extends B { int c = 3; } \
             class D extends C { constructor(bool f) { if (f) { parent(A).constructor(); } \
             else { parent(B).constructor(); } } } ",
            "D t = new D(true); D e = new D(false); Output.printLine(\"{t.a} {t.b} {t.c} {e.a} {e.b} {e.c}\");",
            "a\nb\n1 2 3 1 2 3\n",
            "pcc_named_ancestors_on_exclusive_branches_of_one_chain",
        ),
        (
            "function k(string s, int v): int { Output.printLine(s); return v; } \
             open class G { int g = k(\"G.init\", 1); } \
             open class P extends G { int p = k(\"P.init\", 2); constructor() { parent.constructor(); Output.printLine(\"P.body\"); } } \
             open class X extends P { int x = k(\"X.init\", 3); constructor(int q) { Output.printLine(\"X.body\"); } } \
             class D extends X { constructor() { parent.constructor(1); Output.printLine(\"D.body\"); } } ",
            "D d = new D(); Output.printLine(\"{d.g} {d.p} {d.x}\");",
            "G.init\nP.init\nX.init\nX.body\nD.body\n1 2 3\n",
            "pcc_target_chain_through_a_forwarder_that_never_runs",
        ),
        (
            "function k(string s, int v): int { Output.printLine(s); return v; } \
             open class G { int g = k(\"G.init\", 1); } \
             open class P extends G { int p = k(\"P.init\", 2); constructor() { parent.constructor(); Output.printLine(\"P.body\"); } } \
             open class X extends P { int x = k(\"X.init\", 3); constructor(int q) { Output.printLine(\"X.body\"); } } \
             open class Y extends X { int y = k(\"Y.init\", 4); constructor() { Output.printLine(\"Y.body\"); } } \
             class D extends Y { constructor() { parent(X).constructor(1); Output.printLine(\"D.body\"); } } ",
            "D d = new D(); Output.printLine(\"{d.g} {d.p} {d.x} {d.y}\");",
            "G.init\nP.init\nX.init\nY.init\nX.body\nD.body\n1 2 3 4\n",
            "pcc_named_target_chain_through_a_forwarder_that_never_runs",
        ),
    ];
    for (decls, body, expected, label) in cases {
        agree_out_php(
            &format!(
                "import Core.Output; {decls}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}"
            ),
            expected,
            label,
        );
    }
}

/// Item 2: a static field read or written through a subclass is the declaring class's ONE slot, as in
/// PHP (spec "Comprehensive statics", Area A: statics are inherited, resolved to the declaring class,
/// the most-derived owner first). A redeclaring subclass keeps its own slot; a trait's static stays a
/// per-using-class copy (S8). Before the fix the VM rejected
/// `M.sa` at compile time and the tree-walker faulted on the read and forked a second copy on a write.
/// PARENT-IN-LAMBDA: `parent.m()` inside a lambda runs the method the lambda's own class inherits, on the
/// receiver the lambda captured, wherever the lambda is called (as `this` does, and as a PHP closure binds
/// `$this` and its scope). Before: the VM refused to compile it and the tree-walker resolved `parent` against
/// whatever class was running when the lambda was called (none in `main`).
#[test]
fn parent_inside_a_lambda_runs_the_lexical_classs_parent_on_every_leg() {
    let decls = "open class A { open function m(): int { return 7; } } \
         class B extends A { function m(): int { return 1; } \
         public function run(): int { var f = function(): int { return parent.m(); }; return f(); } \
         public function get(): () -> int { return function(): int { return parent.m(); }; } \
         public function nest(): int { var f = function(): int { var g = function(): int { return parent.m() + 1; }; \
         return g(); }; return f(); } } \
         open class Y { open function m(): int { return 9; } } \
         class X extends Y { function m(): int { return 2; } public function call(() -> int f): int { return f(); } } ";
    let cases: &[(&str, &str, &str)] = &[
        (
            "B b = new B(); Output.printLine(\"{b.run()}\");",
            "7\n",
            "pil_called_in_its_method",
        ),
        (
            "B b = new B(); var g = b.get(); Output.printLine(\"{g()}\");",
            "7\n",
            "pil_called_from_main",
        ),
        (
            "B b = new B(); Output.printLine(\"{new X().call(b.get())}\");",
            "7\n",
            "pil_called_from_another_classs_method",
        ),
        (
            "B b = new B(); Output.printLine(\"{b.nest()}\");",
            "8\n",
            "pil_nested_lambda",
        ),
    ];
    for (body, expected, label) in cases {
        agree_out_php(
            &format!(
                "import Core.Output; {decls}#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}"
            ),
            expected,
            label,
        );
    }
}

#[test]
fn an_inherited_static_field_is_the_declaring_classs_one_slot() {
    for (src, expected, tag) in [
        (
            "open class A { static mutable int sa = 2; } class M extends A {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { int v = M.sa + 1; \
             Output.printLine(\"{v}\"); M.sa = 7; Output.printLine(\"{A.sa} {M.sa}\"); \
             A.sa = 9; Output.printLine(\"{A.sa} {M.sa}\"); M.sa += 1; Output.printLine(\"{A.sa}\"); }",
            "3\n7 7\n9 9\n10\n",
            "row4c_static_inherited_shared",
        ),
        (
            "open class A { static mutable int sa = 2; } class M extends A { static mutable int sa = 5; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { M.sa = 7; \
             Output.printLine(\"{A.sa} {M.sa}\"); }",
            "2 7\n",
            "row4c_static_redeclared_own_slot",
        ),
        (
            "open class A { static mutable int sa = 2; } open class B { function g(): int { return 1; } } \
             class M extends A, B {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { M.sa = 7; \
             Output.printLine(\"{A.sa} {M.sa}\"); }",
            "7 7\n",
            "row4c_static_inherited_multi_parent",
        ),
        (
            "trait T { static mutable int s = 1; } class U { use T; } class W { use T; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { U.s = 4; \
             Output.printLine(\"{U.s} {W.s}\"); }",
            "4 1\n",
            "row4c_static_trait_copy_per_user",
        ),
    ] {
        agree_out_php(&format!("import Core.Output; {src}"), expected, tag);
    }
}

/// Item 5: a subclass of a trait-using class inherits what its parent composed — a trait method, a
/// static method, a static field (the user's copy, shared with the subclass), an instance field and
/// the trait constructor. The checker rejected all of them on the subclass before (a false rejection
/// on every leg); the backends already inherited them.
#[test]
fn a_subclass_of_a_trait_user_inherits_the_trait_members() {
    agree_out_php(
        "import Core.Output; trait T { constructor(public mutable int k) {} static mutable int s = 1; \
         function f(): int { return this.k * 10; } static function sf(): int { return 3; } } \
         open class U { use T; } class V extends U {} \
         #[Entry(kind: EntryKind.Cli)] function main(): void { V v = new V(2); v.k = v.k + 1; \
         V.s = 4; Output.printLine(\"{v.f()} {V.sf()} {U.s} {V.s} {v.k}\"); \
         V w = new V(k: 5); U u = new U(k: 6); Output.printLine(\"{w.k} {u.k}\"); }",
        "30 3 4 4 3\n5 6\n",
        "row4c_trait_members_through_a_subclass",
    );
}

/// Item 1: a trait's NON-literal static initializer runs once per using class (the S8 per-user copy),
/// in one shared order (`ast::static_runtime_inits`): class by class in program order, its traits'
/// statics, then its own (close panel round 1 — so `U` and `W`, declared first, initialize before `C`). Before, the VM evaluated it once into an inert trait slot (a
/// side effect printed there, never on the tree-walker) and every user read `Unit`.
#[test]
fn a_trait_non_literal_static_initializer_runs_once_per_user() {
    agree_out_php(
        "import Core.Output; function k(int n): int { Output.printLine(\"init {n}\"); return n; } \
         trait T { static mutable int s = k(4) + 1; } class U { use T; } class W { use T; } \
         class C { static int c = k(1); } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { U.s = U.s + 10; \
         Output.printLine(\"{U.s} {W.s} {C.c}\"); }",
        "init 4\ninit 4\ninit 1\n15 5 1\n",
        "row4c_trait_static_runtime_init",
    );
}

/// Item 4: field initializers composed from traits and multiple parents run on every leg. A class's
/// initializer set is its traits' (in `uses` order) then its own, owned by the class whose
/// constructor plan runs (`ast::field_initializers` mirrors `ast::ctor_plan`); a multi-parent class
/// with nothing of its own runs each parent's set in `extends` order. Before, only the invoked
/// class's OWN initializers ran natively (a trait's never, a second parent's never), and the PHP leg
/// kept trait initializers in a trait `__construct` that a user's constructor overrode.
#[test]
fn trait_and_multi_parent_field_initializers_run_on_every_leg() {
    for (src, expected, tag) in [
        (
            "trait T { int k = 9; } class U { use T; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{new U().k}\"); }",
            "9\n",
            "row4c_init_trait_only",
        ),
        (
            "trait T { int k = 9; } class U { use T; int j; constructor(int j0) { this.j = j0; } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { U u = new U(2); \
             Output.printLine(\"{u.k} {u.j}\"); }",
            "9 2\n",
            "row4c_init_trait_with_user_ctor",
        ),
        (
            "trait T { int k = 9; } class U { use T; int j = this.k + 1; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { U u = new U(); \
             Output.printLine(\"{u.k} {u.j}\"); }",
            "9 10\n",
            "row4c_init_own_reads_trait",
        ),
        (
            "trait T { int k = 9; } trait R { int r = 4; } class U { use T; use R; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { U u = new U(); \
             Output.printLine(\"{u.k} {u.r}\"); }",
            "9 4\n",
            "row4c_init_two_traits",
        ),
        (
            "trait T { int k = 9; int m; constructor(int m0) { this.m = m0; } } class U { use T; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { U u = new U(5); \
             Output.printLine(\"{u.k} {u.m}\"); }",
            "9 5\n",
            "row4c_init_trait_ctor",
        ),
        (
            "trait T { int k = 9; int m; constructor(int m0) { this.m = m0; } } \
             trait R { int r = 4; } class U { use T; use R; int j = 3; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { U u = new U(5); \
             Output.printLine(\"{u.k} {u.m} {u.r} {u.j}\"); }",
            "9 5 4 3\n",
            "row4c_init_trait_ctor_plus_others",
        ),
        (
            "open class A { int x = 1; } open class B { int y = 2; } class M extends A, B {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { M m = new M(); \
             Output.printLine(\"{m.x} {m.y} {new A().x} {new B().y}\"); }",
            "1 2 1 2\n",
            "row4c_init_multi_parent",
        ),
        (
            "open class A { mutable int x = 1; constructor(public int a) { this.x = this.a + 10; } } \
             open class B { int y = 2; constructor(public int b) {} } class M extends A, B {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { M m = new M(5, 6); \
             Output.printLine(\"{m.x} {m.y} {m.a} {m.b}\"); }",
            "15 2 5 6\n",
            "row4c_init_multi_parent_order",
        ),
    ] {
        agree_out_php(&format!("import Core.Output; {src}"), expected, tag);
    }
}

/// Row 4c close panel round 1. (A) correctness F1: in a diamond whose right arm redeclares a static
/// with another type, `D.s` resolved through the BFS MRO to R while the checker typed it as the left
/// arm's (Base's) `int` — the VM printed `r1`, the tree-walker faulted. The owner map now walks the
/// checker's order (`ast::class_lookup_order`: depth-first, `extends` order). (B) correctness F3: a
/// class static reading its own trait's static ran before the trait copy (classes' statics all ran
/// first); each class now runs its traits' statics, then its own. (D) DEC-574: a protected static of a
/// multi-parent parent, used by the child.
#[test]
fn static_owner_order_trait_first_inits_and_a_protected_multi_parent_static() {
    // A static declared again with another type, or reaching a class twice, is refused.
    for (again, code) in [
        ("string s = \"r\"", "[E-FIELD-OVERRIDE]"),
        ("int s = 5", "[E-MI-FIELD-CONFLICT]"),
    ] {
        let src = with_pkg(&format!(
            "open class Base {{ static mutable int s = 1; }} open class L extends Base {{}} \
             open class R extends Base {{ static mutable {again}; }} class D extends L, R {{}} \
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ }}"
        ));
        let e = cmd_run(&src).expect_err("refused");
        assert!(e.contains(code), "{e}");
    }
    for (src, expected, tag) in [
        (
            "function k(): int { return 4; } trait T { static int s = k() + 1; } \
             class U { use T; static int own = U.s + 1; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{U.own}\"); }",
            "6\n",
            "row4c_r1_static_reads_its_trait_static",
        ),
        (
            "open class A { protected static mutable int sa = 2; } open class B {} \
             class M extends A, B { function bump(): int { M.sa = M.sa + 1; return M.sa; } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { int r = new M().bump(); \
             Output.printLine(\"{r}\"); }",
            "3\n",
            "row4c_r1_protected_multi_parent_static",
        ),
    ] {
        agree_out_php(&format!("import Core.Output; {src}"), expected, tag);
    }
}

/// Defect INIT-CHAIN (P0), DEC-575 refined by DEC-585 and DEC-586, then DEC-674 (a) (plan
/// `docs/plans/2026-11-18-init-chain.plan.md`): every class's field initializers run on construction, base-first,
/// in the prelude of a constructor that does not forward; a `parent.constructor(…)` statement runs the forwarded
/// ancestors' initializers at the call; a diamond's shared base runs once per arm. Before the fix the first group
/// faulted `no field … on …` on both native legs alike (so each case pins the output, never a bare agreement), and
/// the PHP-only cases fataled in PHP. Every case runs; the failing labels are reported together.
const INIT_K: &str =
    "import Core.Output; function k(string n, int v): int { Output.printLine(n); return v; } ";

fn run_init_chain_cases(cases: &[(&str, &str, &str)]) {
    let mut failed = Vec::new();
    for (src, expected, tag) in cases {
        let src = format!("{INIT_K}{src}");
        if std::panic::catch_unwind(|| agree_out_php(&src, expected, tag)).is_err() {
            failed.push(*tag);
        }
    }
    assert!(failed.is_empty(), "init-chain cases failed: {failed:?}");
}

#[test]
fn init_chain_runs_every_class_initializers() {
    run_init_chain_cases(&[
        (
            "open class A { int x = 1; } class B extends A { int y = 2; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine(\"{b.x} {b.y}\"); }",
            "1 2\n",
            "initchain_inherited",
        ),
        (
            "open class A { int x = 1; } class B extends A { int y = 2; constructor() {} } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine(\"{b.x} {b.y}\"); }",
            "1 2\n",
            "initchain_own_ctor_no_forward",
        ),
        (
            "trait T { int t = 5; } open class A { use T; } class B extends A { int y = 2; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine(\"{b.t} {b.y}\"); }",
            "5 2\n",
            "initchain_trait_on_parent",
        ),
        (
            "open class A { int x = 1; } open class B extends A { int y = this.x + 1; } \
             class C extends B { int z = this.y + 1; constructor(public int w) {} } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(9); \
             Output.printLine(\"{c.x} {c.y} {c.z} {c.w}\"); }",
            "1 2 3 9\n",
            "initchain_three_levels",
        ),
        (
            "open class Base { int b = k(\"base\", 1); } open class L extends Base { int l = k(\"l\", 2); } \
             open class R extends Base { int r = k(\"r\", 3); } class D extends L, R {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { D d = new D(); Output.printLine(\"{d.b} {d.l} {d.r}\"); }",
            "base\nl\nr\n1 2 3\n",
            "initchain_diamond_once_first_reach",
        ),
        (
            "open class A { int a = k(\"A.init\", 1); constructor() { Output.printLine(\"A.body\"); } } \
             open class M extends A { int m = k(\"M.init\", 2); } \
             open class B extends M { int b = k(\"B.init\", 3); constructor() { parent.constructor(); Output.printLine(\"B.body\"); } } \
             class C extends B { int c = k(\"C.init\", 4); constructor() { parent.constructor(); Output.printLine(\"C.body\"); } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(); \
             Output.printLine(\"{c.a} {c.m} {c.b} {c.c}\"); }",
            "C.init\nB.init\nA.init\nM.init\nA.body\nB.body\nC.body\n1 2 3 4\n",
            "initchain_forwarding_three_levels_middle",
        ),
        (
            "open class A { constructor(public int x) {} } class B extends A { int y = this.x + 1; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(5); Output.printLine(\"{b.x} {b.y}\"); }",
            "5 6\n",
            "initchain_php_inherited_ctor_own_inits",
        ),
        (
            "trait T { constructor(public int x) { Output.printLine(\"T.body\"); } } open class A { use T; } \
             class B extends A { int y = 2; constructor() { parent.constructor(7); Output.printLine(\"B.body\"); } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine(\"{b.x} {b.y}\"); }",
            "T.body\nB.body\n7 2\n",
            "initchain_forward_into_trait_ctor",
        ),
        (
            "open class A { private int x = 4; public function getX(): int { return this.x; } } \
             class B extends A { int y = 2; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine(\"{b.getX()} {b.y}\"); }",
            "4 2\n",
            "initchain_private_inherited",
        ),
    ]);
}

/// DEC-674 (a): a class's field initializers run at most once per construction, on first reach, even
/// when two arms of a diamond both forward to the shared base (DIAMOND-INIT-LOSES-WRITE). Constructor
/// bodies still run once per forward.
#[test]
fn a_diamond_base_initializes_once_when_both_arms_forward() {
    run_init_chain_cases(&[(
        "open class Base { mutable int count = 0; constructor() { Output.printLine(\"Base.body\"); } } \
         open class L extends Base { constructor() { parent.constructor(); this.count = this.count + 1; } } \
         open class R extends Base { constructor() { parent.constructor(); this.count = this.count + 10; } } \
         class D extends L, R { } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { D d = new D(); Output.printLine(\"count={d.count}\"); }",
        "Base.body\nBase.body\ncount=11\n",
        "initchain_diamond_forward_once",
    ),
    // One arm forwards, the other does not: the prelude initializes Base through `R`, so its guard
    // starts `true` and `L`'s forward skips the initializers (`base` once), in both `extends` orders.
    (
        "open class Base { mutable int count = k(\"base\", 0); constructor() {} } \
         open class L extends Base { constructor() { parent.constructor(); this.count = this.count + 1; } } \
         open class R extends Base { } \
         class D extends L, R { } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { D d = new D(); Output.printLine(\"count={d.count}\"); }",
        "base\ncount=1\n",
        "initchain_diamond_mixed_arms_lr",
    ),
    (
        "open class Base { mutable int count = k(\"base\", 0); constructor() {} } \
         open class L extends Base { constructor() { parent.constructor(); this.count = this.count + 1; } } \
         open class R extends Base { } \
         class D extends R, L { } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { D d = new D(); Output.printLine(\"count={d.count}\"); }",
        "base\ncount=1\n",
        "initchain_diamond_mixed_arms_rl",
    ),
    // DEC-613's shape 1 as the register writes it: overlapping direct forwards keep `A`'s body write
    // (`a=5` before DEC-674 (a)).
    (
        "open class A { mutable int a = 5; constructor(int x) { this.a = x; } } \
         open class B extends A { int b = k(\"b\", 0); constructor() { Output.printLine(\"B.body\"); } } \
         class C extends B { constructor() { parent(A).constructor(1); parent.constructor(); } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(); Output.printLine(\"a={c.a}\"); }",
        "b\nB.body\na=1\n",
        "dec613_shape1",
    ),
    // DEC-613's shape 2 forwards on one path only: refused since DEC-697 (a) (`E-PARENT-CTOR-PATH`,
    // `src/checker/tests/ctor_forward_path.rs`).
    // DEC-613's shapes, ruled by DEC-674 (a): `b` initialized once and `A`'s body write kept.
    (
        "open class A { mutable int a = 5; constructor(int x) { this.a = x; } } open class B { mutable int bb = k(\"b\", 0); constructor(int y) { this.bb = y; } } \
         class C extends A, B { constructor(bool f) { if (f) { parent(A).constructor(1); } parent(B).constructor(2); } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(true); Output.printLine(\"a={c.a}\"); }",
        "b\na=1\n",
        "dec613_shape3",
    ),
    // DEC-613's shapes, ruled by DEC-674 (a): `b` initialized once and `A`'s body write kept.
    (
        "open class A { mutable int a = 5; constructor(int x) { this.a = x; } } open class B { mutable int bb = k(\"b\", 0); constructor(int y) { this.bb = y; } } \
         class C extends A, B { constructor(bool f) { parent(A).constructor(1); if (f) { parent(B).constructor(2); } } } \
         #[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(true); Output.printLine(\"a={c.a}\"); }",
        "b\na=1\n",
        "dec613_shape4",
    )]);
}

/// DEC-674 (a): the hidden initializer guard of a forwarded-to class is invisible to a program —
/// reflection, `Debug.dump`, `==` and list search see only declared fields. `a` forwards (guard set),
/// `b` does not and sets the field itself (guard unset), so the two differ only in the guard. The
/// conditional forward is the only way to give one class two guard states; DEC-697 (a) (ruled
/// 2026-12-14, not yet built) refuses it, and with it this whole case can no longer arise.
#[test]
fn the_initializer_guard_is_invisible() {
    agree_out_php(
        r#"import Core.Output;
import Core.Reflection;
import Core.String;
import Core.List;
import Core.DebugModule;
import Core.DebugModule.Debug;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
open class A { mutable int x = 1; constructor() {} }
class B extends A {
    constructor(bool forward) { if (forward) { parent.constructor(); } else { parent.constructor(); this.x = 1; } }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    B a = new B(true);
    B b = new B(false);
    Output.printLine("fields={String.join(Reflection.fields(a), ",")}");
    Output.printLine("equal={a == b}");
    Output.printLine("dump={Debug.dump(a).text()}");
    List<B> xs = [b];
    Output.printLine("contains={List.contains(xs, a)} index={List.indexOf(xs, a) ?? -1} lists={[b] == [a]}");
}"#,
        "fields=x\nequal=true\nB { x: 1 }\ndump=B { x: 1 }\ncontains=true index=0 lists=true\n",
        "ctor_guard_invisible",
    );
}

/// DEC-585 / DEC-586, DEC-674: forwarding and diamond shapes on every leg (regression pins).
#[test]
fn init_chain_keeps_the_forwarding_and_diamond_shapes() {
    run_init_chain_cases(&[
        (
            "open class A { int x = k(\"A.init\", 1); constructor() { Output.printLine(\"A.body\"); } } \
             class B extends A { int y = k(\"B.init\", 2); constructor() { parent.constructor(); Output.printLine(\"B.body\"); } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine(\"{b.x} {b.y}\"); }",
            "B.init\nA.init\nA.body\nB.body\n1 2\n",
            "initchain_keep_forwarding_order",
        ),
        (
            "open class A { int d = this.x * 2; constructor(public int x) {} } \
             class B extends A { int y = 1; constructor() { parent.constructor(3); } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine(\"{b.x} {b.d} {b.y}\"); }",
            "3 6 1\n",
            "initchain_keep_forwarded_promoted_read",
        ),
        (
            "open class Base { int b = k(\"base\", 1); } open class L extends Base {} open class R extends Base {} \
             class D extends L, R {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { D d = new D(); Output.printLine(\"{d.b}\"); }",
            "base\n1\n",
            "initchain_keep_diamond_once",
        ),
            (
            "open class A { int x = k(\"A.init\", 1); constructor() { Output.printLine(\"A.body\"); } } \
             class B extends A { int y = k(\"B.init\", 2); constructor() { parent.constructor(); parent.constructor(); } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { B b = new B(); Output.printLine(\"{b.y}\"); }",
            "B.init\nA.init\nA.body\nA.body\n2\n",
            "initchain_keep_double_forward",
        ),
        (
            "open class G { int g = k(\"G.init\", 1); } \
             open class P extends G { int p = k(\"P.init\", 2); constructor() { parent.constructor(); Output.printLine(\"P.body\"); } } \
             class T extends P { int t = k(\"T.init\", 3); constructor() { Output.printLine(\"T.body\"); } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { T t = new T(); Output.printLine(\"{t.g} {t.p} {t.t}\"); }",
            "G.init\nP.init\nT.init\nT.body\n1 2 3\n",
            "initchain_forwarding_parent_whose_ctor_never_runs",
        ),
        (
            "open class G { int g = k(\"G.init\", 1); } \
             open class P extends G { int p = k(\"P.init\", 2); constructor() { parent.constructor(); Output.printLine(\"P.body\"); } } \
             open class M extends P { int m = k(\"M.init\", 4); } \
             class T extends M { constructor() { Output.printLine(\"T.body\"); } } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { T t = new T(); Output.printLine(\"{t.g} {t.p} {t.m}\"); }",
            "G.init\nP.init\nM.init\nT.body\n1 2 4\n",
            "initchain_forwarder_below_a_class_with_no_constructor_never_runs",
        ),
        (
            "open class G { int g = k(\"G.init\", 1); } \
             open class P extends G { int p = k(\"P.init\", 2); constructor() { parent.constructor(); Output.printLine(\"P.body\"); } } \
             trait Tr { constructor() { Output.printLine(\"Tr.body\"); } } \
             class T extends P { use Tr; } \
             #[Entry(kind: EntryKind.Cli)] function main(): void { T t = new T(); Output.printLine(\"{t.g} {t.p}\"); }",
            "G.init\nP.init\nTr.body\n1 2\n",
            "initchain_forwarder_replaced_by_a_trait_constructor_never_runs",
        ),
        (
            "open class G { int g = k(\"G.init\", 1); } \
             open class P extends G { constructor() { parent.constructor(); Output.printLine(\"P.body\"); } } \
             open class Q {} class T extends P, Q {} \
             #[Entry(kind: EntryKind.Cli)] function main(): void { T t = new T(); Output.printLine(\"{t.g}\"); }",
            "G.init\nP.body\n1\n",
            "initchain_forwarding_parent_whose_ctor_runs_through_the_plan",
        ),
    ]);
}

/// FORWARD-PRIVATE-INIT (found planning row 4h, 2026-11-18; FIXED 2026-12-07 by PARENT-CTOR-AS-CALL): a
/// `private` ancestor field initialized through `parent.constructor(…)`. The forwarded initializers used
/// to be spliced into the subclass's constructor, which PHP runs in the subclass's scope ("Creation of
/// dynamic property B::$x", then a fatal); each class's set now runs in its own
/// `__phorj_ctorinit_<Class>` method, so every leg prints `4 2`.
#[test]
fn init_chain_private_field_through_forwarding() {
    let src = &(format!(
        "{INIT_K}open class A {{ private int x = 4; public function getX(): int {{ return this.x; }} constructor(int z) {{}} }} \
         class B extends A {{ int y = 2; constructor() {{ parent.constructor(1); }} }} \
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ B b = new B(); Output.printLine(\"{{b.getX()}} {{b.y}}\"); }}"
    ));
    agree_out_php(src, "4 2\n", "init_chain_private_field_through_forwarding");
}

/// UFCS-REPLACEMENT-IS-A-STALE-CLONE (deep review 2026-12-09, P0). The combined call-rewrite map
/// (`rewrite_ufcs`: UFCS, cast conversions, member-imported functions, overload selectors, reflect)
/// stored CHECK-TIME clones of each site's receiver and arguments and spliced them back after the
/// earlier passes had already filled defaults and packed variadics in the live tree, so a defaulted or
/// variadic call inside a UFCS receiver/argument, a converting cast, or an imported-function argument
/// reached the backends unfilled: the VM panicked, the tree-walker and PHP faulted on arity.
#[test]
fn a_rewritten_call_site_keeps_the_filled_and_packed_live_children() {
    let cases = [
        (
            "function mk(int a = 3): int { return a; }\nfunction twice(int x): int { return x * 2; }\n",
            "Output.printLine(\"{mk().twice()}\");",
            "6\n",
            "stale_clone_ufcs_receiver_default",
        ),
        (
            "function sum(int ...xs): int { mutable int t = 0; for (int x in xs) { t = t + x; } return t; }\nfunction twice(int x): int { return x * 2; }\n",
            "Output.printLine(\"{sum(1, 2, 3).twice()}\");",
            "12\n",
            "stale_clone_ufcs_receiver_variadic",
        ),
        (
            "function mk(int a = 3): int { return a; }\nfunction add(int x, int y): int { return x + y; }\n",
            "Output.printLine(\"{(10).add(mk())}\");",
            "13\n",
            "stale_clone_ufcs_argument_default",
        ),
        (
            "function mk(int a = 3): int { return a; }\nfunction add(int x, int y): int { return x + y; }\nfunction maybe(bool b): int? { if (b) { return 5; } return null; }\n",
            "int? r = maybe(true)?.add(mk());\n  Output.printLine(\"{r ?? 0}\");",
            "8\n",
            "stale_clone_null_safe_ufcs_argument_default",
        ),
        (
            "function mk(int a = 3): int { return a; }\n",
            "float f = mk() as float;\n  Output.printLine(\"{f}\");",
            "3\n",
            "stale_clone_cast_value_default",
        ),
        (
            "class Box { constructor(public int v) {} }\nfunction mk(int a = 3): int { return a; }\nfunction doubled(Box b): int { return b.v * 2; }\n",
            "Output.printLine(\"{(new Box(mk())).doubled()}\");",
            "6\n",
            "stale_clone_ufcs_new_receiver_default",
        ),
    ];
    for (fns, body, expected, label) in cases {
        let src = format!(
            "import Core.Output;\n{fns}#[Entry(kind: EntryKind.Cli)] function main(): void {{\n  {body}\n}}"
        );
        agree_out_php(&src, expected, label);
    }
    // A member-imported native function: its bare call is rewritten to the qualified native through the
    // same map, so its argument was the stale clone too.
    let src =
        "import Core.Output.printLine;\nfunction mk(int a = 3): string { return \"v{a}\"; }\n\
               #[Entry(kind: EntryKind.Cli)] function main(): void { printLine(mk()); }";
    agree_out_php(src, "v3\n", "stale_clone_fn_import_argument_default");
}

/// VM-PROPAGATE-SKIPS-FINALLY-USING (deep review 2026-12-09, P0). `expr?` on a `Failure` compiled to a
/// bare `Op::Return`: the VM skipped every enclosing `finally` and `using` release, which the
/// tree-walker and PHP run. Now it leaves them like a `return` statement does.
#[test]
fn propagation_runs_every_enclosing_finally_and_using() {
    let cases: [(&str, &str, &str); 4] = [
        (
            "propagate_skips_finally",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
import Core.Result;
function g(int n): Result<int, string> {
    if (n > 0) { return new Result.Failure("bad"); }
    return new Result.Success(n);
}
function f(int n): Result<int, string> {
    try {
        int v = g(n)?;
        Output.printLine("got {v}");
        return new Result.Success(v + 1);
    } finally {
        Output.printLine("finally ran");
    }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var a = f(0);
    var b = f(5);
    Output.printLine("done");
}
"#,
            "got 0\nfinally ran\nfinally ran\ndone\n",
        ),
        (
            "propagate_skips_using",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
import Core.Result; import Core.ClosableModule;
import Core.ClosableModule.Closable;
class Handle implements Closable {
    constructor(public string tag) {}
    function close(): void { Output.printLine("close {this.tag}"); }
}
function g(int n): Result<int, string> {
    if (n > 0) { return new Result.Failure("bad"); }
    return new Result.Success(n);
}
function f(int n): Result<int, string> {
    using (Handle h = new Handle("h{n}")) {
        int v = g(n)?;
        return new Result.Success(v + 1);
    }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var a = f(0);
    var b = f(5);
    Output.printLine("done");
}
"#,
            "close h0\nclose h5\ndone\n",
        ),
        (
            "propagate_through_nested_try_in_loop",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
import Core.Result;
function g(int n): Result<int, string> {
    if (n > 1) { return new Result.Failure("bad {n}"); }
    return new Result.Success(n);
}
function f(): Result<int, string> {
    mutable int t = 0;
    try {
        for (int n in [0, 1, 2, 3]) {
            int keep = n * 10;
            try {
                int v = g(n)?;
                t = t + v + keep;
            } finally {
                Output.printLine("inner {n} {keep}");
            }
        }
        return new Result.Success(t);
    } finally {
        Output.printLine("outer {t}");
    }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var r = f();
    string s = match (r) { Result.Success(v) => "ok {v}", Result.Failure(e) => "err {e}" };
    Output.printLine(s);
}
"#,
            "inner 0 0\ninner 1 10\ninner 2 20\nouter 11\nerr bad 2\n",
        ),
        (
            "propagate_from_catch_body_with_finally",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
import Core.Result;
class OopsError implements Error { constructor(public string message) {} }
function boom(): void throws OopsError { throw new OopsError("x"); }
function g(int n): Result<int, string> {
    if (n > 0) { return new Result.Failure("bad {n}"); }
    return new Result.Success(n);
}
function inCatch(int n): Result<int, string> {
    try {
        boom();
        return new Result.Success(0);
    } catch (OopsError e) {
        int v = g(n)?;
        Output.printLine("catch ok {v}");
        return new Result.Success(v);
    } finally {
        Output.printLine("fin {n}");
    }
}
function catchNoFinally(int n): Result<int, string> {
    try {
        int v = g(n)?;
        boom();
        return new Result.Success(v);
    } catch (OopsError e) {
        Output.printLine("caught {n}");
        return new Result.Success(-1);
    }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var a = inCatch(0);
    var b = inCatch(3);
    var c = catchNoFinally(0);
    var d = catchNoFinally(2);
    try {
        boom();
    } catch (OopsError e) {
        Output.printLine("main caught");
    }
    string s = match (d) { Result.Success(v) => "ok {v}", Result.Failure(e) => "err {e}" };
    Output.printLine(s);
}
"#,
            "catch ok 0\nfin 0\nfin 3\ncaught 0\nmain caught\nerr bad 2\n",
        ),
    ];
    for (label, src, expected) in cases {
        agree_out_php(src, expected, label);
    }
}

/// VM-CTOR-RETURN-BARE-JUMP (deep review 2026-12-09, P0). A `return` in a constructor body was a bare
/// jump to the end of that body: the VM skipped its `finally`, left its `catch` handler installed, and
/// left its locals on the stack, so the next parent's body (multiple inheritance) read the wrong slots
/// and one shape panicked the VM. Every case but the first builds through two parents, because a
/// wrong pop count is visible only when another body follows.
#[test]
fn constructor_return_unwinds_like_break() {
    let cases: [(&str, &str, &str); 7] = [
        (
            "ctor_return_skips_finally",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
class Box {
    constructor(public int v) {
        try {
            if (v > 0) { return; }
            Output.printLine("body tail");
        } finally {
            Output.printLine("ctor finally {v}");
        }
    }
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var a = new Box(0);
    var b = new Box(5);
    Output.printLine("done {a.v} {b.v}");
}
"#,
            "body tail\nctor finally 0\nctor finally 5\ndone 0 5\n",
        ),
        (
            "ctor_return_misaligns_next_parent",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
open class A {
    constructor(public int a) {
        if (a > 0) { return; }
        int z = 99;
        Output.printLine("A z {z}");
    }
}
open class B {
    constructor(public int b) {
        int local = b * 2;
        int other = local + 1;
        Output.printLine("B local {local} other {other}");
    }
}
class D extends A, B {}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var d0 = new D(0, 5);
    var d1 = new D(1, 7);
    Output.printLine("built {d1.a} {d1.b}");
}
"#,
            "A z 99\nB local 10 other 11\nB local 14 other 15\nbuilt 1 7\n",
        ),
        (
            "ctor_return_leaves_handler",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
class BadError implements Error { constructor(public string message) {} }
open class A {
    constructor(public int a) {
        try {
            if (a > 0) { return; }
            Output.printLine("A tail");
        } catch (BadError e) {
            Output.printLine("A caught (stale handler)");
        }
    }
}
open class B {
    constructor(public int b) throws BadError {
        int local = b * 2;
        Output.printLine("B body {local}");
        if (b > 0) { throw new BadError("from B"); }
    }
}
class D extends A, B {}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    try {
        var d = new D(1, 2);
        Output.printLine("built {d.a} {d.b}");
    } catch (BadError e) {
        Output.printLine("main caught {e.message}");
    }
}
"#,
            "B body 4\nmain caught from B\n",
        ),
        (
            "ctor_return_from_for_in",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
open class A {
    constructor(public int a) {
        int before = a + 100;
        for (int i in [1, 2, 3]) {
            int sq = i * i;
            if (sq > a) { return; }
            Output.printLine("A {i} {sq} {before}");
        }
    }
}
open class B {
    constructor(public int b) {
        int local = b * 2;
        int other = local + 1;
        Output.printLine("B {local} {other}");
    }
}
class D extends A, B {}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var d0 = new D(9, 5);
    var d1 = new D(2, 7);
    Output.printLine("built {d0.a} {d0.b} {d1.a} {d1.b}");
}
"#,
            "A 1 1 109\nA 2 4 109\nA 3 9 109\nB 10 11\nA 1 1 102\nB 14 15\nbuilt 9 5 2 7\n",
        ),
        (
            "ctor_return_from_catch_body",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
class OopsError implements Error { constructor(public string message) {} }
function boom(): void throws OopsError { throw new OopsError("x"); }
open class A {
    constructor(public int a) {
        int pre = a + 1;
        try {
            boom();
        } catch (OopsError e) {
            int inCatch = pre * 2;
            if (a > 0) { return; }
            Output.printLine("A caught {e.message} {inCatch}");
        } finally {
            Output.printLine("A fin {a}");
        }
        Output.printLine("A after {pre}");
    }
}
open class B {
    constructor(public int b) {
        int local = b * 3;
        Output.printLine("B {local}");
    }
}
class D extends A, B {}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var d0 = new D(0, 1);
    var d1 = new D(4, 2);
    Output.printLine("built {d1.a} {d1.b}");
}
"#,
            "A caught x 2\nA fin 0\nA after 1\nB 3\nA fin 4\nB 6\nbuilt 4 2\n",
        ),
        (
            "ctor_return_from_nested_try",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
open class A {
    constructor(public int a) {
        try {
            int x = a * 2;
            try {
                int y = x + 1;
                if (y > 3) { return; }
                Output.printLine("A inner {y}");
            } finally {
                Output.printLine("A fin inner {x}");
            }
        } finally {
            Output.printLine("A fin outer");
        }
        Output.printLine("A tail");
    }
}
open class B {
    constructor(public int b) {
        int local = b + 40;
        int other = local + 1;
        Output.printLine("B {local} {other}");
    }
}
class D extends A, B {}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var d0 = new D(1, 1);
    var d1 = new D(5, 2);
    Output.printLine("built {d1.a} {d1.b}");
}
"#,
            "A inner 3\nA fin inner 2\nA fin outer\nA tail\nB 41 42\nA fin inner 10\nA fin outer\nB 42 43\nbuilt 5 2\n",
        ),
        (
            "ctor_return_from_binding_range_using_let_else",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
import Core.ClosableModule;
import Core.ClosableModule.Closable;
class Handle implements Closable {
    constructor(public string tag) {}
    function close(): void { Output.printLine("close {this.tag}"); }
}
function maybe(int k): int? {
    if (k > 0) { return k; }
    return null;
}
open class A {
    constructor(public int a, public List<int> xs) {
        int pre = a * 10;
        if (var m = maybe(a)) {
            int inIf = m + pre;
            if (a == 1) { return; }
            Output.printLine("A if {inIf}");
        }
        for (int i in 0..3) {
            int r = i + pre;
            if (a == 2 && i == 1) { return; }
            Output.printLine("A range {r}");
        }
        using (Handle h = new Handle("h{a}")) {
            int inUsing = pre + 7;
            if (a == 3) { return; }
            Output.printLine("A using {inUsing}");
        }
        var [p, q] = xs else { return; }
        int sum = p + q + pre;
        if (a == 4) { return; }
        Output.printLine("A tail {sum}");
    }
}
open class B {
    constructor(public int b) {
        int local = b * 2;
        int other = local + 1;
        Output.printLine("B {local} {other}");
    }
}
class D extends A, B {}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    var d1 = new D(1, [1, 2], 5);
    var d2 = new D(2, [1, 2], 6);
    var d3 = new D(3, [1, 2], 7);
    var d4 = new D(4, [1, 2], 8);
    var d5 = new D(5, [1], 9);
    var d6 = new D(6, [3, 4], 10);
    Output.printLine("built {d1.b} {d2.b} {d3.b} {d4.b} {d5.b} {d6.b}");
}
"#,
            "B 10 11\nA if 22\nA range 20\nB 12 13\nA if 33\nA range 30\nA range 31\nA range 32\nclose h3\nB 14 15\nA if 44\nA range 40\nA range 41\nA range 42\nA using 47\nclose h4\nB 16 17\nA if 55\nA range 50\nA range 51\nA range 52\nA using 57\nclose h5\nB 18 19\nA if 66\nA range 60\nA range 61\nA range 62\nA using 67\nclose h6\nA tail 67\nB 20 21\nbuilt 5 6 7 8 9 10\n",
        ),
    ];
    for (label, src, expected) in cases {
        agree_out_php(src, expected, label);
    }
}

/// VM-STRUCT-BIND-LAZY (deep review 2026-12-09, P0). A struct-pattern field binding (`Counter { n: k }`)
/// was re-read from the shared instance at every use on the VM, so a mutation inside the arm (or its
/// guard) changed `k`; the tree-walker and PHP bind it once. Covers a guard that mutates and fails into
/// a later arm, two field bindings, an enum payload holding the instance, a type pattern through a
/// reassigned field, two matches in one expression, a throw out of an arm, a lambda capturing `k`, a
/// `mutable` field inherited from the parent, a declared (not promoted) one, a trait's `mutable`
/// field, and matches on `this` in a method and in a constructor.
#[test]
fn struct_pattern_bindings_are_read_once() {
    let cases: [(&str, &str, &str); 3] = [
        (
            "struct_binding_read_after_mutation",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
class Counter {
    constructor(public mutable int n) {}
    public function bump(): int { this.n = this.n + 10; return 0; }
}
function probe(Counter c): int {
    return match (c) {
        Counter { n: k } => c.bump() + k,
        default => -1
    };
}
function probe2(Counter c): string {
    return match (c) {
        Counter { n: k } => "{k} {c.bump()} {k}",
        default => "none"
    };
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("{probe(new Counter(1))}");
    Output.printLine(probe2(new Counter(1)));
}
"#,
            "1\n1 0 1\n",
        ),
        (
            "guard_two_bindings_nested_type_capture",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
class Counter {
    constructor(public mutable int n) {}
    public function bump(): int { this.n = this.n + 10; return 0; }
}
class Box {
    constructor(public mutable Counter item) {}
    public function swap(): int { this.item = new Counter(500); return 0; }
}
enum Wrap { Held(Counter c), Empty }
function guarded(Counter c): string {
    return match (c) {
        Counter { n: k } when c.bump() == 0 && k > 100 => "big {k}",
        Counter { n: k } => "small {k} {c.n}",
        default => "none"
    };
}
function nested(Wrap w): string {
    return match (w) {
        Wrap.Held(Counter { n: k }) => "{k} {bumpOf(w)} {k}",
        Wrap.Empty => "empty",
        default => "other"
    };
}
function bumpOf(Wrap w): int {
    return match (w) {
        Wrap.Held(c) => c.bump(),
        default => 0
    };
}
function typed(Box b): string {
    return match (b) {
        Box { item: Counter c } => "{c.n} {b.swap()} {c.n} {b.item.n}",
        default => "none"
    };
}
function twice(Counter a, Counter b): int {
    return 1 + match (a) {
        Counter { n: x } => a.bump() + x,
        default => 0
    } + match (b) {
        Counter { n: y } => b.bump() + y + match (a) { Counter { n: z } => a.bump() + z, default => 0 },
        default => 0
    };
}
class Pair {
    constructor(public mutable int a, public mutable int b) {}
    public function bump(): int { this.a = this.a + 100; this.b = this.b + 1000; return 0; }
}
class OopsError implements Error { constructor(public string message) {} }
function two(Pair p): string {
    return match (p) {
        Pair { a: x, b: y } when p.bump() == 0 && x > 50 => "big {x} {y}",
        Pair { a: x, b: y } => "{x} {y} {p.bump()} {x} {y} {p.a}",
        default => "none"
    };
}
function boom(Pair p): int throws OopsError {
    discard p.bump();
    throw new OopsError("boom");
}
function thrown(Pair p): string {
    try {
        return match (p) {
            Pair { a: x, b: y } => "{x} {boom(p)} {y}",
            default => "none"
        };
    } catch (OopsError e) {
        return "caught {p.a} {e.message}";
    }
}
function captured(Counter c): int {
    return match (c) {
        Counter { n: k } => c.bump() + (function(): int => k)(),
        default => 0
    };
}
function mid(Pair p): int {
    return 1000000 + match (p) {
        Pair { a: x, b: y } => x + p.bump() + y,
        default => 0
    } * 2;
}
function unused(Counter c): int {
    return match (c) {
        Counter { n: k } => c.bump() + 7,
        default => 0
    };
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine(guarded(new Counter(1)));
    Output.printLine(guarded(new Counter(200)));
    Output.printLine(nested(new Wrap.Held(new Counter(2))));
    Output.printLine(typed(new Box(new Counter(3))));
    Output.printLine("{twice(new Counter(4), new Counter(5))}");
    Output.printLine("{unused(new Counter(6))}");
    Output.printLine(two(new Pair(1, 2)));
    Output.printLine(thrown(new Pair(3, 4)));
    Output.printLine("{captured(new Counter(7))}");
    Output.printLine("{mid(new Pair(5, 6))}");
}
"#,
            "small 11 11\nbig 200\n2 0 2\n3 0 3 500\n24\n7\n101 1002 0 101 1002 201\ncaught 103 boom\n7\n1000022\n",
        ),
        (
            "inherited_declared_and_in_method",
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
open class Base {
    constructor(public mutable int n) {}
    public function bump(): int { this.n = this.n + 10; return 0; }
}
class Sub extends Base {
    constructor(public int extra) { parent.constructor(extra * 2); }
}
class Decl {
    public mutable int d = 1;
    public function poke(): int { this.d = this.d + 100; return 0; }
}
class Point {
    constructor(public int x, public int y) {}
    public function score(): int {
        return match (this) {
            Point { x: a, y: b } => a * 3 + b,
            default => 0
        };
    }
}
class Holder {
    constructor(public mutable int v) {}
    public function inMethod(): int {
        return match (this) {
            Holder { v: k } => this.bumpV() + k,
            default => 0
        };
    }
    public function bumpV(): int { this.v = this.v + 7; return 0; }
}
trait Bumps {
    public mutable int t = 1;
    public function bumpT(): int { this.t = this.t + 10; return 0; }
}
class UsesTrait {
    use Bumps;
    constructor() {}
}
class InCtor {
    public int x;
    public mutable int m = 2;
    public int got;
    constructor(int v) {
        this.x = v;
        this.got = match (this) {
            InCtor { x: a, m: b } => this.poke() + a * 10 + b,
            default => -1
        };
    }
    public function poke(): int { this.m = this.m + 100; return 0; }
}
function viaTrait(UsesTrait u): int {
    return match (u) {
        UsesTrait { t: k } => u.bumpT() + k,
        default => -1
    };
}
function inherited(Sub s): int {
    return match (s) {
        Sub { n: k } => s.bump() + k,
        default => -1
    };
}
function declared(Decl x): int {
    return match (x) {
        Decl { d: k } => x.poke() + k,
        default => -1
    };
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Output.printLine("{inherited(new Sub(3))}");
    Output.printLine("{declared(new Decl())}");
    Output.printLine("{new Point(2, 5).score()}");
    Output.printLine("{new Holder(4).inMethod()}");
    Output.printLine("{viaTrait(new UsesTrait())}");
    Output.printLine("{new InCtor(3).got}");
}
"#,
            "6\n1\n11\n4\n1\n32\n",
        ),
    ];
    for (label, src, expected) in cases {
        agree_out_php(src, expected, label);
    }
}

/// INIT-READ-VIA-STRUCT-PATTERN (2026-12-09, P1). A struct pattern that names a field a constructor has
/// not set yet, reached through a method the constructor calls (no check rule sees it, DEC-587), was a
/// silent no-match on the tree-walker (`-1`) while the VM faulted ``no field `x` on `R` `` and PHP
/// fatals on the uninitialized typed property. Every leg runs a pattern's tests first (a literal or a
/// nested pattern reads its field in written order, faulting if it is unset) and reads a binding only
/// once the whole pattern has matched, before the guard, whether the arm or its guard uses it or not
/// (DEC-660: the VM never loaded an unused one over an immutable field); a `_` step reads nothing.
#[test]
fn a_struct_pattern_over_an_unset_field_faults_on_every_leg() {
    let probe_decl = |x_decl: &str, arm: &str| {
        format!(
            r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
class R {{
    {x_decl}
    int y;
    int z;
    constructor(int v) {{
        Output.printLine("building");
        this.y = 9;
        this.z = this.probe();
        this.x = v;
    }}
    function probe(): int {{ return match (this) {{ {arm}, default => -1 }}; }}
}}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine("{{new R(5).z}}"); }}
"#
        )
    };
    let probe = |arm: &str| probe_decl("int x;", arm);
    for src in [
        probe("R { x: a } => a"),
        probe("R { x: 0 } => 7"),
        probe("R { x: a } when a > 0 => a"),
        // The pattern matched (`y` is 9), so its binding is read before the arm runs.
        probe("R { x: a, y: 9 } => a"),
        // DEC-660: read when the pattern matches, though nothing uses it.
        probe_decl("mutable int x;", "R { x: a } => 7"),
        probe("R { x: a } => 7"),
        probe("R { x: a, y: b } when b > 10 => 7"),
        probe("R { y: b, x: a } when false => a"),
    ] {
        let arm = &src;
        agree_err_php(&src);
        let tree = format!("{:?}", cmd_treewalk(&with_pkg(&src)));
        assert!(tree.contains("no field `x` on `R`"), "{arm}: {tree}");
        let vm = format!("{:?}", cmd_run(&with_pkg(&src)));
        assert!(vm.contains("no field `x` on `R`"), "{arm}: {vm}");
    }
    agree_out_php(
        &probe("R { x: _ } => 7"),
        "building\n7\n",
        "wildcard_step_reads_nothing",
    );
    // A later test fails (`y` is 9), so the binding over the unset field is never read: the next arm.
    for (label, arm) in [
        ("binding_then_failing_literal", "R { x: a, y: 5 } => a"),
        ("failing_literal_then_binding", "R { y: 5, x: a } => a"),
        (
            "failing_literal_with_guard",
            "R { x: a, y: 5 } when a > 0 => a",
        ),
    ] {
        agree_out_php(&probe(arm), "building\n-1\n", label);
    }
}

/// VM-CTY-FOLLOWS-LHS (deep review 2026-12-09, P0). An arithmetic expression whose LEFT operand is
/// an `int` and whose right one is a `decimal` is a `decimal` (the checker types it so), but the
/// compiler typed every binary by its left operand, so `(2 * d) * 3` emitted `MulI` for the outer
/// `*` and the VM faulted `expected int, found decimal` where the tree-walker and PHP print `7.50`.
/// Invariant 7's `expr + 1` shape for each of `+ - * / %`, a unary minus over one, and two nested.
#[test]
fn int_left_arithmetic_with_a_decimal_operand_is_decimal() {
    agree_out_php(
        r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
function f1(decimal d): decimal { return (2 * d) * 3; }
function f2(decimal d): decimal { return -(1 + d) + 1; }
function f3(decimal d): decimal { return (7 / d) + 1; }
function f4(decimal d): decimal { return (9 % d) - 1; }
function f5(decimal d): decimal { return ((2 - d) * 4) + (1 + d) * 2; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    decimal d = 1.25d;
    Output.printLine("{f1(d)}");
    Output.printLine("{f2(d)}");
    Output.printLine("{f3(d)}");
    Output.printLine("{f4(d)}");
    Output.printLine("{f5(d)}");
    Output.printLine("{(1 + d) + 1}");
    Output.printLine("{(1 + d) < 5} {(2 * d) == 2.50d} {(3 - d) > d}");
    Output.printLine("{2 * d} {-(2 * d)}");
    decimal e = (2 * d) * 3;
    Output.printLine("{e + 1}");
}
"#,
        "7.50\n-1.25\n6.6\n-0.75\n7.50\n3.25\ntrue true true\n2.50 -2.50\n8.50\n",
        "int_left_decimal_operand",
    );
}

/// IFLET-GUARD-EXPONENTIAL — an if-let `when` guard is the node's own `guard`, so every pass that
/// rewrites or checks a condition must reach it: `new`, a pipe, an enum variant, `x + 1` typed from the
/// binding (Invariant 7), two `??` scratch slots (Invariant 8), a guarded `else if`, and a guard that
/// throws inside `try` (the binding's scope is left before the catch runs).
#[test]
fn if_let_guard_is_reached_by_every_pass() {
    agree_out_php(
        r#"package Main;
import Core.Output;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
enum Level { Low, High }
class FaultError implements Error { constructor(public string msg) {} }
class Box { constructor(public int n) {} }
function twice(int v): int { return v * 2; }
function level(int v): Level { if (v > 10) { return new Level.High(); } return new Level.Low(); }
function look(int k): int? { if (k > 0) { return k; } return null; }
function opt(int k): int? { if (k > 100) { return k; } return null; }
function classify(int k): string {
    if (var x = look(k) when new Box(x).n + 1 > 3 && (x |> twice) < 40 && level(x) == new Level.High()) {
        return "high {x + 1}";
    } else if (var y = look(k) when (opt(y) ?? 0) + (opt(y + 1) ?? y) > 4) {
        return "mid {y + 1}";
    } else {
        return "none";
    }
}
function boom(int k): bool throws FaultError {
    if (k == 7) { throw new FaultError("guard fault"); }
    return true;
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
    Output.printLine(classify(15));
    Output.printLine(classify(5));
    Output.printLine(classify(2));
    Output.printLine(classify(0));
    int outer = 41;
    try {
        if (var z = look(7) when boom(z)) {
            Output.printLine("taken {z}");
        } else {
            Output.printLine("else");
        }
    } catch (FaultError e) {
        Output.printLine("caught {e.msg}");
    }
    Output.printLine("outer {outer + 1}");
}
"#,
        "high 16\nmid 6\nnone\nnone\ncaught guard fault\nouter 42\n",
        "if_let_guard_every_pass",
    );
}

/// STATIC-INIT-INDIRECT-READ: a static initializer that reads a static not set yet THROUGH a call
/// (a function, a static method, a called closure, a construction's field initializer) checks clean,
/// because the checker sees only the direct reads (`static_forward.rs`). Both native legs used to read
/// the computed static's `unit` placeholder and print it; PHP faults on its uninitialized typed static.
/// Every leg now faults, the native legs with the same message naming the slot's owner (an inherited
/// static names its declaring class, a trait copy the using class, as PHP does).
#[test]
fn a_static_read_through_a_call_before_it_is_set_faults_on_every_leg() {
    let head = "import Core.Output;\nfunction seed(): int { return 40; }\n";
    let main = "#[Entry(kind: EntryKind.Cli)]\nfunction main(): void { ";
    for (label, body, owner) in [
        (
            "through_a_function",
            "function rd(): int { return A.x; }\nclass B { static int y = rd(); }\nclass A { static int x = seed(); }\n",
            "A.x",
        ),
        (
            "through_a_static_method",
            "class C { static function rd(): int { return A.x; } }\nclass B { static int y = C.rd(); }\nclass A { static int x = seed(); }\n",
            "A.x",
        ),
        (
            "through_a_called_closure",
            "function viaLambda(): int { () -> int g = function(): int { return A.x; }; return g(); }\nclass B { static int y = viaLambda(); }\nclass A { static int x = seed(); }\n",
            "A.x",
        ),
        (
            "through_a_construction",
            "class Box { int v = A.x; }\nclass B { static Box b = new Box(); }\nclass A { static int x = seed(); }\n",
            "A.x",
        ),
        (
            "as_an_operand",
            "function rd(): int { return A.x; }\nclass B { static int y = rd() + 1; }\nclass A { static int x = seed(); }\n",
            "A.x",
        ),
        (
            "an_inherited_static_names_its_owner",
            "function rd(): int { return K.x; }\nclass B { static int y = rd(); }\nopen class A { static int x = seed(); }\nclass K extends A {}\n",
            "A.x",
        ),
        (
            "a_trait_copy_names_the_using_class",
            "trait T { static int x = seed(); }\nfunction rd(): int { return U.x; }\nclass B { static int y = rd(); }\nclass U { use T; }\n",
            "U.x",
        ),
    ] {
        for tail in [
            "Output.printLine(\"{B.y}\"); }\n",
            "Output.printLine(\"start\"); int k = B.y; Output.printLine(\"got {k}\"); }\n",
        ] {
            let tail = if label == "through_a_construction" {
                tail.replace("B.y", "B.b.v")
            } else {
                tail.to_string()
            };
            let src = format!("{head}{body}{main}{tail}");
            agree_err_php(&src);
            let (class, field) = owner.split_once('.').expect("Class.field");
            let want = faults::static_unset(class, field);
            for (leg, got) in [
                ("tree-walker", cmd_treewalk(&with_pkg(&src))),
                ("vm", cmd_run(&with_pkg(&src))),
            ] {
                let err = got.expect_err("a faulting program");
                assert!(
                    err.contains(&want),
                    "{label} on the {leg}: want `{want}` in:\n{err}"
                );
            }
        }
    }
}

/// STATIC-INIT-INDIRECT-READ's boundary: a static written before its initializer runs, then read,
/// holds the written value (the initializer still runs after and overwrites it, as in PHP); and a
/// computed static whose value is `empty` is set, not "not set yet".
#[test]
fn a_static_written_before_its_initializer_or_holding_empty_still_reads() {
    agree_out_php(
        "import Core.Output;
function seed(): int { return 40; }
function wr(): int { A.x = 5; return A.x; }
class B { static int y = wr(); }
class A { mutable static int x = seed(); }
#[Entry(kind: EntryKind.Cli)]
function main(): void { Output.printLine(\"{B.y} {A.x}\"); }",
        "5 40\n",
        "static_written_before_its_initializer",
    );
    agree_out_php(
        "import Core.Output;
function nothing(): empty { return; }
class A { static empty e = nothing(); }
#[Entry(kind: EntryKind.Cli)]
function main(): void { empty z = A.e; Output.printLine(\"ok\"); }",
        "ok\n",
        "computed_static_holding_empty",
    );
}

/// CONVERSION-TOSTRING-UNCHECKED: a `#[ToString]` class converted through a function import of
/// `Conversion.toString` faulted on both native legs (`cannot convert instance`) while PHP printed
/// the method's result; it now lowers through the method, as the qualified call and interpolation
/// do. A union of primitives keeps converting alike on every leg.
#[test]
fn a_tostring_class_converts_through_every_route() {
    agree_out_php(
        "import Core.Output;
import Core.Conversion;
import Core.Conversion.toString;
class Bar { #[ToString] function show(): string { return \"bar\"; } }
#[Entry(kind: EntryKind.Cli)]
function main(): void { Bar b = new Bar(); Output.printLine(toString(b) + Conversion.toString(b) + \"{b}\" + (b |> toString) + (b |> Conversion.toString(%))); }",
        "barbarbarbarbar\n",
        "tostring_class_every_route",
    );
    agree_out_php(
        "import Core.Output;
import Core.Conversion;
function pick(bool b): int | string { if (b) { return 1; } return \"s\"; }
#[Entry(kind: EntryKind.Cli)]
function main(): void { Output.printLine(Conversion.toString(pick(false)) + (pick(true) as string) + 42.toString()); }",
        "s142\n",
        "tostring_union_of_primitives",
    );
    // The pipe is desugared before checking, so the refusal is pinned through the whole pipeline:
    // the bare imported name and the placeholder form both reach the same check.
    for pipe in ["xs |> toString", "xs |> Conversion.toString(%)"] {
        let err = cmd_run(&with_pkg(&format!(
            "import Core.Output;
import Core.Conversion;
import Core.Conversion.toString;
#[Entry(kind: EntryKind.Cli)]
function main(): void {{ List<int> xs = [1, 2]; string a = toString(1) + Conversion.toString(2); Output.printLine({pipe}); }}"
        )))
        .expect_err("a list through a pipe must not check");
        assert!(err.contains("cannot convert `List<int>`"), "{pipe}: {err}");
    }
}

/// A `<T: Interface>` bound on a generic method, class or UFCS-called function is enforced at check:
/// a non-conforming type argument used to check clean and then fail at run time on every leg.
#[test]
fn a_bound_on_a_generic_method_or_class_is_checked_where_it_binds() {
    let decls = "import Core.Output;
interface Named { function name(): string; }
class Cat implements Named { public function name(): string { return \"tom\"; } }
class Dog { public function bark(): string { return \"woof\"; } }
class G { public function greet<T: Named>(T x): string { return \"hi \" + x.name(); } }
class Box<T: Named> { constructor(public T v) {} public function show(): string { return this.v.name(); } }
function wave<T: Named>(T x): string { return \"wave \" + x.name(); }
#[Entry(kind: EntryKind.Cli)]
";
    for body in [
        "Output.printLine(new G().greet(new Dog()));",
        "Output.printLine(new Box(new Dog()).show());",
        "Output.printLine(new Dog().wave());",
    ] {
        let err = cmd_run(&with_pkg(&format!(
            "{decls}function main(): void {{ {body} }}"
        )))
        .expect_err("a non-conforming type argument must not check");
        assert!(err.contains("does not satisfy the bound"), "{body}: {err}");
    }
    agree_out_php(
        &format!(
            "{decls}function main(): void {{ Output.printLine(new G().greet(new Cat()) + \" \" + new Box(new Cat()).show() + \" \" + new Cat().wave()); }}"
        ),
        "hi tom tom wave tom\n",
        "bound_method_class_ufcs",
    );
    // A trait bound (DEC-211) holds for a class that uses the trait, directly or through an ancestor
    // (TRAIT-BOUND-REFUSES-USER): it was refused on every route.
    agree_out_php(
        "import Core.Output;
trait Speaks { public function speak(): string { return \"hi\"; } }
open class Pet { use Speaks; }
class Kitten extends Pet { }
function talk<T: Speaks>(T x): string { return x.speak(); }
class Crate<T: Speaks> { constructor(public T v) {} public function say(): string { return this.v.speak(); } }
#[Entry(kind: EntryKind.Cli)]
function main(): void { Output.printLine(talk(new Kitten()) + \" \" + new Crate(new Pet()).say()); }",
        "hi hi\n",
        "trait_bound_user",
    );
}

/// An overloaded call that more than one overload matches, with none strictly most specific, faults
/// on every leg (AMBIGUOUS-OVERLOAD-PHP-RUNS-FIRST). The VM and the tree-walker faulted "ambiguous
/// overloaded call" while the transpiled dispatcher ran the first matching branch: a class-only pair
/// called with two `Dog`s printed `AD` in PHP, and two optional overloads called with `5` printed
/// `int?`. A call with a unique most-specific match still selects it on every leg.
#[test]
fn an_ambiguous_overloaded_call_faults_on_every_leg() {
    let classes = r#"import Core.Output;
open class Animal { constructor() {} }
class Dog extends Animal { constructor() {} }
class Cat extends Animal { constructor() {} }
function f(Animal a, Dog d): string { return "AD"; }
function f(Dog d, Animal a): string { return "DA"; }
function g(int? x): string { return "int?"; }
function g(string? x): string { return "string?"; }
function h(Animal a, Animal b): string { return "AA"; }
function h(Dog d, Animal a): string { return "DA"; }
function h(Animal a, Dog d): string { return "AD"; }
function k(int a, int? b): string { return "k1"; }
function k(int? a, int b): string { return "k2"; }
class Clinic {
  constructor() {}
  function see(Animal a, Dog d): string { return "AD"; }
  function see(Dog d, Animal a): string { return "DA"; }
  static function file(Animal a, Dog d): string { return "sAD"; }
  static function file(Dog d, Animal a): string { return "sDA"; }
}
"#;
    agree_out_php(
        &format!(
            "{classes}#[Entry(kind: EntryKind.Cli)]
function main(): void {{
  Output.printLine(f(new Animal(), new Dog()) + f(new Dog(), new Cat()));
  Output.printLine(h(new Dog(), new Cat()) + h(new Cat(), new Dog()) + h(new Cat(), new Cat()));
  Output.printLine(k(5, null) + k(null, 5) + g(5) + g(\"s\"));
  Clinic c = new Clinic();
  Output.printLine(c.see(new Animal(), new Dog()) + Clinic.file(new Dog(), new Animal()));
}}"
        ),
        "ADDA\nDAADAA\nk1k2int?string?\nADsDA\n",
        "resolvable overloaded calls",
    );
    // `g(null)` and `k(5, 5)` are true ambiguities: both overloads fit. The check refuses them.
    for call in [
        "f(new Dog(), new Dog())",
        "g(null)",
        "h(new Dog(), new Dog())",
        "k(5, 5)",
        "new Clinic().see(new Dog(), new Dog())",
        "Clinic.file(new Dog(), new Dog())",
    ] {
        let src = format!(
            "{classes}#[Entry(kind: EntryKind.Cli)]
function main(): void {{
  Output.printLine(\"before\");
  Output.printLine({call});
}}"
        );
        let err = cli::cmd_check(&with_pkg(&src)).expect_err(call);
        assert!(err.contains("E-OVERLOAD-AMBIGUOUS"), "{call}: {err}");
    }
}

/// An optional or union overload parameter dispatches on its members, `null` included
/// (UNION-OVERLOAD-NULL-DISPATCH). It dispatched as "any value": `g(int?)` + `g(string?)` called
/// with `5` faulted "ambiguous" on every leg, and `null` reached the non-null `string | int`
/// parameter of the more specific overload on the native legs while PHP threw a `TypeError`. An
/// `Html?` parameter still takes an `Html` value (it dispatches as any value: an `Html` is a string
/// at run time).
#[test]
fn an_optional_or_union_overload_dispatches_on_its_members() {
    agree_out_php(
        r#"import Core.Output;
import Core.Html;
open class Animal { constructor() {} }
class Dog extends Animal { constructor() {} }
function f(string? x, Animal? a): string { return "opt"; }
function f(string | int x, Animal a): string { return "union"; }
function u(int | bool x): string { return "int|bool"; }
function u(string? x): string { return "string?"; }
function page(Html? h): string { return "html?"; }
function page(int n): string { return "int"; }
class Box {
  constructor() {}
  function put(int? n): string { return "m-int?"; }
  function put(string s): string { return "m-string"; }
}
function nu(int | null x): string { return "int|null"; }
function nu(string s): string { return "string"; }
function w(int? x): string { return "int?"; }
function w(int | string | null x): string { return "wide"; }
function k(Dog d): string { return "dog"; }
function k(Animal? a): string { return "animal?"; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Output.printLine(nu(null) + " " + nu(5) + " " + nu("s"));
  Output.printLine(w(5) + " " + w("s") + " " + w(null));
  Output.printLine(k(new Dog()) + " " + k(null) + " " + k(new Animal()));
  Output.printLine(f(null, new Dog()) + " " + f(1, new Dog()) + " " + f("s", null));
  Output.printLine(u(1) + " " + u(true) + " " + u("s") + " " + u(null));
  Html h = html"<b>x</b>";
  Output.printLine(page(h) + " " + page(3));
  Box b = new Box();
  Output.printLine(b.put(null) + " " + b.put(2) + " " + b.put("t"));
}"#,
        "int|null int|null string\nint? wide int?\ndog animal? animal?\nopt union opt\nint|bool int|bool string? string?\nhtml? int\nm-int? m-int? m-string\n",
        "optional and union overloads",
    );
}

/// DEC-643 (PHP-ARG-ORDER, PHP-EMITTER-REPEATS-ARGUMENT): a native's arguments are evaluated once
/// each, left to right as written, on every leg. The PHP emitters place them where the builtin wants
/// them (`array_map(f, xs)`, `Map.getOrDefault` naming the map and key twice and the default on one
/// branch), so the transpiler binds them to temporaries first. Run through the static and the UFCS
/// form, and inside a short-circuit that must stay lazy. A single-file program emits no PHP
/// `namespace`, so the namespaced case is the project test below.
#[test]
fn a_native_call_evaluates_each_argument_once_in_source_order() {
    const BODY: &str = r#"import Core.Output;
import Core.Map;
import Core.List;
import Core.Set;
import Core.String;
import Core.Bytes;
import Core.Hash;

function say(string t): void { Output.print(t); }
function m(): Map<string, int> { say("m"); return ["a" => 1]; }
function k(): string { say("k"); return "a"; }
function d(): int { say("d"); return 9; }
function xs(): List<int> { say("xs"); return [1, 2, 3]; }
function v(): int { say("v"); return 2; }
function n(): int { say("n"); return 2; }
function f(): (int) => int { say("f"); return function(int x) => x * 10; }
function s(): string { say("s"); return "a,b"; }
function sep(): string { say("sep"); return ","; }
function bs(): bytes { say("b"); return Bytes.fromString("hi"); }
function st(): Set<int> { say("st"); return Set.of([1, 2]); }
class Pt { constructor() {} }
function pts(): List<Pt> { say("pts"); return [new Pt()]; }
function pt(): Pt { say("p"); return new Pt(); }

#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Output.printLine(" getOrDefault={Map.getOrDefault(m(), k(), d())}");
  Output.printLine(" has={Map.has(m(), k())}");
  Output.printLine(" entries={List.length(Map.entries(m()))}");
  Output.printLine(" last={List.last(xs()) ?? 0}");
  Output.printLine(" fill={List.length(List.fill(v(), n()))}");
  Output.printLine(" contains={List.contains(xs(), v())}");
  Output.printLine(" map={List.length(List.map(xs(), f()))}");
  Output.printLine(" reduce={List.reduce(xs(), v(), function(int a, int b) => a + b)}");
  Output.printLine(" sumBy={List.sumBy(xs(), f())}");
  Output.printLine(" split={List.length(String.split(s(), sep()))}");
  Output.printLine(" join={String.join(String.split(s(), sep()), sep())}");
  Output.printLine(" replace={String.replace(s(), sep(), k())}");
  Output.printLine(" setContains={Set.contains(st(), v())}");
  Output.printLine(" superset={Set.isSuperset(st(), st())}");
  Output.printLine(" toString={Bytes.toString(bs()) ?? "-"}");
  Output.printLine(" hmac={Bytes.length(Hash.hmac(bs(), bs()))}");
  Output.printLine(" ufcs={m().getOrDefault(k(), d())}");
  Output.printLine(" instances={List.contains(pts(), pt())}");
  bool lazy = false && List.contains(xs(), v());
  Output.printLine(" lazy={lazy}");
}
"#;
    let expected = "mkd getOrDefault=1\nmk has=true\nm entries=1\nxs last=3\nvn fill=2\n\
xsv contains=true\nxsf map=3\nxsv reduce=8\nxsf sumBy=60\nssep split=2\nssepsep join=a,b\n\
ssepk replace=aab\nstv setContains=true\nstst superset=true\nb toString=hi\nbb hmac=32\n\
mkd ufcs=1\nptsp instances=true\n lazy=false\n";
    agree_out_php(
        &format!("package Main;\n{BODY}"),
        expected,
        "native_arg_order",
    );
}

/// DEC-643, the rest of the natives whose emitter misplaces an argument, plus the transpiler's own
/// `__phorj_search` rewrites (`indexOf`, `lastIndexOf`, `unique`, `difference`, `intersection`): the
/// PHP leg printed `seps`, `gxs`, `dm`, `fm`, `bnbb` and `stvv` before the binding.
#[test]
fn more_native_calls_evaluate_each_argument_once_in_source_order() {
    agree_out_php(
        r#"import Core.Output;
import Core.Map;
import Core.List;
import Core.Set;
import Core.String;
import Core.Bytes;
import Core.Hash;
function say(string t): void { Output.print(t); }
function m(): Map<string, int> { say("m"); return ["a" => 1]; }
function d(): int { say("d"); return 9; }
function xs(): List<int> { say("xs"); return [1, 2, 2, 3]; }
function v(): int { say("v"); return 2; }
function n(): int { say("n"); return 4; }
function f(): (int) => int { say("f"); return function(int x) => x * 10; }
function g(): (int) => List<int> { say("g"); return function(int x) => [x, x]; }
function s(): string { say("s"); return "a,b,c"; }
function sep(): string { say("sep"); return ","; }
function bs(): bytes { say("b"); return Bytes.fromString("hi"); }
function st(): Set<int> { say("st"); return Set.of([1, 2]); }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  Output.printLine(" splitOnce={List.length(String.splitOnce(s(), sep()))}");
  Output.printLine(" strIndexOf={String.indexOf(s(), sep()) ?? -1}");
  Output.printLine(" flatMap={List.length(List.flatMap(xs(), g()))}");
  Output.printLine(" containsValue={Map.containsValue(m(), d())}");
  Output.printLine(" mapMap={Map.size(Map.map(m(), f()))}");
  Output.printLine(" hkdf={Bytes.length(Hash.hkdf(bs(), bs(), bs(), n()))}");
  Output.printLine(" indexOf={List.indexOf(xs(), v()) ?? -1}");
  Output.printLine(" lastIndexOf={List.lastIndexOf(xs(), v()) ?? -1}");
  Output.printLine(" unique={List.length(List.unique(xs()))}");
  Output.printLine(" difference={List.length(List.difference(xs(), xs()))}");
  Output.printLine(" intersection={List.length(List.intersection(xs(), xs()))}");
  Output.printLine(" setRemove={Set.size(Set.remove(st(), v()))}");
  Output.printLine(" setInter={Set.size(Set.intersection(st(), st()))}");
}"#,
        "ssep splitOnce=2\nssep strIndexOf=1\nxsg flatMap=8\nmd containsValue=false\nmf mapMap=1\n\
bbbn hkdf=4\nxsv indexOf=1\nxsv lastIndexOf=2\nxs unique=3\nxsxs difference=0\n\
xsxs intersection=4\nstv setRemove=1\nstst setInter=2\n",
        "native_arg_order_more",
    );
}

/// DEC-643's temps are plain PHP variables assigned inside an expression, so a bound call must still
/// agree where that expression lands in another PHP scope: an arrow function (captures by value), a
/// closure with a `use` list (the temps must not join it), a field initializer (emitted in the
/// constructor) and a static initializer. Each lambda runs twice.
#[test]
fn a_bound_native_call_agrees_in_lambdas_and_initializers() {
    agree_out_php(
        r#"import Core.Output;
import Core.Map;
function say(string t): void { Output.print(t); }
function m(): Map<string, int> { say("m"); return ["a" => 1]; }
function k(): string { say("k"); return "a"; }
function d(): int { say("d"); return 9; }
class Holder {
  int got = Map.getOrDefault(m(), k(), d());
  static int shared = Map.getOrDefault(m(), k(), d());
  constructor() {}
}
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  string tag = "x";
  var arrow = function(int i) => Map.getOrDefault(m(), k(), d()) + i;
  var block = function(int i): int {
    int r = Map.getOrDefault(m(), k(), d());
    say(tag);
    return r + i;
  };
  Output.printLine(" arrow={arrow(1)} {arrow(2)}");
  Output.printLine(" block={block(1)} {block(2)}");
  Holder h = new Holder();
  Output.printLine(" field={h.got}");
  Output.printLine(" static={Holder.shared}");
}"#,
        "mkdmkdmkd arrow=2 3\nmkdxmkdx block=2 3\nmkd field=1\n static=1\n",
        "native_arg_order_scopes",
    );
}

/// DEC-643 in a namespaced package: a project's `Shop.Orders` file emits `namespace Shop\Orders`, and
/// the `\\` prefix of a global builtin (`\array_key_exists`, `\in_array`) must survive the binding.
#[test]
fn a_native_call_in_a_namespaced_package_evaluates_each_argument_once_in_order() {
    let main_src = r#"package Main;
import Core.Runtime.Entry;
import Core.Runtime.EntryKind;
import Shop.Orders;
#[Entry(kind: EntryKind.Cli)]
function main(): void { Orders.report(); }
"#;
    let lib_src = r#"package Shop.Orders;
import Core.Output;
import Core.Map;
import Core.List;
function say(string t): void { Output.print(t); }
function m(): Map<string, int> { say("m"); return ["a" => 1]; }
function k(): string { say("k"); return "a"; }
function d(): int { say("d"); return 9; }
function xs(): List<int> { say("xs"); return [1, 2, 3]; }
function v(): int { say("v"); return 2; }
function report(): void {
  Output.printLine(" getOrDefault={Map.getOrDefault(m(), k(), d())}");
  Output.printLine(" has={Map.has(m(), k())}");
  Output.printLine(" contains={List.contains(xs(), v())}");
  Output.printLine(" ufcs={m().getOrDefault(k(), d())}");
}
"#;
    let entry = write_plain_project(
        "native_arg_order_ns",
        &[("main.phg", main_src), ("Shop/Orders/Orders.phg", lib_src)],
    );
    let unit = loader::load(&entry).expect("load");
    let php = cli::transpile_program(&unit.program, &unit.diag_src).expect("transpile");
    assert!(
        php.contains("namespace Shop\\Orders") && php.contains("\\array_key_exists($__phorj_a"),
        "the library must be namespaced and its calls bound:\n{php}"
    );
    project_agrees_php(
        &entry,
        "mkd getOrDefault=1\nmk has=true\nxsv contains=true\nmkd ufcs=1\n",
        "native_arg_order_namespaced",
    );
}

/// The DEC-643 binding leaves a local (and `this`) in place and moves an effectful argument before
/// it. That is sound only because no expression assigns a caller's local: assigning a captured
/// local is refused at check time (`E-CAPTURE-WRITE`, DEC-357), and an element-set on one, still
/// accepted (DEC-809 PENDING), lands on the lambda's by-value copy, so `xs` below still reads `[1]`
/// after `f()` runs, on every leg. If DEC-809 refuses the element-set, this program moves to a
/// `Mutable` box. If a capture ever writes through, the legs split and `native_order::ordered` must
/// count locals.
#[test]
fn a_local_left_in_place_by_the_binding_is_never_changed_by_a_later_argument() {
    agree_out_php(
        r#"import Core.Output;
import Core.List;
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  mutable List<int> xs = [1];
  var f = function(): int { mutable List<int> ys = xs; ys[0] = 2; return ys[0]; };
  Output.printLine("{List.contains(xs, f())} {List.length(List.fill(f(), List.length(xs)))}");
}"#,
        "false 1\n",
        "native_arg_order_local",
    );
}

/// TRANSPILE-ERROR-SUBCLASS: a throwable subclass keeps its throwable parent on PHP (a repeated
/// `implements Error` used to emit `extends \Exception`, so `catch (BaseError e)` missed it), a
/// subclass may re-promote `message`, `file`/`line` fields carry `\Exception`'s own types, and an
/// interface extending `Error` extends PHP's `\Throwable`, not the engine's `Error` class.
#[test]
fn error_subclasses_keep_their_parent_and_exception_fields_on_php() {
    agree_out_php(
        r#"import Core.Output;
open class BaseError implements Error {
  constructor(public string message) {}
  public function tag(): string { return "b"; }
}
class SubError extends BaseError implements Error {
  public function x(): int { return 1; }
}
class OtherError extends BaseError {
  constructor(public string message) {}
}
class PlaceError implements Error {
  constructor(public string message, public string file, public int line) {}
}
interface Tagged { function tag(): string; }
interface AppError extends Error {}
class TaggedError implements AppError, Tagged {
  constructor(public string message) {}
  public function tag(): string { return "t"; }
}
function show(Tagged t): string { return t.tag(); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  try { throw new TaggedError("a"); } catch (AppError e) { Output.printLine("caught {show(new TaggedError("y"))}"); }
  try { throw new SubError("s"); } catch (BaseError e) { Output.printLine("{e.message} {e.tag()}"); }
  try { throw new OtherError("o"); } catch (BaseError e) { Output.printLine("{e.message} {e.tag()}"); }
  try { throw new PlaceError("p", "f.txt", 7); } catch (PlaceError e) { Output.printLine("{e.message} {e.file} {e.line}"); }
}"#,
        "caught t\ns b\no b\np f.txt 7\n",
        "error_subclass_parent_fields",
    );
}

/// TRANSPILE-ERROR-SUBCLASS: under a throwable Phorj parent, `parent::__construct` is that class's
/// own constructor, so a subclass feeds `\Exception`'s stores by name: a narrower constructor, an
/// inherited one and a `cause`-only one all run on PHP.
#[test]
fn error_subclass_constructors_feed_exception_not_the_phorj_parent() {
    agree_out_php(
        r#"import Core.Output;
open class BaseError implements Error {
  constructor(public string message, public int code) {}
}
class SubError extends BaseError {
  constructor(public string message, public int code) {}
}
class BareError extends BaseError {}
class CauseError extends BaseError {
  constructor(public string message, public int code, public Error? cause) {}
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
  try { throw new SubError("s", 1); } catch (BaseError e) { Output.printLine("{e.message}"); }
  try { throw new BareError("b", 2); } catch (BaseError e) { Output.printLine("{e.message} {e.code}"); }
  try { throw new CauseError("c", 3, null); } catch (BaseError e) { Output.printLine("cause"); }
}"#,
        "s\nb 2\ncause\n",
        "error_subclass_ctor",
    );
}

/// A throwable class whose `message` is not a `string` keeps its own value: `\Exception`'s
/// constructor takes a string, so it is fed only a `string` message, and a cause goes by the
/// named `previous:` argument so it never overwrites the field.
#[test]
fn a_non_string_error_message_runs_on_php() {
    agree_out_php(
        r#"import Core.Output;
class NumError implements Error {
  constructor(public int message) {}
}
class NumCauseError implements Error {
  constructor(public int message, public Error? cause) {}
}
#[Entry(kind: EntryKind.Cli)] function main(): void {
  try { throw new NumError(5); } catch (NumError e) { Output.printLine("{e.message + 1}"); }
  try { throw new NumCauseError(8, null); } catch (NumCauseError e) { Output.printLine("{e.message + 1}"); }
}"#,
        "6\n9\n",
        "error_non_string_message",
    );
}

/// TRANSPILE-MI-IMPLEMENTS-DROPPED: a multi-parent class, and a class decomposed because it is a
/// multi-inheritance parent, keep their own `implements` list on PHP.
#[test]
fn multi_inheritance_keeps_the_class_own_interfaces_on_php() {
    agree_out_php(
        r#"import Core.Output;
interface Named { function name(): string; }
interface Ranked { function rank(): int; }
open class A implements Ranked {
  public function a(): int { return 1; }
  public function rank(): int { return 9; }
}
open class B { public function b(): int { return 2; } }
class C extends A, B implements Named { public function name(): string { return "c"; } }
function show(Named n): string { return n.name(); }
function rankOf(Ranked r): int { return r.rank(); }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  C c = new C();
  Output.printLine("{show(c)} {rankOf(c)} {rankOf(new A())} {c.a()} {c.b()}");
}"#,
        "c 9 9 1 2\n",
        "mi_own_interfaces",
    );
}

/// TRANSPILE-MI-IMPLEMENTS-DROPPED: a throwable class that is a multi-inheritance parent is caught
/// through its interface, so the multi-parent child is caught too.
#[test]
fn a_throwable_multi_inheritance_parent_catches_its_child_on_php() {
    agree_out_php(
        r#"import Core.Output;
open class BaseError implements Error { constructor(public string message) {} public function tag(): string { return "t"; } }
open class BError implements Error { constructor(public string message) {} public function b(): int { return 2; } }
class MixError extends BaseError, BError { constructor(public string message) {} }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  try { throw new MixError("m"); } catch (BaseError e) { Output.printLine("{e.message} {e.tag()}"); }
  try { throw new BaseError("p"); } catch (BaseError e) { Output.printLine("{e.message}"); }
}"#,
        "m t\np\n",
        "mi_throwable_parent",
    );
}

/// ERROR-TYPE-POSITION-PHP: `Error` written as a parameter, return or field type names the same
/// PHP type a `catch (Error e)` does, so a user throwable passes it.
#[test]
fn error_in_a_type_position_accepts_user_throwables_on_php() {
    agree_out_php(
        r#"import Core.Output;
class XError implements Error { constructor(public string message) {} }
open class BaseError implements Error { constructor(public string message, public int code) {} }
open class AError implements Error { constructor(public string message) {} public function a(): int { return 1; } }
open class BError implements Error { constructor(public string message) {} public function b(): int { return 2; } }
class MixError extends BaseError, BError { constructor(public string message, public int code) {} }
class CError extends AError, BError { constructor(public string message) {} }
function kind(Error e): string {
  return match (e) { BaseError x => "base {x.code}", default => "other" };
}
function wrap(Error e): Error { return e; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Error m = new MixError("m", 7);
  Output.printLine("{m is BaseError} {kind(m)} {kind(wrap(new XError("x")))} {kind(new CError("c"))}");
  try { throw new CError("c"); } catch (CError e) { Output.printLine("{e.message} {e.a()}"); }
  try { throw new MixError("q", 3); } catch (BaseError e) { Output.printLine("{e.message} {e.code}"); }
}"#,
        "true base 7 other other\nc 1\nq 3\n",
        "error_type_position",
    );
}

/// ERROR-TYPE-POSITION-PHP: `is Error`, a `match` arm on `Error`, an overload taking a class
/// decomposed for multiple inheritance, and `Error`-typed fields all name the same PHP type.
#[test]
fn error_type_tests_fields_and_overloads_agree_on_php() {
    agree_out_php(
        r#"import Core.Output;
interface Thing { function n(): int; }
class XError implements Error, Thing { constructor(public string message) {} public function n(): int { return 1; } }
class Plain implements Thing { public function n(): int { return 2; } }
open class BaseError implements Error { constructor(public string message) {} }
open class BError implements Error { constructor(public string message) {} public function b(): int { return 2; } }
class MixError extends BaseError, BError { constructor(public string message) {} }
class CodeError implements Error { public int code = 3; constructor(public string message) {} }
class Holder { public Error last; public Error? maybe = null; constructor(public Error first, Error l) { this.last = l; } }
function f(BaseError e): string { return "base"; }
function f(int i): string { return "int"; }
function k(Thing t): string { return match (t) { Error e => "err", default => "no" }; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Thing a = new XError("x"); Thing p = new Plain();
  Output.printLine("{a is Error} {p is Error} {k(a)} {k(p)} {f(new MixError("m"))} {f(3)}");
  Holder h = new Holder(new XError("a"), new XError("b"));
  Output.printLine("{h.first is XError} {h.maybe is null}");
  try { throw new CodeError("c"); } catch (CodeError e) { Output.printLine("{e.message} {e.code}"); }
}"#,
        "true false err no base int\ntrue true\nc 3\n",
        "error_type_tests",
    );
}

/// ERROR-TYPE-POSITION-PHP: a declared foreign `\Error`-family class is a Phorj `Error`, so an
/// `Error`-typed parameter, `is Error` and an overload on `Error` accept it on the PHP leg.
#[test]
fn a_foreign_error_family_class_is_an_error_on_php() {
    let Some(php) = php_or_gate("a_foreign_error_family_class_is_an_error_on_php") else {
        return;
    };
    let src = with_pkg(
        r#"import Core.Output;
declare function intdiv(int a, int b): int;
declare class DivisionByZeroError implements Error { function getMessage(): string; }
function k(Error e): string { return "err"; }
function k(int i): string { return "int"; }
function f(Error e): string { return "f"; }
#[Entry(kind: EntryKind.Cli)]
function main(): void {
  try { int q = intdiv(10, 0); Output.printLine("{q}"); }
  catch (DivisionByZeroError e) { Output.printLine("{e is Error} {k(e)} {f(e)} {k(1)}"); }
}"#,
    );
    let php_src = cli::cmd_transpile(&src).expect("transpiles");
    assert_eq!(
        run_php(&php, &php_src, "foreign_error_family"),
        "true err f int\n",
        "PHP leg for:\n{php_src}"
    );
}

/// TRANSPILE-XPKG-STATIC-INIT-NEVER-RUN: a multi-package project runs its non-literal static
/// initializers before `main` on PHP too, in every package, including a non-public static and a
/// singleton behind a private constructor.
#[test]
fn a_multi_package_project_runs_its_static_initializers_on_php() {
    let entry = write_plain_project(
        "xpkg_statics",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\nimport Acme.Cfg.Settings;\nclass Local { public static int twice = 2 * 21; private static int hidden = 1 + 1; private static Local inst = new Local(5); private constructor(public int n) {} public static function seen(): int { return Local.hidden; } public static function one(): Local { return Local.inst; } }\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  Output.printLine(\"{Settings.limit} {Settings.label} {Local.twice} {Local.seen()} {Local.one().n}\");\n}\n",
            ),
            (
                "Acme/Cfg/Settings.phg",
                "package Acme.Cfg;\npublic class Settings {\n  public static int limit = 3 * 7;\n  public static string label = \"x\" + \"y\";\n}\n",
            ),
        ],
    );
    project_agrees_php(&entry, "21 xy 42 2 5\n", "xpkg_statics");
}

/// XPKG-STATIC-INIT-NEW-REFUSED: a static initializer in a package other than `Main` names its
/// own class, a sibling, a same-package function and a third package, and runs on every leg.
#[test]
fn static_initializers_outside_main_resolve_their_names() {
    let entry = write_plain_project(
        "xpkg_static_names",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\nimport Acme.Cfg.Settings;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  Output.printLine(\"{Settings.one().n} {Settings.item.v} {Settings.made} {Settings.base} {Settings.seen()} {Settings.ext} {Settings.one().own.v}\");\n}\n",
            ),
            (
                "Acme/Cfg/Settings.phg",
                "package Acme.Cfg;\nimport Acme.Lib.Ext;\npublic class Settings {\n  private static Settings inst = new Settings(5);\n  public static Item item = new Item(4);\n  public static int made = Settings.make();\n  public static int base = baseValue() + 1;\n  private static int hidden = 1 + 1;\n  public static int ext = Ext.seven() * 2;\n  public Item own = new Item(baseValue());\n  private constructor(public int n) {}\n  public static function one(): Settings { return Settings.inst; }\n  public static function make(): int { return new Item(3).v; }\n  public static function seen(): int { return Settings.hidden; }\n}\n",
            ),
            ("Acme/Cfg/Item.phg", "package Acme.Cfg;\npublic class Item { constructor(public int v) {} }\n"),
            ("Acme/Cfg/base.phg", "package Acme.Cfg;\nfunction baseValue(): int { return 10; }\n"),
            ("Acme/Lib/Ext.phg", "package Acme.Lib;\npublic class Ext { public static function seven(): int { return 7; } }\n"),
        ],
    );
    project_agrees_php(&entry, "5 4 3 11 2 14 10\n", "xpkg_static_names");
}

/// DECIMAL-CMP-ALIGN-OVERFLOW: two decimals whose scales are far apart overflow i128 when aligned,
/// and the order must still come out right on every leg (the native legs answered `false` to both
/// `<` and `>`).
#[test]
fn decimals_of_far_apart_scales_still_order() {
    agree_out_php(
        "import Core.Output;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  decimal big = 100000000000000000000000000000000000000d;\n  decimal tiny = 0.000000000000000000000000000000000000001d;\n  Output.printLine(\"{big > tiny} {big < tiny} {tiny < big} {(0d - big) < tiny} {big >= tiny} {tiny > (0d - big)} {big == tiny}\");\n}\n",
        "true false true true true true false\n",
        "decimal_far_scales",
    );
}

/// DECIMAL-INTERMEDIATE-OVERFLOW: `%` and `Decimal.divide` must not fault when only an intermediate
/// (the aligned or power-of-ten-scaled operand) overflows i128 and the result itself fits.
#[test]
fn decimal_remainder_and_divide_survive_an_overflowing_intermediate() {
    agree_out_php(
        "import Core.Output;\nimport Core.Decimal;\nimport Core.Decimal.RoundingMode;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  decimal big = 100000000000000000000000000000000000000d;\n  decimal tiny = 0.000000000000000000000000000000000000003d;\n  decimal step = 0.000000000000000000000000000000000000007d;\n  Output.printLine(\"{0d + tiny} {Decimal.round(0d, 50, new RoundingMode.HalfUp())}\");\n  Output.printLine(\"{tiny % 7d} {(0d - tiny) % 7d}\");\n  Output.printLine(\"{big % step} {(0d - big) % step}\");\n  Output.printLine(\"{Decimal.divide(10d, 7d, 38, new RoundingMode.HalfUp())}\");\n  Output.printLine(\"{Decimal.divide(10d, 7d, 38, new RoundingMode.Down())}\");\n  Output.printLine(\"{Decimal.divide(-10d, 7d, 38, new RoundingMode.Floor())}\");\n  Output.printLine(\"{Decimal.divide(tiny, 1000d, 0, new RoundingMode.HalfUp())} {Decimal.divide(tiny, 1000d, 0, new RoundingMode.Ceiling())} {Decimal.divide(0d - tiny, 1000d, 0, new RoundingMode.Floor())} {Decimal.divide(0d - tiny, 1000d, 0, new RoundingMode.Up())}\");\n}\n",
        "0.000000000000000000000000000000000000003 0.00000000000000000000000000000000000000000000000000\n0.000000000000000000000000000000000000003 -0.000000000000000000000000000000000000003\n0.000000000000000000000000000000000000005 -0.000000000000000000000000000000000000005\n1.42857142857142857142857142857142857143\n1.42857142857142857142857142857142857142\n-1.42857142857142857142857142857142857143\n0 1 -1 -1\n",
        "decimal_intermediate_overflow",
    );
}

/// DECIMAL-INTERMEDIATE-OVERFLOW, the sweep: rounding a scale-39 decimal down to scale 0 and turning
/// it into an int must not fault or come back null natively (its integer part is 0), zero compares
/// against it, and a quotient that really passes i128 still faults on every leg.
#[test]
fn far_scale_decimals_round_convert_and_still_fault_past_range() {
    agree_out_php(
        "import Core.Output;\nimport Core.Decimal;\nimport Core.Decimal.RoundingMode;\nimport Core.Conversion;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  decimal tiny = 0.000000000000000000000000000000000000003d;\n  decimal zero = 0d * tiny;\n  Output.printLine(\"{Decimal.round(tiny, 0, new RoundingMode.Up())} {Decimal.round(tiny, 0, new RoundingMode.HalfUp())} {Decimal.round(0d - tiny, 0, new RoundingMode.Floor())} {Decimal.round(zero, 0, new RoundingMode.Up())}\");\n  Output.printLine(\"{Conversion.decimalToInt(tiny) ?? -1} {zero as int ?? -1} {tiny as int ?? -1}\");\n  Output.printLine(\"{0d < tiny} {0d == tiny} {0 < tiny} {tiny > 0} {zero == 0d}\");\n}\n",
        "1 0 -1 0\n0 0 -1\ntrue false true true true\n",
        "decimal_far_scale_sweep",
    );
    agree_err_php(
        "import Core.Output;\nimport Core.Decimal;\nimport Core.Decimal.RoundingMode;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  decimal big = 100000000000000000000000000000000000000d;\n  Output.printLine(\"{Decimal.divide(big, 0.5d, 0, new RoundingMode.HalfUp())}\");\n}\n",
    );
}

/// DECIMAL-PHP-BOUND-TYPO: the PHP leg checked decimal results against a mistyped i128::MAX (about
/// 3·10^9 too high), so `MAX + 1d` printed on PHP while both native legs faulted; and a result of
/// exactly -2^127, which the native legs hold, must print on PHP too.
#[test]
fn decimal_results_at_the_i128_bounds_agree_on_php() {
    agree_err_php(
        "import Core.Output;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  decimal m = 170141183460469231731687303715884105727d;\n  Output.printLine(\"{m + 1d}\");\n}\n",
    );
    agree_out_php(
        "import Core.Output;\nimport Core.Decimal;\nimport Core.Decimal.RoundingMode;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  decimal m = 170141183460469231731687303715884105727d;\n  Output.printLine(\"{m} {0d - m - 1d}\");\n  Output.printLine(\"{Decimal.divide(-85070591730234615865843651857942052864d, 0.5d, 0, new RoundingMode.Down())}\");\n  Output.printLine(\"{Decimal.of(\\\"170141183460469231731687303715884105727\\\") ?? -1d} {Decimal.of(\\\"170141183460469231731687303715884105728\\\") ?? -1d} {Decimal.of(\\\"-170141183460469231731687303715884105728\\\") ?? -1d}\");\n}\n",
        "170141183460469231731687303715884105727 -170141183460469231731687303715884105728\n-170141183460469231731687303715884105728\n170141183460469231731687303715884105727 -1 -1\n",
        "decimal_i128_bounds",
    );
    // An exact quotient or a remainder whose value is exactly representable never faults:
    // `MIN / 1` is MIN and `MIN % -1` is 0, on every leg.
    agree_out_php(
        "import Core.Output;\n#[Entry(kind: EntryKind.Cli)] function main(): void {\n  decimal m = 0d - 170141183460469231731687303715884105727d - 1d;\n  Output.printLine(\"{m / 1d} {m % -1d} {m % -1.0d}\");\n}\n",
        "-170141183460469231731687303715884105728 0 0.0\n",
        "decimal_i128_min_quotient_remainder",
    );
}

/// REFLECT-CLASSNAME-MAIN-NAMESPACE + F-029 item 2: in a multi-package project the transpiled PHP puts
/// `Main` in `namespace Main`, and `get_class` returns `Main\Local`; the oracle names a `Main` class
/// bare. `className`, `typeName` and `Debug.dump` of a `Main` class and enum must agree on every leg,
/// and a library class keeps its qualified name everywhere.
#[test]
fn a_main_class_is_named_bare_in_a_multi_package_project() {
    let entry = write_plain_project(
        "reflect_main_ns",
        &[
            (
                "main.phg",
                "package Main;\nimport Core.Output;\nimport Core.Reflection;\nimport Core.String;\nimport Core.DebugModule;\nimport Core.DebugModule.Debug;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Acme.Geo.Rect;\ninterface Shape { function area(): int; }\nopen class Base { constructor(public int n) {} }\nclass Local extends Base implements Shape { function area(): int { return this.n; } }\nenum Tint { Red, Blue }\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    Local l = new Local(1);\n    Output.printLine(Reflection.className(l) ?? \"null\");\n    Output.printLine(Reflection.typeName(l));\n    Output.printLine(Reflection.className(new Rect(2)) ?? \"null\");\n    Output.printLine(Reflection.className(new Blue()) ?? \"null\");\n    discard Debug.dump(l);\n    discard Debug.dump(new Red());\n    Output.printLine(\"{String.join(Reflection.parents(l), \",\")} {String.join(Reflection.interfaces(l), \",\")} {String.join(Reflection.methods(l), \",\")}\");\n}\n",
            ),
            ("Acme/Geo/Rect.phg", "package Acme.Geo;\nclass Rect { constructor(public int w) {} }\n"),
        ],
    );
    project_agrees_php(
        &entry,
        "Local\nLocal\nAcme\\Geo\\Rect\nBlue\nLocal { n: 1 }\nTint.Red\nBase Shape area\n",
        "reflect_main_ns",
    );
}

/// EMPTY-VALUE-OBSERVED-AS-NULL-ON-PHP (`is null` half): an `empty` value is PHP `null`, so a bare
/// `is_null` told the legs apart. A test whose operand's static type holds `empty` and cannot hold
/// `null` is `false` on every leg, and the operand is still evaluated once.
#[test]
fn an_empty_value_is_not_null_on_any_leg() {
    agree_out_php(
        "import Core.Output;\nfunction side(): empty { Output.printLine(\"side\"); }\nfunction pick(bool b): empty | int { if (b) { return 3; } return side(); }\n#[Entry(kind: EntryKind.Cli)]\nfunction main(): void {\n    empty e = side();\n    Output.printLine(\"{e is null}\");\n    Output.printLine(\"{side() is null}\");\n    Output.printLine(\"{pick(false) is null} {pick(true) is null}\");\n    int? o = null;\n    Output.printLine(\"{o is null}\");\n}\n",
        "side\nfalse\nside\nfalse\nside\nfalse false\ntrue\n",
        "empty_is_null",
    );
}

/// PHP keeps a `bool` map key as an int: every place that hands one to the program gives a `bool` back.
#[test]
fn a_bool_map_key_stays_a_bool() {
    let src = r#"package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output; import Core.Map; import Core.List;
#[Entry(kind: EntryKind.Cli)] function main(): void {
  Map<bool, int> m = [true => 1, false => 0];
  for (bool k in m.keys()) { Output.printLine("{k == true}"); }
  for (bool k, int v in m) { Output.printLine("{k == true} {v}"); }
  for ((k, v) in Map.entries(m)) { Output.printLine("{k == true} {v}"); }
  for (bool k in List.groupBy([1, 2], function(int x): bool => x > 1).keys()) { Output.printLine("{k == true}"); }
}
"#;
    agree_out_php(
        src,
        "true\nfalse\ntrue 1\nfalse 0\ntrue 1\nfalse 0\nfalse\ntrue\n",
        "bool map keys",
    );
}
