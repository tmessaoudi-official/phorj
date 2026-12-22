//! `E-CASE-ONLY-NAME-CLASH` (DEC-648 (a)) across the files of one package: the two spellings
//! live in different files, so the check must see the whole loaded program, not one file. The
//! single-file shapes are in `src/checker/tests/case_clash.rs`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use phorj::{cli, loader};

const CODE: &str = "E-CASE-ONLY-NAME-CLASH";

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let unique = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "phorj_case_clash_it_{}_{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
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

const MAIN: &str = "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\nimport Acme.Zoo.countLegs;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n  Output.printLine(\"{countLegs()}\");\n}";

#[test]
fn a_case_only_clash_split_across_two_files_is_refused() {
    let tmp = TempDir::new();
    let entry = tmp.write("src/main.phg", MAIN);
    tmp.write(
        "src/Acme/Zoo/legs.phg",
        "package Acme.Zoo;\npublic function countLegs() -> int { return 4; }",
    );
    tmp.write(
        "src/Acme/Zoo/more.phg",
        "package Acme.Zoo;\npublic function countlegs() -> int { return 5; }",
    );
    let unit = loader::load(&entry).expect("project loads");
    let err = cli::treewalk_program(&unit).expect_err("the check must reject the program");
    assert!(err.contains(CODE), "expected {CODE}, got: {err}");
}

#[test]
fn the_same_project_without_the_clash_runs() {
    let tmp = TempDir::new();
    let entry = tmp.write("src/main.phg", MAIN);
    tmp.write(
        "src/Acme/Zoo/legs.phg",
        "package Acme.Zoo;\npublic function countLegs() -> int { return 4; }",
    );
    let unit = loader::load(&entry).expect("project loads");
    assert_eq!(cli::treewalk_program(&unit).expect("runs"), "4\n");
}
