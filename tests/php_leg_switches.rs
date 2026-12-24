//! The commit hook runs the suite with `PHORJ_SKIP_PHP=1`, on a machine whose `php` may be an old one.
//! A test that asks for the oracle (`PHORJ_PHP`) must look at that switch too.

use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn a_test_with_a_php_leg_honours_the_skip_switch() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("tests"), &mut files);
    sources(&root.join("src"), &mut files);
    let (mut asks, mut deaf) = (0, Vec::new());
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        // Split, so that this file is not one of its own findings.
        let named = |l: &str| {
            let code = l.trim_start();
            !code.starts_with("//")
                && (code.contains(concat!("\"PHORJ", "_PHP\""))
                    || code.contains(concat!("new(\"p", "hp\")")))
        };
        // `phg benchmark` itself runs a `php`: in a file with both, the tests are below.
        let tests = text.rsplit("#[cfg(test)]").next().unwrap();
        if tests.contains(concat!("#[te", "st]")) && tests.lines().any(named) {
            asks += 1;
            if !text.contains("var(\"PHORJ_SKIP_PHP\")") {
                deaf.push(f.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    assert!(asks > 20, "the scan found only {asks} files with a PHP leg");
    assert!(deaf.is_empty(), "no `PHORJ_SKIP_PHP` check in {deaf:?}");
}
