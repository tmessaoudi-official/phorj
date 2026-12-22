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

/// Never-false-reject twin: PHP folds case inside one namespace only, so the same pair split
/// across two packages is two distinct names and must still check and run.
#[test]
fn a_case_only_pair_in_two_packages_runs() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\nimport Acme.Zoo.countLegs;\nimport Acme.Farm.countlegs;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n  Output.printLine(\"{countLegs()} {countlegs()}\");\n}",
    );
    tmp.write(
        "src/Acme/Zoo/legs.phg",
        "package Acme.Zoo;\npublic function countLegs() -> int { return 4; }",
    );
    tmp.write(
        "src/Acme/Zoo/HttpPen.phg",
        "package Acme.Zoo;\npublic class HttpPen {}",
    );
    tmp.write(
        "src/Acme/Farm/legs.phg",
        "package Acme.Farm;\npublic function countlegs() -> int { return 2; }",
    );
    tmp.write(
        "src/Acme/Farm/HTTPPen.phg",
        "package Acme.Farm;\npublic class HTTPPen {}",
    );
    let unit = loader::load(&entry).expect("project loads");
    assert_eq!(cli::treewalk_program(&unit).expect("runs"), "4 2\n");
}

/// PHP namespaces fold case too: `Acme.Zoo.legs` and `AcMe.Zoo.legs` are one PHP function, and
/// the message names both package paths, since their last segments are equal.
#[test]
fn package_paths_differing_only_in_case_are_refused_with_both_paths_named() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\nimport Acme.Zoo.legs;\nimport AcMe.Zoo.legs as legz;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n  Output.printLine(\"{legs()} {legz()}\");\n}",
    );
    tmp.write(
        "src/Acme/Zoo/a.phg",
        "package Acme.Zoo;\npublic function legs() -> int { return 4; }",
    );
    tmp.write(
        "src/AcMe/Zoo/a.phg",
        "package AcMe.Zoo;\npublic function legs() -> int { return 2; }",
    );
    let unit = loader::load(&entry).expect("project loads");
    let err = cli::treewalk_program(&unit).expect_err("the check must reject the program");
    assert!(err.contains(CODE), "expected {CODE}, got: {err}");
    assert!(
        err.contains("Acme.Zoo.legs") && err.contains("AcMe.Zoo.legs"),
        "expected both package paths named, got: {err}"
    );
}

/// `type A = T;` over a type imported from another package names that type.
#[test]
fn an_alias_of_an_imported_type_names_it() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\nimport Acme.Zoo.Dog;\ntype Pet = Dog;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {\n  Pet p = new Dog(3);\n  Output.printLine(\"{p.age}\");\n}",
    );
    tmp.write(
        "src/Acme/Zoo/Dog.phg",
        "package Acme.Zoo;\npublic class Dog { constructor(public int age) {} }",
    );
    let unit = loader::load(&entry).expect("project loads");
    assert_eq!(cli::treewalk_program(&unit).expect("runs"), "3\n");
}
