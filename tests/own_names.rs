//! A program's own names beside the names of the code it imports: a function named like a local of a
//! prelude, and an attribute class named like a built-in attribute.

use phorj::cli::{
    cmd_run, cmd_transpile, cmd_treewalk, run_program, transpile_program, treewalk_program,
};

const HEAD: &str = "package Main;\nimport Core.Output;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\n";

fn php(tag: &str, emitted: &str) -> Option<String> {
    if std::env::var("PHORJ_SKIP_PHP").as_deref() == Ok("1") {
        return None;
    }
    let cand = std::env::var("PHORJ_PHP").unwrap_or_else(|_| "php".to_string());
    let ok = std::process::Command::new(&cand)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        assert!(
            std::env::var("PHORJ_REQUIRE_PHP").as_deref() != Ok("1"),
            "php required but not found"
        );
        eprintln!("SKIP php leg: php not found — set PHORJ_REQUIRE_PHP=1 to require it");
        return None;
    }
    let file = std::env::temp_dir().join(format!("phorj-own-{tag}-{}.php", std::process::id()));
    std::fs::write(&file, emitted).unwrap();
    let out = std::process::Command::new(cand).arg(&file).output();
    let _ = std::fs::remove_file(&file);
    let out = out.unwrap();
    assert!(out.status.success(), "{tag}: {out:?}");
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn agrees(tag: &str, body: &str, want: &str) {
    let src = format!("{HEAD}{body}");
    assert_eq!(cmd_run(&src).as_deref(), Ok(want), "{tag}: vm");
    assert_eq!(cmd_treewalk(&src).as_deref(), Ok(want), "{tag}: tree");
    if let Some(got) = php(tag, &cmd_transpile(&src).expect("transpiles")) {
        assert_eq!(got, want, "{tag}: php");
    }
}

#[test]
fn a_function_may_share_its_name_with_a_local_of_a_prelude() {
    agrees(
        "date",
        r#"import Core.Time.Date;
function day(int n): int { return n + 1; }
function y(int n): int { return n + 2; }
function d(int n): int { return n + 3; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  string at = Date.of(2026, 1, 2)?.toString() ?? "none";
  Output.printLine("{day(1) + 1} {y(2)} {d(3)} {at}");
}
"#,
        "3 4 6 2026-01-02\n",
    );
    agrees(
        "toml",
        r#"import Core.Toml;
import Core.Toml.TomlError;
function count(int n): int { return n + 1; }
function text(int n): string { return "t{n}"; }
function key(int n): int { return n * 2; }
#[Entry(kind: EntryKind.Cli)] function main(): void {
  mutable string said = "bad";
  try { discard Toml.parse("a = 1"); said = "ok"; } catch (TomlError e) { said = e.message; }
  Output.printLine("{count(1)} {text(2)} {key(3)} {said}");
}
"#,
        "2 t2 6 ok\n",
    );
}

