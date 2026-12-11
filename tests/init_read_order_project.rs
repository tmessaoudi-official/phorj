//! `E-INIT-READ-BEFORE-SET` (DEC-587, code name DEC-610) in a multi-file project: the parent class
//! lives in another package, so the replay must find it under its project name. The checker unit
//! tests (`src/checker/tests/init_read_order.rs`) cover the single-file shapes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use phorj::{cli, loader};

const CODE: &str = "E-INIT-READ-BEFORE-SET";

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let unique = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "phorj_init_read_it_{}_{unique}",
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

const HEAD: &str = "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\n";

/// The library parent: its initializer reads the field its constructor promotes.
const PARENT: &str = "package Acme.Zoo;\nopen class Animal {\n  int legs2 = this.legs * 2;\n  constructor(public int legs) {}\n}";

fn project(main: &str) -> (TempDir, PathBuf) {
    let tmp = TempDir::new();
    let entry = tmp.write("src/main.phg", &format!("{HEAD}{main}"));
    tmp.write("src/Acme/Zoo/Animal.phg", PARENT);
    (tmp, entry)
}

fn run_err(entry: &Path) -> String {
    let unit = loader::load(entry).expect("project loads");
    cli::treewalk_program(&unit).expect_err("the check must reject the program")
}

#[test]
fn a_cross_package_parent_whose_promoted_field_is_never_set_is_rejected() {
    // `Dog`'s constructor replaces `Animal`'s, so `legs` is never set when `legs2` reads it.
    let (_tmp, entry) = project(
        "import Acme.Zoo.Animal;\n\
         class Dog extends Animal {\n  constructor() {}\n}\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {\n  Output.printLine(\"{new Dog().legs2}\");\n}",
    );
    let err = run_err(&entry);
    assert!(err.contains(CODE), "expected {CODE}, got: {err}");
}

#[test]
fn a_cross_package_parent_whose_constructor_runs_is_kept() {
    // `Dog` inherits `Animal`'s promoting constructor: `legs` is set before `legs2` reads it.
    let (_tmp, entry) = project(
        "import Acme.Zoo.Animal;\n\
         class Dog extends Animal {\n  int tail = 1;\n}\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {\n  Output.printLine(\"{new Dog(4).legs2}\");\n}",
    );
    let unit = loader::load(&entry).expect("project loads");
    let run = cli::treewalk_program(&unit).expect("the program runs");
    let vm = cli::run_program(&unit).expect("the vm runs");
    assert_eq!(run, "8\n");
    assert_eq!(run, vm, "run and vm must be byte-identical");
}

#[test]
fn a_cross_package_forward_to_the_parent_is_kept() {
    // `Dog` forwards to `Animal`'s constructor, which promotes `legs`.
    let (_tmp, entry) = project(
        "import Acme.Zoo.Animal;\n\
         class Dog extends Animal {\n  constructor() { parent.constructor(3); }\n}\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {\n  Output.printLine(\"{new Dog().legs2}\");\n}",
    );
    let unit = loader::load(&entry).expect("project loads");
    let run = cli::treewalk_program(&unit).expect("the program runs");
    assert_eq!(run, "6\n");
}
