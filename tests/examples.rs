//! Guard rail: every program in `examples/` must be a *runnable* Phorj program.
//! Running `phg run <file>` on each must exit 0. This turns "someone committed a
//! broken/fragment example" into a caught regression rather than a silent rot.

use std::path::Path;
use std::process::Command;

/// Path to the compiled `phorj` binary (Cargo sets this for integration tests).
const BIN: &str = env!("CARGO_BIN_EXE_phg");

#[test]
fn every_example_runs_clean() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut phg: Vec<_> = std::fs::read_dir(&dir)
        .expect("examples/ dir must exist")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "phg"))
        .collect();
    phg.sort();

    assert!(
        !phg.is_empty(),
        "no .phg files found under {}",
        dir.display()
    );

    for file in &phg {
        let out = Command::new(BIN)
            .args(["run", file.to_str().unwrap()])
            .output()
            .expect("spawn phorj");
        assert!(
            out.status.success(),
            "example {} did not run clean (exit {:?}):\n{}",
            file.display(),
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// Every example in every subfolder must at least type-check. `every_example_runs_clean` reads only
/// the top level, and the differential skips impure examples (filesystem, network, stdin), so a
/// language change could break `examples/fs/lines.phg` with no test noticing (found 2026-12-21
/// building DEC-774). Project sources (`src/`, `tests/`, `vendor/`) are checked through their
/// project by the differential, not file by file.
#[test]
fn every_nested_example_type_checks() {
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("examples/ is readable")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        entries.sort();
        for p in entries {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if p.is_dir() {
                if !matches!(name, "src" | "tests" | "vendor") {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "phg") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("examples"),
        &mut files,
    );
    assert!(
        files.len() > 250,
        "the walk found only {} examples",
        files.len()
    );
    let failed: Vec<String> = files
        .iter()
        .filter_map(|f| {
            let out = Command::new(BIN)
                .args(["check", f.to_str().unwrap()])
                .output()
                .expect("spawn phg");
            let err = String::from_utf8_lossy(&out.stderr);
            // An extension this build leaves out is the feature gate, accounted by the
            // differential's `CorpusTally`, not a broken example.
            (!out.status.success() && !err.contains("[E-EXTENSION-DISABLED]"))
                .then(|| format!("{}: {err}", f.display()))
        })
        .collect();
    assert!(
        failed.is_empty(),
        "examples that do not type-check:\n{}",
        failed.join("\n")
    );
}