/// Writes a project whose entry file is `main`, beside `files`.
fn project(tag: &str, main: &str, files: &[(&str, &str)]) -> phorj::loader::Unit {
    let root = std::env::temp_dir().join(format!("phorj-own-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let main = format!("{HEAD}{main}");
    for (rel, text) in files.iter().chain([&("main.phg", main.as_str())]) {
        let path = root.join("src").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let unit = phorj::loader::load(&root.join("src/main.phg"));
    let _ = std::fs::remove_dir_all(&root);
    unit.unwrap_or_else(|e| panic!("{tag}: {e}"))
}

fn native_agrees(tag: &str, unit: &phorj::loader::Unit, want: &str) {
    assert_eq!(run_program(unit).as_deref(), Ok(want), "{tag}: vm");
    assert_eq!(treewalk_program(unit).as_deref(), Ok(want), "{tag}: tree");
}

fn project_agrees(tag: &str, main: &str, files: &[(&str, &str)], want: &str) {
    let unit = project(tag, main, files);
    native_agrees(tag, &unit, want);
    let emitted = transpile_program(&unit.program, &unit.diag_src).expect("transpiles");
    if let Some(got) = php(tag, &emitted) {
        assert_eq!(got, want, "{tag}: php");
    }
}

/// A library cannot name a `Main` function, so its local of that name is what a call of it means: its
/// result is of the local's type, and a task runs the local.
#[test]
fn a_library_local_keeps_its_own_type_and_runs_in_a_task() {
    let main = r#"import Acme.Text;
function half(int n): float { return 0.5; }
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("{half(1)} {Text.run()}"); }
"#;
    project_agrees(
        "local-kind",
        main,
        &[(
            "Acme/Text/a.phg",
            "package Acme.Text;\npublic function run(): int {\n  var half = function(int n) => n;\n  \
             return half(7) / 2;\n}\n",
        )],
        "0.5 3\n",
    );
    let unit = project(
        "local-task",
        main,
        &[(
            "Acme/Text/a.phg",
            "package Acme.Text;\npublic function run(): int {\n  var half = function(int n) => n * 10;\n  \
             var t = spawn half(7);\n  return t.join();\n}\n",
        )],
    );
    native_agrees("local-task", &unit, "0.5 70\n");
}

/// A library's lambda that uses such a local has it on every leg, whatever the lambda's body is.
#[test]
fn a_library_lambda_captures_a_local_named_like_a_main_function() {
    project_agrees(
        "capture",
        r#"import Acme.Text;
function total(int n): int { return n; }
function half(int n): int { return n; }
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("{total(2)} {half(1)} {Text.run()}"); }
"#,
        &[(
            "Acme/Text/a.phg",
            r#"package Acme.Text;
import Core.Output;
public function run(): int {
  int total = 5;
  var half = function(int n) => n * 10;
  var block = function(int n): int { int k = half(n) + total; return k; };
  var arrow = function(int n): int => n + total;
  var said = function(int n): void => Output.printLine("{n + total}");
  said(1);
  return block(7) + arrow(1);
}
"#,
        )],
        "6\n2 1 81\n",
    );
}

/// A library's binding does meet the library's own function: a call ran the function, silently. It meets
/// a PHP function the library declares too.
#[test]
fn a_library_local_named_like_its_own_function_is_refused() {
    let main = "import Acme.Text;\n#[Entry(kind: EntryKind.Cli)] function main(): void { \
                Output.printLine(\"{Text.run()}\"); }\n";
    let own = "function day(int n): int { return n * 2; }\n";
    for (tag, declared, run) in [
        (
            "local",
            own,
            "function run(): int { var day = function(int n) => n; return day(5); }",
        ),
        (
            "parameter",
            own,
            "function run(int day = 1): int { return day; }",
        ),
        (
            "foreign",
            "declare function strlen(string s): int;\n",
            "function run(): int { int strlen = 1; return strlen; }",
        ),
    ] {
        let lib = format!("package Acme.Text;\n{declared}public {run}\n");
        let unit = project(&format!("own-{tag}"), main, &[("Acme/Text/a.phg", &lib)]);
        for e in [run_program(&unit), treewalk_program(&unit)] {
            let e = e.expect_err(tag);
            assert!(e.contains("E-SHADOW-FN"), "{tag}: {e}");
        }
    }
}

/// The refusal stays for the program's own bindings: there the two names do meet.
#[test]
fn a_local_named_like_a_function_of_the_program_is_still_refused() {
    let src = format!(
        "{HEAD}import Core.Time.Date;\nfunction day(int n): int {{ return n; }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{\n  int day = 1;\n  \
         Output.printLine(\"{{day}} {{Date.of(2026, 1, 2) == null}}\");\n}}\n"
    );
    let e = cmd_run(&src).unwrap_err();
    assert_eq!(e.matches("E-SHADOW-FN").count(), 1, "{e}");
}

#[test]
fn an_attribute_class_of_the_program_is_not_the_built_in_of_its_name() {
    agrees(
        "attributes",
        r#"import Core.Runtime.Attribute;
#[Attribute] class Route { constructor(public string a, public string b) {} }
#[Attribute] class Invoke { constructor(public int n) {} }
#[Attribute] class ToString { constructor(public int n) {} }
#[Attribute] class Transient { constructor(public int n) {} }
#[Attribute] class Config { constructor(public int n) {} }
#[Attribute] class UncheckedOverflow { constructor(public int n) {} }
#[Transient(3)] class A { #[Invoke(1)] #[ToString(5)] public function go(int k): int { return k; } }
#[Route("GET", "/y")] #[Config(4)] #[UncheckedOverflow(1)] function f(): int { return 1; }
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("{f() + 1} {new A().go(4)}"); }
"#,
        "2 4\n",
    );
    // Its own arguments are what the use is checked against.
    let src = format!(
        "{HEAD}import Core.Runtime.Attribute;\n#[Attribute] class Config {{ constructor(public int n) {{}} }}\n\
         #[Config] function f(): int {{ return 1; }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{f()}}\"); }}\n"
    );
    let e = cmd_run(&src).unwrap_err();
    assert!(e.contains("Config"), "{e}");
}

