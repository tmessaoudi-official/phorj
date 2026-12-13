//! DEC-737 (a), reading (i), ruled 2026-12-12: a class and an enum variant of one package may not
//! share a name. Phorj has no package-qualified class name, so a bare `new Point(3)` beside
//! `enum Shape { Point(int n) }` could mean either; before the ruling the variant was taken, a type
//! error when the class was meant (`expected Point, found Shape`) and a silent variant build when the
//! payload fitted. The library-package shape is in `tests/class_variant_clash_project.rs`.
use super::super::*;

const HEAD: &str = "package Main;\nimport Core.Runtime.Entry;\nimport Core.Runtime.EntryKind;\nimport Core.Output;\n";

/// One `E-VARIANT-AMBIGUOUS` at the variant (`line`), naming the shared name and the enum, and
/// nothing else: no cascade at the construction site, whichever reading the code meant.
fn assert_one_clash(err: &str, line: usize) {
    assert!(
        err.contains("E-VARIANT-AMBIGUOUS"),
        "want E-VARIANT-AMBIGUOUS, got:\n{err}"
    );
    assert!(
        err.contains(&format!("at {line}:")),
        "want the error at line {line}, got:\n{err}"
    );
    assert!(
        err.contains("`Point`") && err.contains("`Shape`"),
        "want the class and the enum named, got:\n{err}"
    );
    assert_eq!(
        err.matches("type error").count(),
        1,
        "want exactly one diagnostic, got:\n{err}"
    );
}

#[test]
fn a_class_declared_before_a_variant_of_its_name_is_refused() {
    // The variant used to win: `expected Point, found Shape` at the construction.
    let err = cmd_check(&format!(
        "{HEAD}class Point {{ constructor(public int x) {{}} }}\n\
         enum Shape {{ Point(int n), Dot() }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Point p = new Point(3); Output.printLine(\"{{p.x}}\"); }}\n"
    ))
    .expect_err("the shared name must be refused");
    assert_one_clash(&err, 6);
}

#[test]
fn a_variant_declared_before_a_class_of_its_name_is_refused() {
    // The payload fitted, so the variant was built with no diagnostic, on all three legs.
    let err = cmd_check(&format!(
        "{HEAD}enum Shape {{ Point(int n), Dot() }}\n\
         class Point {{ constructor(public int x) {{}} }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Shape s = new Point(3); Output.printLine(\"x\"); }}\n"
    ))
    .expect_err("the shared name must be refused");
    assert_one_clash(&err, 5);
}

#[test]
fn no_use_of_the_name_cascades() {
    // An untyped binding, a field read, a discarded construction and a return: still the one error.
    let err = cmd_check(&format!(
        "{HEAD}class Point {{ constructor(public int x) {{}} }}\n\
         enum Shape {{ Point(int n), Dot() }}\n\
         function mk(): Point {{ return new Point(3); }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
           var p = new Point(3);\n\
           Output.printLine(\"{{p.x}} {{new Point(4).x}} {{mk().x}}\");\n\
           discard new Point(5);\n}}\n"
    ))
    .expect_err("the shared name must be refused");
    assert_one_clash(&err, 6);
}

#[test]
fn the_declarations_alone_are_refused() {
    // No construction at all: the rule is about the declarations, not a use.
    let err = cmd_check(&format!(
        "{HEAD}class Point {{ }}\nenum Shape {{ Point(int n), Dot() }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Output.printLine(\"x\"); }}\n"
    ))
    .expect_err("the shared name must be refused");
    assert_one_clash(&err, 6);
}

#[test]
fn a_user_class_named_like_an_injected_variant_is_its_own() {
    // `Core.Log`'s `Level` has an `Info()` variant; an injected variant is never constructed bare,
    // so a user `class Info` beside the import is unambiguous (VARIANT-SHADOWS-CLASS).
    let src = format!(
        "{HEAD}import Core.Log;\nclass Info {{ constructor(public int n) {{}} }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{ Info i = new Info(4); Output.printLine(\"{{i.n}}\"); }}\n"
    );
    assert_eq!(
        cmd_run(&src).expect("no clash with an injected variant"),
        "4\n"
    );
}

#[test]
fn a_variant_with_no_class_of_its_name_is_untouched() {
    let src = format!(
        "{HEAD}enum Shape {{ Point(int n), Dot() }}\n\
         #[Entry(kind: EntryKind.Cli)] function main(): void {{\n\
           Shape s = new Point(3);\n\
           Output.printLine(match (s) {{ Shape.Point(n) => \"p {{n}}\", Shape.Dot() => \"d\" }});\n}}\n"
    );
    assert_eq!(cmd_run(&src).expect("no class, no clash"), "p 3\n");
}

#[test]
fn the_lsp_reports_the_same_clash() {
    // Invariant 17 / DEC-252: the LSP path refuses it with the same code, at the same line.
    let src = format!("{HEAD}class Point {{ }}\nenum Shape {{ Point(int n), Dot() }}\n");
    let prog = lex_parse(&src).expect("parses");
    let ds = front_end_diagnostics(&prog);
    assert_eq!(ds.len(), 1, "want one diagnostic, got {ds:?}");
    assert_eq!(ds[0].code, Some("E-VARIANT-AMBIGUOUS"), "got {ds:?}");
    assert_eq!(ds[0].line, 6, "got {ds:?}");
}
