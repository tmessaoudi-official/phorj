//! DEC-686 (a) in a multi-package project. `Main`'s types share the namespace of the injected `Core`
//! types, so a `Main` class named like one is refused even when only a library imports the module
//! (INJECTED-TYPE-CAPTURED-ACROSS-PACKAGES: it used to replace the library's `JsonOptions`, silently).
//! A library package's own type lives under its package's name and clashes with nothing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use phorj::{cli, loader};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let unique = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "phorj_injected_clash_{}_{unique}",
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

const HEAD: &str = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n";

fn run(entry: &Path) -> Result<String, String> {
    let unit = loader::load(entry).expect("project loads");
    cli::treewalk_program(&unit)
}

#[test]
fn a_main_class_named_like_a_type_a_library_imports_is_refused() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        &format!(
            "{HEAD}import Acme.Enc.Enc;\n\
             class JsonOptions {{ constructor(public bool escapeSlashes = true) {{}} }}\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(Enc.slash()); }}\n"
        ),
    );
    tmp.write(
        "src/Acme/Enc/Enc.phg",
        "package Acme.Enc;\nimport Core.Json;\nimport Core.Json.JsonOptions;\n\
         class Enc {\n  static function slash(): string {\n\
             return Json.stringifyWith(new Json.String(\"a/b\"), new JsonOptions(escapeSlashes: false));\n  }\n}\n",
    );
    let err = run(&entry).expect_err("the clash must be refused");
    assert!(err.contains("E-DUP-TYPE"), "want E-DUP-TYPE, got:\n{err}");
    assert!(
        err.contains("Core.Json"),
        "want the module named, got:\n{err}"
    );
    assert_eq!(
        err.matches("type error").count(),
        1,
        "want one diagnostic, got:\n{err}"
    );
}

#[test]
fn a_library_class_named_like_an_injected_type_is_its_own() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        &format!(
            "{HEAD}import Core.Json;\nimport Core.Json.JsonOptions;\nimport Acme.Opt.Holder;\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
               Output.printLine(Json.stringifyWith(new Json.String(\"a/b\"), new JsonOptions(escapeSlashes: false)));\n\
               Output.printLine(\"{{Holder.depth()}}\");\n}}\n"
        ),
    );
    tmp.write(
        "src/Acme/Opt/JsonOptions.phg",
        "package Acme.Opt;\nclass JsonOptions { constructor(public int depth = 3) {} }\n",
    );
    tmp.write(
        "src/Acme/Opt/Holder.phg",
        "package Acme.Opt;\nimport Acme.Opt.JsonOptions;\n\
         class Holder {\n  static function depth(): int { return new JsonOptions().depth; }\n}\n",
    );
    let unit = loader::load(&entry).expect("project loads");
    let tree = cli::treewalk_program(&unit).expect("a library's own type clashes with nothing");
    let vm = cli::run_program(&unit).expect("the vm runs");
    assert_eq!(tree, "\"a/b\"\n3\n");
    assert_eq!(tree, vm, "run and vm must be byte-identical");
}

#[test]
fn a_library_type_is_not_the_injected_one_even_beside_the_import() {
    // The library imports `Core.Json` AND declares its own `JsonOptions`: no clash (the library's
    // type lives under its package's name), and the native that expects the injected `JsonOptions`
    // refuses the library's at type-check time instead of taking it in its place.
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        &format!(
            "{HEAD}import Acme.Opt.Holder;\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(Holder.enc()); }}\n"
        ),
    );
    tmp.write(
        "src/Acme/Opt/JsonOptions.phg",
        "package Acme.Opt;\nclass JsonOptions { constructor(public int depth = 3) {} }\n",
    );
    tmp.write(
        "src/Acme/Opt/Holder.phg",
        "package Acme.Opt;\nimport Core.Json;\nimport Acme.Opt.JsonOptions;\n\
         class Holder {\n  static function enc(): string {\n\
             return Json.stringifyWith(new Json.String(\"a/b\"), new JsonOptions());\n  }\n}\n",
    );
    let err = run(&entry).expect_err("the native must refuse the library's own type");
    assert!(
        err.contains("`Json.stringifyWith` argument 2 expects `JsonOptions`"),
        "want the argument type error, got:\n{err}"
    );
    assert!(
        !err.contains("E-DUP-TYPE"),
        "a library's type clashes with nothing, got:\n{err}"
    );
}

