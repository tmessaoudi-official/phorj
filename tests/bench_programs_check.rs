//! Every benchmark program checks: the gate that runs them times out of reach of a cloud session, so a
//! language change that breaks one would show up on the next timed run only.

use std::path::{Path, PathBuf};

fn programs(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            programs(&path, out);
        } else if path.extension().is_some_and(|x| x == "phg") {
            out.push(path);
        }
    }
}

#[test]
fn every_benchmark_program_checks() {
    let mut all = Vec::new();
    programs(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("bench"),
        &mut all,
    );
    all.sort();
    let off = phorj::cli::unavailable_gated_modules();
    let (mut broken, mut checks) = (Vec::new(), 0);
    for path in &all {
        let source = std::fs::read_to_string(path).unwrap();
        if off.iter().any(|m| source.contains(m.as_str())) {
            eprintln!("skipped, module not in this build: {}", path.display());
            continue;
        }
        // A library file is checked with the program that imports it.
        if path.iter().any(|dir| dir == "src") {
            continue;
        }
        let checked = phorj::loader::load(path)
            .and_then(|unit| phorj::cli::check_program(&unit.program, &unit.diag_src));
        if let Err(e) = checked {
            broken.push(format!("{}: {e}", path.display()));
        }
        checks += 1;
    }
    assert!(checks >= 60, "only {checks} programs checked");
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
