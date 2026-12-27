//! `phg test` runner integration tests (M-Test T3). Drives `cli::cmd_test` against throwaway temp
//! directories holding `.phg` test files — covering a passing test, a failing assertion, a real
//! runtime fault, a file-level type error, and the discovery/exit-code contract.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use phorj::cli;

/// A unique temp dir, removed on drop.
struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let unique = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "phorj_mtest_it_{tag}_{}_{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
    fn write(&self, rel: &str, contents: &str) -> PathBuf {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, contents).unwrap();
        p
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The committed self-hosted suite under `selftest/` must always pass (it doubles as the M-Test
/// showcase — `selftest/README.md`). It lives outside `examples/`, so the byte-identity differential
/// never touches it; this is its gate.
#[test]
fn the_selftest_suite_is_green() {
    let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("selftest");
    let (report, code) = cli::cmd_test(&[suite.display().to_string()]);
    assert_eq!(code, 0, "selftest/ suite must be green:\n{report}");
    assert!(report.contains("0 failed"), "{report}");
}

#[test]
fn all_passing_tests_exit_zero() {
    let d = TempDir::new("pass");
    d.write(
        "ok_test.phg",
        "package Main;\nimport Core.Test;\n\
         test \"adds\" { Test.assertEquals(2 + 2, 4); }\n\
         test \"booleans\" { Test.assertTrue(1 < 2); Test.assertFalse(2 < 1); }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 0, "all-pass should exit 0:\n{report}");
    assert!(report.contains("2 passed, 0 failed"), "{report}");
}

#[test]
fn failing_assertion_is_reported_and_exits_one() {
    let d = TempDir::new("fail");
    d.write(
        "bad_test.phg",
        "package Main;\nimport Core.Test;\n\
         test \"good\" { Test.assertEquals(1, 1); }\n\
         test \"bad\" { Test.assertEquals(1, 2); }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 1, "a failure should exit 1:\n{report}");
    assert!(report.contains("1 passed, 1 failed"), "{report}");
    assert!(report.contains("assertion failed"), "{report}");
    assert!(
        report.contains(":: bad"),
        "failing test name in report:\n{report}"
    );
}

#[test]
fn real_runtime_fault_fails_the_test() {
    let d = TempDir::new("fault");
    d.write(
        "oob_test.phg",
        "package Main;\n\
         test \"out of range\" { var xs = [1, 2, 3]; var bad = xs[9]; }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 1, "{report}");
    assert!(report.contains("list index out of range"), "{report}");
}

#[test]
fn a_type_error_in_a_test_file_is_a_failure() {
    let d = TempDir::new("typeerr");
    d.write(
        "type_test.phg",
        "package Main;\ntest \"bad types\" { var y = 1 + true; }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 1, "{report}");
    assert!(
        report.contains("<check>"),
        "file-level check failure:\n{report}"
    );
}

#[test]
fn no_test_files_found_exits_zero() {
    let d = TempDir::new("empty");
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 0, "{report}");
    assert!(report.contains("no test files found"), "{report}");
}

#[test]
fn assert_faults_passes_when_the_closure_faults() {
    let d = TempDir::new("faults");
    d.write(
        "faults_test.phg",
        "package Main;\nimport Core.Test;\n\
         test \"oob faults\" { Test.assertFaults(function() => [1, 2, 3][9]); }\n\
         test \"no fault is a failure\" { Test.assertFaults(function() => 1 + 1); }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 1, "{report}");
    assert!(report.contains("1 passed, 1 failed"), "{report}");
    assert!(
        report.contains(":: oob faults ... ok"),
        "the faulting closure should pass:\n{report}"
    );
    assert!(
        report.contains("expected the closure to fault"),
        "the non-faulting closure should fail:\n{report}"
    );
}

#[test]
fn a_single_file_path_runs_just_that_file() {
    let d = TempDir::new("single");
    let f = d.write(
        "one_test.phg",
        "package Main;\nimport Core.Test;\ntest \"x\" { Test.assertTrue(true); }\n",
    );
    let (report, code) = cli::cmd_test(&[f.display().to_string()]);
    assert_eq!(code, 0, "{report}");
    assert!(report.contains("1 passed, 0 failed"), "{report}");
}

/// KNOWN_ISSUES §TEST-RAW-CHECKER — `phg test` used to run the RAW checker, so every symbol that
/// exists only in an injected prelude was reported as the user's own type error.
///
/// `phg check` and `phg run` both accept the program below; `phg test` rejected it with a wall of
/// `E-UNKNOWN-IDENT` and three cascading consequences, none of which is a real defect in the file.
/// This is precisely the hole DEC-252 closed for the LSP and left open here: the LSP was routed
/// through the shared front end, `phg test` was not, so `phg check` ≡ LSP held while
/// `phg check` ≢ `phg test`.
///
/// The blast radius is every injected module — `Core.Http`, `Core.Database`, `Core.Secret`,
/// `Core.DI`'s `inject<T>()`, `Core.Runtime.EntryKind` — so a whole class of programs simply could
/// not be `phg test`ed, and the failure blamed the user.
#[test]
fn a_test_file_using_an_injected_prelude_type_is_checked_through_the_front_end() {
    let d = TempDir::new("prelude");
    d.write(
        "http_test.phg",
        "package Main;\nimport Core.Test;\nimport Core.Http;\nimport Core.Http.ServeConfig;\n\
         test \"the injected ServeConfig is constructible\" {\n\
         \x20   ServeConfig cfg = new ServeConfig(port: 3000);\n\
         \x20   Test.assertEquals(cfg.port, 3000);\n\
         }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    // The point of the test is the ABSENCE of the spurious diagnostic, so assert on that first —
    // a bare exit-code check would also pass if the runner started failing for some new reason.
    assert!(
        !report.contains("E-UNKNOWN-IDENT"),
        "an injected-prelude symbol must not be reported as an unknown identifier:\n{report}"
    );
    assert!(
        !report.contains(":: <check> ... FAILED"),
        "the file-level check must not reject an injected-prelude program:\n{report}"
    );
    assert_eq!(code, 0, "the test file should pass:\n{report}");
    assert!(report.contains("1 passed, 0 failed"), "{report}");
}

/// DEC-486 (Invariant 17): every committed `selftest/*.phg` must pass `phg check` — the same files
/// `phg test` runs. A document containing a `test` item is checked in test mode by `check` and the
/// editors; before this every selftest file was rejected with `E-TEST-OUTSIDE-TESTS` on lines
/// `phg test` accepted. Runs the loader + `check_program`, exactly the CLI's `phg check <file>` path.
#[test]
fn every_selftest_file_type_checks_under_phg_check() {
    let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("selftest");
    let mut checked = 0;
    for entry in std::fs::read_dir(&suite).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("phg") {
            continue;
        }
        let unit = phorj::loader::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let ok = cli::check_program(&unit.program, &unit.diag_src)
            .unwrap_or_else(|e| panic!("`phg check {}` must pass:\n{e}", path.display()));
        assert!(ok.contains("OK"), "{ok}");
        checked += 1;
    }
    assert!(
        checked >= 3,
        "the selftest suite has {checked} files — the loop ran vacuously"
    );
}

/// Project mode: a `test` item in an IMPORTED library file also puts the merged unit in test mode
/// for `phg check`, while the run path on the very same unit still rejects it — the boundary DEC-486
/// draws (test mode belongs to `check` and the editors, never to run/transpile/build).
#[test]
fn a_test_item_in_an_imported_file_checks_but_does_not_run() {
    let dir = TempDir::new("check_project_test_item");
    dir.write(
        "Lib/Box.phg",
        "package Lib;\npublic class Box { }\ntest \"a box builds\" { var b = new Box(); }\n",
    );
    let entry = dir.write(
        "main.phg",
        "package Main;\nimport Lib.Box;\nfunction main() -> void { var b = new Box(); }\n",
    );
    let unit = phorj::loader::load(&entry).expect("load");
    cli::check_program(&unit.program, &unit.diag_src).expect("`phg check` accepts the test item");
    let err = cli::treewalk_program(&unit).expect_err("the run path still rejects the test item");
    assert!(err.contains("E-TEST-OUTSIDE-TESTS"), "{err}");
}

/// DEC-525 (scout row 5e) made a file load its whole package. `phg test` loads each discovered file,
/// so two test files of ONE package each saw the other's `test` blocks too: every test ran twice and
/// half the results were reported under the wrong file. Each file now runs only its own tests.
#[test]
fn each_file_of_a_package_runs_only_its_own_tests() {
    let d = TempDir::new("pkg");
    d.write(
        "src/Acme/Core/a_test.phg",
        "package Acme.Core;\nimport Core.Test;\ntest \"from a\" { Test.assertTrue(true); }\n",
    );
    d.write(
        "src/Acme/Core/b_test.phg",
        "package Acme.Core;\nimport Core.Test;\ntest \"from b\" { Test.assertTrue(true); }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().join("src").display().to_string()]);
    assert_eq!(code, 0, "{report}");
    assert!(
        report.contains("2 passed, 0 failed"),
        "each test runs once:\n{report}"
    );
    for line in report.lines().filter(|l| l.contains(" :: ")) {
        let own = (line.contains("a_test.phg") && line.contains("from a"))
            || (line.contains("b_test.phg") && line.contains("from b"));
        assert!(own, "a test reported under another file: {line}\n{report}");
    }
}

#[test]
fn a_test_recursing_as_deep_as_phg_run_allows_passes() {
    // `phg run` interprets on a 256 MB worker thread (`on_deep_stack`), so recursion is bounded by
    // `limits::MAX_CALL_DEPTH` (4096). `phg test` interpreted on the caller's thread, whose small stack
    // overflowed long before that limit: the runner aborted on a recursion `phg run` handles.
    let d = TempDir::new("deep");
    d.write(
        "deep_test.phg",
        "package Main;\nimport Core.Test;\n\
         function down(int n): int { if (n == 0) { return 0; } return 1 + down(n - 1); }\n\
         test \"deep\" { Test.assertTrue(down(4000) == 4000); }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 0, "{report}");
    assert!(report.contains("deep ... ok"), "{report}");
}

#[test]
fn a_test_that_exits_non_zero_fails() {
    // `Runtime.exit(3)` ends the test body early with a failing status; the runner dropped the exit
    // code and reported the test as passed.
    let d = TempDir::new("exit");
    d.write(
        "exit_test.phg",
        "package Main;\nimport Core.Test;\nimport Core.Runtime;\n\
         test \"exits\" { Runtime.exit(3); Test.assertTrue(false); }\n\
         test \"after\" { Test.assertTrue(true); }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 1, "{report}");
    assert!(report.contains("exits ... FAILED"), "{report}");
    assert!(report.contains("exit code 3"), "{report}");
    assert!(report.contains("after ... ok"), "{report}");
}

#[test]
fn a_test_that_calls_a_foreign_declare_fails_and_the_others_run() {
    // A foreign `declare` has no PHP runtime behind it on the Rust backends: a call must fail the test
    // that makes it, never run to a wrong value. The tests that make none still run.
    let d = TempDir::new("foreign");
    d.write(
        "foreign_test.phg",
        "package Main;\nimport Core.Test;\n\
         declare function strtoupper(string s): string;\n\
         declare class Clock { function now(): int; }\n\
         declare class Timer { constructor(int ms); static function of(int ms): int; }\n\
         test \"upper\" { Test.assertTrue(strtoupper(\"a\") == \"A\"); }\n\
         test \"clock\" { Clock c = new Clock(); Test.assertTrue(true); }\n\
         test \"timer\" { Timer t = new Timer(3); Test.assertTrue(true); }\n\
         test \"plain\" { Test.assertEquals(2 + 2, 4); }\n",
    );
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 1, "{report}");
    for name in ["strtoupper", "Clock", "Timer"] {
        let line = format!("E-FOREIGN-RUNTIME: `{name}` is a foreign PHP symbol");
        assert!(report.contains(&line), "{name}: {report}");
    }
    assert!(report.contains(":: plain ... ok"), "{report}");
    assert!(report.contains("1 passed, 3 failed"), "{report}");
}

#[test]
fn a_project_with_a_declaration_file_still_runs_its_tests() {
    let d = TempDir::new("decl_file");
    d.write(
        "src/php.d.phg",
        "declare function strtoupper(string s): string;\n",
    );
    d.write(
        "src/main_test.phg",
        "package Main;\nimport Core.Test;\ntest \"plain\" { Test.assertEquals(2 + 2, 4); }\n",
    );
    let file = d.path().join("src/main_test.phg");
    let (report, code) = cli::cmd_test(&[file.display().to_string()]);
    assert_eq!(code, 0, "{report}");
    assert!(report.contains("1 passed, 0 failed"), "{report}");
}

/// A file may hold an ordinary function called `main`, and a test may call it.
#[test]
fn a_file_with_a_function_called_main_is_tested() {
    let d = TempDir::new("main");
    let file = "package Main;\nimport Core.Test;\nfunction main(): int { return 7; }\n\
                test \"calls it\" { Test.assertEquals(main(), 7); }\n\
                test \"fails\" { Test.assertEquals(main(), 8); }\n";
    d.write("a_test.phg", file);
    let (report, code) = cli::cmd_test(&[d.path().display().to_string()]);
    assert_eq!(code, 1, "{report}");
    assert!(report.contains("1 passed, 1 failed"), "{report}");
    assert!(!report.contains("the test()"), "{report}");
}

/// The entry of the file is a function like any other for its tests.
#[test]
fn a_test_may_call_the_entry() {
    let d = TempDir::new("entry");
    let file = "package Main;\nimport Core.Output; import Core.Test; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
                #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"m\"); }\n\
                function other(): int { main(); return 3; }\n\
                test \"x\" { main(); Test.assertEquals(other(), 3); }\n";
    let file = d.write("a_test.phg", file);
    let (report, code) = cli::cmd_test(&[file.display().to_string()]);
    assert_eq!(code, 0, "{report}");
}

/// So is an entry that is a static method, which a test may call too.
#[test]
fn an_entry_in_a_class_is_no_entry_of_a_test() {
    let d = TempDir::new("static_entry");
    let file = "package Main;\nimport Core.Test; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n\
                class App { static mutable int runs = 0;\n\
                #[Entry(kind: EntryKind.Cli)] static function main(): void { App.runs = App.runs + 1; } }\n\
                test \"calls it\" { App.main(); Test.assertEquals(App.runs, 1); }\n\
                test \"alone\" { Test.assertEquals(App.runs, 0); }\n";
    let file = d.write("a_test.phg", file);
    let (report, code) = cli::cmd_test(&[file.display().to_string()]);
    assert_eq!(code, 0, "{report}");
    assert!(report.contains("2 passed"), "{report}");
}
