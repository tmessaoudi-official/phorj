//! A parameter default naming a variant of an enum from another package (DEFAULT-CROSS-PACKAGE-UNRESOLVED):
//! the loader resolves a default expression like any other expression, so the imported name is found.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use phorj::{cli, loader};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let unique = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "phorj_default_xpkg_{}_{unique}",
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

const HEAD: &str = "package Main;\nimport Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Core.Output;\nimport Lib.Color;\n";

fn run_both(main: &str) -> (String, String) {
    let tmp = TempDir::new();
    let entry: PathBuf = tmp.write("src/main.phg", &format!("{HEAD}{main}"));
    tmp.write(
        "src/Lib/Color.phg",
        "package Lib;\nenum Color { Red, Blue }\n",
    );
    run_entry(&entry)
}

fn run_entry(entry: &Path) -> (String, String) {
    let unit = loader::load(entry).expect("project loads");
    let tw = cli::treewalk_program(&unit).expect("the tree-walker runs");
    let vm = cli::run_program(&unit).expect("the vm runs");
    (tw, vm)
}

#[test]
fn a_default_may_name_a_variant_of_an_imported_enum() {
    let (tw, vm) = run_both(
        "function name(Color c) -> string { return match (c) { Red() => \"red\", Blue() => \"blue\" }; }\n\
         function f(Color c = new Color.Red()) -> string { return name(c); }\n\
         class K {\n  constructor(Color c = new Color.Blue()) { Output.printLine(name(c)); }\n  \
         public function g(Color c = new Color.Blue()) -> string { return name(c); }\n}\n\
         #[Entry(kind: EntryKind.Cli)] function main() -> void {\n  \
         Output.printLine(f());\n  K k = new K();\n  Output.printLine(k.g());\n}",
    );
    assert_eq!(tw, "red\nblue\nblue\n");
    assert_eq!(tw, vm, "tree-walker and vm must be byte-identical");
}
