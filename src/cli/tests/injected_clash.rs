//! DEC-686 (a), ruled 2026-12-12: a type the program declares with the name of a type an imported
//! `Core` module brings in is `E-DUP-TYPE`, whatever its kind (class, enum, interface, trait, alias).
//! Before the ruling a user type of the SAME kind replaced the injected one, for every package of the
//! program and for the natives that name it (NATIVE-ARG-ACCEPTS-SHADOWING-CLASS,
//! INJECTED-TYPE-CAPTURED-ACROSS-PACKAGES). The cross-package shapes are in `tests/injected_clash_project.rs`.
use super::super::*;

const HEAD: &str = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n";

/// The rendered errors of a program the check must refuse.
fn refused(body: &str) -> String {
    cmd_check(&format!("{HEAD}{body}")).expect_err("the clash must be refused")
}

/// One `E-DUP-TYPE`, at the user's declaration (`line`), naming the module, and nothing else: the
/// checker never runs on a clash, so no error lands at a prelude line.
fn assert_one_clash(err: &str, name: &str, module: &str, line: usize) {
    assert!(err.contains("E-DUP-TYPE"), "want E-DUP-TYPE, got:\n{err}");
    assert!(
        err.contains(&format!("at {line}:")),
        "want the error at line {line}, got:\n{err}"
    );
    assert!(
        err.contains(&format!("`{name}`")),
        "want the name `{name}`, got:\n{err}"
    );
    assert!(
        err.contains(module),
        "want the module `{module}` named, got:\n{err}"
    );
    assert_eq!(
        err.matches("type error").count(),
        1,
        "want exactly one diagnostic, got:\n{err}"
    );
}

#[test]
fn a_user_class_named_like_an_injected_class_is_refused() {
    // NATIVE-ARG-ACCEPTS-SHADOWING-CLASS: the native took this class in place of its own.
    let err = refused(
        "import Core.Process;\nimport Core.List;\n\
         class ProcessOptions { constructor(public int depth = 3) {} }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
           var r = Process.runWith(\"true\", new List<string>(), new ProcessOptions());\n\
           Output.printLine(\"{r.exitCode}\");\n}\n",
    );
    assert_one_clash(&err, "ProcessOptions", "Core.Process", 7);
}

#[test]
fn every_kind_of_user_type_clashes() {
    for (decl, what) in [
        (
            "class JsonOptions { constructor(public int depth = 3) {} }",
            "class",
        ),
        ("enum JsonOptions { Pretty(), Compact() }", "enum"),
        (
            "interface JsonOptions { function depth(): int; }",
            "interface",
        ),
        (
            "trait JsonOptions { function hi(): string { return \"hi\"; } }",
            "trait",
        ),
        ("type JsonOptions = int;", "alias"),
    ] {
        let err = refused(&format!(
            "import Core.Json;\n{decl}\n\
             #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(Json.stringify(new Json.Null())); }}\n"
        ));
        assert!(
            err.contains("E-DUP-TYPE"),
            "{what}: want E-DUP-TYPE, got:\n{err}"
        );
        assert_one_clash(&err, "JsonOptions", "Core.Json", 6);
    }
}

#[test]
fn a_type_brought_in_through_another_module_clashes_too() {
    // `Core.FileSystemModule` imports `Core.Option` itself: the user's `Option` would replace the
    // one its prelude names. It used to print five errors, three at prelude lines with no snippet.
    let err = refused(
        "import Core.FileSystemModule;\nimport Core.FileSystemModule.FileSystem;\n\
         class Option { constructor(public int v) {} }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {\n\
           Option o = new Option(4);\n\
           Output.printLine(\"{o.v} {FileSystem.exists(\\\"/nonexistent-x\\\")}\");\n}\n",
    );
    assert_one_clash(&err, "Option", "Core.Option", 7);
}

#[test]
fn a_user_enum_named_like_an_injected_enum_is_refused() {
    // The old rule let a user `Option` replace the injected one when `Core.Option` was imported
    // (`user_declared_option_shadows_injection`, superseded by DEC-686).
    let err = refused(
        "import Core.Option;\nenum Option<T> { None, Some(T value) }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }\n",
    );
    assert_one_clash(&err, "Option", "Core.Option", 6);
}

#[test]
fn a_user_interface_named_like_an_injected_interface_is_refused() {
    // The injection's absent check has an interface arm too: a user `LogSink` must not stand in for
    // the one `Core.Log` declares.
    let err = refused(
        "import Core.Log;\ninterface LogSink { function sinkKind(): string; }\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void { Output.printLine(\"x\"); }\n",
    );
    assert_one_clash(&err, "LogSink", "Core.Log", 6);
}

#[test]
fn without_the_import_a_user_type_of_that_name_is_its_own() {
    // Nothing is injected, so nothing clashes (the `s2c_user_type_shadows_injected_name` shape).
    let src = format!(
        "{HEAD}class JsonOptions {{ constructor(public int depth = 3) {{}} }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"{{new JsonOptions().depth}}\"); }}\n"
    );
    assert_eq!(cmd_run(&src).expect("no import, no clash"), "3\n");
}

#[test]
fn the_lsp_reports_the_same_clash() {
    // Invariant 17 / DEC-252: the LSP path refuses it with the same code, at the same line.
    let src = format!("{HEAD}import Core.Json;\nclass JsonOptions {{ }}\n");
    let prog = lex_parse(&src).expect("parses");
    let ds = front_end_diagnostics(&prog);
    assert_eq!(ds.len(), 1, "want one diagnostic, got {ds:?}");
    assert_eq!(ds[0].code, Some("E-DUP-TYPE"), "got {ds:?}");
    assert_eq!(ds[0].line, 6, "got {ds:?}");
    // The pass itself, not the checker's generic duplicate: it names the module.
    assert!(ds[0].message.contains("Core.Json"), "got {ds:?}");
}
