//! `phg test` — discover and run `test "name" { … }` blocks (M-Test T3).
//!
//! Discovery: with no path, every `*.phg` under the project's `tests/` directory (the project root
//! is the nearest ancestor holding a `src/` directory, else the current directory); with a path, that
//! file, or every `*.phg` under that directory.
//!
//! Each file is loaded through the normal loader (so a test gets packages, imports, cross-package
//! types — a real program) and validated once in **test mode** (`cli::check_and_expand_tests`, which allows `test`
//! items). Then every `test` block is run **independently on the interpreter**: the block's body is
//! lowered into a synthetic `main` and routed through the ordinary `check_and_expand` → `interpret`
//! pipeline, so every front-end pass (alias/generic/`html`/UFCS/`new` rewrites) processes the body
//! exactly as it would a normal function — no test-specific backend path. A failing assertion (or
//! any other fault) surfaces as a runtime error with its stack trace; the runner records it and
//! moves on. Exit code is `0` iff every test passed, else `1`.

use std::path::{Path, PathBuf};

use crate::ast::{ClassMember, Expr, FunctionDecl, Item, Program, Stmt, StrPart, Type, Visibility};
use crate::diagnostic::one_line;
use crate::interpreter::interpret_main;
use crate::loader::{self, Unit};
use crate::token::Span;

use super::check_and_expand;

/// One test's result: its file, its name, and `None` on pass or the rendered error on failure. A
/// file that fails to load/check contributes a single outcome with a sentinel name.
struct Outcome {
    file: String,
    name: String,
    error: Option<String>,
}

/// Run `phg test` over `paths` (empty ⇒ the project's `tests/` directory). Returns the report text
/// and the process exit code (`0` all-pass, `1` any failure or a discovery error).
pub fn cmd_test(paths: &[String]) -> (String, i64) {
    // On the same 256 MB worker as `phg run` (`on_deep_stack`), so recursion is bounded by
    // `limits::MAX_CALL_DEPTH` and faults cleanly: on the caller's thread a test that recursed as deep
    // as `phg run` allows overflowed the native stack and aborted the whole runner.
    super::pipeline::on_deep_stack(|| run_all(paths))
}

fn run_all(paths: &[String]) -> (String, i64) {
    let files = match discover(paths) {
        Ok(f) => f,
        Err(e) => return (format!("test discovery failed: {e}\n"), 1),
    };
    if files.is_empty() {
        return (
            "no test files found (looked for `*.phg` under `tests/`)\n".to_string(),
            0,
        );
    }

    let mut out = String::new();
    let mut outcomes: Vec<Outcome> = Vec::new();
    for file in &files {
        run_file(file, &mut out, &mut outcomes);
    }

    let failed = outcomes.iter().filter(|o| o.error.is_some()).count();
    let passed = outcomes.len() - failed;
    if failed > 0 {
        out.push_str("\nfailures:\n");
        for o in outcomes.iter().filter(|o| o.error.is_some()) {
            let msg = o.error.as_deref().unwrap_or("");
            out.push_str(&format!("\n  {} :: {}\n", o.file, one_line(&o.name)));
            for line in msg.lines() {
                out.push_str(&format!("    {line}\n"));
            }
        }
    }
    out.push_str(&format!(
        "\n{passed} passed, {failed} failed, {} tests in {} files\n",
        outcomes.len(),
        files.len()
    ));
    (out, i64::from(failed > 0))
}

