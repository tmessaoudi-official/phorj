use super::*;

// --- project mode ------------------------------------------------------

#[test]
fn project_merges_files_flat() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Acme.Util;\n// Util referenced for the unused-import scan\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}\nfunction local() -> void {}",
    );
    tmp.write(
        "src/Acme/Util/parse.phg",
        "package Acme.Util;\nfunction parse() -> void {}",
    );
    let u = load(&entry).unwrap();
    assert_eq!(u.program.package, ["Main"]);
    // Items from both files are merged into one flat program.
    assert!(
        u.program.items.len() >= 3,
        "merged items: {:?}",
        u.program.items.len()
    );
    assert!(u.diag_src.is_empty(), "merged unit has no single source");
}

#[test]
fn project_load_reports_stats() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Acme.Util;\n// Util referenced for the unused-import scan\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}\nclass C {}",
    );
    tmp.write(
        "src/Acme/Util/parse.phg",
        "package Acme.Util;\nfunction parse() -> void {}",
    );
    let u = load(&entry).unwrap();
    let stats = u.stats.expect("project mode reports stats");
    assert_eq!(stats.files, 2, "two source files");
    assert_eq!(stats.packages, 2, "main + Acme.Util");
    assert_eq!(stats.defs, 3, "main, C, parse");
    // The human summary mentions the project-wide scope.
    let summary = stats.summary();
    assert!(summary.contains("2 files"), "got: {summary}");
    assert!(summary.contains("whole project"), "got: {summary}");
}

#[test]
fn project_main_is_folder_exempt_at_root() {
    let tmp = TempDir::new();
    // main lives at the project root, outside src/ — allowed.
    let entry = tmp.write(
        "main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    let u = load(&entry).unwrap();
    assert_eq!(u.program.package, ["Main"]);
}

#[test]
fn folder_path_mismatch_is_rejected() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Acme.Wrong;\n\
         // Wrong referenced for the unused-import scan\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    // File sits in src/Acme/Util but declares the wrong package — reached via its DECLARED name.
    tmp.write(
        "src/Acme/Util/parse.phg",
        "package Acme.Wrong;\nfunction parse() -> void {}",
    );
    let err = load(&entry).unwrap_err();
    assert!(err.contains("E-PKG-PATH"), "got: {err}");
    assert!(err.contains("does not match its location"), "got: {err}");
}

#[test]
fn non_main_directly_in_source_root_is_rejected() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport App;\n\
         // App referenced for the unused-import scan\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    tmp.write("src/loose.phg", "package App;\nfunction f() -> void {}");
    let err = load(&entry).unwrap_err();
    assert!(
        err.contains("cannot sit directly in the source root"),
        "got: {err}"
    );
}

