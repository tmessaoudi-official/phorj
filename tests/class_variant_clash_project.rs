//! DEC-737 (a), reading (i), in a library package: a class and an enum variant of ONE package may not
//! share a name, there as in `Main`. Before the ruling the class won inside the library (its key is
//! package-qualified, the variant's name is bare), while in `Main` the variant won: the same two
//! declarations meant different things by package. A class imported from ANOTHER package beside a
//! local variant of its name is not covered by the ruling (recorded PENDING, DEC-740).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use phorj::{cli, loader};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let unique = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "phorj_class_variant_clash_{}_{unique}",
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

const MAIN: &str = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n\
import Acme.Geo.Inner;\n\
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(Inner.go()); }\n";

fn run(entry: &Path) -> Result<String, String> {
    let unit = loader::load(entry).expect("project loads");
    cli::treewalk_program(&unit)
}

#[test]
fn a_library_class_and_a_variant_of_its_package_may_not_share_a_name() {
    let tmp = TempDir::new();
    let entry = tmp.write("src/main.phg", MAIN);
    tmp.write(
        "src/Acme/Geo/Point.phg",
        "package Acme.Geo;\nclass Point { constructor(public int x) {} }\n",
    );
    tmp.write(
        "src/Acme/Geo/Inner.phg",
        "package Acme.Geo;\nimport Acme.Geo.Point;\nprivate enum Mark { Point(int n), None() }\n\
         class Inner {\n  static function go(): string { Point p = new Point(5); return \"inner {p.x}\"; }\n}\n",
    );
    let err = run(&entry).expect_err("the shared name must be refused in a library too");
    assert!(
        err.contains("E-VARIANT-AMBIGUOUS"),
        "want E-VARIANT-AMBIGUOUS, got:\n{err}"
    );
    assert!(
        err.contains("`Point`") && err.contains("`Mark`"),
        "want the names, got:\n{err}"
    );
    assert_eq!(
        err.matches("type error").count(),
        1,
        "want one diagnostic, got:\n{err}"
    );
}

#[test]
fn a_variant_of_another_packages_class_name_is_not_this_rule() {
    // Control: the library's class and `Main`'s variant are in different packages (the PENDING case);
    // this rule leaves it as it was, the imported class winning on both engines.
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n\
         import Acme.Geo.Point;\nenum Shape { Point(int n), Dot() }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { Point p = new Point(3); Output.printLine(\"{p.x}\"); }\n",
    );
    tmp.write(
        "src/Acme/Geo/Point.phg",
        "package Acme.Geo;\nclass Point { constructor(public int x) {} }\n",
    );
    let unit = loader::load(&entry).expect("project loads");
    let tree = cli::treewalk_program(&unit).expect("not this rule");
    let vm = cli::run_program(&unit).expect("the vm runs");
    assert_eq!(tree, "3\n");
    assert_eq!(tree, vm, "run and vm must be byte-identical");
}
