//! Names a class or interface DECLARATION carries across packages: the parent or trait a
//! `use`/`rename`/`exclude` clause names (CLAUSE-CROSS-PACKAGE), an interface method's `throws` and the
//! type arguments of `implements I<T>` (INTERFACE-THROWS-XPKG). Each program runs on both engines and,
//! transpiled, under PHP.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use phorj::{cli, loader};

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const HEAD: &str = "package Main;
import Core.Runtime.Entry; import Core.Runtime.EntryKind; import Core.Output;
";

/// A project of `main` (after [`HEAD`]) and library files; its unit.
fn load(main: &str, lib: &[(&str, &str)]) -> (TempDir, loader::Unit) {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("phorj_decl_names_{}_{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let main = format!("{HEAD}{main}");
    for (rel, text) in [("main.phg", main.as_str())].iter().chain(lib) {
        let p = dir.join("src").join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
    }
    let unit = loader::load(&dir.join("src/main.phg")).expect("project loads");
    (TempDir(dir), unit)
}

fn agrees(main: &str, lib: &[(&str, &str)], want: &str) {
    let (dir, unit) = load(main, lib);
    assert_eq!(cli::treewalk_program(&unit).expect("tree-walker"), want);
    assert_eq!(cli::run_program(&unit).expect("VM"), want);
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return;
    }
    let php = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".into());
    let code = cli::transpile_program(&unit.program, &unit.diag_src).expect("transpiles");
    let file = dir.0.join("out.php");
    std::fs::write(&file, code).unwrap();
    let args = ["-n", "-d", "display_errors=1"];
    match Command::new(&php).args(args).arg(&file).output() {
        Ok(o) => assert_eq!(String::from_utf8_lossy(&o.stdout), want, "PHP: {o:?}"),
        Err(e) => assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found: {e}"
        ),
    }
}

const TRAITS: [(&str, &str); 2] = [
    (
        "Acme/Lib/A.phg",
        "package Acme.Lib;\ntrait A { function m(): string { return \"A\"; } }",
    ),
    (
        "Acme/Lib/B.phg",
        "package Acme.Lib;\ntrait B { function m(): string { return \"B\"; } }",
    ),
];

fn composed(clauses: &str, print: &str) -> String {
    format!(
        "import Acme.Lib.A; import Acme.Lib.B;
class C {{ use A; use B; {clauses} }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ C c = new C(); Output.printLine(\"{print}\"); }}
"
    )
}

#[test]
fn a_clause_picks_the_imported_trait_it_names() {
    agrees(&composed("use A.m;", "{c.m()}"), &TRAITS, "A\n");
    agrees(&composed("use B.m;", "{c.m()}"), &TRAITS, "B\n");
    agrees(&composed("exclude A.m;", "{c.m()}"), &TRAITS, "B\n");
    agrees(&composed("exclude B.m;", "{c.m()}"), &TRAITS, "A\n");
    agrees(
        &composed("use A.m; rename B.m as bm;", "{c.m()}{c.bm()}"),
        &TRAITS,
        "AB\n",
    );
}

#[test]
fn a_clause_inside_the_library_picks_its_own_trait() {
    let mut lib = TRAITS.to_vec();
    lib.extend([(
        "Acme/Lib/C.phg",
        "package Acme.Lib;\nclass C { use A; use B; use A.m; rename B.m as bm; }",
    )]);
    agrees(
        "import Acme.Lib.C;
#[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(); Output.printLine(\"{c.m()}{c.bm()}\"); }
",
        &lib,
        "AB\n",
    );
}

#[test]
fn a_clause_picks_the_imported_parent_it_names() {
    let lib = [
        (
            "Acme/Lib/A.phg",
            "package Acme.Lib;\nopen class A { open function m(): string { return \"A\"; } }",
        ),
        (
            "Acme/Lib/B.phg",
            "package Acme.Lib;\nopen class B { open function m(): string { return \"B\"; } }",
        ),
    ];
    agrees(
        "import Acme.Lib.A; import Acme.Lib.B;
class C extends A, B { use B.m; rename A.m as am; }
#[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(); Output.printLine(\"{c.m()}{c.am()}\"); }
",
        &lib,
        "BA\n",
    );
}

const ERR: (&str, &str) = (
    "Acme/Lib/BadError.phg",
    "package Acme.Lib;\nclass BadError implements Error { constructor(public string message) {} }",
);

#[test]
fn an_interface_method_throws_an_error_of_another_package() {
    agrees(
        "import Acme.Lib.BadError;
interface Getter { function get(): int throws BadError; }
class G implements Getter { function get(): int throws BadError { throw new BadError(\"boom\"); } }
function show(Getter g): void { try { Output.printLine(\"{g.get()}\"); } catch (BadError e) { Output.printLine(e.message); } }
#[Entry(kind: EntryKind.Cli)] function main(): void { show(new G()); }
",
        &[ERR],
        "boom\n",
    );
}

#[test]
fn an_implements_argument_names_a_type_of_another_package() {
    agrees(
        "import Acme.Lib.BadError;
interface Box<T> { function get(): T; }
class G implements Box<BadError> { function get(): BadError { return new BadError(\"held\"); } }
#[Entry(kind: EntryKind.Cli)] function main(): void { Box<BadError> b = new G(); Output.printLine(b.get().message); }
",
        &[ERR],
        "held\n",
    );
}
