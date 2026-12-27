//! A function import calls what the call under the module's name does.

use super::{agrees, entry, load, refused};
use phorj::cli;

#[test]
fn an_imported_function_is_the_function_of_its_module() {
    agrees(
        &entry(
            "import Core.Regex.compile as rx; import Core.Regex.matches; import Core.Reflection.typeName; import Core.Json.encode as toJson; import Core.Json.decode as fromJson; import Core.Result;",
            "class P { constructor(public int x) {} }",
            r#"int? none = null; Output.printLine("{matches(rx("a"), "cat")} {typeName(1)} {typeName(new P(1))} {typeName(none)}"); Output.printLine(toJson(new P(2))); Output.printLine(match (fromJson<P>(toJson(new P(3)))) { Result.Success(p) => "{p.x}", Result.Failure(e) => e.message, });"#,
        ),
        &[],
        "true int P null\n{\"x\":2}\n3\n",
    );
}

/// The checks of the qualified call hold for the imported name.
#[test]
fn an_imported_function_is_checked_as_the_qualified_call_is() {
    for (imports, body, code) in [
        (
            "import Core.Regex.compile;",
            r#"var r = compile("((");"#,
            "E-REGEX-INVALID",
        ),
        (
            "import Core.Json.decode;",
            r#"var r = decode("1");"#,
            "E-JSON-DECODE-NO-TYPE",
        ),
    ] {
        let body = format!("{body} Output.printLine(\"x\");");
        let e = refused(&entry(imports, "", &body), &[]);
        assert!(e.contains(code), "{imports}: {e}");
    }
}

/// Two imports of one name are refused whoever wrote the functions.
#[test]
fn a_library_and_a_package_function_of_one_name_collide() {
    let dir = std::env::temp_dir().join(format!("phorj_import_scope_fn_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("Acme/Lib")).unwrap();
    std::fs::write(
        dir.join("Acme/Lib/reverse.phg"),
        "package Acme.Lib;\nfunction reverse(string s): string { return s; }",
    )
    .unwrap();
    let main = |imports: &str, call: &str| {
        let text = format!(
            "{}{}",
            super::HEAD,
            entry(imports, "", &format!("Output.printLine({call});"))
        );
        std::fs::write(dir.join("main.phg"), text).unwrap();
        phorj::loader::load(&dir.join("main.phg")).map(|_| ())
    };
    let clash = "import Acme.Lib.reverse; import Core.String.reverse;";
    let e = main(clash, r#"reverse("ab")"#).unwrap_err();
    assert!(e.contains("E-IMPORT-CONFLICT"), "{e}");
    let one = "import Acme.Lib.reverse; import Core.String.reverse as back;";
    main(one, r#"reverse(back("ab"))"#).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// PHP has no `Channel`: no alias of an import hides the use of one.
#[test]
fn an_alias_does_not_hide_a_channel_from_the_transpiler() {
    let (_dir, unit) = load(
        &entry(
            "import Core.Result; import Core.Result.Success as Channel;",
            "function f(Channel<int> c): void {} function g(): Result<int, string> { return new Channel(1); }",
            r#"Output.printLine("x");"#,
        ),
        &[],
    );
    let e = cli::transpile_program(&unit.program, &unit.diag_src).unwrap_err();
    assert!(e.contains("E-CONCURRENCY-NO-PHP"), "{e}");
}

/// An alias of a variant is what `new` builds, not a type of the library.
#[test]
fn a_variant_alias_is_no_library_type() {
    let lib = [(
        "Acme/Lib/wait.phg",
        "package Acme.Lib;\nimport Core.Time.Duration;\nfunction wait(): int { return new Duration(5).milliseconds; }",
    )];
    let e = refused(
        &entry(
            "import Acme.Lib.wait; import Core.Result; import Core.Result.Success as Duration;",
            "function f(Duration d): void {} function g(): Result<int, string> { return new Duration(1); }",
            r#"Output.printLine("{wait()}");"#,
        ),
        &lib,
    );
    assert!(e.contains("E-INJECTED-TYPE-BARE"), "{e}");
}

/// Nor does an alias of one library class make another class of that name one this file imports.
#[test]
fn an_alias_of_a_library_class_is_no_other_class() {
    let e = refused(
        &entry(
            "import Core.FileSystemModule.FileSystemIoError as FileSystemNotFoundError;",
            "",
            r#"Output.printLine(new FileSystemNotFoundError("x").message);"#,
        ),
        &[],
    );
    assert!(e.contains("E-INJECTED-TYPE-BARE"), "{e}");
}

/// A call under a module's name with no import says which import is missing, also when the library has a
/// type of that name.
#[test]
fn a_missing_module_import_is_named() {
    let lib = [(
        "Acme/Lib/a.phg",
        "package Acme.Lib;\nimport Core.Regex; import Core.Json;\nfunction a(): bool { return Regex.matches(Regex.compile(Json.stringify(new Json.Int(1))), \"1\"); }",
    )];
    for (call, module) in [
        (r#"Regex.compile("a")"#, "Core.Regex"),
        (r#"Json.stringify(null)"#, "Core.Json"),
        (r#"Math.abs(1)"#, "Core.Math"),
    ] {
        let body = format!("bool x = a(); var y = {call}; Output.printLine(\"x\");");
        let e = refused(&entry("import Acme.Lib.a;", "", &body), &lib);
        assert!(
            e.contains(&format!("add `import {module};`")),
            "{call}: {e}"
        );
    }
}

/// Only a function that takes or gives a type of its module brings the module's types with it.
#[test]
fn a_function_import_leaves_the_names_of_other_types_alone() {
    for (import, decls, body, want) in [
        (
            "import Core.Regex.quoteMeta;",
            "class Regex { public int v = 7; }",
            r#"Output.printLine("{quoteMeta("a.b")} {new Regex().v}");"#,
            "a\\.b 7\n",
        ),
        (
            "import Core.Log.info;",
            "class Logger { public int v = 7; } enum Level { Low, High }",
            r#"if (1 > 2) { info("x"); } Output.printLine("{new Logger().v}");"#,
            "7\n",
        ),
    ] {
        agrees(&entry(import, decls, body), &[], want);
    }
    let lib = ("Acme/Lib/quoted.phg", "package Acme.Lib;\nimport Core.Regex.quoteMeta;\nfunction quoted(string s): string { return quoteMeta(s); }");
    agrees(
        &entry(
            "import Acme.Lib.quoted;",
            "class Regex { public int v = 7; }",
            r#"Output.printLine("{quoted("a.b")} {new Regex().v}");"#,
        ),
        &[lib],
        "a\\.b 7\n",
    );
}

/// A function that takes or gives the module's type: a class of that name would pass for it.
#[test]
fn a_function_of_a_library_type_refuses_a_class_of_its_name() {
    for (import, body) in [
        (
            "import Core.Regex.compile;",
            r#"Regex r = compile("a"); Output.printLine("{r.v}");"#,
        ),
        (
            "import Core.Regex.matches;",
            r#"Output.printLine("{matches(new Regex(), "a")}");"#,
        ),
    ] {
        let e = refused(
            &entry(import, "class Regex { public int v = 7; }", body),
            &[],
        );
        assert!(e.contains("E-DUP-TYPE"), "{import}: {e}");
    }
}