#[test]
fn library_package_outside_source_root_is_rejected() {
    let tmp = TempDir::new();
    tmp.write(
        "src/main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    // A dotted package outside src/ run AS THE ENTRY — legal under DEC-282 (any file may be an
    // entry; the old outside-the-source-root rejection retired with the manifest).
    tmp.write(
        "lib/parse.phg",
        "package Acme.Util;\nfunction parse() -> void {}",
    );
    let u = load(&tmp.path().join("lib/parse.phg")).expect("a library entry loads");
    assert_eq!(u.program.package, ["Acme", "Util"]);
}

#[test]
fn missing_entry_file_errors() {
    let tmp = TempDir::new();
    let err = load(&tmp.path().join("does-not-exist.phg")).unwrap_err();
    assert!(err.contains("cannot read"), "got: {err}");
}

#[test]
fn duplicate_function_in_package_is_rejected() {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Acme.Util;\n\
         // Util referenced for the unused-import scan\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    // Two files in the same package each define `f` — collides after the flat merge.
    tmp.write(
        "src/Acme/Util/a.phg",
        "package Acme.Util;\nfunction f() -> void {}",
    );
    tmp.write(
        "src/Acme/Util/b.phg",
        "package Acme.Util;\nfunction f() -> void {}",
    );
    // PROJECT-FN-OVERLOAD-DUP-DEF (DEC-670 (a)): same-named functions of one visibility form an
    // overload set across files, so the load succeeds and the checker refuses two identical
    // signatures, as it does in one file.
    let unit = load(&entry).expect("an overload set loads");
    let errs = crate::checker::check(&unit.program).unwrap_err();
    assert!(
        errs.iter().any(|d| d.code == Some("E-OVERLOAD-DUPLICATE")),
        "got: {errs:?}"
    );
}

/// A load that must still fail with `E-DUP-DEF` (PROJECT-FN-OVERLOAD-DUP-DEF): `a` and `b` are the
/// two files of package `Acme.Util`.
fn dup_def_load(a: &str, b: &str) -> String {
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Acme.Util;\n\
         // Util referenced for the unused-import scan\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    tmp.write("src/Acme/Util/a.phg", &format!("package Acme.Util;\n{a}"));
    tmp.write("src/Acme/Util/b.phg", &format!("package Acme.Util;\n{b}"));
    let err = load(&entry).unwrap_err();
    assert!(err.contains("E-DUP-DEF"), "got: {err}");
    err
}

#[test]
fn overloads_of_different_visibility_still_collide() {
    let err = dup_def_load(
        "private function f(int n): void {}",
        "public function f(string s): void {}",
    );
    assert!(err.contains("share one visibility"), "got: {err}");
}

#[test]
fn a_private_overload_set_over_two_files_still_collides() {
    dup_def_load(
        "private function f(int n): void {}",
        "private function f(string s): void {}",
    );
}

#[test]
fn vendored_package_main_is_inert() {
    // DEC-282: a `package Main` file inside vendor/ is UNREACHABLE (Main is never indexed, never
    // importable) — the old E-VENDOR-MAIN collision cannot occur; the stray file is simply inert.
    let tmp = TempDir::new();
    let entry = tmp.write(
        "src/main.phg",
        "package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Acme.Lib;\n\
         // Lib referenced for the unused-import scan\n#[Entry(kind: EntryKind.Cli)] function main() -> void {}",
    );
    tmp.write(
        "vendor/Acme/Lib/Real.phg",
        "package Acme.Lib;\npublic function real() -> int { return 1; }",
    );
    tmp.write(
        "vendor/Acme/Lib/oops.phg",
        "package Main;\nfunction stray() -> void {}",
    );
    let u = load(&entry).expect("the stray vendored Main file is inert");
    assert_eq!(u.program.package, ["Main"]);
}

/// An alias is a type of its package: it clashes with a class of that package, not with one of another,
/// and is imported like one.
#[test]
fn an_alias_belongs_to_its_package() {
    let project = |main: &str, a: &str, b: &str| {
        let tmp = TempDir::new();
        let entry = tmp.write(
            "src/main.phg",
            &format!("package Main; import Core.Runtime.Entry; import Core.Runtime.EntryKind;\nimport Acme.Text; {main}\n#[Entry(kind: EntryKind.Cli)] function main(): void {{ int n = Text.f(); }}"),
        );
        tmp.write("src/Acme/Text/a.phg", &format!("package Acme.Text;\n{a}"));
        tmp.write("src/Acme/Text/Foo.phg", &format!("package Acme.Text;\n{b}"));
        let unit = load(&entry)?;
        crate::cli::check_and_expand(&unit.program, &unit.diag_src).map(drop)
    };
    let uses = "type Foo = int; function f(): Foo { return 1; }";
    let class = "class Foo { constructor() {} }";
    assert_eq!(project(class, uses, ""), Ok(()));
    assert_eq!(
        project(
            "import Acme.Text.Foo as Num; function g(): Num { return 2; }",
            uses,
            ""
        ),
        Ok(())
    );
    // A type parameter hides an alias or a class of its name.
    let bag = "type T = int; function f(): T { return k(new Bag(\"q\").get(), 1).length(); }
        private class Bag<T> { constructor(private T v) {} function get(): T { return this.v; } }
        private function k<U>(U u, T n): U { return u; }";
    let bag = &format!("import Core.String; {bag}");
    assert_eq!(project("", bag, ""), Ok(()));
    let bag = &bag
        .replace("type T = int;", "")
        .replace("(): T { return k", "(): int { return k")
        .replace("T n)", "int n)");
    assert_eq!(project("", &bag.replace('T', "Foo"), class), Ok(()));
    let twice = project("", uses, class).unwrap_err();
    assert!(twice.contains("E-DUP-DEF"), "{twice}");
    let clash = project(&format!("import Acme.Text.Foo; {class}"), uses, "").unwrap_err();
    assert!(clash.contains("E-IMPORT-SHADOW"), "{clash}");
}