/// Load, validate (test mode), and run every `test` block in one file, appending a per-test result
/// line to `out` and an [`Outcome`] per test (or one sentinel outcome if the file itself is bad).
fn run_file(file: &Path, out: &mut String, outcomes: &mut Vec<Outcome>) {
    let fname = one_line(file.display());
    let unit = match loader::load(file) {
        Ok(u) => u,
        Err(e) => {
            out.push_str(&format!("{fname} :: <load> ... FAILED\n"));
            outcomes.push(Outcome {
                file: fname,
                name: "<load>".into(),
                error: Some(e),
            });
            return;
        }
    };
    // Validate the whole file once, in test mode (so `test` items are allowed) — through the SAME
    // front end as `phg check` and the LSP, never the raw checker.
    //
    // This used to call `checker::check_tests` directly. That is the raw checker: no prelude
    // injection, no intrinsic/variant import resolution, no DI/Db desugar — so every symbol existing
    // only in an injected prelude came back as the user's own `E-UNKNOWN-IDENT`, and any program
    // importing `Core.Http` / `Core.Database` / `Core.Secret` / `Core.DI` / `Core.Runtime.EntryKind`
    // could not be `phg test`ed at all, while `phg check` and `phg run` accepted it happily. Worse,
    // the first unknown identifier cascaded into three more messages, so the report misdirected
    // toward the user's file. DEC-252 closed exactly this hole for the LSP; `phg test` was the
    // surface it was never routed through (KNOWN_ISSUES §TEST-RAW-CHECKER).
    //
    // `check_and_expand_tests` is `check_and_expand` with the test-mode flag threaded through the
    // shared body. ⚠ It does NOT yet make the three surfaces equivalent — the LSP still calls the
    // non-test path (see the caveat on `cli::check_and_expand_tests`). A milestone panel disproved
    // the earlier "≡ by construction" wording here on 2026-09-02. The item-desugar half of that
    // finding is CLOSED (CD-31): the walks carry explicit `Item::Test` arms. It returns the EXPANDED program; the runner deliberately keeps using
    // `unit.program` below, because lowering test bodies into synthetic mains is its own concern and
    // each lowered body goes through the ordinary compile path afterwards.
    if let Err(rendered) = crate::cli::check_and_expand_tests(&unit.program, &unit.diag_src) {
        out.push_str(&format!("{fname} :: <check> ... FAILED\n"));
        outcomes.push(Outcome {
            file: fname,
            name: "<check>".into(),
            error: Some(rendered),
        });
        return;
    }

    // DEC-525: a file loads its whole package, so the unit also holds its package-mates' `test` blocks.
    // Run only THIS file's — the loaded file owns span window `[0, len]` (`loader::SpanWindows`).
    let own_len = match file.canonicalize().ok().and_then(|c| unit.sources.get(&c)) {
        Some(text) => text.len(),
        // A single-file unit carries no `sources`, and `diag_src` is then the whole file.
        None if unit.sources.is_empty() => unit.diag_src.len(),
        // Never silently run nothing: a merged unit that lacks this file's text is a loader bug.
        None => {
            out.push_str(&format!("{fname} :: <load> ... FAILED\n"));
            outcomes.push(Outcome {
                file: fname,
                name: "<load>".into(),
                error: Some("internal error: the loaded unit has no source for this file".into()),
            });
            return;
        }
    };
    let tests: Vec<(String, Vec<Stmt>, Span)> = unit
        .program
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Test { name, body, span } if span.start <= own_len => {
                Some((name.clone(), body.clone(), *span))
            }
            _ => None,
        })
        .collect();

    for (name, body, span) in tests {
        let error = guarded(|| run_one(&unit, &body, span));
        let status = if error.is_none() { "ok" } else { "FAILED" };
        out.push_str(&format!("{fname} :: {} ... {status}\n", one_line(&name)));
        outcomes.push(Outcome {
            file: fname.clone(),
            name,
            error,
        });
    }
}

/// What `run` says, or that it panicked: a defect of `phg` in one test must not lose what the others say.
fn guarded(run: impl FnOnce() -> Option<String>) -> Option<String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|why| {
        let text = why.downcast_ref::<String>().map(String::as_str);
        let text = text.or_else(|| why.downcast_ref::<&str>().copied());
        Some(format!(
            "`phg` itself stopped here, which is a defect of `phg`: {}",
            text.unwrap_or("no reason given")
        ))
    })
}

/// Run a single `test` body: lower it into a synthetic `main`, route it through the ordinary
/// check/expand/interpret pipeline, and return `None` on success or the rendered fault on failure.
fn run_one(unit: &Unit, body: &[Stmt], span: Span) -> Option<String> {
    let synth = synthesize_main(&unit.program, body, span);
    match check_and_expand(&synth, &unit.diag_src) {
        // `interpret_main`, not `interpret`: a `Runtime.exit(n)` (or `Debug.dd`) ends the body early,
        // and a non-zero status is a failure, never a pass.
        Ok(mut expanded) => {
            fault_foreign_bodies(&mut expanded);
            match interpret_main(&expanded) {
                Ok((_stdout, 0)) => None,
                Ok((_stdout, code)) => Some(format!("the test exited with exit code {code}")),
                Err(mut e) => {
                    let src = unit.attribute_frames(&mut e);
                    Some(e.render(&src))
                }
            }
        }
        // The file already type-checked in test mode; a failure here is unexpected, but surface it.
        Err(err) => Some(err),
    }
}

/// A foreign `declare` has no body the Rust backends can run, and a unit holds every declaration file
/// of its project, so the whole-program gate of `phg run` would refuse every test of that project.
/// Each foreign function, method and constructor gets a body that faults instead: a test that calls one
/// fails and names it, and the others run.
fn fault_foreign_bodies(program: &mut Program) {
    let fault = |name: &str, span: Span| {
        let text = format!(
            "E-FOREIGN-RUNTIME: `{name}` is a foreign PHP symbol (`declare`); `phg test` has no PHP runtime to call it"
        );
        vec![Stmt::Expr(
            Expr::Call {
                callee: Box::new(Expr::Ident("panic".into(), span)),
                args: vec![Expr::Str(vec![StrPart::Literal(text)], span)],
                type_args: Vec::new(),
                span,
            },
            span,
        )]
    };
    for item in &mut program.items {
        match item {
            Item::Function(f) if f.foreign => f.body = fault(&f.name, f.span),
            Item::Class(c) if c.foreign => {
                let mut constructed = false;
                for m in &mut c.members {
                    match m {
                        ClassMember::Method(f) => {
                            f.body = fault(&format!("{}.{}", c.name, f.name), f.span);
                        }
                        ClassMember::Constructor { body, span, .. } => {
                            constructed = true;
                            *body = fault(&c.name, *span);
                        }
                        ClassMember::Field { .. } | ClassMember::Hook { .. } => {}
                    }
                }
                if !constructed {
                    c.members.extend([ClassMember::Constructor {
                        modifiers: Vec::new(),
                        params: Vec::new(),
                        throws: Vec::new(),
                        body: fault(&c.name, c.span),
                        span: c.span,
                    }]);
                }
            }
            _ => {}
        }
    }
}