/// `queryInto<T>` and `inject<T>` build a function named after `T`; a library's class is known by its
/// package too, and that name must still make a valid function name.
#[test]
fn a_library_class_can_be_hydrated_and_injected() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        &format!(
            "{HEAD}import Core.Database;\nimport Core.Database.Connection;\nimport Core.Database.DatabaseError;\n\
             import Core.DependencyInjection;\nimport Acme.Model.Repo;\nimport Acme.Model.Svc;\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
               Svc s = DependencyInjection.inject<Svc>();\n  Output.printLine(\"{{s.n() + 1}}\");\n\
               try {{\n    Connection db = new Connection(\"sqlite::memory:\");\n\
                 List<Repo> rs = db.prepare(\"SELECT 4 AS n\").queryInto<Repo>();\n\
                 Output.printLine(\"{{rs[0].n + 1}}\");\n\
                 for (Repo r in db.prepare(\"SELECT 8 AS n\").streamInto<Repo>()) {{ Output.printLine(\"{{r.n + 1}}\"); }}\n\
                 Map<string, Repo> m = db.prepare(\"SELECT 'k', 9 AS n\").queryMap();\n\
                 for (string k, Repo r in m) {{ Output.printLine(\"{{k}} {{r.n + 1}}\"); }}\n\
               }} catch (DatabaseError e) {{ Output.printLine(e.message); }}\n}}\n"
        ),
    );
    tmp.write(
        "src/Acme/Model/Repo.phg",
        "package Acme.Model;\nclass Repo { constructor(public int n) {} }\n",
    );
    tmp.write(
        "src/Acme/Model/Svc.phg",
        "package Acme.Model;\nimport Core.DependencyInjection;\nimport Core.DependencyInjection.Injectable;\n\
         #[Injectable] class Svc { constructor() {} function n(): int { return 6; } }\n",
    );
    assert_eq!(run(&entry).expect("checks and runs"), "7\n5\n9\nk 10\n");
}

/// `Acme.Repo` and a class `AcmeRepo` are two classes, and so are the functions built for them.
#[test]
fn a_library_class_and_a_class_of_its_joined_name_are_two() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        &format!(
            "{HEAD}import Core.Database;\nimport Core.Database.Connection;\nimport Core.Database.DatabaseError;\n\
             import Core.DependencyInjection;\nimport Core.DependencyInjection.Injectable;\nimport Acme.Repo;\nimport Acme.Row;\n\
             #[Injectable] class AcmeRepo {{ constructor() {{}} function n(): int {{ return 2; }} }}\n\
             class AcmeRow {{ constructor(public int a) {{}} }}\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
               Repo a = DependencyInjection.inject<Repo>();\n  AcmeRepo b = DependencyInjection.inject<AcmeRepo>();\n\
               Output.printLine(\"{{a.n()}} {{b.n()}}\");\n\
               try {{\n    Connection db = new Connection(\"sqlite::memory:\");\n\
                 List<Row> xs = db.prepare(\"SELECT 4 AS n\").queryInto<Row>();\n\
                 List<AcmeRow> ys = db.prepare(\"SELECT 5 AS a\").queryInto<AcmeRow>();\n\
                 Output.printLine(\"{{xs[0].n}} {{ys[0].a}}\");\n\
               }} catch (DatabaseError e) {{ Output.printLine(e.message); }}\n}}\n"
        ),
    );
    tmp.write(
        "src/Acme/Repo.phg",
        "package Acme;\nimport Core.DependencyInjection;\nimport Core.DependencyInjection.Injectable;\n\
         #[Injectable] class Repo { constructor() {} function n(): int { return 1; } }\n",
    );
    tmp.write(
        "src/Acme/Row.phg",
        "package Acme;\nclass Row { constructor(public int n) {} }\n",
    );
    assert_eq!(run(&entry).expect("checks and runs"), "1 2\n4 5\n");
}
