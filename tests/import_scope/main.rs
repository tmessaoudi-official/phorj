//! An import counts in the file that writes it, and nowhere else: not in another file of the project, not
//! in a prelude, and not in the code the compiler writes for `as`, a method call or a template
//! (IMPORT-ALIAS-CAPTURES-NAME). Each program runs on both engines and, transpiled, under PHP.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use phorj::{cli, loader};

mod clashes;
mod functions;
mod library;
mod packages;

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
    let dir = std::env::temp_dir().join(format!("phorj_import_scope_{}_{n}", std::process::id()));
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

fn entry(imports: &str, decls: &str, body: &str) -> String {
    format!(
        "{imports}\n{decls}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}\n"
    )
}

fn refused(main: &str, lib: &[(&str, &str)]) -> String {
    let (_dir, unit) = load(main, lib);
    cli::run_program(&unit).expect_err("the checker refuses it")
}

/// The code the compiler writes names its module whatever the file calls that name.
#[test]
fn an_alias_does_not_reach_the_code_the_compiler_writes() {
    for (imports, body, want) in [
        (
            "import Core.List as Conversion; import Core.Math as String;",
            r#"int n = 5; Output.printLine("{n as string} {("12" as int) ?? 0}"); Output.printLine("{Conversion.length([1])} {String.abs(-2)}");"#,
            "5 12\n1 2\n",
        ),
        (
            "import Core.String.reverse; import Core.List as String;",
            r#"Output.printLine("{reverse("xyz")} {String.length([1])}");"#,
            "zyx 1\n",
        ),
        (
            "import Core.List as String; import Core.String.reverse;",
            r#"Output.printLine("{"abc".reverse()} {String.length([1])}");"#,
            "cba 1\n",
        ),
        (
            "import Core.Html as H; import Core.List as Bytes;",
            r#"string lt = "<"; Output.printLine(H.render(html"<b>{lt}</b>")); Output.printLine("{Bytes.length([1])}");"#,
            "<b>&lt;</b>\n1\n",
        ),
    ] {
        agrees(&entry(imports, "", body), &[], want);
    }
    agrees(
        &entry(
            "import Core.Reflection as R; import Core.List as Reflection;",
            "open class P {} class Q extends P {}",
            r#"P? p = new Q(); Output.printLine("{R.typeName(p)} {Reflection.length([1])}");"#,
        ),
        &[],
        "Q 1\n",
    );
}

/// A class of the user's keeps its name, whatever module is spelled like it.
#[test]
fn a_user_class_keeps_the_name_of_a_module() {
    agrees(
        &entry(
            "",
            r#"class Math { public static function abs(int x): int { return 42; } }
class Time { public static function now(): int { return 7; } }
class Conversion { public static function toString(int x): string { return "mine"; } }"#,
            r#"int n = 5; Output.printLine("{Math.abs(-1)} {Time.now()}"); Output.printLine(n as string); Output.printLine(Conversion.toString(3));"#,
        ),
        &[],
        "42 7\n5\nmine\n",
    );
}

const SIZES: [(&str, &str); 2] = [
    (
        "Acme/Lib/A.phg",
        "package Acme.Lib;\nimport Core.List as M;\nfunction ofList(List<int> xs, int n = 3): int { return M.length(xs) * 10 + n; }",
    ),
    (
        "Acme/Lib/Named.phg",
        "package Acme.Lib;\nimport Core.String as M;\ntrait Named { function size(): int { return M.length(\"four\"); } }",
    ),
];

/// Three files give one name to three modules. A trait's body runs in the class that uses it and keeps the
/// names of the file that wrote it.
#[test]
fn two_files_give_one_name_to_two_modules() {
    agrees(
        &entry(
            "import Acme.Lib.ofList; import Acme.Lib.Named; import Core.Math as M;",
            "class C { use Named; }",
            r#"C c = new C(); Output.printLine("{ofList([1, 2])} {c.size()} {M.abs(-6)}");"#,
        ),
        &SIZES,
        "23 4 6\n",
    );
}

/// Each file imports the functions it calls, the same one or another of the same name.
#[test]
fn two_files_import_one_function_name() {
    let lib = [(
        "Acme/Lib/Up.phg",
        "package Acme.Lib;\nimport Core.String.reverse;\nfunction back(string s): string { return reverse(s); }",
    )];
    for (import, want) in [
        ("import Core.String.reverse;", "cba yx\n"),
        ("import Core.String.upperCase as reverse;", "cba XY\n"),
    ] {
        agrees(
            &entry(
                &format!("import Acme.Lib.back; {import}"),
                "",
                r#"Output.printLine("{back("abc")} {reverse("xy")}");"#,
            ),
            &lib,
            want,
        );
    }
    let e = refused(
        &entry(
            "import Core.String.reverse; import Core.String.upperCase as reverse;",
            "",
            r#"Output.printLine(reverse("a"));"#,
        ),
        &[],
    );
    assert!(e.contains("E-IMPORT-CONFLICT"), "{e}");
}

/// What another file imports is not a name here.
#[test]
fn an_import_of_another_file_is_not_a_name_here() {
    let e = refused(
        &entry(
            "import Acme.Lib.ofList;",
            "",
            r#"Output.printLine("{ofList([1])} {M.length([1])}");"#,
        ),
        &SIZES,
    );
    assert!(e.contains("unknown identifier `M`"), "{e}");
    let lib = [(
        "Acme/Lib/Up.phg",
        "package Acme.Lib;\nimport Core.String.reverse;\nfunction loud(string s): string { return reverse(s); }",
    )];
    let e = refused(
        &entry(
            "import Acme.Lib.loud;",
            "",
            r#"Output.printLine(loud("a")); Output.printLine(reverse("a"));"#,
        ),
        &lib,
    );
    assert!(e.contains("unknown function `reverse`"), "{e}");
    let e = refused(
        &entry(
            "import Acme.Lib.loud;",
            "",
            r#"Output.printLine(loud("a")); Output.printLine("a".reverse());"#,
        ),
        &lib,
    );
    assert!(e.contains("type `string` has no method `reverse`"), "{e}");
}

/// The library's own sources import modules for themselves: a program that uses the library still has to
/// write its own import, and is told which.
#[test]
fn an_import_of_the_library_is_not_a_name_here() {
    let uses = r#"try { var c = new Connection("sqlite::memory:"); Output.printLine("{List.length([1])}"); } catch (DatabaseError e) { Output.printLine("no"); }"#;
    let db = "import Core.Database.Connection; import Core.Database.DatabaseError;";
    let e = refused(&entry(db, "", uses), &[]);
    assert!(e.contains("unknown identifier `List`"), "{e}");
    assert!(e.contains("import Core.List;"), "{e}");
    // The same module, under a name of the program's own.
    let own = uses.replace("List.length", "Many.length");
    let (_dir, unit) = load(
        &entry(&format!("{db} import Core.List as Many;"), "", &own),
        &[],
    );
    assert_eq!(cli::treewalk_program(&unit).expect("tree-walker"), "1\n");
    assert_eq!(cli::run_program(&unit).expect("VM"), "1\n");
}