/// Build a runnable program from `program` with the test body as `main`: keep every item except the
/// `test` blocks, then append a `function main(): void { body }`. An entry of the program is a function like
/// any other here, which a test may call. The result has no `test` items, so the normal (non-test-mode)
/// pipeline processes it like any program.
fn synthesize_main(program: &Program, body: &[Stmt], span: Span) -> Program {
    let mut items: Vec<Item> = program
        .items
        .iter()
        .filter(|i| !matches!(i, Item::Test { .. }))
        .cloned()
        .collect();
    for i in &mut items {
        // DEC-191: entries are attribute-declared; the one below is the program's only one.
        let strip = |f: &mut FunctionDecl| f.attrs.retain(|a| !crate::ast::is_entry_attr(a));
        match i {
            Item::Function(f) => strip(f),
            Item::Class(c) => c.members.iter_mut().for_each(|m| {
                if let crate::ast::ClassMember::Method(f) = m {
                    strip(f);
                }
            }),
            _ => {}
        }
    }
    // An ordinary function of the file may be called `main`; no program can write the other name.
    let taken = |i: &Item| matches!(i, Item::Function(f) if f.name == "main");
    let name = if items.iter().any(taken) {
        "the test"
    } else {
        "main"
    };
    items.push(Item::Function(FunctionDecl {
        modifiers: Vec::new(),
        // DEC-331 D1: the synthetic test entry is a CLI driver — `#[Entry(kind: EntryKind.Cli)]`.
        // Zero span = the synthetic marker the import-gate exempts (no user wrote this).
        attrs: vec![crate::ast::entry_attr(
            "Cli",
            crate::token::Span {
                start: 0,
                len: 0,
                line: 0,
                col: 0,
            },
        )],
        vis: Visibility::Public,
        name: name.into(),
        type_params: Vec::new(),
        type_param_bounds: Vec::new(),
        params: Vec::new(),
        ret: Some(Type::Named {
            name: "void".into(),
            args: Vec::new(),
            span,
        }),
        throws: Vec::new(),
        body: body.to_vec(),
        foreign: false,
        generic_ret_from_param: None,
        private_window: None,
        answers: Vec::new(),
        span,
    }));
    Program {
        package: program.package.clone(),
        items,
        span: program.span,
        files: program.files.clone(),
    }
}

/// Resolve the test files to run. Empty `paths` ⇒ `<project-root>/tests/` (project root = nearest
/// ancestor with a `src/` directory, else the current directory). A path argument is taken literally:
/// a file runs as-is, a directory is searched recursively for `*.phg`.
fn discover(paths: &[String]) -> Result<Vec<PathBuf>, String> {
    if paths.is_empty() {
        let root = project_root();
        let tests = root.join("tests");
        return loader::discover_phg(&tests);
    }
    let mut out = Vec::new();
    for p in paths {
        let path = Path::new(p);
        if path.is_dir() {
            out.extend(loader::discover_phg(path)?);
        } else if path.is_file() {
            out.push(path.to_path_buf());
        } else {
            return Err(format!("no such file or directory: {}", one_line(p)));
        }
    }
    Ok(out)
}

/// The nearest ancestor of the current directory that contains a `src/` directory (the DEC-282
/// app-root marker), else the current directory itself.
fn project_root() -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut dir = cwd.as_path();
    loop {
        if dir.join("src").is_dir() {
            return dir.to_path_buf();
        }
        match dir.parent() {
            Some(p) => dir = p,
            None => return cwd,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::guarded;

    /// One test that breaks `phg` is reported as failed, and the run goes on.
    #[test]
    fn a_panic_is_one_failed_test() {
        assert_eq!(guarded(|| None), None);
        assert_eq!(guarded(|| Some("no".into())).as_deref(), Some("no"));
        let said = guarded(|| panic!("index {}", 3)).unwrap();
        assert!(said.contains("a defect of `phg`: index 3"), "{said}");
        let said = guarded(|| panic!("plain")).unwrap();
        assert!(said.ends_with("plain"), "{said}");
    }
}