/// The class may be in another file of the package or in a package the file imports, and the use may be
/// on a method of a trait.
#[test]
fn an_attribute_class_of_another_file_is_not_the_built_in_either() {
    project_agrees(
        "attribute-files",
        r#"import Acme.Text;
import Acme.Marks.Config;
#[Config(4)] function f(): int { return 1; }
#[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine("{f()} {Text.run()}"); }
"#,
        &[
            (
                "Acme/Marks/Config.phg",
                "package Acme.Marks;\nimport Core.Runtime.Attribute;\n\
                 #[Attribute] public class Config { constructor(public int n) {} }\n",
            ),
            (
                "Acme/Text/Route.phg",
                "package Acme.Text;\nimport Core.Runtime.Attribute;\n\
                 #[Attribute] internal class Route { constructor(public int n) {} }\n",
            ),
            (
                "Acme/Text/Going.phg",
                "package Acme.Text;\n\
                 trait Going { #[Route(2)] public function went(int k): int { return k; } }\n",
            ),
            (
                "Acme/Text/run.phg",
                "package Acme.Text;\n\
                 private class A { use Going; #[Route(3)] public function go(int k): int { return k; } }\n\
                 public function run(): int { return new A().go(4) + new A().went(5); }\n",
            ),
        ],
        "1 9\n",
    );
}

/// The built-in a file imports is the one its attribute means, though its package, or an import under
/// another name, has a class of that name too.
#[test]
fn an_imported_built_in_attribute_is_the_built_in() {
    let class = |package: &str| {
        format!(
            "package {package};\nimport Core.Runtime.Attribute;\n\
             #[Attribute] public class UncheckedOverflow {{ constructor() {{}} }}\n"
        )
    };
    let main = "import Acme.Text;\n#[Entry(kind: EntryKind.Cli)] function main(): void { \
                Output.printLine(\"{Text.run()}\"); }\n";
    let run = "import Core.Runtime.Integer.UncheckedOverflow;\n\
               #[UncheckedOverflow] public function run(): int { int k = 9223372036854775807; return k * 2; }\n";
    let marks = class("Acme.Marks");
    let alias = format!(
        "package Acme.Text;\nimport Acme.Marks.UncheckedOverflow as Mine;\n{run}\
         public function held(): bool {{ var m = new Mine(); return m instanceof Mine; }}\n"
    );
    let unit = project(
        "built-in-alias",
        main,
        &[
            ("Acme/Marks/UncheckedOverflow.phg", &marks),
            ("Acme/Text/a.phg", &alias),
        ],
    );
    native_agrees("built-in-alias", &unit, "-2\n");
    let beside = class("Acme.Text");
    let user = format!("package Acme.Text;\n{run}");
    let unit = project(
        "built-in-package",
        main,
        &[
            ("Acme/Text/UncheckedOverflow.phg", &beside),
            ("Acme/Text/a.phg", &user),
        ],
    );
    native_agrees("built-in-package", &unit, "-2\n");
}
