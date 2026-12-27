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

/// Every word PHP reserves that phorj reads as a name: FUNCTION-NAMED-USE-PHP. A library's function is
/// known by its full path, so the rule that refuses the name in `Main` does not see it, and the PHP leg
/// renames it. The list is written out, so that the test does not read the table it checks.
const WORDS: &str = "and array as callable case clone declare default die echo elseif empty enddeclare \
    endfor endforeach endif endswitch endwhile eval exit fn foreach global goto include insteadof isset \
    list namespace or print readonly require switch unset use var xor yield";

#[test]
fn a_library_function_may_have_any_name_php_reserves() {
    let mut lib = String::from("package Acme.Lib;\n");
    let (mut body, mut want) = (String::new(), String::new());
    for (n, w) in WORDS.split_whitespace().enumerate() {
        lib.push_str(&format!("function {w}(int a): int {{ return a + {n}; }}\n"));
        body.push_str(&format!("Output.printLine(\"{{Lib.{w}(1)}}\");\n"));
        want.push_str(&format!("{}\n", n + 1));
    }
    // A reference to the function, an imported bare name and a call inside the library name it too.
    lib.push_str("function twice(int a): int { return use(use(a)); }\n");
    lib.push_str("function again(int a): int { return a.use().use(); }\n");
    body.push_str("(int) => int f = use; Output.printLine(\"{f(1)} {use(1)} {Lib.twice(1)} {Lib.again(1)}\");\n");
    let used = WORDS.split_whitespace().position(|w| w == "use").unwrap();
    want.push_str(&format!("{0} {0} {1} {1}\n", used + 1, 2 * used + 1));
    let main = format!(
        "import Acme.Lib; import Acme.Lib.use;
#[Entry(kind: EntryKind.Cli)] function main(): void {{ {body} }}
"
    );
    agrees(&main, &[("Acme/Lib/words.phg", &lib)], &want);
    // An overload set of one.
    agrees(
        "import Acme.Lib;
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{Lib.use(1)} {Lib.use(\"ab\")}\"); }
",
        &[(
            "Acme/Lib/a.phg",
            "package Acme.Lib;\nfunction use(int a): int { return a + 1; }\nfunction use(string a): int { return 9; }",
        )],
        "2 9\n",
    );
}

fn refused(main: &str, lib: &[(&str, &str)]) -> String {
    let (_dir, unit) = load(main, lib);
    cli::run_program(&unit).expect_err("the program is refused")
}

#[test]
fn a_library_type_may_not_have_a_name_php_reserves() {
    // Each was accepted, ran on both engines and gave PHP that does not load.
    for (name, decl) in [
        (
            "Match",
            "class Match { public function v(): int { return 7; } }",
        ),
        (
            "Object",
            "class Object { public function v(): int { return 7; } }",
        ),
        ("Switch", "interface Switch { function v(): int; }"),
        ("Unset", "enum Unset { One, Two }"),
        (
            "Print",
            "trait Print { public function v(): int { return 7; } }",
        ),
        ("Is", "class Is { public function v(): int { return 7; } }"),
    ] {
        let lib = format!("package Acme.Lib;\n{decl}");
        let main = "import Acme.Lib;
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{Lib.one()}\"); }
";
        let file = format!("Acme/Lib/{name}.phg");
        let one = "package Acme.Lib;\nfunction one(): int { return 1; }";
        let e = refused(main, &[(&file, &lib), ("Acme/Lib/one.phg", one)]);
        assert!(e.contains("E-RESERVED-NAME"), "{name}: {e}");
        assert!(e.contains(&format!("`{name}` ")), "the short name: {e}");
    }
}

#[test]
fn a_library_type_may_be_called_as_a_class_of_php() {
    // It lives in a namespace, so nothing is declared twice; `Iterator` and `RoundingMode` were
    // declared under one name and used under another.
    for name in ["Iterator", "RoundingMode", "Exception", "Countable"] {
        let lib = format!(
            "package Acme.Lib;\nclass {name} {{ public static int n = 3; constructor(public int v) {{}} }}"
        );
        let main = format!(
            "import Acme.Lib.{name};
function show({name} x): int {{ return x.v + {name}.n; }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{ {name} a = new {name}(4); Output.printLine(\"{{show(a)}} {{a instanceof {name}}}\"); }}
"
        );
        let file = format!("Acme/Lib/{name}.phg");
        agrees(&main, &[(&file, &lib)], "7 true\n");
    }
    agrees(
        "import Acme.Lib.Iterator;
class C { use Iterator; }
#[Entry(kind: EntryKind.Cli)] function main(): void { C c = new C(); Output.printLine(\"{c.m()}\"); }
",
        &[(
            "Acme/Lib/Iterator.phg",
            "package Acme.Lib;\ntrait Iterator { public function m(): int { return 5; } }",
        )],
        "5\n",
    );
}

/// What a value says of its class is the name the program gave it, on the PHP leg too.
#[test]
fn a_type_named_as_one_of_php_prints_its_own_name() {
    const SAID: &str =
        "import Core.Reflection; import Core.DebugModule; import Core.DebugModule.Debug; import Core.String;\n";
    for name in ["Iterator", "RoundingMode", "Secret", "Error"] {
        let lib = format!("package Acme.Lib;\nclass {name} {{ constructor(public int n) {{}} }}");
        let main = format!(
            "import Acme.Lib.{name};\n{SAID}#[Entry(kind: EntryKind.Cli)] function main(): void {{
    {name} v = new {name}(4); discard Debug.dump(v);
    Output.printLine(Reflection.className(v) ?? \"?\"); Output.printLine(\"{{String.join(Reflection.fields(v), \",\")}}\");
}}
"
        );
        let want = format!("Acme\\Lib\\{name} {{ n: 4 }}\nAcme\\Lib\\{name}\nn\n");
        agrees(&main, &[(&format!("Acme/Lib/{name}.phg"), &lib)], &want);
    }
    // In the entry package, alone and beside a library.
    let main = format!(
        "{SAID}class RoundingMode {{ constructor(public int n) {{}} }}
#[Entry(kind: EntryKind.Cli)] function main(): void {{
    RoundingMode v = new RoundingMode(4); discard Debug.dump(v);
    Output.printLine(Reflection.className(v) ?? \"?\"); Output.printLine(\"{{String.join(Reflection.fields(v), \",\")}}\");
}}
"
    );
    let want = "RoundingMode { n: 4 }\nRoundingMode\nn\n";
    agrees(&main, &[], want);
    let one = "package Acme.Lib;\nfunction one(): int { return 1; }";
    let beside = format!("import Acme.Lib;\nfunction two(): int {{ return Lib.one(); }}\n{main}");
    agrees(&beside, &[("Acme/Lib/one.phg", one)], want);
}

/// The marker `Error` is the language's; a package's own type of that name is another one.
#[test]
fn a_library_type_named_error_is_not_the_marker() {
    let error = "package Acme.Lib;\nopen class Error { constructor(public string s) {} public function go(): int { return 3; } }";
    let main = "import Acme.Lib.Error; import Acme.Other.BadError;
class Mine extends Error { }
class Plain { constructor(public int n) {} }
function make(bool good): Plain|Error { if (good) { return new Plain(1); } return new Error(\"no\"); }
function text(Error e): string { return e.s; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
    Error a = new Error(\"x\");
    Output.printLine(\"{a instanceof Error} {text(a)} {new Mine(\"m\").go()} {new Mine(\"m\") instanceof Error}\");
    for (bool b in [true, false]) {
        Output.printLine(match (make(b)) { Plain p => \"plain {p.n}\", Error e => \"error {e.s}\" });
    }
    try { throw new BadError(\"thrown\"); } catch (BadError b) { Output.printLine(b.message); }
}
";
    let thrown =
        "package Acme.Other;\nclass BadError implements Error { constructor(public string message) {} }";
    let lib = [
        ("Acme/Lib/Error.phg", error),
        ("Acme/Other/BadError.phg", thrown),
    ];
    let want = "true x 3 true\nplain 1\nerror no\nthrown\n";
    agrees(main, &lib, want);
}

#[test]
fn a_package_may_not_begin_with_namespace() {
    // PHP reads `Namespace\…` as "in this namespace", in any letter case, and refuses to declare it.
    for (n, root) in ["Namespace", "NameSpace"].into_iter().enumerate() {
        let dir = std::env::temp_dir().join(format!("phorj_decl_ns_{}_{n}", std::process::id()));
        std::fs::create_dir_all(dir.join(root)).unwrap();
        let dir = TempDir(dir);
        let lib = format!("package {root};\nfunction one(): int {{ return 1; }}\n");
        std::fs::write(dir.0.join(root).join("a.phg"), lib).unwrap();
        let main = format!("{HEAD}import {root};\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{{root}.one()}}\"); }}\n");
        std::fs::write(dir.0.join("main.phg"), main).unwrap();
        let Err(e) = loader::load(&dir.0.join("main.phg")) else {
            panic!("the package name is refused");
        };
        assert!(e.contains("E-RESERVED-PACKAGE"), "{e}");
    }
    // Further in, the word is a name like any other.
    agrees(
        "import Acme.Namespace;
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"{Namespace.one()}\"); }
",
        &[(
            "Acme/Namespace/a.phg",
            "package Acme.Namespace;\nfunction one(): int { return 1; }",
        )],
        "1\n",
    );
}
